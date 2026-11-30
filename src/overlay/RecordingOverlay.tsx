import { listen } from "@tauri-apps/api/event";
import {
  animate,
  motion,
  useMotionValue,
  useTransform,
  type MotionValue,
} from "motion/react";
import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import "./RecordingOverlay.css";
import { commands, events } from "@/bindings";
import type { Notice } from "@/bindings";
import { syncLanguageFromSettings } from "@/i18n";
import { noticeDisplay } from "@/lib/notices";

// What the backend asks the indicator to show.
type BackendState =
  | "recording"
  | "streaming"
  | "transcribing"
  | "processing"
  | "notice"
  | "live_notice";

// What the indicator draws: the live waveform, the "working" spinner, or a
// short message.
type Mode = "listening" | "working" | "notice";

const modeOf = (state: BackendState): Mode =>
  state === "recording" || state === "streaming"
    ? "listening"
    : state === "notice" || state === "live_notice"
      ? "notice"
      : "working";

// Sent by the backend right before `show-overlay` when the indicator sits in
// the camera notch; null when it is the floating pill. Sizes are in points.
interface NotchGeometry {
  notch_width: number;
  height: number;
  side_width: number;
  ear_width: number;
  drop_height: number;
}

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
const BAR_MAX = 14;

// Matches the delay in `hide_recording_overlay`, so a notice can fade out.
const FADE_MS = 300;

// Springs. A spring starts from rest, so the shape is slow to leave, fast
// through the middle and slow to settle, which is how Apple's Dynamic Island
// moves. Opening overshoots by about 5% (response 0.45 s, damping 0.68);
// closing is critically damped, so the shape slips back behind the camera
// housing without a wobble. The open-source notch apps use the same response
// times with a little less bounce.
const OPEN_SPRING = { type: "spring", stiffness: 195, damping: 19 } as const;
const CLOSE_SPRING = { type: "spring", stiffness: 195, damping: 28 } as const;

// How far the island grows below the camera housing, and how much wider than
// it, in points.
const ISLAND_DROP = 34;
const ISLAND_EXTRA_WIDTH = 22;
const ISLAND_HANDS_FREE_EXTRA_WIDTH = 46;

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

/** The outline of the island: a notch with concave top corners that blend
 *  into the menu bar and round bottom corners, centred in a `total`-wide box. */
const islandPath = (
  total: number,
  width: number,
  height: number,
  topRadius: number,
  bottomRadius: number,
) => {
  const h = Math.max(height, topRadius + bottomRadius);
  const left = (total - width) / 2;
  const right = left + width;
  return [
    `M${left - topRadius} 0`,
    `Q${left} 0 ${left} ${topRadius}`,
    `L${left} ${h - bottomRadius}`,
    `Q${left} ${h} ${left + bottomRadius} ${h}`,
    `L${right - bottomRadius} ${h}`,
    `Q${right} ${h} ${right} ${h - bottomRadius}`,
    `L${right} ${topRadius}`,
    `Q${right} 0 ${right + topRadius} 0`,
    "Z",
  ].join(" ");
};

interface IslandProps {
  geometry: NotchGeometry;
  open: boolean;
  mode: Mode;
  handsFree: boolean;
  label: string;
  children: React.ReactNode;
}

/** The notch form: the camera housing grows downward into a small island that
 *  holds the marks, and shrinks back into it when done. */
const NotchIsland: React.FC<IslandProps> = ({
  geometry,
  open,
  mode,
  handsFree,
  label,
  children,
}) => {
  const total =
    geometry.notch_width + 2 * (geometry.side_width + geometry.ear_width);
  const closed = {
    width: geometry.notch_width,
    height: geometry.height,
    top: 6,
    bottom: 12,
  };
  const target = !open
    ? closed
    : {
        width:
          mode === "notice"
            ? geometry.notch_width + 2 * geometry.side_width
            : geometry.notch_width +
              (handsFree ? ISLAND_HANDS_FREE_EXTRA_WIDTH : ISLAND_EXTRA_WIDTH),
        height: geometry.height + ISLAND_DROP,
        top: 9,
        bottom: 20,
      };

  const width = useMotionValue(closed.width);
  const height = useMotionValue(closed.height);
  const top = useMotionValue(closed.top);
  const bottom = useMotionValue(closed.bottom);

  // `animate` retargets a value that is already moving and keeps its
  // velocity, so a state change mid-flight bends the motion instead of
  // restarting it.
  useEffect(() => {
    const spring = open ? OPEN_SPRING : CLOSE_SPRING;
    const controls = [
      animate(width, target.width, spring),
      animate(height, target.height, spring),
      animate(top, target.top, spring),
      animate(bottom, target.bottom, spring),
    ];
    return () => controls.forEach((control) => control.stop());
    // The motion values are stable; only the targets matter.
  }, [open, target.width, target.height, target.top, target.bottom]);

  const d = useTransform(
    [width, height, top, bottom] as MotionValue<number>[],
    ([w, h, t, b]: number[]) => islandPath(total, w, h, t, b),
  );

  return (
    <div
      className={cx("island", open && "is-open")}
      role="status"
      aria-label={label}
    >
      <svg className="island-shape" width={total} height="100%">
        <motion.path d={d} />
      </svg>
      <motion.div
        className="island-content"
        style={{ top: geometry.height, height: ISLAND_DROP }}
        initial={false}
        animate={
          open
            ? { opacity: 1, scale: 1, filter: "blur(0px)" }
            : { opacity: 0, scale: 0.86, filter: "blur(5px)" }
        }
        transition={
          open
            ? {
                ...OPEN_SPRING,
                delay: 0.07,
                opacity: { duration: 0.16, delay: 0.07 },
              }
            : { duration: 0.1, ease: "easeOut" }
        }
      >
        {children}
      </motion.div>
    </div>
  );
};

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
  const [notch, setNotch] = useState<NotchGeometry | null>(null);
  const [app, setApp] = useState<TargetApp | null>(null);
  const [position, setPosition] = useState<"top" | "bottom">("bottom");

  const smoothed = useRef<number[]>(Array(16).fill(0));
  const fadeTimer = useRef<ReturnType<typeof setTimeout>>();

  useEffect(() => {
    const subscriptions = [
      listen<NotchGeometry | null>("overlay-notch", (event) =>
        setNotch(event.payload),
      ),

      listen<TargetApp | null>("overlay-app", (event) => setApp(event.payload)),

      listen<Notice>("overlay-notice", (event) => {
        clearTimeout(fadeTimer.current);
        setNotice(event.payload);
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

        // Fire and forget: neither may hold up the indicator.
        void syncLanguageFromSettings();
        void commands.getAppSettings().then((settings) => {
          if (settings.status === "ok") {
            setPosition(
              settings.data.overlay_position === "top" ? "top" : "bottom",
            );
          }
        });
      }),

      listen("hide-overlay", () => {
        setShown(false);
        setCaptureReady(false);
        setLocked(false);
        setTapped(false);
        // The notice keeps rendering while it fades out.
        clearTimeout(fadeTimer.current);
        fadeTimer.current = setTimeout(() => setNotice(null), FADE_MS);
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
    ];

    return () => {
      clearTimeout(fadeTimer.current);
      subscriptions.forEach((subscription) =>
        subscription.then((unlisten) => unlisten()),
      );
    };
  }, []);

  const shownNotice = mode === "notice" ? notice : null;
  const open = shown && !tapped;
  const handsFree = locked && mode === "listening";

  const label = shownNotice
    ? t(noticeDisplay(shownNotice.code).title)
    : mode === "working"
      ? t(polishing ? "overlay.processing" : "overlay.transcribing")
      : t("overlay.listening");

  const marks = shownNotice ? (
    <span className={cx("ind-notice", `level-${shownNotice.level}`)}>
      <i />
      {label}
    </span>
  ) : (
    <>
      {app?.icon && <img className="ind-app" src={app.icon} alt="" />}
      {/* The waveform and the spinner share one slot and crossfade, so the
          indicator keeps its size when the recording ends. */}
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
  );

  const stateClasses = cx(
    open && "is-open",
    `is-${mode}`,
    handsFree && "is-hands-free",
    app?.icon && "has-app",
  );

  // The notch form stays mounted while hidden so it can shrink back into the
  // camera housing; the native window hides once that has played.
  if (notch) {
    return (
      <div className={cx("notch", stateClasses)}>
        <NotchIsland
          geometry={notch}
          open={open}
          mode={mode}
          handsFree={handsFree}
          label={label}
        >
          {marks}
        </NotchIsland>
      </div>
    );
  }

  return (
    <div className={cx("pill-stage", `at-${position}`)}>
      <motion.div
        className={cx("pill", stateClasses)}
        role="status"
        aria-label={label}
        initial={false}
        animate={
          open
            ? { opacity: 1, y: 0, scale: 1 }
            : { opacity: 0, y: position === "top" ? -14 : 14, scale: 0.82 }
        }
        transition={
          open
            ? { ...OPEN_SPRING, opacity: { duration: 0.12 } }
            : { duration: 0.14, ease: "easeOut" }
        }
        onClick={
          shownNotice ? () => commands.dismissOverlayNotice() : undefined
        }
      >
        {marks}
      </motion.div>
    </div>
  );
};

export default RecordingOverlay;
