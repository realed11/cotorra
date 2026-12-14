import React, { useState, useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { relaunch } from "@tauri-apps/plugin-process";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { commands } from "@/bindings";
import { ProgressBar } from "../shared";
import { useSettings } from "../../hooks/useSettings";

interface UpdateCheckerProps {
  className?: string;
  /** Show nothing while there is nothing to say: no "check for updates"
   *  link, only a check in progress, its answer, or an update. */
  quiet?: boolean;
}

/** How old the last answer may be before the app asks again. */
const CHECK_AGAIN_AFTER_MS = 60 * 60 * 1000;

const UpdateChecker: React.FC<UpdateCheckerProps> = ({
  className = "",
  quiet = false,
}) => {
  const { t } = useTranslation();
  // Update checking state
  const [isChecking, setIsChecking] = useState(false);
  const [updateAvailable, setUpdateAvailable] = useState(false);
  const [isInstalling, setIsInstalling] = useState(false);
  const [downloadProgress, setDownloadProgress] = useState(0);
  const [showUpToDate, setShowUpToDate] = useState(false);

  const { settings, isLoading, updateChecksLocked } = useSettings();
  // Wait for the lock state too (null = not loaded yet), otherwise the first
  // render could fire an update check before HANDY_DISABLE_UPDATER is known.
  const settingsLoaded =
    !isLoading && settings !== null && updateChecksLocked !== null;
  // Forced-off by system configuration (HANDY_DISABLE_UPDATER) overrides the
  // stored preference without persisting it, mirroring the backend's effective
  // updater state.
  const updateChecksEnabled =
    (settings?.update_checks_enabled ?? false) && updateChecksLocked === false;

  const upToDateTimeoutRef = useRef<ReturnType<typeof setTimeout>>();
  const isManualCheckRef = useRef(false);
  const lastCheckRef = useRef(0);

  useEffect(() => {
    // Wait for settings to load before doing anything
    if (!settingsLoaded) return;

    if (!updateChecksEnabled) {
      if (upToDateTimeoutRef.current) {
        clearTimeout(upToDateTimeoutRef.current);
      }
      setIsChecking(false);
      setUpdateAvailable(false);
      setShowUpToDate(false);
      return;
    }

    checkForUpdates();

    // Listen for update check events
    const updateUnlisten = listen("check-for-updates", () => {
      handleManualUpdateCheck();
    });

    // Closing the window only hides it, so the check above runs once per
    // launch, and Cotorra stays open for days: ask again when the window
    // comes back, and every hour while it is open.
    const checkIfStale = () => {
      if (Date.now() - lastCheckRef.current >= CHECK_AGAIN_AFTER_MS) {
        checkQuietly();
      }
    };
    const staleTimer = setInterval(checkIfStale, CHECK_AGAIN_AFTER_MS);
    const focusUnlisten = getCurrentWindow().onFocusChanged(({ payload }) => {
      if (payload) checkIfStale();
    });

    return () => {
      if (upToDateTimeoutRef.current) {
        clearTimeout(upToDateTimeoutRef.current);
      }
      clearInterval(staleTimer);
      updateUnlisten.then((fn) => fn());
      focusUnlisten.then((fn) => fn());
    };
  }, [settingsLoaded, updateChecksEnabled]);

  // Update checking functions
  const checkForUpdates = async () => {
    if (!updateChecksEnabled || isChecking) return;

    lastCheckRef.current = Date.now();
    try {
      setIsChecking(true);
      const update = await commands.updateAvailable();
      if (update.status === "error") throw update.error;

      if (update.data) {
        setUpdateAvailable(true);
        setShowUpToDate(false);
      } else {
        setUpdateAvailable(false);

        if (isManualCheckRef.current) {
          setShowUpToDate(true);
          if (upToDateTimeoutRef.current) {
            clearTimeout(upToDateTimeoutRef.current);
          }
          upToDateTimeoutRef.current = setTimeout(() => {
            setShowUpToDate(false);
          }, 3000);
        }
      }
    } catch (error) {
      console.error("Failed to check for updates:", error);
    } finally {
      setIsChecking(false);
      isManualCheckRef.current = false;
    }
  };

  /** Asks again with nothing shown unless the answer changed: no "checking"
   *  line each time the window comes back. */
  const checkQuietly = async () => {
    if (!updateChecksEnabled) return;

    lastCheckRef.current = Date.now();
    try {
      const update = await commands.updateAvailable();
      if (update.status === "error") throw update.error;
      setUpdateAvailable(update.data);
      if (update.data) setShowUpToDate(false);
    } catch (error) {
      console.error("Failed to check for updates:", error);
    }
  };

  const handleManualUpdateCheck = () => {
    if (!updateChecksEnabled) return;
    isManualCheckRef.current = true;
    checkForUpdates();
  };

  const installUpdate = async () => {
    if (!updateChecksEnabled) return;

    setIsInstalling(true);
    setDownloadProgress(0);
    let progressUnlisten: (() => void) | undefined;
    try {
      progressUnlisten = await listen<number>(
        "update-download-progress",
        (event) => setDownloadProgress(event.payload),
      );
      const installed = await commands.installUpdate();
      if (installed.status === "error") throw installed.error;

      if (!installed.data) {
        console.log("No update available during install attempt");
        setUpdateAvailable(false);
        return;
      }
      await relaunch();
    } catch (error) {
      console.error("Failed to install update:", error);
    } finally {
      progressUnlisten?.();
      setIsInstalling(false);
      setDownloadProgress(0);
    }
  };

  // Update status functions
  const getUpdateStatusText = () => {
    if (!updateChecksEnabled) {
      return t("footer.updateCheckingDisabled");
    }
    if (isInstalling) {
      return downloadProgress > 0 && downloadProgress < 100
        ? t("footer.downloading", {
            progress: downloadProgress.toString().padStart(3),
          })
        : downloadProgress === 100
          ? t("footer.installing")
          : t("footer.preparing");
    }
    if (isChecking) return t("footer.checkingUpdates");
    if (showUpToDate) return t("footer.upToDate");
    if (updateAvailable) return t("footer.updateAvailableShort");
    return t("footer.checkForUpdates");
  };

  const getUpdateStatusAction = () => {
    if (!updateChecksEnabled) return undefined;
    if (updateAvailable && !isInstalling) return installUpdate;
    if (!isChecking && !isInstalling && !updateAvailable)
      return handleManualUpdateCheck;
    return undefined;
  };

  const isUpdateDisabled = !updateChecksEnabled || isChecking || isInstalling;
  const isUpdateClickable =
    !isUpdateDisabled && (updateAvailable || (!isChecking && !showUpToDate));

  return (
    <>
      {(!quiet ||
        (updateChecksEnabled &&
          (isInstalling || isChecking || showUpToDate || updateAvailable))) && (
        <div className={`flex items-center gap-3 ${className}`}>
          {isUpdateClickable ? (
            <button
              onClick={getUpdateStatusAction()}
              disabled={isUpdateDisabled}
              className={`transition-colors disabled:opacity-50 tabular-nums ${
                updateAvailable
                  ? "text-logo-primary hover:text-logo-primary font-medium"
                  : "text-ink-2 hover:text-text"
              }`}
            >
              {getUpdateStatusText()}
            </button>
          ) : (
            <span className="text-ink-2 tabular-nums">
              {getUpdateStatusText()}
            </span>
          )}

          {isInstalling && downloadProgress > 0 && downloadProgress < 100 && (
            <ProgressBar
              progress={[
                {
                  id: "update",
                  percentage: downloadProgress,
                },
              ]}
              size="large"
            />
          )}
        </div>
      )}
    </>
  );
};

export default UpdateChecker;
