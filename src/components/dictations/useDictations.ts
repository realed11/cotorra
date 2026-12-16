import { convertFileSrc } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, events } from "@/bindings";
import type { HistoryEntry } from "@/bindings";
import { notify } from "@/stores/noticeStore";

/** What a dictation reads as: the text that was pasted, else the cleaned one,
 *  else the transcript (`HistoryEntry::shown_text` in history.rs). */
export const textOf = (entry: HistoryEntry) =>
  entry.pasted_text?.trim() ||
  entry.post_processed_text?.trim() ||
  entry.transcription_text.trim();

/** The dictations kept on this Mac, newest first and kept current, with what
 *  can be done to one: copy it, play its recording, transcribe it again,
 *  recover it if it was cancelled, or delete it. */
export const useDictations = (pageSize: number) => {
  const { t } = useTranslation();
  const [entries, setEntries] = useState<HistoryEntry[]>([]);
  const [hasMore, setHasMore] = useState(false);
  const [copied, setCopied] = useState<number | null>(null);
  const copiedTimer = useRef<ReturnType<typeof setTimeout>>();
  // One recording plays at a time.
  const [playing, setPlaying] = useState<number | null>(null);
  const player = useRef<HTMLAudioElement | null>(null);
  const [recovering, setRecovering] = useState<number | null>(null);

  const loadPage = useCallback(
    async (cursor: number | null) => {
      const result = await commands.getHistoryEntries(cursor, pageSize);
      if (result.status !== "ok") return;
      setEntries((prev) => {
        if (cursor === null) return result.data.entries;
        const known = new Set(prev.map((entry) => entry.id));
        return [
          ...prev,
          ...result.data.entries.filter((entry) => !known.has(entry.id)),
        ];
      });
      setHasMore(result.data.has_more);
    },
    [pageSize],
  );

  useEffect(() => {
    void loadPage(null);
    const unlisten = events.historyUpdatePayload.listen(({ payload }) => {
      if (payload.action === "added") {
        setEntries((prev) => [
          payload.entry,
          ...prev.filter((entry) => entry.id !== payload.entry.id),
        ]);
      } else if (payload.action === "updated") {
        setEntries((prev) =>
          prev.map((entry) =>
            entry.id === payload.entry.id ? payload.entry : entry,
          ),
        );
      } else if (payload.action === "deleted") {
        setEntries((prev) => prev.filter((entry) => entry.id !== payload.id));
      } else if (payload.action === "cleared") {
        setEntries([]);
        setHasMore(false);
      }
    });
    return () => {
      clearTimeout(copiedTimer.current);
      player.current?.pause();
      void unlisten.then((stop) => stop());
    };
  }, [loadPage]);

  const stop = () => {
    player.current?.pause();
    player.current = null;
    setPlaying(null);
  };

  const copy = async (entry: HistoryEntry) => {
    const result = await commands
      .copyHistoryEntry(entry.id)
      .catch((error) => ({ status: "error" as const, error: String(error) }));
    if (result.status !== "ok") {
      notify({ title: t("home.history.copyFailed"), detail: result.error });
      return;
    }
    setCopied(entry.id);
    clearTimeout(copiedTimer.current);
    copiedTimer.current = setTimeout(() => setCopied(null), 1400);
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

  const retry = (entry: HistoryEntry) =>
    commands.retryHistoryEntryTranscription(entry.id);

  const remove = async (entry: HistoryEntry) => {
    if (playing === entry.id) stop();
    setEntries((prev) => prev.filter((known) => known.id !== entry.id));
    await commands.deleteHistoryEntry(entry.id);
  };

  return {
    entries,
    hasMore,
    loadMore: () => loadPage(entries[entries.length - 1]?.id ?? null),
    copied,
    playing,
    recovering,
    copy,
    play,
    recover,
    retry,
    remove,
  };
};

export type Dictations = ReturnType<typeof useDictations>;
