import React, { useState, useEffect } from "react";
import { useTranslation } from "react-i18next";
import { getVersion } from "@tauri-apps/api/app";
import { openUrl } from "@tauri-apps/plugin-opener";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { SettingContainer } from "../../ui/SettingContainer";
import { Button } from "../../ui/Button";
import { AppDataDirectory } from "../AppDataDirectory";
import { AppLanguageSelector } from "../AppLanguageSelector";
import { ShowWhatsNewOnUpdate } from "../ShowWhatsNewOnUpdate";
import { findLatestReleaseNote } from "../../whats-new/releaseNotes";
import { ThemeSelector } from "../ThemeSelector";
import { LogDirectory } from "../debug";
import { Diagnostics } from "./Diagnostics";

// The window may open only the addresses listed under `opener:allow-open-url`
// in `src-tauri/capabilities/default.json`: a new one has to be added there.
const COTORRA_REPO = "https://github.com/realed11/cotorra";
// Cotorra is a fork of Handy (MIT); this is its one credit in the app.
const HANDY_REPO = "https://github.com/cjpais/Handy";
// Each model's source and the text of its licence, in the README.
const MODEL_CREDITS = `${COTORRA_REPO}#models`;

export const AboutSettings: React.FC = () => {
  const { t } = useTranslation();
  const [version, setVersion] = useState("");

  useEffect(() => {
    const fetchVersion = async () => {
      try {
        const appVersion = await getVersion();
        setVersion(appVersion);
      } catch (error) {
        // Without it the row is left out rather than guessed.
        console.error("Failed to get app version:", error);
      }
    };

    fetchVersion();
  }, []);

  const open = (url: string) => {
    openUrl(url).catch((error) =>
      console.error(`Failed to open ${url}:`, error),
    );
  };

  return (
    <div className="w-full space-y-8">
      <SettingsGroup>
        <AppLanguageSelector descriptionMode="tooltip" grouped={true} />
        <ThemeSelector descriptionMode="tooltip" grouped={true} />
        {version && (
          <SettingContainer
            title={t("settings.about.version.title")}
            description={t("settings.about.version.description")}
            grouped={true}
          >
            {/* eslint-disable-next-line i18next/no-literal-string */}
            <span className="text-[13px] tabular-nums text-ink-2">
              v{version}
            </span>
          </SettingContainer>
        )}

        {/* A switch for notes that do not exist yet would do nothing. */}
        {findLatestReleaseNote() && (
          <ShowWhatsNewOnUpdate descriptionMode="tooltip" grouped={true} />
        )}

        <SettingContainer
          title={t("settings.about.sourceCode.title")}
          description={t("settings.about.sourceCode.description")}
          grouped={true}
        >
          <Button
            variant="secondary"
            size="md"
            onClick={() => open(COTORRA_REPO)}
          >
            {t("settings.about.sourceCode.button")}
          </Button>
        </SettingContainer>

        <AppDataDirectory descriptionMode="tooltip" grouped={true} />
        <LogDirectory grouped={true} />
        <Diagnostics issuesUrl={`${COTORRA_REPO}/issues/new`} grouped={true} />
      </SettingsGroup>

      <SettingsGroup title={t("settings.about.acknowledgments.title")}>
        <SettingContainer
          title={t("settings.about.acknowledgments.handy.title")}
          description={t("settings.about.acknowledgments.handy.description")}
          grouped={true}
        >
          <Button
            variant="secondary"
            size="md"
            onClick={() => open(HANDY_REPO)}
          >
            {t("settings.about.acknowledgments.handy.button")}
          </Button>
        </SettingContainer>
        <SettingContainer
          title={t("settings.about.acknowledgments.ggml.title")}
          description={t("settings.about.acknowledgments.ggml.description")}
          grouped={true}
          layout="stacked"
        >
          <div className="text-[12.5px] leading-snug text-ink-3">
            {t("settings.about.acknowledgments.ggml.details")}
          </div>
        </SettingContainer>
        {/* Parakeet Ultra's licence (CC BY 4.0) asks for this credit. */}
        <SettingContainer
          title={t("settings.about.acknowledgments.models.title")}
          description={t("settings.about.acknowledgments.models.description")}
          grouped={true}
          layout="stacked"
        >
          <div className="space-y-1 text-[12.5px] leading-snug text-ink-3">
            <p>{t("settings.about.acknowledgments.models.parakeet")}</p>
            <p>{t("settings.about.acknowledgments.models.gemma")}</p>
            <p>{t("settings.about.acknowledgments.models.spokenly")}</p>
            <p>{t("settings.about.acknowledgments.models.silero")}</p>
          </div>
          <Button
            variant="secondary"
            size="md"
            className="mt-3"
            onClick={() => open(MODEL_CREDITS)}
          >
            {t("settings.about.acknowledgments.models.button")}
          </Button>
        </SettingContainer>
      </SettingsGroup>
    </div>
  );
};
