import type { TFunction } from "i18next";
import { Mic01Icon } from "@hugeicons/core-free-icons";
import type { IconSvgElement } from "@/components/ui/Icon";
import type { Notice, NoticeCode } from "@/bindings";

interface NoticeDisplay {
  // Can name the notice's detail as {{detail}}.
  title: string;
  // Without one, the Live overlay shows the notice's detail instead.
  explanation?: (t: TFunction) => string;
  // The indicator's card shows the level's icon unless one is given here.
  icon?: IconSvgElement;
}

// See "Error notices" in AGENTS.md for how to add a code.
const NOTICE_DISPLAY: Record<NoticeCode, NoticeDisplay> = {
  TranscriptionFailed: {
    title: "errors.transcriptionFailedTitle",
  },
  PasteFailed: {
    title: "errors.pasteFailedTitle",
    explanation: (t) => t("errors.pasteFailed"),
  },
  NoMicrophone: {
    title: "errors.noInputDeviceTitle",
    explanation: (t) => t("errors.noInputDevice"),
  },
  MicrophoneSilent: {
    title: "errors.microphoneSilentTitle",
    explanation: (t) => t("errors.microphoneSilent"),
  },
  MicPermissionDenied: {
    title: "errors.micPermissionDeniedTitle",
    explanation: (t) => t("errors.micPermissionDenied"),
  },
  RecordingFailed: {
    title: "errors.recordingFailedTitle",
  },
  ModelLoadFailed: {
    title: "errors.modelLoadFailedTitle",
    explanation: (t) => t("errors.modelLoadFailed"),
  },
  NoModelSelected: {
    title: "errors.noModelSelectedTitle",
    explanation: (t) => t("errors.noModelSelected"),
  },
  PostProcessFailed: {
    title: "errors.postProcessFailedTitle",
    explanation: (t) => t("errors.postProcessFailed"),
  },
  FileTranscriptionFailed: {
    title: "errors.fileTranscriptionFailedTitle",
  },
  FilePostProcessFailed: {
    title: "errors.filePostProcessFailedTitle",
    explanation: (t) => t("errors.filePostProcessFailed"),
  },
  CleanupFailed: {
    title: "errors.cleanupFailedTitle",
    explanation: (t) => t("errors.cleanupFailed"),
  },
  NoTextField: {
    title: "errors.noTextFieldTitle",
    explanation: (t) => t("errors.noTextField"),
  },
  // Informational: shown on the indicator only. These two carry an Undo,
  // which takes the place of the explanation.
  WordLearned: {
    title: "errors.wordLearnedTitle",
  },
  DictationCancelled: {
    title: "errors.dictationCancelledTitle",
  },
  // Its button installs the version instead of undoing anything.
  UpdateAvailable: {
    title: "errors.updateAvailableTitle",
  },
  // What a button of the indicator did.
  LastDictationCopied: {
    title: "errors.lastDictationCopiedTitle",
  },
  NoDictationToCopy: {
    title: "errors.noDictationToCopyTitle",
  },
  // Its button brings the indicator back.
  IndicatorHidden: {
    title: "errors.indicatorHiddenTitle",
  },
  MicrophoneChanged: {
    title: "errors.microphoneChangedTitle",
    explanation: (t) => t("errors.microphoneChanged"),
    icon: Mic01Icon,
  },
};

export const noticeDisplay = (code: NoticeCode) => NOTICE_DISPLAY[code];

/** A notice's title, with its detail where the title names it. */
export const noticeTitle = (t: TFunction, notice: Notice) =>
  t(NOTICE_DISPLAY[notice.code].title, { detail: notice.detail ?? "" });
