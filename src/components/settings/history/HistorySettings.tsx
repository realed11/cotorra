import React from "react";
import { useTranslation } from "react-i18next";
import { commands } from "@/bindings";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { SettingContainer } from "../../ui/SettingContainer";
import { Button } from "../../ui/Button";
import { HistoryLimit } from "../HistoryLimit";
import { RecordingRetentionPeriodSelector } from "../RecordingRetentionPeriod";

/** How much history is kept and where its recordings are. The dictations
 *  themselves are on the Dictations page. */
export const HistorySettings: React.FC = () => {
  const { t } = useTranslation();

  const openRecordingsFolder = async () => {
    try {
      const result = await commands.openRecordingsFolder();
      if (result.status !== "ok") throw new Error(String(result.error));
    } catch (error) {
      console.error("Failed to open recordings folder:", error);
    }
  };

  return (
    <div className="w-full space-y-8">
      <SettingsGroup>
        <HistoryLimit descriptionMode="tooltip" grouped={true} />
        <RecordingRetentionPeriodSelector
          descriptionMode="tooltip"
          grouped={true}
        />
        <SettingContainer
          title={t("settings.history.recordingsFolder.title")}
          description={t("settings.history.recordingsFolder.description")}
          grouped={true}
        >
          <Button variant="secondary" size="md" onClick={openRecordingsFolder}>
            {t("settings.history.recordingsFolder.button")}
          </Button>
        </SettingContainer>
      </SettingsGroup>
    </div>
  );
};
