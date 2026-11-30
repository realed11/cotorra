import React, { useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { isComposingKeyEvent } from "@/lib/utils/keyboard";
import {
  getLanguage,
  languageName,
  searchLanguages,
} from "@/lib/constants/languages";
import { cjkSubsetFont } from "@/lib/utils/cjkFont";

/** Spoken-language picker pieces shared by onboarding's Welcome and the Preferred Languages setting. */

const RemoveIcon = () => (
  <svg
    width="10"
    height="10"
    viewBox="0 0 10 10"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.6"
    strokeLinecap="round"
    aria-hidden="true"
  >
    <path d="M2 2l6 6M8 2L2 8" />
  </svg>
);

interface LanguageChipProps {
  code: string;
  /** What the button does, for screen readers ("Remove English"). */
  removeLabel: string;
  onRemove: () => void;
  /** The last language can't go: the chip stays, without its ×. */
  locked?: boolean;
}

const CHIP =
  "inline-flex h-[26px] shrink-0 items-center gap-1 whitespace-nowrap rounded-md bg-wash text-xs font-medium text-text";

/** A picked language by its endonym, with a remove button that keeps focus in the search. */
export const LanguageChip: React.FC<LanguageChipProps> = ({
  code,
  removeLabel,
  onRemove,
  locked = false,
}) => {
  const { native } = getLanguage(code);
  const name = (
    <bdi lang={code} className={cjkSubsetFont(native)}>
      {native}
    </bdi>
  );
  if (locked) return <span className={`${CHIP} px-2.5`}>{name}</span>;
  return (
    <button
      type="button"
      aria-label={removeLabel}
      onMouseDown={(e) => e.preventDefault()}
      onClick={onRemove}
      className={`group ${CHIP} cursor-pointer ps-2.5 pe-1.5 transition-colors hover:bg-line`}
    >
      {name}
      <span className="grid size-[14px] place-items-center text-ink-3 transition-colors group-hover:text-text">
        <RemoveIcon />
      </span>
    </button>
  );
};

/** Search keys: Enter adds, Backspace on empty removes the last, Escape clears. Returns true if handled. */
export const languageSearchKeys = (
  e: React.KeyboardEvent<HTMLInputElement>,
  {
    query,
    first,
    last,
    toggle,
    clear,
  }: {
    query: string;
    /** The language Enter adds. */
    first: string | undefined;
    /** The language Backspace removes (none when it can't). */
    last: string | undefined;
    toggle: (code: string) => void;
    clear: () => void;
  },
): boolean => {
  if (isComposingKeyEvent(e.nativeEvent)) return false;
  if (e.key === "Enter" && query) {
    e.preventDefault();
    if (first) toggle(first);
    return true;
  }
  if (e.key === "Backspace" && !query && last) {
    e.preventDefault();
    toggle(last);
    return true;
  }
  if (e.key === "Escape" && query) {
    clear();
    return true;
  }
  return false;
};

/**
 * The picker's search: what matches, what's left to add, and toggling. With
 * `keepOne` the last language can't be removed; a `suggestion` leads the list
 * until something is typed.
 */
export const useLanguagePicker = ({
  languages,
  onChange,
  keepOne = false,
  suggestion = null,
}: {
  languages: string[];
  onChange: (next: string[]) => void;
  keepOne?: boolean;
  suggestion?: string | null;
}) => {
  const { i18n } = useTranslation();
  const ui = i18n.language;
  const [query, setQuery] = useState("");
  const inputRef = useRef<HTMLInputElement>(null);

  const matches = useMemo(() => {
    const found = searchLanguages(query, ui);
    if (!suggestion || query) return found;
    return [
      ...found.filter((l) => l.code === suggestion),
      ...found.filter((l) => l.code !== suggestion),
    ];
  }, [query, ui, suggestion]);
  const available = matches.filter((l) => !languages.includes(l.code));
  const removable = !keepOne || languages.length > 1;

  const toggle = (code: string) => {
    const next = languages.includes(code)
      ? languages.filter((c) => c !== code)
      : [...languages, code];
    if (!next.length && keepOne) return;
    onChange(next);
    setQuery("");
    inputRef.current?.focus({ preventScroll: true });
  };

  const onKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) =>
    languageSearchKeys(e, {
      query,
      first: available[0]?.code,
      last: removable ? languages[languages.length - 1] : undefined,
      toggle,
      clear: () => setQuery(""),
    });

  return {
    languages,
    query,
    setQuery,
    inputRef,
    matches,
    available,
    removable,
    toggle,
    onKeyDown,
    nameOf: (code: string) => languageName(code, ui),
  };
};
