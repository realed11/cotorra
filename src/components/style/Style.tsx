import {
  BriefcaseIcon,
  ChatCircleIcon,
  CheckCircleIcon,
  EnvelopeSimpleIcon,
  SquaresFourIcon,
} from "@phosphor-icons/react";
import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands } from "@/bindings";
import type { AppCategory, CleanupTone } from "@/bindings";
import { useSettings } from "../../hooks/useSettings";

const CATEGORIES = [
  { id: "personal", icon: ChatCircleIcon },
  { id: "work", icon: BriefcaseIcon },
  { id: "email", icon: EnvelopeSimpleIcon },
  { id: "other", icon: SquaresFourIcon },
] as const satisfies readonly { id: AppCategory; icon: unknown }[];

const TONES: CleanupTone[] = ["none", "formal", "casual", "very_casual"];

const DEFAULT_TONES: Record<AppCategory, CleanupTone> = {
  personal: "casual",
  work: "casual",
  email: "formal",
  other: "none",
};

interface StyleProps {
  onOpenCleanupSettings: () => void;
}

/** How the cleanup writes, by the kind of app the dictation goes into. A tone
 *  only changes capitals and punctuation; the words stay the speaker's. */
export const Style: React.FC<StyleProps> = ({ onOpenCleanupSettings }) => {
  const { t } = useTranslation();
  const { getSetting, refreshSettings } = useSettings();
  const [category, setCategory] = useState<AppCategory>("personal");
  // The tones only apply once the cleanup can run.
  const [ready, setReady] = useState(true);

  const cleanupEnabled = getSetting("cleanup_enabled") ?? true;
  const chosenModel = getSetting("cleanup_model");
  useEffect(() => {
    void commands.getCleanupModels().then((models) => {
      const chosen = models.find((model) => model.id === chosenModel);
      setReady(cleanupEnabled && (chosen?.downloaded ?? false));
    });
  }, [cleanupEnabled, chosenModel]);

  const tones = { ...DEFAULT_TONES, ...getSetting("cleanup_tones") };

  const choose = async (tone: CleanupTone) => {
    await commands.changeCleanupToneSetting(category, tone);
    await refreshSettings();
  };

  return (
    <div className="flex flex-col gap-6">
      <header>
        <h1 className="text-[22px] font-semibold tracking-tight">
          {t("style.title")}
        </h1>
        <p className="mt-1 text-[14.5px] text-ink-2">{t("style.subtitle")}</p>
      </header>

      {!ready && (
        <div className="flex items-center justify-between gap-4 rounded-[14px] bg-warning-wash px-4 py-3 text-[13.5px]">
          <span>{t("style.needsCleanup")}</span>
          <button
            type="button"
            className="shrink-0 rounded-full bg-background px-3.5 py-1.5 text-[13px] font-medium transition-transform duration-150 active:scale-[0.97]"
            onClick={onOpenCleanupSettings}
          >
            {t("style.openCleanup")}
          </button>
        </div>
      )}

      <div role="tablist" className="flex w-fit gap-1 rounded-full bg-wash p-1">
        {CATEGORIES.map(({ id, icon: Icon }) => (
          <button
            key={id}
            type="button"
            role="tab"
            aria-selected={category === id}
            className={`flex items-center gap-1.5 rounded-full px-3.5 py-[6px] text-[13.5px] font-medium transition-[background-color,color,box-shadow,transform] duration-150 active:scale-[0.98] ${
              category === id
                ? "bg-background text-text shadow-[0_1px_2px_rgb(0_0_0/0.12)]"
                : "text-ink-2 hover:text-text"
            }`}
            onClick={() => setCategory(id)}
          >
            <Icon size={15} />
            {t(`style.categories.${id}.name`)}
          </button>
        ))}
      </div>

      <section className="flex flex-col gap-3">
        <div>
          <h2 className="text-[16px] font-semibold">
            {t(`style.categories.${category}.heading`)}
          </h2>
          <p className="mt-0.5 text-[13.5px] text-ink-2">
            {t(`style.categories.${category}.apps`)}
          </p>
        </div>

        <div role="radiogroup" className="grid grid-cols-2 gap-2.5">
          {TONES.map((tone) => {
            const selected = tones[category] === tone;
            return (
              <button
                key={tone}
                type="button"
                role="radio"
                aria-checked={selected}
                className={`relative rounded-[14px] border px-4 py-3.5 text-start transition-[background-color,border-color,transform] duration-150 active:scale-[0.99] ${
                  selected
                    ? "border-logo-primary bg-logo-primary/[0.07]"
                    : "border-line hover:bg-wash"
                }`}
                onClick={() => choose(tone)}
              >
                <div className="text-[14.5px] font-medium">
                  {t(`style.tones.${tone}.name`)}
                </div>
                <div className="mt-0.5 text-[13px] text-ink-2">
                  {t(`style.tones.${tone}.description`)}
                </div>
                <div className="mt-3 rounded-[9px] bg-wash px-3 py-2 text-[13.5px] leading-[1.4]">
                  {t(`style.tones.${tone}.example`)}
                </div>
                {selected && (
                  <CheckCircleIcon
                    size={18}
                    weight="fill"
                    className="absolute end-3.5 top-3.5 text-logo-primary"
                  />
                )}
              </button>
            );
          })}
        </div>
      </section>
    </div>
  );
};
