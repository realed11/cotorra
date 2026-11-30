import { ArrowRight01Icon } from "@hugeicons/core-free-icons";
import React, { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands } from "@/bindings";
import type { DictationStats } from "@/bindings";
import { DictationRow } from "../dictations/DictationRow";
import { useDictations } from "../dictations/useDictations";
import { Icon } from "../ui/Icon";
import { CleanupSetup } from "./CleanupSetup";
import { Hero } from "./Hero";

// The latest dictations the summary lists; the rest are a click away.
const RECENT = 8;

// How fast people type, in words a minute, for the "time saved" figure.
const TYPING_WPM = 45;

/** Minutes of typing the dictated words would have taken, less the time spent
 *  speaking them. */
const minutesSaved = (stats: DictationStats) =>
  Math.max(0, stats.words / TYPING_WPM - stats.speaking_ms / 60000);

const Figure: React.FC<{ label: string; children: React.ReactNode }> = ({
  label,
  children,
}) => (
  <div className="min-w-0 px-7 first:ps-0 last:pe-0">
    <div className="truncate text-[13.5px] text-ink-2">{label}</div>
    <div className="mt-1.5 flex items-baseline gap-1.5 text-[26px] font-semibold leading-tight tracking-tight tabular-nums">
      {children}
    </div>
  </div>
);

const Unit: React.FC<{ children: React.ReactNode }> = ({ children }) => (
  <span className="text-[13.5px] font-normal tracking-normal text-ink-2">
    {children}
  </span>
);

/** The summary: how to dictate, three figures and the latest dictations,
 *  straight on the page. */
export const Home: React.FC<{ onShowAll: () => void }> = ({ onShowAll }) => {
  const { t, i18n } = useTranslation();
  const dictations = useDictations(RECENT);
  const [stats, setStats] = useState<DictationStats | null>(null);

  const loadStats = useCallback(async () => {
    const result = await commands.getDictationStats();
    if (result.status === "ok") setStats(result.data);
  }, []);

  // The figures follow the list: a new dictation at its top changes them.
  const newest = dictations.entries[0]?.id;
  useEffect(() => {
    void loadStats();
  }, [loadStats, newest]);

  const number = useMemo(
    () => new Intl.NumberFormat(i18n.language),
    [i18n.language],
  );
  const formats = useMemo(
    () => ({
      time: new Intl.DateTimeFormat(i18n.language, {
        hour: "2-digit",
        minute: "2-digit",
      }),
      date: new Intl.DateTimeFormat(i18n.language, {
        day: "numeric",
        month: "short",
      }),
    }),
    [i18n.language],
  );
  const today = new Date().toDateString();
  const when = (timestamp: number) => {
    const date = new Date(timestamp * 1000);
    return (date.toDateString() === today ? formats.time : formats.date).format(
      date,
    );
  };

  const saved = stats ? minutesSaved(stats) : 0;
  const wpm =
    stats && stats.speaking_ms > 0
      ? Math.round(stats.words / (stats.speaking_ms / 60000))
      : 0;
  const recent = dictations.entries.slice(0, RECENT);

  return (
    <>
      <header className="mb-9 flex min-h-[44px] items-center">
        <Hero />
      </header>
      <div className="flex flex-col gap-10">
        <CleanupSetup />

        <section className="grid grid-cols-3 divide-x divide-line">
          <Figure label={t("home.stats.words")}>
            {number.format(stats?.words ?? 0)}
            <Unit>{t("home.stats.wordsUnit")}</Unit>
          </Figure>
          <Figure label={t("home.stats.saved")}>
            {saved >= 60 && (
              <>
                {Math.floor(saved / 60)}
                <Unit>{t("home.stats.hours")}</Unit>
              </>
            )}
            {Math.round(saved % 60)}
            <Unit>{t("home.stats.minutes")}</Unit>
          </Figure>
          <Figure label={t("home.stats.speed")}>
            {wpm}
            <Unit>{t("home.stats.wpm")}</Unit>
          </Figure>
        </section>

        <section>
          <div className="flex h-9 items-center justify-between">
            <h2 className="text-[16px] font-semibold">
              {t("home.history.title")}
            </h2>
            {recent.length > 0 && (
              <button
                type="button"
                className="-me-2 flex items-center gap-0.5 rounded-full px-2 py-1 text-[12.5px] font-medium text-ink-3 transition-[background-color,color] duration-150 hover:bg-line hover:text-text"
                onClick={onShowAll}
              >
                {t("home.history.all")}
                <Icon icon={ArrowRight01Icon} size={13} />
              </button>
            )}
          </div>
          {recent.length === 0 ? (
            <p className="border-t border-line py-12 text-center text-[13.5px] text-ink-3">
              {t("home.history.empty")}
            </p>
          ) : (
            <ul className="border-t border-line">
              {recent.map((entry) => (
                <DictationRow
                  key={entry.id}
                  entry={entry}
                  when={when(entry.timestamp)}
                  dictations={dictations}
                  clamp
                />
              ))}
            </ul>
          )}
        </section>
      </div>
    </>
  );
};
