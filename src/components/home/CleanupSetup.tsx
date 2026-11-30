import { AiMagicIcon } from "@hugeicons/core-free-icons";
import { Icon } from "../ui/Icon";
import React from "react";
import { useTranslation } from "react-i18next";
import { commands } from "@/bindings";
import { formatModelSize, BYTES_PER_MB } from "@/lib/utils/format";
import { notify } from "@/stores/noticeStore";
import { useSettings } from "../../hooks/useSettings";
import { useCleanupModels } from "../settings/cleanup/CleanupSettings";

/** Shown on Home while the cleanup is on but its model is not on disk: until
 *  then every dictation is pasted exactly as it was heard. */
export const CleanupSetup: React.FC = () => {
  const { t } = useTranslation();
  const { getSetting } = useSettings();
  const { models, progress } = useCleanupModels();

  const enabled = getSetting("cleanup_enabled") ?? true;
  const model = models.find((m) => m.id === getSetting("cleanup_model"));
  if (!enabled || !model || model.downloaded) return null;

  const current = progress[model.id];
  const fraction =
    model.downloading && current && current.total > 0
      ? current.downloaded / current.total
      : 0;

  const download = async () => {
    const result = await commands.downloadCleanupModel(model.id);
    if (result.status === "error") {
      notify({
        title: t("home.cleanup.failed"),
        detail: result.error,
        level: "error",
      });
    }
  };

  return (
    <section className="flex items-center gap-4 rounded-[18px] bg-gradient-to-r from-mint to-[color-mix(in_srgb,var(--color-mint)_40%,var(--color-background))] px-5 py-4">
      <span className="grid size-10 shrink-0 place-items-center rounded-[12px] bg-card text-primary shadow-soft">
        <Icon icon={AiMagicIcon} size={20} />
      </span>
      <div className="min-w-0 flex-1">
        <h2 className="text-[14.5px] font-semibold text-mint-ink">
          {t("home.cleanup.title")}
        </h2>
        <p className="mt-0.5 text-[13px] leading-snug text-ink-2">
          {t("home.cleanup.body", {
            size: formatModelSize(model.size_bytes / BYTES_PER_MB),
          })}
        </p>
        {model.downloading && (
          <div
            role="progressbar"
            aria-valuenow={Math.round(fraction * 100)}
            aria-valuemin={0}
            aria-valuemax={100}
            className="mt-2.5 h-1.5 overflow-hidden rounded-full bg-card"
          >
            <div
              className="h-full origin-left rounded-full bg-primary transition-transform duration-300 ease-out"
              style={{ transform: `scaleX(${fraction})` }}
            />
          </div>
        )}
      </div>
      {model.downloading ? (
        <button
          type="button"
          className="shrink-0 rounded-full bg-card px-4 py-2 text-[13.5px] font-semibold tabular-nums shadow-soft transition-transform duration-150 active:scale-[0.97]"
          onClick={() => commands.cancelCleanupModelDownload(model.id)}
        >
          {t("home.cleanup.cancel", { percent: Math.round(fraction * 100) })}
        </button>
      ) : (
        <button
          type="button"
          className="shrink-0 rounded-full bg-primary px-4 py-2 text-[13.5px] font-semibold text-primary-ink shadow-press transition-[filter,transform] duration-150 hover:brightness-105 active:scale-[0.97]"
          onClick={download}
        >
          {t("home.cleanup.download")}
        </button>
      )}
    </section>
  );
};
