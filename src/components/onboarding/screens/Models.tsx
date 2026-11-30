import { AiMagicIcon, Mic01Icon } from "@hugeicons/core-free-icons";
import React from "react";
import { useTranslation } from "react-i18next";
import { commands, type CleanupDownloadProgress } from "@/bindings";
import type { CleanupModelInfo } from "@/bindings";
import type { CatalogModel } from "@/lib/models/catalog";
import { BYTES_PER_MB, formatModelSize } from "@/lib/utils/format";
import { notify } from "@/stores/noticeStore";
import { TextLink } from "../../ui/TextLink";
import {
  Done,
  MainButton,
  Row,
  Rows,
  Step,
  StepActions,
} from "../OnboardingShell";
import { useOnboardingStore } from "../onboardingStore";
import { useDownloadWords } from "../useDownloadWords";
import type { useOnboardingModels } from "../useOnboardingModels";

type Models = ReturnType<typeof useOnboardingModels>;

/** Where one model's download is, as its row shows it. */
type Load =
  | { state: "none" | "ready" | "failed" | "checking" }
  | { state: "downloading"; fraction: number; percent: number };

/** The far end of a model's row: its size, how far along it is, or done. */
const Status: React.FC<{ load: Load; size: string; onRetry?: () => void }> = ({
  load,
  size,
  onRetry,
}) => {
  const { t } = useTranslation();
  switch (load.state) {
    case "ready":
      return <Done>{t("onboarding.download.ready")}</Done>;
    case "downloading":
      return (
        <span className="text-[13.5px] font-medium tabular-nums text-ink-2">
          {t("onboarding.download.percent", { percent: load.percent })}
        </span>
      );
    case "checking":
      return (
        <span className="text-[13.5px] text-ink-2">
          {t("onboarding.download.checking")}
        </span>
      );
    case "failed":
      return (
        <>
          <span className="text-[13.5px] text-warning">
            {t("onboarding.download.stopped")}
          </span>
          {onRetry && (
            <TextLink onClick={onRetry}>
              {t("onboarding.download.retry")}
            </TextLink>
          )}
        </>
      );
    default:
      return (
        <span className="text-[13.5px] tabular-nums text-ink-3">{size}</span>
      );
  }
};

/** A row's line of progress, under its words. Its room is always kept, so
 *  the rows don't move when a download starts or ends. */
const Bar: React.FC<{ load: Load }> = ({ load }) => {
  const shown = load.state === "downloading" || load.state === "checking";
  const fraction = load.state === "downloading" ? load.fraction : 1;
  return (
    <div
      role={shown ? "progressbar" : undefined}
      aria-hidden={!shown}
      aria-valuemin={shown ? 0 : undefined}
      aria-valuemax={shown ? 100 : undefined}
      aria-valuenow={shown ? Math.round(fraction * 100) : undefined}
      className={`mt-2.5 h-1 overflow-hidden rounded-full bg-line transition-opacity duration-200 ${shown ? "" : "opacity-0"}`}
    >
      <div
        className="h-full origin-left rounded-full bg-primary transition-transform duration-300 ease-linear rtl:origin-right"
        style={{ transform: `scaleX(${shown ? fraction : 0})` }}
      />
    </div>
  );
};

interface ModelsProps {
  models: Models;
  /** The speech model this Mac gets: the pick for the languages, or one
   *  already on disk. */
  speech: CatalogModel | undefined;
  onDownloadSpeech: () => void;
  /** The model that tidies the text; none where the cleanup is unavailable,
   *  or on the screen that only replaces a speech model. */
  cleanup?: {
    model: CleanupModelInfo;
    progress: CleanupDownloadProgress | undefined;
  };
  title: string;
  sub: string;
  /** Moving on needs the speech model on disk (replacing a retired one). */
  waitForSpeech?: boolean;
  onContinue: () => void;
}

/** Screen 3: the two models that do the work, downloaded with one button.
 *  The flow moves on while they come down. */
export const Models: React.FC<ModelsProps> = ({
  models,
  speech,
  onDownloadSpeech,
  cleanup,
  title,
  sub,
  waitForSpeech = false,
  onContinue,
}) => {
  const { t } = useTranslation();
  const words = useDownloadWords();
  const preview = useOnboardingStore((s) => s.preview);

  const speechState = models.downloadState(speech);
  const speechLoad: Load =
    speechState.state === "downloading"
      ? {
          state: "downloading",
          fraction: speechState.progress,
          percent: words.percent(speechState),
        }
      : { state: speechState.state };
  const speechMb = Number((speech && models.infoFor(speech)?.size_mb) ?? 0);

  const cleanupFraction =
    cleanup?.progress && cleanup.progress.total > 0
      ? cleanup.progress.downloaded / cleanup.progress.total
      : 0;
  const cleanupLoad: Load = !cleanup
    ? { state: "ready" }
    : cleanup.model.downloaded
      ? { state: "ready" }
      : cleanup.model.downloading
        ? cleanup.progress?.verifying
          ? { state: "checking" }
          : {
              state: "downloading",
              fraction: cleanupFraction,
              percent: Math.min(99, Math.floor(cleanupFraction * 100)),
            }
        : { state: "none" };
  const cleanupMb = cleanup ? cleanup.model.size_bytes / BYTES_PER_MB : 0;

  const downloadCleanup = async () => {
    if (!cleanup || preview) return;
    const result = await commands.downloadCleanupModel(cleanup.model.id);
    if (result.status === "error")
      notify({
        title: t("cleanup.model.downloadFailed", { model: cleanup.model.name }),
        detail: result.error,
      });
  };

  const idle = (load: Load) => load.state === "none" || load.state === "failed";
  const missingMb =
    (idle(speechLoad) ? speechMb : 0) + (idle(cleanupLoad) ? cleanupMb : 0);
  const anythingLeft =
    speechLoad.state !== "ready" || cleanupLoad.state !== "ready";

  const download = () => {
    if (idle(speechLoad)) onDownloadSpeech();
    if (idle(cleanupLoad)) void downloadCleanup();
  };

  return (
    <Step title={title} sub={sub}>
      {speech && (
        <Rows>
          <Row
            icon={Mic01Icon}
            title={t("onboarding.download.speech.name")}
            detail={
              <>
                {t("onboarding.download.speech.what", { name: speech.name })}
                <Bar load={speechLoad} />
              </>
            }
          >
            <Status
              load={speechLoad}
              size={formatModelSize(speechMb)}
              onRetry={onDownloadSpeech}
            />
          </Row>
          {cleanup && (
            <Row
              icon={AiMagicIcon}
              title={t("onboarding.download.cleanup.name")}
              detail={
                <>
                  {t("onboarding.download.cleanup.what", {
                    name: cleanup.model.name,
                  })}
                  <Bar load={cleanupLoad} />
                </>
              }
            >
              <Status load={cleanupLoad} size={formatModelSize(cleanupMb)} />
            </Row>
          )}
        </Rows>
      )}

      <StepActions
        hint={
          // Replacing a model waits for it: nothing to carry on with.
          !waitForSpeech &&
          t(
            missingMb > 0
              ? "onboarding.download.hint.before"
              : anythingLeft
                ? "onboarding.download.hint.during"
                : "onboarding.download.hint.after",
          )
        }
      >
        {missingMb > 0 ? (
          <MainButton disabled={!speech} onClick={download}>
            {t("onboarding.download.download", {
              size: formatModelSize(missingMb),
            })}
          </MainButton>
        ) : (
          <MainButton
            disabled={waitForSpeech && speechLoad.state !== "ready"}
            onClick={onContinue}
          >
            {t("onboarding.shell.continue")}
          </MainButton>
        )}
      </StepActions>
    </Step>
  );
};
