import React, { useEffect, useLayoutEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { modelMatchesLanguage } from "@handy-computer/models";
import { commands, type ChineseScript } from "@/bindings";
import { useSettings } from "@/hooks/useSettings";
import {
  STEP_ORDER,
  clearOnboardingProgress,
  useOnboardingStore,
  type OnboardingStep,
} from "./onboardingStore";
import { usePermissions } from "./usePermissions";
import type { ChineseScriptChoice } from "@/lib/utils/languageSuggestions";
import { isChinese } from "@/lib/utils/languageSuggestions";
import { OnboardingShell } from "./OnboardingShell";
import { Welcome } from "./screens/Welcome";
import { Permissions } from "./screens/Permissions";
import { Models } from "./screens/Models";
import { Key } from "./screens/Key";
import { TryIt } from "./screens/TryIt";
import { useOnboardingModels } from "./useOnboardingModels";
import { useModelStore } from "@/stores/modelStore";
import { useCleanupModels } from "../settings/cleanup/CleanupSettings";
import { downloadPick } from "./downloadPick";

interface OnboardingFlowProps {
  /** Debug preview: inert (no prompts, downloads or setting writes). */
  preview?: boolean;
  /** The screen a preview opens on. */
  previewStep?: OnboardingStep;
  /** Called after the last screen, to show the app. */
  onComplete: () => void;
}

// The backend's chinese_script values for the script picked on Welcome.
const SCRIPT_SETTING: Record<ChineseScriptChoice, ChineseScript> = {
  "zh-Hans": "simplified",
  "zh-Hant": "traditional_tw",
  "zh-HK": "traditional_hk",
};

/** First-run onboarding. Progress persists, so a relaunch or quit resumes. */
export const OnboardingFlow: React.FC<OnboardingFlowProps> = ({
  preview = false,
  previewStep,
  onComplete,
}) => {
  const { t, i18n } = useTranslation();
  const store = useOnboardingStore();
  const { settings, updateSetting } = useSettings();
  const permissions = usePermissions(preview);
  const models = useOnboardingModels(store.languages);
  const cleanup = useCleanupModels();
  const currentModel = useModelStore((s) => s.currentModel);
  const selectModel = useModelStore((s) => s.selectModel);

  // Once models load: start from an on-disk model if there is one, or flag a
  // download interrupted by a quit. Reads the store since reset() runs first.
  useEffect(() => {
    if (preview || !models.offered.length) return;
    const { downloadId } = useOnboardingStore.getState();
    if (downloadId) {
      const model = models.offered.find((m) => m.id === downloadId);
      if (model && models.downloadState(model).state === "none")
        store.set({ downloadFailed: true });
      return;
    }
    const onDisk = models.offered.filter(
      (m) => models.infoFor(m)?.is_downloaded,
    );
    if (!onDisk.length) return;
    const selected = models.catalogFor(settings?.selected_model ?? "");
    const chosen =
      onDisk.find((m) => m.id === selected?.id) ??
      onDisk.find((m) => models.picks.some((p) => p.model.id === m.id)) ??
      onDisk[0];
    store.set({ downloadId: chosen.id });
    // Decided once the model list is in.
  }, [models.offered.length]);

  // Select the picked model as soon as it's on disk, so Try it can use it.
  const downloaded = models.offered.find((m) => m.id === store.downloadId);
  const downloadedInfo = downloaded && models.infoFor(downloaded);
  useEffect(() => {
    if (preview || !downloadedInfo?.is_downloaded) return;
    if (currentModel !== downloadedInfo.id) selectModel(downloadedInfo.id);
  }, [
    preview,
    downloadedInfo?.id,
    downloadedInfo?.is_downloaded,
    currentModel,
    selectModel,
  ]);

  // Before first paint so a preview never shows the saved step.
  useLayoutEffect(() => {
    store.reset(preview);
    if (preview && previewStep) store.set({ step: previewStep });
    return () => {
      if (preview) store.reset(false);
    };
    // Once per mount.
  }, []);

  // Restore the UI language a preview may have changed.
  useEffect(() => {
    if (!preview) return;
    const before = i18n.language;
    return () => {
      if (i18n.language !== before) i18n.changeLanguage(before);
    };
  }, [preview]);

  // Which way the last move went: the next screen comes in from that side.
  const direction = useRef<1 | -1>(1);

  if (!permissions.checked) return null;

  const steps = STEP_ORDER.filter(
    (s) => s !== "permissions" || permissions.needed || store.welcomeBack,
  );
  const step = steps.includes(store.step) ? store.step : steps[0];
  const index = steps.indexOf(step);

  const go = (to: OnboardingStep) => {
    direction.current = steps.indexOf(to) < index ? -1 : 1;
    store.set({ step: to });
  };

  const finish = async () => {
    // Saved only now: each login item change posts a macOS notification.
    if (!preview) {
      await updateSetting("autostart_enabled", store.atLogin);
      await commands.completeOnboarding();
    }
    onComplete();
    // After the app replaces the flow, so Welcome doesn't flash.
    if (!preview) clearOnboardingProgress();
  };

  const next = () => {
    if (index < steps.length - 1) go(steps[index + 1]);
    else void finish();
  };

  // The speech model this Mac gets: the one already chosen while it still
  // speaks every language picked, otherwise the pick for them.
  const pick = (models.picks.find((p) => p.role === "pick") ?? models.picks[0])
    ?.model;
  const speech =
    downloaded &&
    store.languages.every((l) => modelMatchesLanguage(downloaded, l))
      ? downloaded
      : pick;
  const startSpeech = () => {
    if (!speech) return;
    if (!preview) downloadPick(models, speech.id, store.downloadId);
    store.set({ downloadId: speech.id });
  };

  const cleanupModel =
    cleanup.models.find((m) => m.id === settings?.cleanup_model) ??
    cleanup.models.find((m) => m.recommended) ??
    cleanup.models[0];

  const saveLanguages = () => {
    if (preview) return;
    const { languages, script } = useOnboardingStore.getState();
    // The model's own Language stays as is; effective_language uses these.
    updateSetting("spoken_languages", languages);
    if (languages.some(isChinese))
      updateSetting("chinese_script", SCRIPT_SETTING[script]);
  };

  const screen = () => {
    switch (step) {
      case "welcome":
        return (
          <Welcome
            onContinue={() => {
              saveLanguages();
              next();
            }}
          />
        );
      case "permissions":
        return <Permissions permissions={permissions} onContinue={next} />;
      case "models":
        return (
          <Models
            models={models}
            speech={speech}
            onDownloadSpeech={startSpeech}
            cleanup={
              cleanupModel && {
                model: cleanupModel,
                progress: cleanup.progress[cleanupModel.id],
              }
            }
            title={t("onboarding.download.title")}
            sub={t("onboarding.download.subtitle")}
            onContinue={next}
          />
        );
      case "key":
        return <Key onContinue={next} />;
      case "try":
        return (
          <TryIt
            speech={
              preview ? { state: "ready" } : models.downloadState(downloaded)
            }
            cleaned={
              (settings?.cleanup_enabled ?? true) && !!cleanupModel?.downloaded
            }
            onRetryDownload={startSpeech}
            onModels={() => go("models")}
            onDone={finish}
          />
        );
    }
  };

  return (
    <OnboardingShell
      progress={{ index, count: steps.length }}
      onBack={index > 0 ? () => go(steps[index - 1]) : undefined}
      screen={step}
      direction={direction.current}
    >
      {screen()}
    </OnboardingShell>
  );
};
