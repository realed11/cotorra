import {
  ArrowRightIcon,
  MagnifyingGlassIcon,
  PlusIcon,
  XIcon,
} from "@phosphor-icons/react";
import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { DictionaryCorrection } from "@/bindings";
import { useSettings } from "../../hooks/useSettings";
import { Dialog, DialogActions } from "../shell/Dialog";

/** What the add dialog is adding. */
type Kind = "term" | "correction";

const KINDS: Kind[] = ["term", "correction"];

const FIELD =
  "w-full select-text rounded-[10px] bg-wash px-3.5 py-2.5 text-[14.5px] outline-none transition-colors duration-150 placeholder:text-ink-2 focus:bg-line";

/** The words the user wants spelled their way: names, products, jargon, and
 *  the texts Cotorra gets wrong with what to write instead. */
export const Dictionary: React.FC = () => {
  const { t } = useTranslation();
  const { getSetting, updateSetting } = useSettings();
  const [query, setQuery] = useState("");
  const [adding, setAdding] = useState(false);
  const [kind, setKind] = useState<Kind>("term");
  const [draft, setDraft] = useState("");
  const [wrong, setWrong] = useState("");
  const [right, setRight] = useState("");
  const first = useRef<HTMLInputElement>(null);

  const terms = getSetting("custom_words") ?? [];
  const corrections: DictionaryCorrection[] =
    getSetting("dictionary_corrections") ?? [];
  const needle = query.trim().toLowerCase();
  const shownTerms = needle
    ? terms.filter((term) => term.toLowerCase().includes(needle))
    : terms;
  const shownCorrections = needle
    ? corrections.filter(
        (correction) =>
          correction.wrong.toLowerCase().includes(needle) ||
          correction.right.toLowerCase().includes(needle),
      )
    : corrections;

  useEffect(() => {
    if (adding) first.current?.focus();
  }, [adding, kind]);

  const close = () => {
    setAdding(false);
    setKind("term");
    setDraft("");
    setWrong("");
    setRight("");
  };

  const tidy = (text: string) => text.trim().replace(/\s+/g, " ");
  const canAdd =
    kind === "term"
      ? !!tidy(draft)
      : !!tidy(wrong) && !!tidy(right) && tidy(wrong) !== tidy(right);

  const add = () => {
    if (!canAdd) return;
    if (kind === "term") {
      const term = tidy(draft);
      if (!terms.some((known) => known.toLowerCase() === term.toLowerCase())) {
        void updateSetting("custom_words", [...terms, term]);
      }
    } else {
      const correction = { wrong: tidy(wrong), right: tidy(right) };
      void updateSetting("dictionary_corrections", [
        ...corrections.filter(
          (known) =>
            known.wrong.toLowerCase() !== correction.wrong.toLowerCase(),
        ),
        correction,
      ]);
    }
    close();
  };

  const removeTerm = (term: string) =>
    updateSetting(
      "custom_words",
      terms.filter((known) => known !== term),
    );

  const removeCorrection = (correction: DictionaryCorrection) =>
    updateSetting(
      "dictionary_corrections",
      corrections.filter((known) => known.wrong !== correction.wrong),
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
            placeholder={t("dictionary.search", {
              count: terms.length + corrections.length,
            })}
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

      {shownTerms.length + shownCorrections.length === 0 ? (
        <p className="rounded-[16px] border border-line px-6 py-10 text-center text-[14px] text-ink-2">
          {needle ? t("dictionary.noMatches") : t("dictionary.empty")}
        </p>
      ) : (
        <ul className="grid grid-cols-3 gap-2.5">
          {shownTerms.map((term) => (
            <li
              key={`term:${term}`}
              className="group flex items-center justify-between gap-2 rounded-[12px] border border-line px-3.5 py-2.5 text-[14.5px] transition-colors duration-150 hover:bg-wash"
            >
              <span className="min-w-0 select-text truncate">{term}</span>
              <button
                type="button"
                aria-label={t("dictionary.remove", { term })}
                className="grid size-6 shrink-0 place-items-center rounded-full text-ink-2 opacity-0 transition-[opacity,background-color,transform] duration-150 hover:bg-line hover:text-text active:scale-95 group-hover:opacity-100"
                onClick={() => removeTerm(term)}
              >
                <XIcon size={12} weight="bold" />
              </button>
            </li>
          ))}
          {shownCorrections.map((correction) => (
            <li
              key={`correction:${correction.wrong}`}
              className="group flex items-center justify-between gap-2 rounded-[12px] border border-line px-3.5 py-2.5 text-[14.5px] transition-colors duration-150 hover:bg-wash"
            >
              <span className="flex min-w-0 items-center gap-1.5">
                <span className="min-w-0 select-text truncate text-ink-2">
                  {correction.wrong}
                </span>
                <ArrowRightIcon size={13} className="shrink-0 text-ink-2" />
                <span className="min-w-0 select-text truncate">
                  {correction.right}
                </span>
              </span>
              <button
                type="button"
                aria-label={t("dictionary.remove", { term: correction.wrong })}
                className="grid size-6 shrink-0 place-items-center rounded-full text-ink-2 opacity-0 transition-[opacity,background-color,transform] duration-150 hover:bg-line hover:text-text active:scale-95 group-hover:opacity-100"
                onClick={() => removeCorrection(correction)}
              >
                <XIcon size={12} weight="bold" />
              </button>
            </li>
          ))}
        </ul>
      )}

      <Dialog open={adding} onClose={close}>
        <form
          onSubmit={(event) => {
            event.preventDefault();
            add();
          }}
        >
          <div role="tablist" className="flex gap-5 border-b border-line">
            {KINDS.map((tab) => (
              <button
                key={tab}
                type="button"
                role="tab"
                aria-selected={kind === tab}
                className={`-mb-px border-b-[1.5px] pb-2.5 text-[14.5px] transition-colors duration-150 ${
                  kind === tab
                    ? "border-text text-text"
                    : "border-transparent text-ink-2 hover:text-text"
                }`}
                onClick={() => setKind(tab)}
              >
                {t(`dictionary.dialog.tabs.${tab}`)}
              </button>
            ))}
          </div>

          {kind === "term" ? (
            <div role="tabpanel">
              <h2 className="mt-5 text-[17px] font-semibold">
                {t("dictionary.dialog.title")}
              </h2>
              <p className="mt-1 text-[13.5px] leading-[1.4] text-ink-2">
                {t("dictionary.dialog.help")}
              </p>
              {/* The correction's fields sit under an 18px label and its
                  gap; the same room here keeps the dialog's size between
                  tabs. */}
              <input
                ref={first}
                value={draft}
                onChange={(event) => setDraft(event.target.value)}
                placeholder={t("dictionary.dialog.placeholder")}
                className={`mt-[calc(1.625rem+18px)] ${FIELD}`}
              />
            </div>
          ) : (
            <div role="tabpanel">
              <h2 className="mt-5 text-[17px] font-semibold">
                {t("dictionary.dialog.correction.title")}
              </h2>
              <p className="mt-1 text-[13.5px] leading-[1.4] text-ink-2">
                {t("dictionary.dialog.correction.help")}
              </p>
              <div className="mt-5 flex items-end gap-2">
                <label className="min-w-0 flex-1">
                  <span className="block h-[18px] text-[12.5px] leading-[18px] text-ink-2">
                    {t("dictionary.dialog.correction.wrong")}
                  </span>
                  <input
                    ref={first}
                    value={wrong}
                    onChange={(event) => setWrong(event.target.value)}
                    placeholder={t(
                      "dictionary.dialog.correction.wrongPlaceholder",
                    )}
                    className={`mt-1.5 ${FIELD}`}
                  />
                </label>
                <ArrowRightIcon
                  size={14}
                  className="mb-[14px] shrink-0 text-ink-2"
                />
                <label className="min-w-0 flex-1">
                  <span className="block h-[18px] text-[12.5px] leading-[18px] text-ink-2">
                    {t("dictionary.dialog.correction.right")}
                  </span>
                  <input
                    value={right}
                    onChange={(event) => setRight(event.target.value)}
                    placeholder={t(
                      "dictionary.dialog.correction.rightPlaceholder",
                    )}
                    className={`mt-1.5 ${FIELD}`}
                  />
                </label>
              </div>
            </div>
          )}

          <DialogActions
            cancel={t("dictionary.dialog.cancel")}
            confirm={
              kind === "term"
                ? t("dictionary.dialog.confirm")
                : t("dictionary.dialog.correction.confirm")
            }
            canConfirm={canAdd}
            onCancel={close}
          />
        </form>
      </Dialog>
    </div>
  );
};
