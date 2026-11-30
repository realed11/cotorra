import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useState } from "react";
import { commands } from "@/bindings";

/** How much of the last level stays when the sound drops: quick to rise,
 *  slower to fall, so speech reads as movement and not as flicker. */
const DECAY = 0.82;
/** The levels arrive shaped to 0–1 per band; a little gain lets ordinary
 *  speech reach most of the meter. */
const GAIN = 1.25;

/**
 * The microphone's live level, 0 to 1, from the backend's meter
 * (`mic_monitor`). The microphone is open only while this is mounted, the
 * window is in front and `active` holds; it reopens when `choice` changes
 * (a new microphone was saved).
 */
export const useMicLevel = (active: boolean, choice: number) => {
  const [level, setLevel] = useState(0);
  /** The device being heard; null until it opens, or when it can't. */
  const [name, setName] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    if (!active) return;
    let alive = true;
    let current = 0;

    const start = async () => {
      const result = await commands.startMicMonitor().catch(() => null);
      if (!alive) return;
      const ok = result?.status === "ok";
      setFailed(!ok);
      setName(ok ? result.data : null);
    };
    const stop = () => {
      void commands.stopMicMonitor().catch(() => undefined);
      current = 0;
      setLevel(0);
    };

    const levels = listen<number[]>("mic-level", ({ payload }) => {
      const loudest = Math.min(1, Math.max(0, ...payload) * GAIN);
      current = Math.max(loudest, current * DECAY);
      setLevel(current);
    });
    // Away from the window, the microphone is given back.
    const focus = getCurrentWindow().onFocusChanged(({ payload }) => {
      if (payload) void start();
      else stop();
    });
    void start();

    return () => {
      alive = false;
      stop();
      void levels.then((off) => off());
      void focus.then((off) => off());
    };
  }, [active, choice]);

  return { level, name, failed };
};
