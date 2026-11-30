import {
  ArrowReloadHorizontalIcon,
  Clock01Icon,
  Copy01Icon,
  DashboardSpeed01Icon,
  Delete02Icon,
  FireIcon,
  PlayIcon,
  Search01Icon,
  StopIcon,
  TextFontIcon,
  Tick02Icon,
} from "@hugeicons/core-free-icons";
import { Icon, type IconSvgElement } from "../ui/Icon";
import { Hero } from "./Hero";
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
import { notify } from "@/stores/noticeStore";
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

// Each figure has its own pastel, as in the Menta design system.
const TONES = {
  c1: "bg-c1-bg text-c1",
  c2: "bg-c2-bg text-c2",
  c3: "bg-c3-bg text-c3",
  c4: "bg-c4-bg text-c4",
} as const;

const Stat: React.FC<{
  label: string;
  icon: IconSvgElement;
  tone: keyof typeof TONES;
  children: React.ReactNode;
}> = ({ label, icon, tone, children }) => (
  <div className="min-w-0 px-5 py-4">
    <span
      className={`grid size-8 place-items-center rounded-[10px] ${TONES[tone]}`}
    >
      <Icon icon={icon} size={16} strokeWidth={1.8} />
    </span>
    <div className="mt-2.5 truncate text-[12.5px] text-ink-2">{label}</div>
    <div className="mt-0.5 flex items-baseline gap-1 text-[22px] font-semibold tracking-tight tabular-nums">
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
  const [stats, setStats] = useState<DictationStats | null>(null);
  const [entries, setEntries] = useState<HistoryEntry[]>([]);
  const [hasMore, setHasMore] = useState(false);
  const [query, setQuery] = useState("");
  const [copied, setCopied] = useState<number | null>(null);
  const copiedTimer = useRef<ReturnType<typeof setTimeout>>();
  // One recording plays at a time.
  const [playing, setPlaying] = useState<number | null>(null);
  const player = useRef<HTMLAudioElement | null>(null);
  const [recovering, setRecovering] = useState<number | null>(null);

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

  // Transcribes a cancelled dictation; the entry comes back as an update.
  const recover = async (entry: HistoryEntry) => {
    setRecovering(entry.id);
    const result = await commands.recoverCancelledDictation(entry.id);
    setRecovering(null);
    if (result.status === "error") {
      notify({ title: t("home.history.recoverFailed"), detail: result.error });
    }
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

  const saved = stats ? minutesSaved(stats) : 0;
  const wpm =
    stats && stats.speaking_ms > 0
      ? Math.round(stats.words / (stats.speaking_ms / 60000))
      : 0;

  return (
    <div className="flex flex-col gap-8">
      <Hero />

      <CleanupSetup />

      <section className="grid grid-cols-4 rounded-[18px] bg-card shadow-soft">
        <Stat label={t("home.stats.words")} icon={TextFontIcon} tone="c1">
          {number.format(stats?.words ?? 0)}
          <Unit>{t("home.stats.wordsUnit")}</Unit>
        </Stat>
        <Stat label={t("home.stats.saved")} icon={Clock01Icon} tone="c2">
          {saved >= 60 && (
            <>
              {Math.floor(saved / 60)}
              <Unit>{t("home.stats.hours")}</Unit>
            </>
          )}
          {Math.round(saved % 60)}
          <Unit>{t("home.stats.minutes")}</Unit>
        </Stat>
        <Stat label={t("home.stats.streak")} icon={FireIcon} tone="c3">
          {stats?.streak_days ?? 0}
          <Unit>
            {t("home.stats.days", { count: stats?.streak_days ?? 0 })}
          </Unit>
        </Stat>
        <Stat
          label={t("home.stats.speed")}
          icon={DashboardSpeed01Icon}
          tone="c4"
        >
          {wpm}
          <Unit>{t("home.stats.wpm")}</Unit>
        </Stat>
      </section>

      <section className="flex flex-col gap-3">
        <div className="flex items-center justify-between">
          <h2 className="text-[16px] font-semibold">
            {t("home.history.title")}
          </h2>
          <label className="flex w-[240px] cursor-text items-center gap-2 rounded-full bg-field px-3.5 py-[7px] text-ink-3 transition-[background-color,box-shadow] duration-150 focus-within:bg-card focus-within:shadow-[0_0_0_1.5px_var(--color-primary)]">
            <Icon icon={Search01Icon} size={15} />
            <input
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              placeholder={t("home.history.search")}
              className="w-full select-text bg-transparent text-[13.5px] text-text outline-none placeholder:text-ink-3"
            />
          </label>
        </div>

        {days.length === 0 ? (
          <p className="rounded-[18px] bg-card px-6 py-10 text-center text-[14px] text-ink-2 shadow-soft">
            {query ? t("home.history.noMatches") : t("home.history.empty")}
          </p>
        ) : (
          days.map((day) => (
            <div key={day.key} className="flex flex-col gap-2">
              <div className="ps-1 text-[12.5px] capitalize text-ink-3">
                {day.label}
              </div>
              <ul className="overflow-hidden rounded-[18px] bg-card shadow-soft">
                {day.entries.map((entry) => (
                  <li
                    key={entry.id}
                    className="group flex items-start gap-4 border-b border-line px-4 py-3.5 transition-colors duration-150 last:border-b-0 hover:bg-[color-mix(in_srgb,var(--color-mint)_45%,transparent)]"
                  >
                    <span className="w-[52px] shrink-0 pt-[3px] text-[11.5px] tabular-nums text-ink-3">
                      {timeFormat.format(new Date(entry.timestamp * 1000))}
                    </span>
                    {entry.cancelled ? (
                      <button
                        type="button"
                        disabled={recovering === entry.id}
                        className="min-w-0 flex-1 text-start text-[14.5px] leading-[1.45] text-ink-2 transition-colors duration-150 hover:text-text disabled:hover:text-ink-2"
                        onClick={() => recover(entry)}
                      >
                        {t(
                          recovering === entry.id
                            ? "home.history.recovering"
                            : "home.history.cancelled",
                        )}
                      </button>
                    ) : (
                      <p className="min-w-0 flex-1 select-text whitespace-pre-wrap text-[14.5px] leading-[1.45]">
                        {textOf(entry)}
                      </p>
                    )}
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
                            <Icon icon={StopIcon} size={14} />
                          ) : (
                            <Icon icon={PlayIcon} size={14} />
                          )}
                        </button>
                      )}
                      {entry.file_name && !entry.cancelled && (
                        <button
                          type="button"
                          aria-label={t("home.history.retry")}
                          title={t("home.history.retry")}
                          className="grid size-7 place-items-center rounded-full text-ink-2 transition-[background-color,transform] duration-150 hover:bg-line hover:text-text active:scale-95"
                          onClick={() =>
                            commands.retryHistoryEntryTranscription(entry.id)
                          }
                        >
                          <Icon icon={ArrowReloadHorizontalIcon} size={15} />
                        </button>
                      )}
                      {!entry.cancelled && (
                        <button
                          type="button"
                          aria-label={t("home.history.copy")}
                          title={t("home.history.copy")}
                          className="grid size-7 place-items-center rounded-full text-ink-2 transition-[background-color,transform] duration-150 hover:bg-line hover:text-text active:scale-95"
                          onClick={() => copy(entry)}
                        >
                          {copied === entry.id ? (
                            <Icon icon={Tick02Icon} size={15} strokeWidth={2} />
                          ) : (
                            <Icon icon={Copy01Icon} size={15} />
                          )}
                        </button>
                      )}
                      <button
                        type="button"
                        aria-label={t("home.history.delete")}
                        title={t("home.history.delete")}
                        className="grid size-7 place-items-center rounded-full text-ink-2 transition-[background-color,transform] duration-150 hover:bg-line hover:text-error active:scale-95"
                        onClick={() => remove(entry)}
                      >
                        <Icon icon={Delete02Icon} size={15} />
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
            className="mx-auto mt-1 rounded-full bg-field px-4 py-2 text-[13px] font-medium transition-[background-color,transform] duration-150 hover:bg-line active:scale-[0.98]"
            onClick={() => loadPage(entries[entries.length - 1]?.id ?? null)}
          >
            {t("home.history.more")}
          </button>
        )}
      </section>
    </div>
  );
};
