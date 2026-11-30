import { MagnifyingGlassIcon, PlusIcon, XIcon } from "@phosphor-icons/react";
import { AnimatePresence, motion } from "motion/react";
import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useSettings } from "../../hooks/useSettings";

/** The words the user wants spelled their way: names, products, jargon. */
export const Dictionary: React.FC = () => {
  const { t } = useTranslation();
  const { getSetting, updateSetting } = useSettings();
  const [query, setQuery] = useState("");
  const [adding, setAdding] = useState(false);
  const [draft, setDraft] = useState("");
  const input = useRef<HTMLInputElement>(null);

  const terms = getSetting("custom_words") ?? [];
  const needle = query.trim().toLowerCase();
  const shown = needle
    ? terms.filter((term) => term.toLowerCase().includes(needle))
    : terms;

  useEffect(() => {
    if (adding) input.current?.focus();
  }, [adding]);

  const close = () => {
    setAdding(false);
    setDraft("");
  };

  const add = () => {
    const term = draft.trim().replace(/\s+/g, " ");
    if (!term) return;
    if (!terms.some((known) => known.toLowerCase() === term.toLowerCase())) {
      void updateSetting("custom_words", [...terms, term]);
    }
    close();
  };

  const remove = (term: string) =>
    updateSetting(
      "custom_words",
      terms.filter((known) => known !== term),
    );

  return (
    <div className="flex flex-col gap-6">
      <header>
        <h1 className="text-[22px] font-semibold tracking-tight">
          {t("dictionary.title")}
        </h1>
        <p className="mt-1 text-[14.5px] text-ink-2">
          {t("dictionary.subtitle")}
        </p>
      </header>

      <div className="flex items-center justify-between gap-3">
        <label className="flex w-[300px] cursor-text items-center gap-2 rounded-full bg-wash px-3.5 py-[8px] text-ink-2 transition-colors duration-150 focus-within:bg-line">
          <MagnifyingGlassIcon size={15} />
          <input
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder={t("dictionary.search", { count: terms.length })}
            className="w-full select-text bg-transparent text-[13.5px] text-text outline-none placeholder:text-ink-2"
          />
        </label>
        <button
          type="button"
          className="flex items-center gap-1.5 rounded-full bg-text px-4 py-[8px] text-[13.5px] font-medium text-background transition-[opacity,transform] duration-150 hover:opacity-90 active:scale-[0.97]"
          onClick={() => setAdding(true)}
        >
          <PlusIcon size={14} weight="bold" />
          {t("dictionary.add")}
        </button>
      </div>

      {shown.length === 0 ? (
        <p className="rounded-[16px] border border-line px-6 py-10 text-center text-[14px] text-ink-2">
          {needle ? t("dictionary.noMatches") : t("dictionary.empty")}
        </p>
      ) : (
        <ul className="grid grid-cols-3 gap-2.5">
          {shown.map((term) => (
            <li
              key={term}
              className="group flex items-center justify-between gap-2 rounded-[12px] border border-line px-3.5 py-2.5 text-[14.5px] transition-colors duration-150 hover:bg-wash"
            >
              <span className="min-w-0 select-text truncate">{term}</span>
              <button
                type="button"
                aria-label={t("dictionary.remove", { term })}
                className="grid size-6 shrink-0 place-items-center rounded-full text-ink-2 opacity-0 transition-[opacity,background-color,transform] duration-150 hover:bg-line hover:text-text active:scale-95 group-hover:opacity-100"
                onClick={() => remove(term)}
              >
                <XIcon size={12} weight="bold" />
              </button>
            </li>
          ))}
        </ul>
      )}

      <AnimatePresence>
        {adding && (
          <motion.div
            className="fixed inset-0 z-40 flex items-center justify-center bg-black/35"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.15 }}
            onPointerDown={(event) => {
              if (event.target === event.currentTarget) close();
            }}
          >
            <motion.form
              className="relative w-[400px] rounded-[18px] bg-background p-6 shadow-[0_24px_60px_rgb(0_0_0/0.28)]"
              initial={{ opacity: 0, scale: 0.96, y: 6 }}
              animate={{ opacity: 1, scale: 1, y: 0 }}
              exit={{ opacity: 0, scale: 0.98 }}
              transition={{ type: "spring", stiffness: 520, damping: 38 }}
              onSubmit={(event) => {
                event.preventDefault();
                add();
              }}
              onKeyDown={(event) => {
                if (event.key === "Escape") close();
              }}
            >
              <h2 className="text-[17px] font-semibold">
                {t("dictionary.dialog.title")}
              </h2>
              <p className="mt-1 text-[13.5px] leading-[1.4] text-ink-2">
                {t("dictionary.dialog.help")}
              </p>
              <input
                ref={input}
                value={draft}
                onChange={(event) => setDraft(event.target.value)}
                placeholder={t("dictionary.dialog.placeholder")}
                className="mt-5 w-full select-text rounded-[10px] bg-wash px-3.5 py-2.5 text-[14.5px] outline-none transition-colors duration-150 placeholder:text-ink-2 focus:bg-line"
              />
              <div className="mt-5 flex justify-end gap-2">
                <button
                  type="button"
                  className="rounded-full px-4 py-2 text-[13.5px] font-medium transition-[background-color,transform] duration-150 hover:bg-wash active:scale-[0.97]"
                  onClick={close}
                >
                  {t("dictionary.dialog.cancel")}
                </button>
                <button
                  type="submit"
                  disabled={!draft.trim()}
                  className="rounded-full bg-text px-4 py-2 text-[13.5px] font-medium text-background transition-[opacity,transform] duration-150 hover:opacity-90 active:scale-[0.97] disabled:opacity-40"
                >
                  {t("dictionary.dialog.confirm")}
                </button>
              </div>
            </motion.form>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
};
