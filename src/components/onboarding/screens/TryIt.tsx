import React, { useEffect } from "react";
import { Trans, useTranslation } from "react-i18next";
import { TextLink } from "../../ui/TextLink";
import { Keycaps } from "../../shared/Keycaps";
import { Done, MainButton, Step, StepActions } from "../OnboardingShell";
import { practiceLine } from "../data/samples";
import { useOnboardingStore } from "../onboardingStore";
import type { DownloadState } from "../useOnboardingModels";
import { useTryEngine } from "../useTryEngine";

interface TryItProps {
  /** Where the speech model's download is; nothing can be said before it. */
  speech: DownloadState;
  /** The cleanup model is on disk, so what lands is already tidied. */
  cleaned: boolean;
  onRetryDownload: () => void;
  /** Back to the models: the download was never started. */
  onModels: () => void;
  onDone: () => void;
}

const quiet = "text-[13.5px] leading-snug text-ink-2";

/** Screen 5: the first real dictation, into a field of its own. One take
 *  that lands ends the flow. */
export const TryIt: React.FC<TryItProps> = ({
  speech,
  cleaned,
  onRetryDownload,
  onModels,
  onDone,
}) => {
  const { t } = useTranslation();
  const e = useTryEngine();
  const { languages, atLogin, set } = useOnboardingStore();
  const done = e.lessons.hold || e.lessons.tap;
  const ready = speech.state === "ready";
  const line = practiceLine(languages);

  // Both ways done: nothing more to show for it than the first.
  const finale = e.result.kind === "finale";
  useEffect(() => {
    if (finale) e.dismiss();
  }, [finale]);

  // The field takes no focus while it waits for the model: give it once it can.
  useEffect(() => {
    if (ready) e.field.current?.focus({ preventScroll: true });
  }, [ready]);

  const listening = e.phase === "listening";

  /** The one line under the field: what is happening, or what went wrong. */
  const status = (): React.ReactNode => {
    if (speech.state === "downloading" || speech.state === "checking") {
      const fraction = speech.state === "downloading" ? speech.progress : 1;
      return (
        <span className="flex w-full flex-col items-center gap-2">
          <span className={quiet}>
            {t("onboarding.try.wait", {
              percent: Math.min(99, Math.floor(fraction * 100)),
            })}
          </span>
          <span className="h-1 w-40 overflow-hidden rounded-full bg-line">
            <span
              className="block h-full origin-left rounded-full bg-primary transition-transform duration-300 ease-linear rtl:origin-right"
              style={{ transform: `scaleX(${fraction})` }}
            />
          </span>
        </span>
      );
    }
    if (!ready)
      return (
        <span className={quiet}>
          {t(
            speech.state === "failed"
              ? "onboarding.try.stopped"
              : "onboarding.try.missing",
          )}{" "}
          <TextLink
            onClick={speech.state === "failed" ? onRetryDownload : onModels}
          >
            {t(
              speech.state === "failed"
                ? "onboarding.download.retry"
                : "onboarding.try.toModels",
            )}
          </TextLink>
        </span>
      );
    if (listening)
      return (
        <span className={`${quiet} inline-flex items-center gap-2`}>
          <i className="size-2 animate-pulse rounded-full bg-primary" />
          {t(
            e.take === "tap"
              ? "onboarding.try.handsFree"
              : "onboarding.try.listening",
          )}
        </span>
      );
    if (e.phase === "typing")
      return <span className={quiet}>{t("onboarding.try.writing")}</span>;
    switch (e.result.kind) {
      case "silent":
      case "noWords":
      case "nothingTyped":
        return (
          <span className="text-[13.5px] leading-snug text-warning">
            {t(`onboarding.try.${e.result.kind}`)}
          </span>
        );
    }
    if (done)
      return (
        <span className="flex flex-col items-center gap-1">
          <Done>{t("onboarding.try.done")}</Done>
          <span className={quiet}>
            {t(cleaned ? "onboarding.try.cleaned" : "onboarding.try.raw")}
          </span>
        </span>
      );
    return null;
  };

  return (
    <Step
      title={t("onboarding.try.title")}
      sub={
        <span className="inline-flex flex-wrap items-center justify-center gap-x-1.5 gap-y-1">
          <Trans
            i18nKey={line ? "onboarding.try.say" : "onboarding.try.sayAnything"}
            components={{
              keys: <Keycaps binding={e.shortcut} pressed={e.keysDown} />,
            }}
          />
        </span>
      }
    >
      {line && (
        <p
          lang={line.language}
          className="-mt-4 mb-7 text-balance text-[19px] font-medium leading-[1.45] tracking-[-0.01em]"
        >
          {line.parts.map((part, i) => (
            // What the cleanup takes out is said too, but reads fainter.
            <span key={i} className={part.dropped ? "text-ink-3" : ""}>
              {part.text}
            </span>
          ))}
        </p>
      )}
      <textarea
        ref={e.field}
        rows={3}
        disabled={!ready}
        spellCheck={false}
        placeholder={t("onboarding.try.placeholder")}
        aria-label={t("onboarding.try.fieldLabel")}
        className={`block w-full cursor-text select-text resize-none rounded-[14px] border bg-transparent px-4 py-3 text-start text-[15px] leading-[1.55] outline-none transition-[border-color,box-shadow] duration-150 placeholder:text-ink-3 focus:border-primary focus:shadow-[0_0_0_3px_var(--color-mint)] disabled:opacity-50 ${
          listening ? "border-primary" : "border-line-strong"
        }`}
      />
      <div
        role="status"
        aria-live="polite"
        className="mt-4 flex min-h-[52px] items-start justify-center"
      >
        {status()}
      </div>

      <StepActions
        hint={
          <label className="inline-flex cursor-pointer items-center gap-2">
            <input
              type="checkbox"
              checked={atLogin}
              onChange={(ev) => set({ atLogin: ev.target.checked })}
              className="size-3.5 accent-[var(--color-primary)]"
            />
            {t("onboarding.try.atLogin")}
          </label>
        }
      >
        <MainButton quiet={!done} onClick={onDone}>
          {t(done ? "onboarding.try.enter" : "onboarding.try.skip")}
        </MainButton>
      </StepActions>
    </Step>
  );
};
