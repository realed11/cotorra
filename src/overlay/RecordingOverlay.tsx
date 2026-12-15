import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  ExclamationMarkBigIcon,
  Tick02Icon,
  Undo02Icon,
  BookEditIcon,
  Cancel01Icon,
  Copy01Icon,
  InformationCircleIcon,
} from "@hugeicons/core-free-icons";
import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import "./RecordingOverlay.css";
import { commands, events } from "@/bindings";
import type {
  HideFor,
  Notice,
  NoticeAction,
  OverlayAlign,
  OverlayPosition,
} from "@/bindings";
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

interface OverlayView {
  generation: number;
  state: BackendState;
  position: OverlayPosition;
  align: OverlayAlign;
  notice: Notice | null;
}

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
const BUCKET_FOR_BAR = [6, 4, 2, 0, 1, 3, 5, 7];
const SHAPE = [0.38, 0.58, 0.8, 1, 1, 0.8, 0.58, 0.38];
const SILENCE = BUCKET_FOR_BAR.map(() => 0);
const BAR_MIN = 2;
const BAR_MAX = 12;

// Let the pill finish fading after Esc. Saving the recording usually takes
// some of that time already. A new dictation never waits for the card.
const CANCEL_FADE_MS = 200;

// How long a notice card waits before it dismisses itself, shown by the ring
// around its close button. One with a button waits longer, to be read and
// acted on. The pointer over the card holds it.
const NOTICE_HOLD_MS = 4000;
const NOTICE_WITH_ACTION_HOLD_MS = 6000;

// After the last window move of a drag, wait this long before snapping.
const SNAP_AFTER_MS = 180;

const cx = (...parts: (string | false | null | undefined)[]) =>
  parts.filter(Boolean).join(" ");

// A padlock drawn for this app: the hands-free mark.
const Lock: React.FC = () => (
  <span className="ind-lock" aria-hidden="true">
    <svg width="11" height="14" viewBox="0 0 18 24">
      <path
        className="ind-shackle"
        d="M4.6 11V7a4.4 4.4 0 0 1 8.8 0V11"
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
  </span>
);

const RecordingOverlay: React.FC = () => {
  const { t } = useTranslation();
  const [shown, setShown] = useState(false);
  const [cancelled, setCancelled] = useState(false);
  const [mode, setMode] = useState<Mode>("listening");
  const [polishing, setPolishing] = useState(false);
  // Hands-free: the recording outlives the key, and a lock says so.
  const [locked, setLocked] = useState(false);
  // The key came up after a tap and a second tap may follow: nothing to show.
  const [tapped, setTapped] = useState(false);
  // The microphone can take a moment to deliver samples after it opens.
  const [captureReady, setCaptureReady] = useState(false);
  const [levels, setLevels] = useState(SILENCE);
  const [notice, setNotice] = useState<Notice | null>(null);
  // Bumped by each notice, so one like the last still restarts the countdown.
  const [noticeSeq, setNoticeSeq] = useState(0);
  // The pointer is over the card: its countdown waits.
  const [held, setHeld] = useState(false);
  const holdLeft = useRef(0);
  const [app, setApp] = useState<TargetApp | null>(null);
  const [position, setPosition] = useState<OverlayPosition>("bottom");
  const [align, setAlign] = useState<OverlayAlign>("center");
  // A right click turned the pill into its menu.
  const [menu, setMenu] = useState(false);
  const menuTimer = useRef<ReturnType<typeof setTimeout>>();

  const snapTimer = useRef<ReturnType<typeof setTimeout>>();
  const dragging = useRef(false);

  useEffect(() => {
    let cancelUntil = 0;
    let pendingCard: ReturnType<typeof setTimeout> | undefined;
    let listening = false;
    let ready = false;
    // Phase events can arrive before the queued window show. Keep the
    // current lock separate from the one still fading on the old pill.
    let lockedByKey = false;
    const show = (view: OverlayView) => {
      const next = modeOf(view.state);
      listening = next === "listening";
      ready = false;
      if (listening) {
        setLocked(lockedByKey);
        setCaptureReady(false);
        setLevels(SILENCE);
        setApp(null);
      }
      setPosition(view.position);
      setAlign(view.align);
      setNotice(view.notice);
      if (view.notice) setNoticeSeq(view.generation);
      else setHeld(false);
      setPolishing(view.state === "processing");
      // A card takes over the panel while the old pill fades in place.
      if (next !== "notice") setMode(next);
      setCancelled(false);
      setShown(true);
      clearTimeout(menuTimer.current);
      setMenu(false);
      if (next !== "working") void syncLanguageFromSettings();
    };

    const subscriptions = [
      listen<TargetApp | null>("overlay-app", (event) => setApp(event.payload)),
      listen<[OverlayPosition, OverlayAlign]>(
        "overlay-placement",
        ({ payload }) => {
          setPosition(payload[0]);
          setAlign(payload[1]);
        },
      ),

      listen<OverlayView>("show-overlay", ({ payload }) => {
        clearTimeout(pendingCard);
        const wait =
          payload.notice?.code === "DictationCancelled"
            ? cancelUntil - performance.now()
            : 0;
        cancelUntil = 0;
        if (wait > 0) pendingCard = setTimeout(() => show(payload), wait);
        else show(payload);
      }),

      listen<boolean>("hide-overlay", ({ payload: cancelled }) => {
        clearTimeout(pendingCard);
        listening = false;
        lockedByKey = false;
        cancelUntil =
          cancelled &&
          !window.matchMedia("(prefers-reduced-motion: reduce)").matches
            ? performance.now() + CANCEL_FADE_MS
            : 0;
        setCancelled(cancelled);
        setShown(false);
        setTapped(false);
        setHeld(false);
        // Keep the content still while it fades, including a lock or menu.
      }),

      listen("recording-ready", () => {
        if (!listening) return;
        ready = true;
        setCaptureReady(true);
      }),

      listen<number[]>("mic-level", ({ payload }) => {
        if (!listening || !ready) return;
        // A syllable should register on its first frame. Release a little
        // more slowly, settling all the way back to dots between words.
        setLevels((previous) =>
          BUCKET_FOR_BAR.map((bucket, i) => {
            const value = payload[bucket] || 0;
            const weight = value > previous[i] ? 0.8 : 0.42;
            const level = previous[i] + weight * (value - previous[i]);
            return level < 0.01 ? 0 : level;
          }),
        );
      }),

      events.recordingStateEvent.listen(({ payload }) => {
        // Expiring a lone tap must never flash the pill back on screen.
        lockedByKey = payload.phase === "locked";
        if (payload.phase === "cancelled") return;
        setLocked(lockedByKey);
        setTapped(payload.phase === "tapped");
      }),

      // The pill can be dragged. The system moves the window; once it stops
      // moving, the backend settles it on the nearest of its six anchors.
      getCurrentWindow().onMoved(() => {
        if (!dragging.current) return;
        clearTimeout(snapTimer.current);
        snapTimer.current = setTimeout(() => {
          dragging.current = false;
          void commands.snapOverlay();
        }, SNAP_AFTER_MS);
      }),
    ];

    return () => {
      clearTimeout(pendingCard);
      clearTimeout(snapTimer.current);
      clearTimeout(menuTimer.current);
      subscriptions.forEach((subscription) =>
        subscription.then((unlisten) => unlisten()),
      );
    };
  }, []);

  const pillOpen = shown && !notice && !(tapped && mode === "listening");
  const cardOpen = shown && !!notice;
  const hold = notice?.action ? NOTICE_WITH_ACTION_HOLD_MS : NOTICE_HOLD_MS;

  // Tell the native sound player only once this card has mounted. Undo
  // can be delayed by a cancel fade or superseded by another recording.
  useEffect(() => {
    if (cardOpen) void commands.overlayNoticeShown(noticeSeq);
  }, [cardOpen, noticeSeq]);

  // A new notice starts its countdown in full.
  useEffect(() => {
    holdLeft.current = hold;
  }, [noticeSeq, hold]);

  // Dismisses the card when its countdown runs out, pausing while it's held.
  useEffect(() => {
    if (!cardOpen || held) return;
    const started = Date.now();
    const timer = setTimeout(
      () => void commands.dismissOverlayNotice(),
      holdLeft.current,
    );
    return () => {
      clearTimeout(timer);
      holdLeft.current = Math.max(0, holdLeft.current - (Date.now() - started));
    };
  }, [cardOpen, held, noticeSeq]);
  const handsFree = locked && mode === "listening";

  const label =
    mode === "working"
      ? t(polishing ? "overlay.processing" : "overlay.transcribing")
      : mode === "idle"
        ? t("overlay.ready")
        : !captureReady
          ? t("overlay.arming")
          : handsFree
            ? t("overlay.handsFree")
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
  const learned = notice?.code === "WordLearned" && notice.detail;
  const outcome =
    notice?.code === "WordLearned" || notice?.code === "LastDictationCopied"
      ? "success"
      : notice?.code === "NoDictationToCopy"
        ? "warning"
        : notice?.level;
  const levelIcon =
    (notice && noticeDisplay(notice.code).icon) ??
    (outcome === "success"
      ? Tick02Icon
      : outcome === "error" || outcome === "warning"
        ? ExclamationMarkBigIcon
        : notice?.code === "DictationCancelled"
          ? Undo02Icon
          : InformationCircleIcon);

  return (
    <div className={cx("stage", `at-${position}`, `align-${align}`)}>
      <div
        className={cx(
          "pill",
          pillOpen && "is-open",
          cancelled && "is-cancelled",
          menu ? "is-menu" : `is-${mode}`,
          !menu && handsFree && "is-hands-free",
          !menu && mode !== "idle" && app?.icon && "has-app",
        )}
        role="status"
        aria-label={label}
        aria-hidden={!pillOpen}
        onPointerDown={startDrag}
        onContextMenu={openMenu}
        onPointerEnter={holdMenu}
        onPointerLeave={leaveMenu}
      >
        <CotorraGlyph className="ind-rise" width={16} height={16} />
        <div className="ind-face">
          {menu ? (
            <div className="ind-menu">
              <span>{t("overlay.hide")}</span>
              {HIDE_FOR.map(({ period, label }) => (
                <button
                  key={period}
                  className="ind-chip"
                  disabled={!pillOpen}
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
                disabled={!pillOpen}
                title={t("overlay.openApp")}
                aria-label={t("overlay.openApp")}
                onPointerDown={noDrag}
                onClick={() => commands.openAppFromOverlay(false)}
              >
                <CotorraGlyph width={17} height={17} />
              </button>
              <button
                className="ind-btn"
                disabled={!pillOpen}
                title={t("overlay.copyLast")}
                aria-label={t("overlay.copyLast")}
                onPointerDown={noDrag}
                onClick={() => commands.copyLastDictationFromOverlay()}
              >
                <Icon icon={Copy01Icon} size={15} strokeWidth={2} />
              </button>
              <button
                className="ind-btn"
                disabled={!pillOpen}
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
                    const loudness = Math.min(1, Math.sqrt(level) * 1.4);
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
        </div>
      </div>

      <div
        className={cx(
          "card",
          cardOpen && "is-open",
          action?.kind === "recover_dictation" && "is-recovery",
          outcome && `level-${outcome}`,
          held && "is-held",
        )}
        role="alert"
        aria-hidden={!cardOpen}
        onPointerEnter={() => setHeld(true)}
        onPointerLeave={() => setHeld(false)}
      >
        <div className="card-body">
          {notice && (
            <>
              <span className="card-icon" key={noticeSeq} aria-hidden="true">
                <Icon
                  icon={levelIcon}
                  size={16}
                  strokeWidth={outcome === "success" ? 3.2 : 2.2}
                />
              </span>
              <div className="card-text">
                {learned ? (
                  <div className="card-learned">
                    <span>{t("overlay.addedToVocabulary")}</span>
                    <strong>{learned}</strong>
                  </div>
                ) : (
                  <strong>{noticeTitle(t, notice)}</strong>
                )}
                {action ? (
                  <button
                    className="card-action"
                    disabled={!cardOpen}
                    onClick={() => commands.runNoticeAction(action)}
                  >
                    {t(ACTION_LABEL[action.kind])}
                  </button>
                ) : (
                  !learned && explanation && <span>{explanation}</span>
                )}
              </div>
              <button
                className="card-close"
                disabled={!cardOpen}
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
            </>
          )}
        </div>
      </div>
    </div>
  );
};

export default RecordingOverlay;
