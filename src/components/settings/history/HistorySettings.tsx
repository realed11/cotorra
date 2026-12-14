import React, { useState } from "react";
import { useTranslation } from "react-i18next";
import { commands } from "@/bindings";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { SettingContainer } from "../../ui/SettingContainer";
import { Button } from "../../ui/Button";
import { HistoryLimit } from "../HistoryLimit";
import { RecordingRetentionPeriodSelector } from "../RecordingRetentionPeriod";
import { Dialog, DialogActions } from "../../shell/Dialog";
import { notify } from "@/stores/noticeStore";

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

  const [confirming, setConfirming] = useState(false);

  const deleteAll = async () => {
    setConfirming(false);
    const result = await commands.deleteAllHistory();
    if (result.status !== "ok") {
      console.error("Failed to delete the history:", result.error);
      notify({ title: t("settings.history.deleteAll.failed"), level: "error" });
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
        <SettingContainer
          title={t("settings.history.deleteAll.title")}
          description={t("settings.history.deleteAll.description")}
          grouped={true}
        >
          <Button
            variant="danger-ghost"
            size="md"
            onClick={() => setConfirming(true)}
          >
            {t("settings.history.deleteAll.button")}
          </Button>
        </SettingContainer>
      </SettingsGroup>

      <Dialog open={confirming} onClose={() => setConfirming(false)}>
        <form
          onSubmit={(event) => {
            event.preventDefault();
            void deleteAll();
          }}
        >
          <h2 className="text-[16px] font-semibold">
            {t("settings.history.deleteAll.confirmTitle")}
          </h2>
          <p className="mt-2 text-[14px] text-ink-2">
            {t("settings.history.deleteAll.confirmBody")}
          </p>
          <DialogActions
            cancel={t("settings.history.deleteAll.cancel")}
            confirm={t("settings.history.deleteAll.button")}
            canConfirm={true}
            onCancel={() => setConfirming(false)}
          />
        </form>
      </Dialog>
    </div>
  );
};
