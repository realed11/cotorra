import { Search01Icon } from "@hugeicons/core-free-icons";
import React, { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { HistoryEntry } from "@/bindings";
import { PageHeader } from "../shell/Page";
import { Icon } from "../ui/Icon";
import { DictationRow } from "./DictationRow";
import { textOf, useDictations } from "./useDictations";

const PAGE_SIZE = 60;

/** Everything dictated, by day, with a search over what is loaded. */
export const Dictations: React.FC = () => {
  const { t, i18n } = useTranslation();
  const dictations = useDictations(PAGE_SIZE);
  const { entries, hasMore } = dictations;
  const [query, setQuery] = useState("");

  const days = useMemo(() => {
    const needle = query.trim().toLowerCase();
    const dayFormat = new Intl.DateTimeFormat(i18n.language, {
      weekday: "long",
      day: "numeric",
      month: "long",
    });
    const today = new Date().toDateString();
    const yesterday = new Date(Date.now() - 86400000).toDateString();
    const groups: { key: string; label: string; entries: HistoryEntry[] }[] =
      [];
    for (const entry of entries) {
      const text = textOf(entry);
      // A cancelled dictation has no text yet, only its recording.
      if (
        entry.cancelled ? needle : !text || !text.toLowerCase().includes(needle)
      )
        continue;
      const date = new Date(entry.timestamp * 1000);
      const key = date.toDateString();
      const last = groups[groups.length - 1];
      if (last?.key === key) {
        last.entries.push(entry);
      } else {
        groups.push({
          key,
          label:
            key === today
              ? t("home.history.today")
              : key === yesterday
                ? t("home.history.yesterday")
                : // "Sábado, 28 de noviembre": the format starts in lower case.
                  dayFormat.format(date).replace(/^./, (c) => c.toUpperCase()),
          entries: [entry],
        });
      }
    }
    return groups;
  }, [entries, query, i18n.language, t]);

  const timeFormat = useMemo(
    () =>
      new Intl.DateTimeFormat(i18n.language, {
        hour: "2-digit",
        minute: "2-digit",
      }),
    [i18n.language],
  );

  return (
    <>
      <PageHeader
        title={t("dictations.title")}
        subtitle={t("dictations.subtitle")}
      >
        <label className="mt-1 flex w-[240px] shrink-0 cursor-text items-center gap-2 rounded-full bg-field px-3.5 py-[7px] text-ink-3 transition-[background-color,box-shadow] duration-150 focus-within:bg-card focus-within:shadow-[0_0_0_1.5px_var(--color-primary)]">
          <Icon icon={Search01Icon} size={15} />
          <input
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder={t("home.history.search")}
            className="w-full select-text bg-transparent text-[13.5px] text-text outline-none placeholder:text-ink-3"
          />
        </label>
      </PageHeader>
      <div className="flex flex-col gap-6">
        {days.length === 0 ? (
          <p className="py-12 text-center text-[13.5px] text-ink-3">
            {query ? t("home.history.noMatches") : t("home.history.empty")}
          </p>
        ) : (
          days.map((day) => (
            <section key={day.key}>
              <h2 className="flex h-8 items-center text-[12.5px] font-medium text-ink-3">
                {day.label}
              </h2>
              <ul className="border-t border-line">
                {day.entries.map((entry) => (
                  <DictationRow
                    key={entry.id}
                    entry={entry}
                    when={timeFormat.format(new Date(entry.timestamp * 1000))}
                    dictations={dictations}
                  />
                ))}
              </ul>
            </section>
          ))
        )}

        {hasMore && !query && (
          <button
            type="button"
            className="mx-auto rounded-full bg-field px-4 py-2 text-[13px] font-medium transition-[background-color,transform] duration-150 hover:bg-line active:scale-[0.98]"
            onClick={dictations.loadMore}
          >
            {t("home.history.more")}
          </button>
        )}
      </div>
    </>
  );
};
