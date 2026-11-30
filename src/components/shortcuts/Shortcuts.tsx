import {
  ArrowBendDownRightIcon,
  MagnifyingGlassIcon,
  PlusIcon,
  XIcon,
} from "@phosphor-icons/react";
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
    <div className="flex flex-col gap-6">
      <header>
        <h1 className="text-[22px] font-semibold tracking-tight">
          {t("shortcuts.title")}
        </h1>
        <p className="mt-1 text-[14.5px] text-ink-2">
          {t("shortcuts.subtitle")}
        </p>
      </header>

      <div className="flex items-center justify-between gap-3">
        <label className="flex w-[300px] cursor-text items-center gap-2 rounded-full bg-wash px-3.5 py-[8px] text-ink-2 transition-colors duration-150 focus-within:bg-line">
          <MagnifyingGlassIcon size={15} />
          <input
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder={t("shortcuts.search", { count: shortcuts.length })}
            className="w-full select-text bg-transparent text-[13.5px] text-text outline-none placeholder:text-ink-2"
          />
        </label>
        <button
          type="button"
          className="flex items-center gap-1.5 rounded-full bg-text px-4 py-[8px] text-[13.5px] font-medium text-background transition-[opacity,transform] duration-150 hover:opacity-90 active:scale-[0.97]"
          onClick={() => setAdding(true)}
        >
          <PlusIcon size={14} weight="bold" />
          {t("shortcuts.add")}
        </button>
      </div>

      {shown.length === 0 ? (
        <p className="rounded-[16px] border border-line px-6 py-10 text-center text-[14px] text-ink-2">
          {needle ? t("shortcuts.noMatches") : t("shortcuts.empty")}
        </p>
      ) : (
        <ul className="grid grid-cols-2 gap-2.5">
          {shown.map((shortcut) => (
            <li
              key={shortcut.trigger}
              className="group relative rounded-[12px] border border-line px-3.5 py-3 transition-colors duration-150 hover:bg-wash"
            >
              <div className="select-text pe-7 text-[14.5px] font-medium">
                {shortcut.trigger}
              </div>
              <div className="mt-1 flex gap-1.5 text-[13.5px] text-ink-2">
                <ArrowBendDownRightIcon
                  size={14}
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
                <XIcon size={12} weight="bold" />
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
            className="mt-5 w-full select-text rounded-[10px] bg-wash px-3.5 py-2.5 text-[14.5px] outline-none transition-colors duration-150 placeholder:text-ink-2 focus:bg-line"
          />
          <textarea
            value={replacement}
            onChange={(event) => setReplacement(event.target.value)}
            placeholder={t("shortcuts.dialog.replacement")}
            rows={4}
            className="mt-2.5 w-full select-text resize-none rounded-[10px] bg-wash px-3.5 py-2.5 text-[14.5px] leading-[1.4] outline-none transition-colors duration-150 placeholder:text-ink-2 focus:bg-line"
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
  );
};
