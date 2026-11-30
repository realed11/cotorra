import { listen } from "@tauri-apps/api/event";
import { CheckIcon, XIcon } from "@phosphor-icons/react";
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

const cx = (...parts: (string | false | null | undefined)[]) =>
  parts.filter(Boolean).join(" ");

const RecordingOverlay: React.FC = () => {
  const { t } = useTranslation();
  const [shown, setShown] = useState(false);
  const [mode, setMode] = useState<Mode>("listening");
  const [polishing, setPolishing] = useState(false);
  // Hands-free: the recording outlives the key, so the indicator offers the
  // buttons that end it.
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

  // The waveform and the spinner share one slot and crossfade, so the
  // indicator keeps its size when the recording ends.
  const marks = (
    <>
      {app?.icon && <img className="ind-app" src={app.icon} alt="" />}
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
    </>
  );

  const cancelButton = (
    <button
      className="ind-btn"
      aria-label={t("overlay.cancel")}
      tabIndex={handsFree ? 0 : -1}
      onClick={() => commands.cancelOperation()}
    >
      <XIcon weight="bold" />
    </button>
  );

  const doneButton = (
    <button
      className="ind-btn is-primary"
      aria-label={t("overlay.done")}
      tabIndex={handsFree ? 0 : -1}
      onClick={() => commands.finishRecording()}
    >
      <CheckIcon weight="bold" />
    </button>
  );

  const noticeLabel = shownNotice && (
    <span className={cx("ind-notice", `level-${shownNotice.level}`)}>
      <i />
      {label}
    </span>
  );

  const stateClasses = cx(
    open && "is-open",
    `is-${mode}`,
    handsFree && "is-hands-free",
    app?.icon && "has-app",
  );

  const actions = (
    <div className="ind-actions">
      {cancelButton}
      {doneButton}
    </div>
  );

  // The notch form stays mounted while hidden so it can shrink back into the
  // camera housing; the native window hides once that has played.
  if (notch) {
    return (
      <div
        className={cx("notch", stateClasses)}
        style={
          {
            "--n-notch-w": `${notch.notch_width}px`,
            "--n-h": `${notch.height}px`,
            "--n-side-w": `${notch.side_width}px`,
            "--n-ear-w": `${notch.ear_width}px`,
            "--n-drop-h": `${notch.drop_height}px`,
          } as React.CSSProperties
        }
      >
        <div className="notch-body" role="status" aria-label={label}>
          <div className="notch-side notch-left">{marks}</div>
          <div className="notch-side notch-right">{actions}</div>
          <div className="notch-drop">{noticeLabel}</div>
        </div>
      </div>
    );
  }

  return (
    <div className={cx("pill-stage", `at-${position}`)}>
      <div
        className={cx("pill", stateClasses)}
        role="status"
        aria-label={label}
        onClick={
          shownNotice ? () => commands.dismissOverlayNotice() : undefined
        }
      >
        {shownNotice ? (
          noticeLabel
        ) : (
          <>
            {marks}
            {actions}
          </>
        )}
      </div>
    </div>
  );
};

export default RecordingOverlay;
