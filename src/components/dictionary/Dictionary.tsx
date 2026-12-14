import { PageHeader } from "../shell/Page";
import {
  Add01Icon,
  ArrowRight02Icon,
  Cancel01Icon,
  Search01Icon,
  SparklesIcon,
} from "@hugeicons/core-free-icons";
import { Icon } from "../ui/Icon";
import { Tooltip } from "../ui/Tooltip";
import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { DictionaryCorrection } from "@/bindings";
import { useSettings } from "../../hooks/useSettings";
import { Dialog, DialogActions } from "../shell/Dialog";

/** What the add dialog is adding. */
type Kind = "term" | "correction";

const KINDS: Kind[] = ["term", "correction"];

const FIELD =
  "w-full select-text rounded-[12px] bg-field px-3.5 py-2.5 text-[14.5px] outline-none transition-colors duration-150 placeholder:text-ink-3 focus:bg-card focus:shadow-[0_0_0_1.5px_var(--color-primary)]";

/** The words the user wants spelled their way: names, products, jargon, and
 *  the texts Cotorra gets wrong with what to write instead. */
export const Dictionary: React.FC<{
  /** Open with the form for a new term, as the indicator's button asks. */
  startAdding?: boolean;
  onStartedAdding?: () => void;
}> = ({ startAdding = false, onStartedAdding }) => {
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
  const learned = getSetting("learned_words") ?? [];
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

  useEffect(() => {
    if (!startAdding) return;
    setKind("term");
    setAdding(true);
    onStartedAdding?.();
  }, [startAdding, onStartedAdding]);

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
    <>
      <PageHeader
        title={t("dictionary.title")}
        subtitle={t("dictionary.subtitle")}
      />
      <div className="flex flex-col gap-6">
        <div className="flex items-center justify-between gap-3">
          <label className="flex w-[300px] cursor-text items-center gap-2 rounded-full bg-field px-3.5 py-[8px] text-ink-3 transition-[background-color,box-shadow] duration-150 focus-within:bg-card focus-within:shadow-[0_0_0_1.5px_var(--color-primary)]">
            <Icon icon={Search01Icon} size={16} />
            <input
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              placeholder={t("dictionary.search", {
                count: terms.length + corrections.length,
              })}
              className="w-full select-text bg-transparent text-[13.5px] text-text outline-none placeholder:text-ink-3"
            />
          </label>
          <button
            type="button"
            className="flex items-center gap-1.5 rounded-full bg-primary px-4 py-[8px] text-[13.5px] font-semibold text-primary-ink shadow-press transition-[filter,transform] duration-150 hover:brightness-105 active:scale-[0.97]"
            onClick={() => setAdding(true)}
          >
            <Icon icon={Add01Icon} size={15} strokeWidth={2} />
            {t("dictionary.add")}
          </button>
        </div>

        {shownTerms.length + shownCorrections.length === 0 ? (
          <p className="py-12 text-center text-[14px] text-ink-3">
            {needle ? t("dictionary.noMatches") : t("dictionary.empty")}
          </p>
        ) : (
          <ul className="grid grid-cols-3 gap-2.5">
            {shownTerms.map((term) => (
              <li
                key={`term:${term}`}
                className="group flex items-center justify-between gap-2 rounded-[12px] px-3.5 shadow-[0_0_0_1px_var(--color-line)] py-2.5 text-[14.5px] transition-colors duration-150 hover:bg-[color-mix(in_srgb,var(--color-mint)_45%,transparent)]"
              >
                <span className="flex min-w-0 items-center gap-1.5">
                  <span className="min-w-0 select-text truncate">{term}</span>
                  {learned.includes(term) && (
                    <Tooltip text={t("dictionary.learned")}>
                      <span
                        tabIndex={0}
                        aria-label={t("dictionary.learned")}
                        className="shrink-0 rounded-full text-mint-ink outline-none focus-visible:ring-1 focus-visible:ring-primary"
                      >
                        <Icon icon={SparklesIcon} size={13} />
                      </span>
                    </Tooltip>
                  )}
                </span>
                <button
                  type="button"
                  aria-label={t("dictionary.remove", { term })}
                  className="grid size-6 shrink-0 place-items-center rounded-full text-ink-2 opacity-0 transition-[opacity,background-color,transform] duration-150 hover:bg-line hover:text-text active:scale-95 group-hover:opacity-100"
                  onClick={() => removeTerm(term)}
                >
                  <Icon icon={Cancel01Icon} size={13} strokeWidth={2} />
                </button>
              </li>
            ))}
            {shownCorrections.map((correction) => (
              <li
                key={`correction:${correction.wrong}`}
                className="group flex items-center justify-between gap-2 rounded-[12px] px-3.5 shadow-[0_0_0_1px_var(--color-line)] py-2.5 text-[14.5px] transition-colors duration-150 hover:bg-[color-mix(in_srgb,var(--color-mint)_45%,transparent)]"
              >
                <span className="flex min-w-0 items-center gap-1.5">
                  <span className="min-w-0 select-text truncate text-ink-2">
                    {correction.wrong}
                  </span>
                  <Icon
                    icon={ArrowRight02Icon}
                    size={14}
                    className="shrink-0 text-ink-2"
                  />
                  <span className="min-w-0 select-text truncate">
                    {correction.right}
                  </span>
                </span>
                <button
                  type="button"
                  aria-label={t("dictionary.remove", {
                    term: correction.wrong,
                  })}
                  className="grid size-6 shrink-0 place-items-center rounded-full text-ink-2 opacity-0 transition-[opacity,background-color,transform] duration-150 hover:bg-line hover:text-text active:scale-95 group-hover:opacity-100"
                  onClick={() => removeCorrection(correction)}
                >
                  <Icon icon={Cancel01Icon} size={13} strokeWidth={2} />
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
                  <Icon
                    icon={ArrowRight02Icon}
                    size={15}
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
    </>
  );
};
