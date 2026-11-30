import {
  Add01Icon,
  Cancel01Icon,
  Search01Icon,
  Tick02Icon,
} from "@hugeicons/core-free-icons";
import { AnimatePresence, motion } from "motion/react";
import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import CotorraMark from "../../icons/CotorraMark";
import { Icon } from "../../ui/Icon";
import { useLanguagePicker } from "../../shared/LanguagePicker";
import { MainButton, Step, StepActions } from "../OnboardingShell";
import { useOnboardingStore } from "../onboardingStore";
import { CHINESE_SCRIPTS, isChinese } from "@/lib/utils/languageSuggestions";
import { isWeakLanguage } from "@/lib/models/catalog";
import { getLanguage, languageList } from "@/lib/constants/languages";
import { cjkSubsetFont } from "@/lib/utils/cjkFont";
import { isComposingKeyEvent } from "@/lib/utils/keyboard";

type Picker = ReturnType<typeof useLanguagePicker>;

/** Every language behind a search, the picked ones ticked. */
const LanguageMenu: React.FC<{ picker: Picker }> = ({ picker }) => {
  const { t } = useTranslation();
  const { inputRef, query, languages, matches } = picker;
  const firstAddable = matches.find((l) => !languages.includes(l.code))?.code;
  return (
    <motion.div
      initial={{ opacity: 0, scale: 0.97, y: -4 }}
      animate={{ opacity: 1, scale: 1, y: 0 }}
      exit={{ opacity: 0, scale: 0.98, transition: { duration: 0.1 } }}
      transition={{ duration: 0.16, ease: [0.23, 1, 0.32, 1] }}
      // Keep focus in the search: WebKit doesn't focus a pressed button, so
      // the blur would close the menu before the click lands.
      onMouseDown={(e) => {
        if (e.target !== inputRef.current) e.preventDefault();
      }}
      className="absolute start-1/2 top-full z-40 mt-2 w-[280px] origin-top -translate-x-1/2 overflow-hidden rounded-[14px] bg-card text-start shadow-float rtl:translate-x-1/2"
    >
      <label className="flex items-center gap-2 border-b border-line px-3.5 text-ink-3">
        <Icon icon={Search01Icon} size={15} />
        <input
          ref={inputRef}
          type="text"
          autoComplete="off"
          spellCheck={false}
          aria-label={t("languagePicker.search")}
          placeholder={t("languagePicker.search")}
          value={query}
          onChange={(e) => picker.setQuery(e.target.value)}
          onKeyDown={(e) => {
            if (isComposingKeyEvent(e.nativeEvent)) return;
            // Escape with a query clears it; without one, the menu closes.
            if (picker.onKeyDown(e)) e.stopPropagation();
          }}
          className="h-10 w-full min-w-0 bg-transparent text-[13.5px] text-text outline-none placeholder:text-ink-3"
        />
      </label>
      <div className="max-h-[168px] overflow-y-auto p-1.5">
        {matches.map((l) => {
          const name = picker.nameOf(l.code);
          const picked = languages.includes(l.code);
          return (
            <button
              key={l.code}
              type="button"
              aria-pressed={picked}
              onClick={() => picker.toggle(l.code)}
              className={`flex h-8 w-full items-center gap-2 rounded-[8px] px-2.5 text-start text-[13.5px] transition-colors duration-100 ${
                query && l.code === firstAddable ? "bg-wash" : "hover:bg-wash"
              }`}
            >
              <span
                lang={l.code}
                className={`shrink-0 ${picked ? "font-semibold" : ""} ${cjkSubsetFont(l.native) ?? ""}`}
              >
                {l.native}
              </span>
              {l.native !== name && (
                <span className="truncate text-[12.5px] text-ink-3">
                  {name}
                </span>
              )}
              {picked && (
                <Icon
                  icon={Tick02Icon}
                  size={15}
                  strokeWidth={2}
                  className="ms-auto shrink-0 text-primary"
                />
              )}
            </button>
          );
        })}
        {!matches.length && (
          <div className="px-2 py-4 text-center text-[13px] text-ink-3">
            {t("onboarding.welcome.noMatch", { query: query.trim() })}
          </div>
        )}
      </div>
    </motion.div>
  );
};

const chip =
  "inline-flex h-8 items-center rounded-full text-[13.5px] font-semibold transition-[background-color,color,transform] duration-150";

/** Screen 1: what Cotorra does, and the languages it will hear. */
export const Welcome: React.FC<{ onContinue: () => void }> = ({
  onContinue,
}) => {
  const { t, i18n } = useTranslation();
  const { languages, script, set } = useOnboardingStore();
  const picker = useLanguagePicker({
    languages,
    onChange: (next) => set({ languages: next }),
  });
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const addRef = useRef<HTMLButtonElement>(null);

  const close = () => {
    setOpen(false);
    picker.setQuery("");
  };
  useEffect(() => {
    if (open) picker.inputRef.current?.focus({ preventScroll: true });
  }, [open, picker.inputRef]);

  const ui = i18n.language;
  const chinese = languages.filter(isChinese);
  const weak = languages.filter(isWeakLanguage);
  const hint = !languages.length
    ? t("onboarding.welcome.hint.pickOne")
    : weak.length
      ? t("onboarding.welcome.hint.weak", {
          count: weak.length,
          languages: languageList(weak, ui),
        })
      : undefined;

  return (
    <Step
      above={
        // The mark settles into place once, on arrival.
        <motion.div
          initial={{ opacity: 0, scale: 0.86, y: 6 }}
          animate={{ opacity: 1, scale: 1, y: 0 }}
          transition={{ type: "spring", stiffness: 420, damping: 28 }}
          className="mb-7"
        >
          <CotorraMark size={68} />
        </motion.div>
      }
      title={t("onboarding.welcome.title")}
      sub={t("onboarding.welcome.subtitle")}
    >
      <div className="text-[13.5px] text-ink-2">
        {t("onboarding.welcome.languagesLabel")}
      </div>
      <div
        ref={rootRef}
        onBlur={(e) => {
          if (!rootRef.current?.contains(e.relatedTarget as Node)) close();
        }}
        onKeyDown={(e) => {
          if (e.key !== "Escape" || !open) return;
          e.preventDefault();
          close();
          addRef.current?.focus();
        }}
        className="relative mt-3 flex flex-wrap items-center justify-center gap-2"
      >
        {languages.map((code) => {
          const { native } = getLanguage(code);
          return (
            <span
              key={code}
              className={`${chip} gap-0.5 bg-mint ps-3.5 pe-1 text-mint-ink`}
            >
              <bdi lang={code} className={cjkSubsetFont(native)}>
                {native}
              </bdi>
              <button
                type="button"
                aria-label={t("languagePicker.remove", {
                  language: picker.nameOf(code),
                })}
                onMouseDown={(e) => e.preventDefault()}
                onClick={() => picker.toggle(code)}
                className="grid size-6 place-items-center rounded-full opacity-60 transition-[opacity,background-color] duration-150 hover:bg-primary/15 hover:opacity-100"
              >
                <Icon icon={Cancel01Icon} size={12} strokeWidth={2.2} />
              </button>
            </span>
          );
        })}
        <button
          ref={addRef}
          type="button"
          aria-expanded={open}
          onMouseDown={(e) => e.preventDefault()}
          onClick={() => (open ? close() : setOpen(true))}
          className={`${chip} gap-1.5 border border-line-strong ps-3 pe-3.5 text-ink-2 hover:bg-wash hover:text-text active:scale-[0.97] ${open ? "bg-wash text-text" : ""}`}
        >
          <Icon icon={Add01Icon} size={14} strokeWidth={2} />
          {t("onboarding.welcome.addLanguage")}
        </button>
        <AnimatePresence>
          {open && <LanguageMenu picker={picker} />}
        </AnimatePresence>
      </div>

      {chinese.length > 0 && (
        <div className="mt-7">
          <p className="text-[13.5px] text-ink-2">
            {t("onboarding.welcome.chinese.question", {
              languages: languageList(chinese, ui),
            })}
          </p>
          <div
            role="radiogroup"
            aria-label={t("onboarding.welcome.chinese.label")}
            className="mt-3 flex flex-wrap justify-center gap-2"
          >
            {CHINESE_SCRIPTS.map((s) => {
              const picked = script === s.id;
              return (
                <button
                  key={s.id}
                  type="button"
                  role="radio"
                  aria-checked={picked}
                  onClick={() => set({ script: s.id })}
                  className={`${chip} gap-1.5 px-3.5 active:scale-[0.97] ${
                    picked
                      ? "bg-mint text-mint-ink"
                      : "border border-line-strong text-ink-2 hover:bg-wash hover:text-text"
                  }`}
                >
                  <span lang={s.lang} className="font-cjk-subset">
                    {s.native}
                  </span>
                  {t(`onboarding.welcome.chinese.${s.id}`)}
                </button>
              );
            })}
          </div>
        </div>
      )}

      <StepActions hint={hint}>
        <MainButton disabled={!languages.length} onClick={onContinue}>
          {t("onboarding.welcome.start")}
        </MainButton>
      </StepActions>
    </Step>
  );
};
