import { PageHeader } from "../shell/Page";
import {
  Briefcase01Icon,
  CheckmarkCircle02Icon,
  GridViewIcon,
  Mail01Icon,
  Message01Icon,
} from "@hugeicons/core-free-icons";
import { Icon } from "../ui/Icon";
import React, { useState } from "react";
import { useTranslation } from "react-i18next";
import { commands } from "@/bindings";
import type { AppCategory, CleanupTone } from "@/bindings";
import { useSettings } from "../../hooks/useSettings";

const CATEGORIES = [
  { id: "personal", icon: Message01Icon },
  { id: "work", icon: Briefcase01Icon },
  { id: "email", icon: Mail01Icon },
  { id: "other", icon: GridViewIcon },
] as const satisfies readonly { id: AppCategory; icon: unknown }[];

const TONES: CleanupTone[] = ["none", "casual", "very_casual"];

const DEFAULT_TONES: Record<AppCategory, CleanupTone> = {
  personal: "casual",
  work: "casual",
  email: "none",
  other: "none",
};

/** How Cotorra writes, by the kind of app the dictation goes into. A tone
 *  only changes capitals and the final stop (`output_rules/tone.rs`); the
 *  words stay the speaker's. */
export const Style: React.FC = () => {
  const { t } = useTranslation();
  const { getSetting, refreshSettings } = useSettings();
  const [category, setCategory] = useState<AppCategory>("personal");
  const tones = { ...DEFAULT_TONES, ...getSetting("cleanup_tones") };

  const choose = async (tone: CleanupTone) => {
    await commands.changeCleanupToneSetting(category, tone);
    await refreshSettings();
  };

  return (
    <>
      <PageHeader title={t("style.title")} subtitle={t("style.subtitle")} />
      <div className="flex flex-col gap-6">
        <div
          role="tablist"
          className="flex w-fit gap-1 rounded-full bg-field p-1"
        >
          {CATEGORIES.map(({ id, icon }) => (
            <button
              key={id}
              type="button"
              role="tab"
              aria-selected={category === id}
              className={`flex items-center gap-1.5 rounded-full px-3.5 py-[6px] text-[13.5px] font-medium transition-[background-color,color,box-shadow,transform] duration-150 active:scale-[0.98] ${
                category === id
                  ? "bg-card text-mint-ink shadow-[0_0_0_1px_var(--color-line)]"
                  : "text-ink-2 hover:text-text"
              }`}
              onClick={() => setCategory(id)}
            >
              <Icon icon={icon} size={16} />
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

          <div role="radiogroup" className="grid grid-cols-3 gap-2.5">
            {TONES.map((tone) => {
              const selected = tones[category] === tone;
              return (
                <button
                  key={tone}
                  type="button"
                  role="radio"
                  aria-checked={selected}
                  className={`relative rounded-[16px] px-4 py-3.5 text-start transition-[background-color,box-shadow,transform] duration-150 active:scale-[0.99] ${
                    selected
                      ? "bg-mint shadow-[0_0_0_1.5px_var(--color-primary)]"
                      : "shadow-[0_0_0_1px_var(--color-line)] hover:shadow-[0_0_0_1.5px_var(--color-line-strong)]"
                  }`}
                  onClick={() => choose(tone)}
                >
                  <div className="text-[14.5px] font-medium">
                    {t(`style.tones.${tone}.name`)}
                  </div>
                  <div className="mt-0.5 text-[13px] text-ink-2">
                    {t(`style.tones.${tone}.description`)}
                  </div>
                  <div className="mt-3 rounded-[10px] bg-field px-3 py-2 text-[13.5px] leading-[1.4]">
                    {t(`style.tones.${tone}.example`)}
                  </div>
                  {selected && (
                    <Icon
                      icon={CheckmarkCircle02Icon}
                      size={19}
                      className="absolute end-3.5 top-3.5 text-primary"
                    />
                  )}
                </button>
              );
            })}
          </div>
        </section>
      </div>
    </>
  );
};
