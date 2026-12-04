import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { listen } from "@tauri-apps/api/event";
import { Alert02Icon, Cancel01Icon } from "@hugeicons/core-free-icons";
import { Icon } from "./ui/Icon";
import { commands, type SecureInputStatus } from "@/bindings";

/**
 * Names the backend reports for a holder of Secure Input the user can do
 * nothing about: the login window, and its own label for a process whose name
 * it could not read.
 */
const NOT_AN_APP = ["loginwindow", "(process no longer running)"];

/** Terminal holds Secure Input while its "Secure Keyboard Entry" is ticked. */
const TERMINAL = "Terminal";

/**
 * Compact warning banner shown while macOS Secure Input is stuck on.
 *
 * Secure Input (password fields, Terminal's "Secure Keyboard Entry", a stuck
 * loginwindow) blocks key events from reaching Cotorra's keyboard listener, so
 * keyed shortcuts silently stop firing (issue #1578). The backend monitor
 * emits `secure-input-changed` on state transitions; `sustained` filters out
 * the normal momentary activation from focusing a password field.
 */
const SecureInputWarning: React.FC = () => {
  const { t } = useTranslation();
  const [status, setStatus] = useState<SecureInputStatus | null>(null);
  const [dismissed, setDismissed] = useState(false);

  const refresh = useCallback(async () => {
    try {
      setStatus(await commands.getSecureInputStatus());
    } catch (e) {
      console.warn("Failed to fetch secure input status:", e);
    }
  }, []);

  useEffect(() => {
    refresh();
    const unlisten = listen<SecureInputStatus>(
      "secure-input-changed",
      (event) => setStatus(event.payload),
    );
    return () => {
      unlisten.then((fn) => fn());
    };
  }, [refresh]);

  // Only warn when the user is actually impacted: a binding is degraded
  // (side-specific matching widened) or dead (e.g. fn+key), or they ran into
  // the blocked shortcut recorder. When the fallback covers everything
  // transparently — and nothing else surfaced — stay silent; the backend
  // still logs.
  const impacted =
    status !== null &&
    ((status.sustained &&
      (status.degraded_bindings.length > 0 ||
        status.uncovered_bindings.length > 0)) ||
      status.recorder_blocked);

  // A dismissal lasts for the current episode only: once the condition
  // clears, the next occurrence warns again. The tray badge is the
  // persistent indicator and is not dismissible.
  useEffect(() => {
    if (!impacted) {
      setDismissed(false);
    }
  }, [impacted]);

  if (!impacted || dismissed) {
    return null;
  }

  const affectedCount = new Set([
    ...status.uncovered_bindings,
    ...status.degraded_bindings,
  ]).size;
  const countSuffix = affectedCount === 1 ? "one" : "other";
  // Whether the holder is an app the user can act on.
  const heldByApp =
    status.culprit_name !== null && !NOT_AN_APP.includes(status.culprit_name);
  const message =
    affectedCount > 0
      ? heldByApp
        ? t(`secureInput.blockedWithCulprit_${countSuffix}`, {
            name: status.culprit_name,
            count: affectedCount,
          })
        : t(`secureInput.blockedNoCulprit_${countSuffix}`, {
            count: affectedCount,
          })
      : heldByApp
        ? t("secureInput.recorderBlockedWithCulprit", {
            name: status.culprit_name,
          })
        : t("secureInput.recorderBlockedNoCulprit");

  // What to do about it.
  const fix = !heldByApp
    ? t("secureInput.fixNoCulprit")
    : status.culprit_name === TERMINAL
      ? t("secureInput.fixTerminal")
      : t("secureInput.fixWithCulprit", { name: status.culprit_name });

  return (
    <div className="w-full rounded-[12px] bg-warning-wash px-3.5 py-2.5">
      <div className="flex items-center gap-3">
        <Icon icon={Alert02Icon} size={18} className="shrink-0 text-warning" />
        <div className="min-w-0 flex-1">
          <p className="text-[13.5px] font-medium leading-5">{message}</p>
          <p className="mt-0.5 text-[12.5px] leading-snug text-ink-2">{fix}</p>
        </div>
        <div className="flex shrink-0 items-center gap-1">
          <button
            onClick={() => setDismissed(true)}
            aria-label={t("secureInput.dismiss")}
            className="grid size-7 cursor-pointer place-items-center rounded-full text-ink-3 hover:bg-background/60 hover:text-text focus:outline-none focus-visible:ring-2 focus-visible:ring-warning/40"
          >
            <Icon icon={Cancel01Icon} size={14} strokeWidth={2} />
          </button>
        </div>
      </div>
    </div>
  );
};

export default SecureInputWarning;
