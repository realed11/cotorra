import {
  ArrowClockwiseIcon,
  CheckIcon,
  CopyIcon,
  MagnifyingGlassIcon,
  PlayIcon,
  StopIcon,
  TrashIcon,
} from "@phosphor-icons/react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import React, {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import { commands, events } from "@/bindings";
import type { DictationStats, HistoryEntry } from "@/bindings";
import { useSettings } from "../../hooks/useSettings";
import { bindingKeys } from "../../lib/utils/keyboard";
import { CleanupSetup } from "./CleanupSetup";

const PAGE_SIZE = 60;

// How fast people type, in words a minute, for the "time saved" figure.
const TYPING_WPM = 45;

const textOf = (entry: HistoryEntry) =>
  entry.post_processed_text?.trim() || entry.transcription_text.trim();

/** Minutes of typing the dictated words would have taken, less the time spent
 *  speaking them. */
const minutesSaved = (stats: DictationStats) =>
  Math.max(0, stats.words / TYPING_WPM - stats.speaking_ms / 60000);

const Stat: React.FC<{ label: string; children: React.ReactNode }> = ({
  label,
  children,
}) => (
  <div className="min-w-0">
    <div className="text-[13px] text-ink-2">{label}</div>
    <div className="mt-1 flex items-baseline gap-1 text-[23px] font-semibold tracking-tight tabular-nums">
      {children}
    </div>
  </div>
);

const Unit: React.FC<{ children: React.ReactNode }> = ({ children }) => (
  <span className="text-[13px] font-normal tracking-normal text-ink-2">
    {children}
  </span>
);

export const Home: React.FC = () => {
  const { t, i18n } = useTranslation();
  const { getSetting } = useSettings();
  const [stats, setStats] = useState<DictationStats | null>(null);
  const [entries, setEntries] = useState<HistoryEntry[]>([]);
  const [hasMore, setHasMore] = useState(false);
  const [query, setQuery] = useState("");
  const [copied, setCopied] = useState<number | null>(null);
  const copiedTimer = useRef<ReturnType<typeof setTimeout>>();
  // One recording plays at a time.
  const [playing, setPlaying] = useState<number | null>(null);
  const player = useRef<HTMLAudioElement | null>(null);

  const loadStats = useCallback(async () => {
    const result = await commands.getDictationStats();
    if (result.status === "ok") setStats(result.data);
  }, []);

  const loadPage = useCallback(async (cursor: number | null) => {
    const result = await commands.getHistoryEntries(cursor, PAGE_SIZE);
    if (result.status !== "ok") return;
    setEntries((prev) => {
      if (cursor === null) return result.data.entries;
      const known = new Set(prev.map((entry) => entry.id));
      return [...prev, ...result.data.entries.filter((e) => !known.has(e.id))];
    });
    setHasMore(result.data.has_more);
  }, []);

  useEffect(() => {
    void loadStats();
    void loadPage(null);
    const unlisten = events.historyUpdatePayload.listen(({ payload }) => {
      if (payload.action === "added") {
        setEntries((prev) => [
          payload.entry,
          ...prev.filter((entry) => entry.id !== payload.entry.id),
        ]);
        void loadStats();
      } else if (payload.action === "updated") {
        setEntries((prev) =>
          prev.map((entry) =>
            entry.id === payload.entry.id ? payload.entry : entry,
          ),
        );
      } else if (payload.action === "deleted") {
        setEntries((prev) => prev.filter((entry) => entry.id !== payload.id));
      }
    });
    return () => {
      clearTimeout(copiedTimer.current);
      player.current?.pause();
      void unlisten.then((stop) => stop());
    };
  }, [loadPage, loadStats]);

  const copy = async (entry: HistoryEntry) => {
    await writeText(textOf(entry));
    setCopied(entry.id);
    clearTimeout(copiedTimer.current);
    copiedTimer.current = setTimeout(() => setCopied(null), 1400);
  };

  const stop = () => {
    player.current?.pause();
    player.current = null;
    setPlaying(null);
  };

  const play = async (entry: HistoryEntry) => {
    if (playing === entry.id) return stop();
    stop();
    const result = await commands.getAudioFilePath(entry.file_name);
    if (result.status !== "ok") return;
    const audio = new Audio(convertFileSrc(result.data, "asset"));
    audio.onended = stop;
    audio.onerror = stop;
    player.current = audio;
    setPlaying(entry.id);
    void audio.play().catch(stop);
  };

  const remove = async (entry: HistoryEntry) => {
    if (playing === entry.id) stop();
    setEntries((prev) => prev.filter((e) => e.id !== entry.id));
    await commands.deleteHistoryEntry(entry.id);
  };

  // Group what is loaded by calendar day, newest first.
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
      if (!text || (needle && !text.toLowerCase().includes(needle))) continue;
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
                : dayFormat.format(date),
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
  const number = useMemo(
    () => new Intl.NumberFormat(i18n.language),
    [i18n.language],
  );

  const keys = bindingKeys(getSetting("bindings")?.transcribe?.current_binding);
  const saved = stats ? minutesSaved(stats) : 0;
  const wpm =
    stats && stats.speaking_ms > 0
      ? Math.round(stats.words / (stats.speaking_ms / 60000))
      : 0;

  return (
    <div className="flex flex-col gap-8">
      <h1 className="flex flex-wrap items-center gap-2.5 text-[24px] font-semibold tracking-tight">
        {t("home.hero.before")}
        <span className="flex gap-1">
          {keys.map((key) => (
            <kbd
              key={key}
              className="rounded-[8px] bg-logo-primary/15 px-2.5 py-1 font-sans text-[20px] font-semibold text-logo-stroke"
            >
              {key.charAt(0).toUpperCase() + key.slice(1)}
            </kbd>
          ))}
        </span>
        {t("home.hero.after")}
      </h1>

      <CleanupSetup />

      <section className="grid grid-cols-4 gap-6 rounded-[16px] border border-line px-7 py-5">
        <Stat label={t("home.stats.words")}>
          {number.format(stats?.words ?? 0)}
          <Unit>{t("home.stats.wordsUnit")}</Unit>
        </Stat>
        <Stat label={t("home.stats.saved")}>
          {saved >= 60 && (
            <>
              {Math.floor(saved / 60)}
              <Unit>{t("home.stats.hours")}</Unit>
            </>
          )}
          {Math.round(saved % 60)}
          <Unit>{t("home.stats.minutes")}</Unit>
        </Stat>
        <Stat label={t("home.stats.streak")}>
          {stats?.streak_days ?? 0}
          <Unit>
            {t("home.stats.days", { count: stats?.streak_days ?? 0 })}
          </Unit>
        </Stat>
        <Stat label={t("home.stats.speed")}>
          {wpm}
          <Unit>{t("home.stats.wpm")}</Unit>
        </Stat>
      </section>

      <section className="flex flex-col gap-3">
        <div className="flex items-center justify-between">
          <h2 className="text-[16px] font-semibold">
            {t("home.history.title")}
          </h2>
          <label className="flex w-[230px] cursor-text items-center gap-2 rounded-full bg-wash px-3.5 py-[7px] text-ink-2 transition-colors duration-150 focus-within:bg-line">
            <MagnifyingGlassIcon size={15} />
            <input
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              placeholder={t("home.history.search")}
              className="w-full select-text bg-transparent text-[13.5px] text-text outline-none placeholder:text-ink-2"
            />
          </label>
        </div>

        {days.length === 0 ? (
          <p className="rounded-[16px] border border-line px-6 py-10 text-center text-[14px] text-ink-2">
            {query ? t("home.history.noMatches") : t("home.history.empty")}
          </p>
        ) : (
          days.map((day) => (
            <div key={day.key} className="flex flex-col gap-2">
              <div className="ps-1 text-[12.5px] capitalize text-ink-3">
                {day.label}
              </div>
              <ul className="overflow-hidden rounded-[16px] border border-line">
                {day.entries.map((entry) => (
                  <li
                    key={entry.id}
                    className="group flex items-start gap-4 border-b border-line px-4 py-3.5 transition-colors duration-150 last:border-b-0 hover:bg-wash"
                  >
                    <span className="w-[52px] shrink-0 pt-[3px] text-[11.5px] tabular-nums text-ink-3">
                      {timeFormat.format(new Date(entry.timestamp * 1000))}
                    </span>
                    <p className="min-w-0 flex-1 select-text whitespace-pre-wrap text-[14.5px] leading-[1.45]">
                      {textOf(entry)}
                    </p>
                    <span
                      className={`flex shrink-0 gap-1 transition-opacity duration-150 group-hover:opacity-100 ${playing === entry.id ? "opacity-100" : "opacity-0"}`}
                    >
                      {entry.file_name && (
                        <button
                          type="button"
                          aria-label={t(
                            playing === entry.id
                              ? "home.history.stop"
                              : "home.history.play",
                          )}
                          title={t(
                            playing === entry.id
                              ? "home.history.stop"
                              : "home.history.play",
                          )}
                          className="grid size-7 place-items-center rounded-full text-ink-2 transition-[background-color,transform] duration-150 hover:bg-line hover:text-text active:scale-95"
                          onClick={() => play(entry)}
                        >
                          {playing === entry.id ? (
                            <StopIcon size={13} weight="fill" />
                          ) : (
                            <PlayIcon size={13} weight="fill" />
                          )}
                        </button>
                      )}
                      {entry.file_name && (
                        <button
                          type="button"
                          aria-label={t("home.history.retry")}
                          title={t("home.history.retry")}
                          className="grid size-7 place-items-center rounded-full text-ink-2 transition-[background-color,transform] duration-150 hover:bg-line hover:text-text active:scale-95"
                          onClick={() =>
                            commands.retryHistoryEntryTranscription(entry.id)
                          }
                        >
                          <ArrowClockwiseIcon size={14} />
                        </button>
                      )}
                      <button
                        type="button"
                        aria-label={t("home.history.copy")}
                        title={t("home.history.copy")}
                        className="grid size-7 place-items-center rounded-full text-ink-2 transition-[background-color,transform] duration-150 hover:bg-line hover:text-text active:scale-95"
                        onClick={() => copy(entry)}
                      >
                        {copied === entry.id ? (
                          <CheckIcon size={14} weight="bold" />
                        ) : (
                          <CopyIcon size={14} />
                        )}
                      </button>
                      <button
                        type="button"
                        aria-label={t("home.history.delete")}
                        title={t("home.history.delete")}
                        className="grid size-7 place-items-center rounded-full text-ink-2 transition-[background-color,transform] duration-150 hover:bg-line hover:text-error active:scale-95"
                        onClick={() => remove(entry)}
                      >
                        <TrashIcon size={14} />
                      </button>
                    </span>
                  </li>
                ))}
              </ul>
            </div>
          ))
        )}

        {hasMore && !query && (
          <button
            type="button"
            className="mx-auto mt-1 rounded-full bg-wash px-4 py-2 text-[13px] font-medium transition-[background-color,transform] duration-150 hover:bg-line active:scale-[0.98]"
            onClick={() => loadPage(entries[entries.length - 1]?.id ?? null)}
          >
            {t("home.history.more")}
          </button>
        )}
      </section>
    </div>
  );
};
