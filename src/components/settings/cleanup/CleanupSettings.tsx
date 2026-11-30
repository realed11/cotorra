import React, { useEffect, useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { Cancel01Icon, Delete02Icon } from "@hugeicons/core-free-icons";
import { Icon } from "../../ui/Icon";
import {
  commands,
  events,
  type CleanupDownloadProgress,
  type CleanupModelId,
  type CleanupModelInfo,
} from "@/bindings";
import { SettingsGroup, ToggleSwitch } from "@/components/ui";
import { Button } from "../../ui/Button";
import { Radio } from "../../ui/Radio";
import { ProgressRing } from "../../shared/ProgressRing";
import { useSettings } from "../../../hooks/useSettings";
import { notify } from "@/stores/noticeStore";
import { BYTES_PER_MB, formatModelSize } from "@/lib/utils/format";
import { ExcludedApps } from "./ExcludedApps";

type ProgressByModel = Partial<Record<CleanupModelId, CleanupDownloadProgress>>;

/** The cleanup models and their download progress, kept current by events. */
export const useCleanupModels = () => {
  const [models, setModels] = useState<CleanupModelInfo[]>([]);
  const [progress, setProgress] = useState<ProgressByModel>({});

  useEffect(() => {
    let active = true;
    commands.getCleanupModels().then((list) => {
      if (active) setModels(list);
    });
    const modelsChanged = events.cleanupModelsChanged.listen((event) => {
      setModels(event.payload.models);
    });
    const progressed = events.cleanupDownloadProgress.listen((event) => {
      setProgress((current) => ({
        ...current,
        [event.payload.model]: event.payload,
      }));
    });
    return () => {
      active = false;
      modelsChanged.then((unlisten) => unlisten());
      progressed.then((unlisten) => unlisten());
    };
  }, []);

  return { models, progress };
};

const iconButton =
  "grid size-7 shrink-0 cursor-pointer place-items-center rounded-full text-ink-3 transition-colors duration-150 hover:bg-field hover:text-text focus:outline-none focus-visible:ring-2 focus-visible:ring-primary/40";

interface ModelRowProps {
  model: CleanupModelInfo;
  selected: boolean;
  progress?: CleanupDownloadProgress;
  onSelect: () => void;
}

const ModelRow: React.FC<ModelRowProps> = ({
  model,
  selected,
  progress,
  onSelect,
}) => {
  const { t } = useTranslation();
  const name = model.name;
  const nameId = useId();
  const descriptionId = useId();

  const download = async () => {
    const result = await commands.downloadCleanupModel(model.id);
    if (result.status === "error") {
      notify({
        title: t("cleanup.model.downloadFailed", { model: name }),
        detail: result.error,
      });
    }
  };

  const remove = async () => {
    const result = await commands.deleteCleanupModel(model.id);
    if (result.status === "error") {
      notify({
        title: t("cleanup.model.deleteFailed", { model: name }),
        detail: result.error,
      });
    }
  };

  // The row is the radio; its buttons must not also select it.
  const apart =
    (action: () => void) => (event: React.MouseEvent<HTMLButtonElement>) => {
      event.stopPropagation();
      action();
    };

  const percentage =
    progress && progress.total > 0
      ? Math.floor((progress.downloaded / progress.total) * 100)
      : 0;

  let action: React.ReactNode;
  if (model.downloading) {
    action = (
      <span className="flex items-center gap-1">
        <span
          role="status"
          aria-label={t("cleanup.model.downloading", {
            model: name,
            percentage,
          })}
          className="flex items-center gap-1.5 text-xs tabular-nums whitespace-nowrap text-ink-3"
        >
          <ProgressRing size={14} value={percentage / 100} />
          {progress?.verifying
            ? t("cleanup.model.verifying")
            : `${percentage}%`}
        </span>
        <button
          type="button"
          onClick={apart(() => commands.cancelCleanupModelDownload(model.id))}
          title={t("cleanup.model.cancel", { model: name })}
          aria-label={t("cleanup.model.cancel", { model: name })}
          className={iconButton}
        >
          <Icon icon={Cancel01Icon} size={14} strokeWidth={2} />
        </button>
      </span>
    );
  } else if (model.downloaded) {
    action = (
      <button
        type="button"
        onClick={apart(remove)}
        title={t("cleanup.model.delete", { model: name })}
        aria-label={t("cleanup.model.delete", { model: name })}
        className={iconButton}
      >
        <Icon icon={Delete02Icon} size={16} />
      </button>
    );
  } else {
    action = (
      <Button
        variant="secondary"
        size="sm"
        onClick={apart(download)}
        aria-label={t("cleanup.model.downloadModel", { model: name })}
      >
        {t("cleanup.model.download")}
      </Button>
    );
  }

  return (
    <div
      role="radio"
      aria-checked={selected}
      aria-labelledby={nameId}
      aria-describedby={descriptionId}
      tabIndex={0}
      onClick={onSelect}
      onKeyDown={(event) => {
        if (event.target !== event.currentTarget) return;
        if (event.key === "Enter" || event.key === " ") {
          event.preventDefault();
          onSelect();
        }
      }}
      className="flex min-h-[60px] cursor-pointer items-center gap-3 py-3 focus:outline-none focus-visible:ring-2 focus-visible:ring-primary/40"
    >
      <Radio checked={selected} />
      <div className="min-w-0 flex-1">
        <p id={nameId} className="text-[14px] font-medium leading-snug">
          {name}
          {model.recommended && (
            <span className="ms-2 text-[12.5px] font-normal text-mint-ink">
              {t("cleanup.model.recommended")}
            </span>
          )}
        </p>
        <p
          id={descriptionId}
          className="mt-0.5 text-[12.5px] leading-snug text-ink-2"
        >
          {t(`cleanup.model.options.${model.id}`)}
        </p>
      </div>
      <span className="text-[12.5px] tabular-nums whitespace-nowrap text-ink-3">
        {formatModelSize(model.size_bytes / BYTES_PER_MB)}
      </span>
      {action}
    </div>
  );
};

export const CleanupSettings: React.FC = () => {
  const { t } = useTranslation();
  const { getSetting, updateSetting, isUpdating } = useSettings();
  const { models, progress } = useCleanupModels();

  const enabled = getSetting("cleanup_enabled") ?? true;
  const useContext = getSetting("cleanup_use_context") ?? true;
  const learn = getSetting("learn_from_corrections") ?? true;
  const selectedId = getSetting("cleanup_model");
  const selected = models.find((model) => model.id === selectedId);
  const needsDownload =
    enabled && selected !== undefined && !selected.downloaded;

  return (
    <div className="w-full space-y-8">
      {/* The modal already says Cleanup: these rows need no label of their own. */}
      <SettingsGroup>
        <ToggleSwitch
          checked={enabled}
          onChange={(value) => updateSetting("cleanup_enabled", value)}
          isUpdating={isUpdating("cleanup_enabled")}
          label={t("cleanup.enabled.label")}
          description={t("cleanup.enabled.description")}
          descriptionMode="tooltip"
          grouped={true}
        />
        <ToggleSwitch
          checked={useContext}
          onChange={(value) => updateSetting("cleanup_use_context", value)}
          isUpdating={isUpdating("cleanup_use_context")}
          label={t("cleanup.context.label")}
          description={t("cleanup.context.description")}
          descriptionMode="tooltip"
          grouped={true}
        />
        <ToggleSwitch
          checked={learn}
          onChange={(value) => updateSetting("learn_from_corrections", value)}
          isUpdating={isUpdating("learn_from_corrections")}
          disabled={!useContext}
          label={t("cleanup.learn.label")}
          description={t("cleanup.learn.description")}
          descriptionMode="tooltip"
          grouped={true}
        />
      </SettingsGroup>

      {useContext && <ExcludedApps disabled={!useContext} />}

      <SettingsGroup
        title={t("cleanup.model.title")}
        description={
          needsDownload ? t("cleanup.model.notDownloaded") : undefined
        }
      >
        <div role="radiogroup" aria-label={t("cleanup.model.title")}>
          <div className="divide-y divide-line">
            {models.map((model) => (
              <ModelRow
                key={model.id}
                model={model}
                selected={model.id === selectedId}
                progress={progress[model.id]}
                onSelect={() => updateSetting("cleanup_model", model.id)}
              />
            ))}
          </div>
        </div>
      </SettingsGroup>
    </div>
  );
};
