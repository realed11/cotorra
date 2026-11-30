import {
  ArrowReloadHorizontalIcon,
  Cancel01Icon,
  Copy01Icon,
  Delete02Icon,
  PlayIcon,
  StopIcon,
  Tick02Icon,
} from "@hugeicons/core-free-icons";
import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type HistoryEntry } from "@/bindings";
import { useTranscriptionJobsStore } from "@/stores/transcriptionJobsStore";
import { Icon, type IconSvgElement } from "../ui/Icon";
import { textOf, type Dictations } from "./useDictations";

const Action: React.FC<{
  label: string;
  icon: IconSvgElement;
  danger?: boolean;
  strokeWidth?: number;
  onClick: () => void;
}> = ({ label, icon, danger, strokeWidth, onClick }) => (
  <button
    type="button"
    aria-label={label}
    title={label}
    className={`grid size-7 place-items-center rounded-full text-ink-2 transition-[background-color,color,transform] duration-150 hover:bg-line active:scale-95 ${danger ? "hover:text-error" : "hover:text-text"}`}
    onClick={onClick}
  >
    <Icon icon={icon} size={15} strokeWidth={strokeWidth} />
  </button>
);

/** One dictation: when, what was said, and on hover what can be done with
 *  it. `clamp` keeps a long one to two lines, for the summary. A transcribed
 *  file also names the file, and while it is transcribed (again) the row
 *  says how far it got and offers to stop. */
export const DictationRow: React.FC<{
  entry: HistoryEntry;
  when: string;
  dictations: Dictations;
  clamp?: boolean;
}> = ({ entry, when, dictations, clamp }) => {
  const { t } = useTranslation();
  const { playing, copied, recovering } = dictations;
  const isPlaying = playing === entry.id;
  const job = useTranscriptionJobsStore((state) => state.jobs[entry.id]);
  // Pressed stop: a running job ends after its current chunk.
  const [stopping, setStopping] = useState(false);
  useEffect(() => {
    if (!job) setStopping(false);
  }, [job]);
  const text = textOf(entry);

  let progress = "";
  if (job?.state === "queued") {
    progress = t("settings.history.waiting");
  } else if (job?.state === "running") {
    progress =
      job.percent > 0
        ? t("settings.history.transcribingPercent", { percent: job.percent })
        : t("settings.history.transcribing");
  }

  return (
    <li className="group flex items-start gap-4 border-b border-line px-2 py-3.5 transition-colors duration-150 hover:bg-[color-mix(in_srgb,var(--color-mint)_40%,transparent)]">
      <span className="min-w-[50px] shrink-0 whitespace-nowrap pt-[3px] text-[12px] tabular-nums text-ink-3">
        {when}
      </span>
      {entry.cancelled ? (
        <button
          type="button"
          disabled={recovering === entry.id}
          className="min-w-0 flex-1 text-start text-[14.5px] leading-[1.5] text-ink-2 transition-colors duration-150 hover:text-text disabled:hover:text-ink-2"
          onClick={() => dictations.recover(entry)}
        >
          {t(
            recovering === entry.id
              ? "home.history.recovering"
              : "home.history.cancelled",
          )}
        </button>
      ) : (
        <div className="min-w-0 flex-1">
          {entry.source_name && (
            <p
              className="truncate pb-0.5 text-[12px] text-ink-3"
              title={entry.source_name}
            >
              {entry.source_name}
            </p>
          )}
          {job || !text ? (
            <p className="text-[14.5px] leading-[1.5] text-ink-3">
              {progress || t("settings.history.notTranscribed")}
            </p>
          ) : (
            <p
              className={`select-text whitespace-pre-wrap text-[14.5px] leading-[1.5] ${clamp ? "line-clamp-2" : ""}`}
            >
              {text}
            </p>
          )}
        </div>
      )}
      <span
        className={`-my-0.5 flex shrink-0 gap-0.5 transition-opacity duration-150 group-hover:opacity-100 ${isPlaying || job ? "opacity-100" : "opacity-0"}`}
      >
        {entry.file_name && (
          <Action
            label={t(isPlaying ? "home.history.stop" : "home.history.play")}
            icon={isPlaying ? StopIcon : PlayIcon}
            onClick={() => dictations.play(entry)}
          />
        )}
        {!entry.cancelled && text && !job && (
          <Action
            label={t("home.history.copy")}
            icon={copied === entry.id ? Tick02Icon : Copy01Icon}
            strokeWidth={copied === entry.id ? 2 : undefined}
            onClick={() => dictations.copy(entry)}
          />
        )}
        {job
          ? !stopping && (
              <Action
                label={t("settings.history.cancelTranscription")}
                icon={Cancel01Icon}
                onClick={() => {
                  setStopping(true);
                  void commands.cancelHistoryEntryTranscription(entry.id);
                }}
              />
            )
          : entry.file_name &&
            !entry.cancelled && (
              <Action
                label={t("home.history.retry")}
                icon={ArrowReloadHorizontalIcon}
                onClick={() => dictations.retry(entry)}
              />
            )}
        <Action
          label={t("home.history.delete")}
          icon={Delete02Icon}
          danger
          onClick={() => dictations.remove(entry)}
        />
      </span>
    </li>
  );
};
