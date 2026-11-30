import { PageHeader } from "../shell/Page";
import {
  Add01Icon,
  ArrowMoveDownRightIcon,
  Cancel01Icon,
  Search01Icon,
} from "@hugeicons/core-free-icons";
import { Icon } from "../ui/Icon";
import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { TextShortcut } from "@/bindings";
import { useSettings } from "../../hooks/useSettings";
import { Dialog, DialogActions } from "../shell/Dialog";

/** Text shortcuts: a phrase you say that stands for a longer text. */
export const Shortcuts: React.FC = () => {
  const { t } = useTranslation();
  const { getSetting, updateSetting } = useSettings();
  const [query, setQuery] = useState("");
  const [adding, setAdding] = useState(false);
  const [trigger, setTrigger] = useState("");
  const [replacement, setReplacement] = useState("");
  const first = useRef<HTMLInputElement>(null);

  const shortcuts: TextShortcut[] = getSetting("text_shortcuts") ?? [];
  const needle = query.trim().toLowerCase();
  const shown = needle
    ? shortcuts.filter(
        (shortcut) =>
          shortcut.trigger.toLowerCase().includes(needle) ||
          shortcut.replacement.toLowerCase().includes(needle),
      )
    : shortcuts;

  useEffect(() => {
    if (adding) first.current?.focus();
  }, [adding]);

  const close = () => {
    setAdding(false);
    setTrigger("");
    setReplacement("");
  };

  const add = () => {
    if (!trigger.trim() || !replacement.trim()) return;
    void updateSetting("text_shortcuts", [
      ...shortcuts.filter(
        (known) => known.trigger.toLowerCase() !== trigger.trim().toLowerCase(),
      ),
      { trigger: trigger.trim(), replacement: replacement.trim() },
    ]);
    close();
  };

  const remove = (shortcut: TextShortcut) =>
    updateSetting(
      "text_shortcuts",
      shortcuts.filter((known) => known.trigger !== shortcut.trigger),
    );

  return (
    <>
      <PageHeader
        title={t("shortcuts.title")}
        subtitle={t("shortcuts.subtitle")}
      />
      <div className="flex flex-col gap-6">
        <div className="flex items-center justify-between gap-3">
          <label className="flex w-[300px] cursor-text items-center gap-2 rounded-full bg-field px-3.5 py-[8px] text-ink-3 transition-[background-color,box-shadow] duration-150 focus-within:bg-card focus-within:shadow-[0_0_0_1.5px_var(--color-primary)]">
            <Icon icon={Search01Icon} size={16} />
            <input
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              placeholder={t("shortcuts.search", { count: shortcuts.length })}
              className="w-full select-text bg-transparent text-[13.5px] text-text outline-none placeholder:text-ink-3"
            />
          </label>
          <button
            type="button"
            className="flex items-center gap-1.5 rounded-full bg-primary px-4 py-[8px] text-[13.5px] font-semibold text-primary-ink shadow-press transition-[filter,transform] duration-150 hover:brightness-105 active:scale-[0.97]"
            onClick={() => setAdding(true)}
          >
            <Icon icon={Add01Icon} size={15} strokeWidth={2} />
            {t("shortcuts.add")}
          </button>
        </div>

        {shown.length === 0 ? (
          <p className="py-12 text-center text-[14px] text-ink-3">
            {needle ? t("shortcuts.noMatches") : t("shortcuts.empty")}
          </p>
        ) : (
          <ul className="grid grid-cols-2 gap-2.5">
            {shown.map((shortcut) => (
              <li
                key={shortcut.trigger}
                className="group relative rounded-[12px] px-3.5 shadow-[0_0_0_1px_var(--color-line)] py-3 transition-colors duration-150 hover:bg-[color-mix(in_srgb,var(--color-mint)_45%,transparent)]"
              >
                <div className="select-text pe-7 text-[14.5px] font-medium">
                  {shortcut.trigger}
                </div>
                <div className="mt-1 flex gap-1.5 text-[13.5px] text-ink-2">
                  <Icon
                    icon={ArrowMoveDownRightIcon}
                    size={15}
                    className="mt-[3px] shrink-0"
                  />
                  <span className="line-clamp-3 select-text whitespace-pre-wrap">
                    {shortcut.replacement}
                  </span>
                </div>
                <button
                  type="button"
                  aria-label={t("shortcuts.remove", {
                    trigger: shortcut.trigger,
                  })}
                  className="absolute end-2.5 top-2.5 grid size-6 place-items-center rounded-full text-ink-2 opacity-0 transition-[opacity,background-color,transform] duration-150 hover:bg-line hover:text-text active:scale-95 group-hover:opacity-100"
                  onClick={() => remove(shortcut)}
                >
                  <Icon icon={Cancel01Icon} size={13} strokeWidth={2} />
                </button>
              </li>
            ))}
          </ul>
        )}

        <Dialog open={adding} onClose={close} width={440}>
          <form
            onSubmit={(event) => {
              event.preventDefault();
              add();
            }}
          >
            <h2 className="text-[17px] font-semibold">
              {t("shortcuts.dialog.title")}
            </h2>
            <p className="mt-1 text-[13.5px] leading-[1.4] text-ink-2">
              {t("shortcuts.dialog.help")}
            </p>
            <input
              ref={first}
              value={trigger}
              onChange={(event) => setTrigger(event.target.value)}
              placeholder={t("shortcuts.dialog.trigger")}
              className="mt-5 w-full select-text rounded-[12px] bg-field px-3.5 py-2.5 text-[14.5px] outline-none transition-colors duration-150 placeholder:text-ink-3 focus:bg-card focus:shadow-[0_0_0_1.5px_var(--color-primary)]"
            />
            <textarea
              value={replacement}
              onChange={(event) => setReplacement(event.target.value)}
              placeholder={t("shortcuts.dialog.replacement")}
              rows={4}
              className="mt-2.5 w-full select-text resize-none rounded-[12px] bg-field px-3.5 py-2.5 text-[14.5px] leading-[1.4] outline-none transition-colors duration-150 placeholder:text-ink-3 focus:bg-card focus:shadow-[0_0_0_1.5px_var(--color-primary)]"
            />
            <DialogActions
              cancel={t("shortcuts.dialog.cancel")}
              confirm={t("shortcuts.dialog.confirm")}
              canConfirm={!!trigger.trim() && !!replacement.trim()}
              onCancel={close}
            />
          </form>
        </Dialog>
      </div>
    </>
  );
};
