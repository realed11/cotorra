import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  Alert02Icon,
  AlertCircleIcon,
  BookEditIcon,
  Cancel01Icon,
  Copy01Icon,
  InformationCircleIcon,
} from "@hugeicons/core-free-icons";
import { motion } from "motion/react";
import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import "./RecordingOverlay.css";
import { commands, events } from "@/bindings";
import type { HideFor, Notice, NoticeAction, OverlayAlign } from "@/bindings";
import { syncLanguageFromSettings } from "@/i18n";
import { noticeDisplay, noticeTitle } from "@/lib/notices";
import { Icon } from "@/components/ui/Icon";
import CotorraGlyph from "@/components/icons/CotorraGlyph";

// What the backend asks the indicator to show.
type BackendState =
  | "recording"
  | "streaming"
  | "transcribing"
  | "processing"
  | "idle"
  | "notice"
  | "live_notice";

// What the indicator draws: the live waveform, the "working" spinner, its
// buttons while nothing is dictated, or a notice card.
type Mode = "listening" | "working" | "idle" | "notice";

/** What the card's button says: an undo, unless the action is something
 *  else. */
const ACTION_LABEL: Record<NoticeAction["kind"], string> = {
  forget_words: "overlay.undo",
  recover_dictation: "overlay.undo",
  install_update: "overlay.update",
  retry_dictation: "overlay.retry",
  open_microphone_settings: "overlay.checkMicrophone",
  show_indicator: "overlay.show",
};

/** The pill's own menu, on a right click: how long to hide it. */
const HIDE_FOR: { period: HideFor; label: string }[] = [
  { period: "ten_minutes", label: "overlay.hideTenMinutes" },
  { period: "hour", label: "overlay.hideHour" },
  { period: "session", label: "overlay.hideSession" },
];

// The menu closes itself this long after the pointer leaves the pill.
const MENU_LEAVE_MS = 1500;

const modeOf = (state: BackendState): Mode =>
  state === "recording" || state === "streaming"
    ? "listening"
    : state === "notice" || state === "live_notice"
      ? "notice"
      : state === "idle"
        ? "idle"
        : "working";

// The app the dictation will go into, sent at the start of each recording.
interface TargetApp {
  name: string;
  bundle_id: string;
  icon: string | null;
}

// Mic levels arrive as 16 FFT buckets, lowest frequencies first. Speech sits in
// the low ones, so those go to the middle bars and the waveform swells from its
// centre. `SHAPE` tapers the ends, which also keeps silence a row of dots.
const BARS = 8;
const BUCKET_FOR_BAR = [6, 4, 2, 0, 1, 3, 5, 7];
const SHAPE = [0.38, 0.58, 0.8, 1, 1, 0.8, 0.58, 0.38];
const BAR_MIN = 2;
const BAR_MAX = 12;

// Matches the delay in `hide_recording_overlay`, so a notice can fade out.
const FADE_MS = 300;

// How long a notice card waits before it dismisses itself, shown by the ring
// around its close button. One with a button waits longer, to be read and
// acted on. The pointer over the card holds it.
const NOTICE_HOLD_MS = 4000;
const NOTICE_WITH_ACTION_HOLD_MS = 6000;

// After the last window move of a drag, wait this long before snapping.
const SNAP_AFTER_MS = 180;

// Timings measured frame by frame from Willow's bar, which this indicator
// follows (see .research/willow-bar):
// - the pill starts as a small dome on the screen edge and is in place about
//   115 ms later, with a slight overshoot that settles by 150 ms;
// - it leaves on a plain 130 ms fade, with no movement;
// - a notice card grows out of the edge in about 170 ms and its text fades in
//   after it.
const PILL_SPRING = { type: "spring", stiffness: 990, damping: 45 } as const;
const CARD_SPRING = { type: "spring", stiffness: 520, damping: 36 } as const;
const PILL_FADE_S = 0.13;
const CARD_FADE_S = 0.18;

const cx = (...parts: (string | false | null | undefined)[]) =>
  parts.filter(Boolean).join(" ");

// A padlock drawn for this app: the hands-free mark.
const Lock: React.FC = () => (
  <svg className="ind-lock" viewBox="0 0 18 24" aria-hidden="true">
    <path
      d="M5 11V7.5a4 4 0 0 1 8 0V11"
      fill="none"
      stroke="currentColor"
      strokeWidth="2.6"
      strokeLinecap="round"
    />
    <rect
      x="1.5"
      y="10"
      width="15"
      height="12.5"
      rx="3.2"
      fill="currentColor"
    />
  </svg>
);

/** A shape that grows out of the screen edge: it starts squashed against the
 *  edge and springs into place, then leaves on a plain fade. The hidden state
 *  resets the squash only after the fade, where nobody sees it. */
const rise = (
  open: boolean,
  fromTop: boolean,
  spring: typeof PILL_SPRING | typeof CARD_SPRING,
  fade: number,
  squash: { y: number; scaleX: number; scaleY: number },
) => ({
  initial: false as const,
  animate: open
    ? { opacity: 1, y: 0, scaleX: 1, scaleY: 1 }
    : { opacity: 0, ...squash, y: fromTop ? -squash.y : squash.y },
  transition: open
    ? { ...spring, opacity: { duration: 0.03 } }
    : {
        opacity: { duration: fade, ease: "easeOut" as const },
        // Hold the shape still until the fade is over, then reset it.
        default: { type: "tween" as const, duration: 0.01, delay: fade },
      },
});

const RecordingOverlay: React.FC = () => {
  const { t } = useTranslation();
  const [shown, setShown] = useState(false);
  const [mode, setMode] = useState<Mode>("listening");
  const [polishing, setPolishing] = useState(false);
  // Hands-free: the recording outlives the key, and a lock says so.
  const [locked, setLocked] = useState(false);
  // The key came up after a tap and a second tap may follow: nothing to show.
  const [tapped, setTapped] = useState(false);
  // The microphone can take a moment to deliver samples after it opens.
  const [captureReady, setCaptureReady] = useState(false);
  const [levels, setLevels] = useState<number[]>(Array(BARS).fill(0));
  const [notice, setNotice] = useState<Notice | null>(null);
  // Bumped by each notice, so one like the last still restarts the countdown.
  const [noticeSeq, setNoticeSeq] = useState(0);
  // The pointer is over the card: its countdown waits.
  const [held, setHeld] = useState(false);
  const holdLeft = useRef(0);
  const [app, setApp] = useState<TargetApp | null>(null);
  const [position, setPosition] = useState<"top" | "bottom">("bottom");
  const [align, setAlign] = useState<OverlayAlign>("center");
  // A right click turned the pill into its menu.
  const [menu, setMenu] = useState(false);
  const menuTimer = useRef<ReturnType<typeof setTimeout>>();

  const smoothed = useRef<number[]>(Array(16).fill(0));
  const fadeTimer = useRef<ReturnType<typeof setTimeout>>();
  const snapTimer = useRef<ReturnType<typeof setTimeout>>();
  const dragging = useRef(false);

  useEffect(() => {
    const readPlacement = () =>
      commands.getAppSettings().then((settings) => {
        if (settings.status !== "ok") return;
        setPosition(
          settings.data.overlay_position === "top" ? "top" : "bottom",
        );
        setAlign(settings.data.overlay_align ?? "center");
      });

    const subscriptions = [
      listen<TargetApp | null>("overlay-app", (event) => setApp(event.payload)),

      listen<Notice>("overlay-notice", (event) => {
        clearTimeout(fadeTimer.current);
        setNotice(event.payload);
        setNoticeSeq((seq) => seq + 1);
        setHeld(false);
      }),

      listen<BackendState>("show-overlay", (event) => {
        const next = modeOf(event.payload);
        clearTimeout(fadeTimer.current);
        if (next !== "notice") setNotice(null);
        if (next === "listening") {
          setCaptureReady(false);
          smoothed.current = Array(16).fill(0);
          setLevels(Array(BARS).fill(0));
        }
        setPolishing(event.payload === "processing");
        setMode(next);
        setShown(true);
        // A dictation that starts over the idle pill gets its waveform.
        if (next !== "working") setMenu(false);

        // Fire and forget: neither may hold up the indicator.
        void syncLanguageFromSettings();
        void readPlacement();
      }),

      listen("hide-overlay", () => {
        setShown(false);
        setCaptureReady(false);
        setLocked(false);
        setTapped(false);
        // The notice and the menu keep rendering while they fade out.
        clearTimeout(fadeTimer.current);
        fadeTimer.current = setTimeout(() => {
          setNotice(null);
          setMenu(false);
        }, FADE_MS);
      }),

      listen("recording-ready", () => setCaptureReady(true)),

      listen<number[]>("mic-level", (event) => {
        const next = smoothed.current.map(
          (prev, i) => prev * 0.7 + (event.payload[i] || 0) * 0.3,
        );
        smoothed.current = next;
        setLevels(BUCKET_FOR_BAR.map((bucket) => next[bucket]));
      }),

      events.recordingStateEvent.listen(({ payload }) => {
        setLocked(payload.phase === "locked");
        setTapped(payload.phase === "tapped");
      }),

      // The pill can be dragged. The system moves the window; once it stops
      // moving, the backend settles it on the nearest of its six anchors.
      getCurrentWindow().onMoved(() => {
        if (!dragging.current) return;
        clearTimeout(snapTimer.current);
        snapTimer.current = setTimeout(() => {
          dragging.current = false;
          void commands.snapOverlay().then(readPlacement);
        }, SNAP_AFTER_MS);
      }),
    ];

    return () => {
      clearTimeout(fadeTimer.current);
      clearTimeout(snapTimer.current);
      clearTimeout(menuTimer.current);
      subscriptions.forEach((subscription) =>
        subscription.then((unlisten) => unlisten()),
      );
    };
  }, []);

  const shownNotice = mode === "notice" ? notice : null;
  const open = shown && !tapped;
  const hold = notice?.action ? NOTICE_WITH_ACTION_HOLD_MS : NOTICE_HOLD_MS;
  const counting = open && !!shownNotice;

  // A new notice starts its countdown in full.
  useEffect(() => {
    holdLeft.current = hold;
  }, [noticeSeq, hold]);

  // Dismisses the card when its countdown runs out, pausing while it's held.
  useEffect(() => {
    if (!counting || held) return;
    const started = Date.now();
    const timer = setTimeout(
      () => void commands.dismissOverlayNotice(),
      holdLeft.current,
    );
    return () => {
      clearTimeout(timer);
      holdLeft.current = Math.max(0, holdLeft.current - (Date.now() - started));
    };
  }, [counting, held, noticeSeq]);
  const handsFree = locked && mode === "listening";
  const fromTop = position === "top";

  const label = shownNotice
    ? noticeTitle(t, shownNotice)
    : mode === "working"
      ? t(polishing ? "overlay.processing" : "overlay.transcribing")
      : mode === "idle"
        ? t("overlay.ready")
        : t("overlay.listening");

  // The pill's buttons must not start a drag of it.
  const noDrag = (event: React.PointerEvent) => event.stopPropagation();
  const openMenu = (event: React.MouseEvent) => {
    event.preventDefault();
    clearTimeout(menuTimer.current);
    setMenu(true);
  };
  const holdMenu = () => clearTimeout(menuTimer.current);
  const leaveMenu = () => {
    clearTimeout(menuTimer.current);
    menuTimer.current = setTimeout(() => setMenu(false), MENU_LEAVE_MS);
  };

  const startDrag = (event: React.PointerEvent) => {
    if (event.button !== 0) return;
    dragging.current = true;
    void getCurrentWindow().startDragging();
  };

  // Both shapes stay mounted so each can rise from the edge and fade away;
  // the notice keeps its content while it fades.
  const explanation = notice
    ? (noticeDisplay(notice.code).explanation?.(t) ?? notice.detail)
    : null;
  const action = notice?.action ?? null;
  const levelIcon =
    (notice && noticeDisplay(notice.code).icon) ??
    (notice?.level === "error"
      ? AlertCircleIcon
      : notice?.level === "warning"
        ? Alert02Icon
        : InformationCircleIcon);

  return (
    <div className={cx("stage", `at-${position}`, `align-${align}`)}>
      <motion.div
        className={cx(
          "pill",
          open && !shownNotice && "is-open",
          menu ? "is-menu" : `is-${mode}`,
          !menu && handsFree && "is-hands-free",
          !menu && mode !== "idle" && app?.icon && "has-app",
        )}
        role="status"
        aria-label={label}
        onPointerDown={startDrag}
        onContextMenu={openMenu}
        onPointerEnter={holdMenu}
        onPointerLeave={leaveMenu}
        {...rise(open && !shownNotice, fromTop, PILL_SPRING, PILL_FADE_S, {
          y: 30,
          scaleX: 0.45,
          scaleY: 0.7,
        })}
      >
        {menu ? (
          <div className="ind-menu">
            <span>{t("overlay.hide")}</span>
            {HIDE_FOR.map(({ period, label }) => (
              <button
                key={period}
                className="ind-chip"
                title={
                  period === "session"
                    ? t("overlay.hideSessionHint")
                    : undefined
                }
                onPointerDown={noDrag}
                onClick={() => commands.hideOverlayFor(period)}
              >
                {t(label)}
              </button>
            ))}
          </div>
        ) : mode === "idle" ? (
          <div className="ind-actions">
            <button
              className="ind-btn"
              title={t("overlay.openApp")}
              aria-label={t("overlay.openApp")}
              onPointerDown={noDrag}
              onClick={() => commands.openAppFromOverlay(false)}
            >
              <CotorraGlyph width={17} height={17} />
            </button>
            <button
              className="ind-btn"
              title={t("overlay.copyLast")}
              aria-label={t("overlay.copyLast")}
              onPointerDown={noDrag}
              onClick={() => commands.copyLastDictationFromOverlay()}
            >
              <Icon icon={Copy01Icon} size={15} strokeWidth={2} />
            </button>
            <button
              className="ind-btn"
              title={t("overlay.addTerm")}
              aria-label={t("overlay.addTerm")}
              onPointerDown={noDrag}
              onClick={() => commands.openAppFromOverlay(true)}
            >
              <Icon icon={BookEditIcon} size={15} strokeWidth={2} />
            </button>
          </div>
        ) : (
          <>
            {app?.icon && <img className="ind-app" src={app.icon} alt="" />}
            {/* The waveform and the spinner share one slot and crossfade, so the
                pill keeps its size when the recording ends. */}
            <div className="ind-slot">
              <div className={cx("ind-wave", !captureReady && "is-arming")}>
                {levels.map((level, i) => {
                  const loudness = Math.min(1, Math.pow(level, 0.6) * 2);
                  return (
                    <i
                      key={i}
                      style={{
                        height: `${BAR_MIN + loudness * SHAPE[i] * (BAR_MAX - BAR_MIN)}px`,
                      }}
                    />
                  );
                })}
              </div>
              <span className="ind-spinner" />
            </div>
            <Lock />
          </>
        )}
      </motion.div>

      <motion.div
        className={cx(
          "card",
          open && shownNotice && "is-open",
          notice && `level-${notice.level}`,
          held && "is-held",
        )}
        role="alert"
        onPointerEnter={() => setHeld(true)}
        onPointerLeave={() => setHeld(false)}
        {...rise(open && !!shownNotice, fromTop, CARD_SPRING, CARD_FADE_S, {
          y: 40,
          scaleX: 0.5,
          scaleY: 0.4,
        })}
      >
        {notice && (
          <motion.div
            className="card-body"
            initial={false}
            animate={{ opacity: open && shownNotice ? 1 : 0 }}
            transition={
              open && shownNotice
                ? { duration: 0.16, delay: 0.14 }
                : { duration: 0.06 }
            }
          >
            {/* Hugeicons are outlines: a heavier stroke keeps the glyph as
                present on black as the filled one it replaced. */}
            <Icon
              icon={levelIcon}
              size={18}
              strokeWidth={2}
              className="card-icon"
            />
            <div className="card-text">
              <strong>{noticeTitle(t, notice)}</strong>
              {action ? (
                <button
                  className="card-action"
                  onClick={() => commands.runNoticeAction(action)}
                >
                  {t(ACTION_LABEL[action.kind])}
                </button>
              ) : (
                explanation && <span>{explanation}</span>
              )}
            </div>
            <button
              className="card-close"
              aria-label={t("overlay.dismiss")}
              onClick={() => commands.dismissOverlayNotice()}
            >
              <Icon icon={Cancel01Icon} size={10} strokeWidth={2.6} />
              {/* The countdown to the card dismissing itself. */}
              <svg
                key={noticeSeq}
                className="card-ring"
                viewBox="0 0 22 22"
                aria-hidden="true"
              >
                <circle
                  cx="11"
                  cy="11"
                  r="10.5"
                  pathLength={100}
                  style={{ animationDuration: `${hold}ms` }}
                />
              </svg>
            </button>
          </motion.div>
        )}
      </motion.div>
    </div>
  );
};

export default RecordingOverlay;
