import React, { useState, useRef, useEffect, useMemo } from "react";
import { useTranslation } from "react-i18next";
import { listen } from "@tauri-apps/api/event";
import { ArrowDown01Icon } from "@hugeicons/core-free-icons";
import { SettingContainer } from "../ui/SettingContainer";
import { Icon } from "../ui/Icon";
import { ResetButton } from "../ui/ResetButton";
import { InfoTooltip } from "../ui/InfoTooltip";
import { Tooltip } from "../ui/Tooltip";
import { LanguageDetectorDownload } from "./LanguageDetectorDownload";
import { useSettings } from "../../hooks/useSettings";
import { isComposingKeyEvent } from "../../lib/utils/keyboard";
import { useLanguageDetector } from "../../hooks/useLanguageDetector";
import { languageIdentity } from "@handy-computer/models";
import {
  commands,
  type AutoUnavailableReason,
  type LanguageStatus,
} from "@/bindings";
import {
  LANGUAGES,
  languageList,
  languageName,
  languagesOf,
  searchLanguages,
} from "../../lib/constants/languages";

interface LanguageSelectorProps {
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
  /** The model whose language status is shown. */
  modelId: string;
  supportedLanguages?: string[];
}

export const LanguageSelector: React.FC<LanguageSelectorProps> = ({
  descriptionMode = "tooltip",
  grouped = false,
  modelId,
  supportedLanguages,
}) => {
  const { t, i18n } = useTranslation();
  const { getSetting, updateSetting, resetSetting, isUpdating } = useSettings();
  const [isOpen, setIsOpen] = useState(false);
  const [searchQuery, setSearchQuery] = useState("");
  const dropdownRef = useRef<HTMLDivElement>(null);
  const searchInputRef = useRef<HTMLInputElement>(null);

  // The persisted *intent* (auto | code). What's shown is what transcription
  // will actually use, which the backend resolves from the same policy.
  const intent = getSetting("selected_language") || "auto";
  const spoken = getSetting("spoken_languages");
  const detectionMode = getSetting("language_detection");
  const spokenKey = spoken?.join(",");
  const [status, setStatus] = useState<LanguageStatus | null>(null);
  const detector = useLanguageDetector();

  useEffect(() => {
    let cancelled = false;
    const refresh = () =>
      commands.getLanguageStatus(modelId).then((next) => {
        if (!cancelled) setStatus(next);
      });
    refresh();
    // The language detector arriving changes what Auto does.
    const unlisten = listen("model-download-complete", refresh);
    return () => {
      cancelled = true;
      unlisten.then((stop) => stop());
    };
  }, [modelId, intent, spokenKey, detectionMode]);

  const selectedLanguage =
    status === null
      ? languageIdentity(intent)
      : status.kind === "auto"
        ? "auto"
        : status.kind === "detector_missing"
          ? languageIdentity(status.fallback)
          : languageIdentity(status.language);

  useEffect(() => {
    const handleClickOutside = (event: MouseEvent) => {
      if (
        dropdownRef.current &&
        !dropdownRef.current.contains(event.target as Node)
      ) {
        setIsOpen(false);
        setSearchQuery("");
      }
    };

    document.addEventListener("mousedown", handleClickOutside);
    return () => {
      document.removeEventListener("mousedown", handleClickOutside);
    };
  }, []);

  useEffect(() => {
    if (isOpen && searchInputRef.current) {
      searchInputRef.current.focus();
    }
  }, [isOpen]);

  // The languages they speak lead, in the order they added them.
  const availableLanguages = useMemo(() => {
    const all = supportedLanguages?.length
      ? languagesOf(supportedLanguages)
      : LANGUAGES;
    const rank = (code: string) => {
      const i = spoken?.indexOf(code) ?? -1;
      return i < 0 ? Infinity : i;
    };
    return [...all].sort((a, b) => {
      const ra = rank(a.code);
      const rb = rank(b.code);
      return ra === rb ? 0 : ra < rb ? -1 : 1;
    });
  }, [supportedLanguages, spoken]);

  const ui = i18n.language;
  const autoLabel = t("settings.general.language.auto");
  const autoUnavailableNote = (reason: AutoUnavailableReason): string => {
    switch (reason.kind) {
      case "one_language":
        return t("settings.general.language.autoUnavailable.oneLanguage");
      case "undetectable":
        return t("settings.general.language.autoUnavailable.undetectable", {
          languages: languageList(reason.languages.map(languageIdentity), ui),
        });
      case "no_match":
        return t("settings.general.language.autoUnavailable.noMatch");
    }
  };
  // Auto is always listed; when it can't work here it stays visible, muted,
  // with the reason in a tooltip, so it's clear why it isn't in use. Without
  // the detector it's offered as a download instead.
  const autoNote =
    status?.kind === "auto_unavailable"
      ? autoUnavailableNote(status.reason)
      : status?.kind === "detector_missing"
        ? t("settings.general.language.detectorMissing")
        : undefined;
  const filteredLanguages = useMemo(() => {
    const showAuto = autoLabel
      .toLowerCase()
      .includes(searchQuery.trim().toLowerCase());
    return [
      ...(showAuto
        ? [
            {
              value: "auto",
              label: autoLabel,
              disabled: autoNote !== undefined,
              note: autoNote,
            },
          ]
        : []),
      ...searchLanguages(searchQuery, ui, availableLanguages).map((l) => ({
        value: l.code,
        label: languageName(l.code, ui),
        disabled: false,
        note: undefined,
      })),
    ];
  }, [searchQuery, ui, autoLabel, autoNote, availableLanguages]);

  const selectedLanguageName =
    selectedLanguage === "auto"
      ? autoLabel
      : languageName(selectedLanguage, ui);

  const handleLanguageSelect = async (languageCode: string) => {
    await updateSetting("selected_language", languageCode);
    setIsOpen(false);
    setSearchQuery("");
  };

  const handleReset = async () => {
    await resetSetting("selected_language");
  };

  const handleToggle = () => {
    if (isUpdating("selected_language")) return;
    setIsOpen(!isOpen);
  };

  const handleSearchChange = (event: React.ChangeEvent<HTMLInputElement>) => {
    setSearchQuery(event.target.value);
  };

  const handleKeyDown = (event: React.KeyboardEvent<HTMLInputElement>) => {
    if (isComposingKeyEvent(event.nativeEvent)) return;
    const first = filteredLanguages.find((language) => !language.disabled);
    if (event.key === "Enter" && first) {
      // Select first selectable filtered language on Enter
      handleLanguageSelect(first.value);
    } else if (event.key === "Escape") {
      setIsOpen(false);
      setSearchQuery("");
    }
  };

  return (
    <SettingContainer
      title={t("settings.general.language.title")}
      description={t("settings.general.language.description")}
      descriptionMode={descriptionMode}
      grouped={grouped}
    >
      <div className="flex items-center gap-1.5">
        <div className="relative" ref={dropdownRef}>
          <button
            type="button"
            className={`flex min-w-[200px] items-center justify-between rounded-[10px] bg-field px-3 py-[7px] text-start text-[13px] font-medium transition-colors duration-150 ${
              isUpdating("selected_language")
                ? "cursor-not-allowed opacity-50"
                : `cursor-pointer hover:bg-line ${isOpen ? "bg-line" : ""}`
            }`}
            onClick={handleToggle}
            disabled={isUpdating("selected_language")}
          >
            <span className="truncate">{selectedLanguageName}</span>
            <span
              className={`ms-2 text-ink-2 transition-transform duration-200 ${
                isOpen ? "rotate-180" : ""
              }`}
            >
              <Icon icon={ArrowDown01Icon} size={15} strokeWidth={1.8} />
            </span>
          </button>

          {isOpen && !isUpdating("selected_language") && (
            <div className="absolute top-full left-0 right-0 z-50 mt-1 max-h-60 overflow-hidden rounded-[14px] bg-card shadow-float">
              {/* Search input */}
              <div className="border-b border-line p-1.5">
                <input
                  ref={searchInputRef}
                  type="text"
                  value={searchQuery}
                  onChange={handleSearchChange}
                  onKeyDown={handleKeyDown}
                  placeholder={t("settings.general.language.searchPlaceholder")}
                  className="w-full select-text rounded-[9px] bg-field px-2.5 py-1.5 text-[13px] outline-none placeholder:text-ink-3 focus:bg-card focus:shadow-[0_0_0_1.5px_var(--color-primary)]"
                />
              </div>

              <div className="max-h-48 overflow-y-auto p-1.5">
                {filteredLanguages.length === 0 ? (
                  <div className="px-2 py-2 text-sm text-ink-3 text-center">
                    {t("settings.general.language.noResults")}
                  </div>
                ) : (
                  filteredLanguages.map((language) =>
                    language.value === "auto" &&
                    status?.kind === "detector_missing" ? (
                      detector.downloading ? (
                        <div
                          key={language.value}
                          className="flex items-center justify-between gap-2 px-2.5 py-1.5 text-[13px] text-ink-3"
                        >
                          <span className="truncate">{language.label}</span>
                          <LanguageDetectorDownload
                            downloading
                            percent={detector.percent}
                            onCancel={detector.cancel}
                          />
                        </div>
                      ) : (
                        // Like a model not downloaded yet: choosing it downloads it.
                        <Tooltip
                          key={language.value}
                          title={t(
                            "settings.general.language.detectorMissingTitle",
                          )}
                          text={language.note}
                          className="w-full"
                        >
                          <button
                            type="button"
                            onClick={detector.download}
                            className="group flex w-full items-center justify-between gap-2 rounded-[9px] px-2.5 py-1.5 text-[13px] text-ink-3 transition-colors duration-150 hover:bg-field hover:text-text"
                          >
                            <span className="truncate">{language.label}</span>
                            <LanguageDetectorDownload
                              downloading={false}
                              percent={0}
                            />
                          </button>
                        </Tooltip>
                      )
                    ) : language.disabled ? (
                      <div
                        key={language.value}
                        className="flex items-center justify-between gap-2 px-2.5 py-1.5 text-[13px] text-ink-3"
                      >
                        <span className="truncate">{language.label}</span>
                        {language.note && (
                          <InfoTooltip
                            title={t(
                              "settings.general.language.autoUnavailable.title",
                            )}
                            text={language.note}
                          />
                        )}
                      </div>
                    ) : (
                      <button
                        key={language.value}
                        type="button"
                        className={`w-full rounded-[9px] px-2.5 py-1.5 text-start text-[13px] transition-colors duration-150 ${
                          selectedLanguage === language.value
                            ? "bg-mint font-semibold text-mint-ink"
                            : "hover:bg-field"
                        }`}
                        onClick={() => handleLanguageSelect(language.value)}
                      >
                        <span className="block truncate">{language.label}</span>
                      </button>
                    ),
                  )
                )}
              </div>
            </div>
          )}
        </div>
        <ResetButton
          ariaLabel={t("common.resetSetting", {
            setting: t("settings.general.language.title"),
          })}
          onClick={handleReset}
          disabled={isUpdating("selected_language")}
        />
      </div>
      {isUpdating("selected_language") && (
        <div className="absolute inset-0 flex items-center justify-center bg-background/70">
          <div className="h-4 w-4 animate-spin rounded-full border-2 border-primary border-t-transparent"></div>
        </div>
      )}
    </SettingContainer>
  );
};
