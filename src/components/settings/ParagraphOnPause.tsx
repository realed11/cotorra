import React from "react";
import { useTranslation } from "react-i18next";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { useSettings } from "../../hooks/useSettings";

interface ParagraphOnPauseProps {
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
}

/** Whether a long pause starts a new paragraph. */
export const ParagraphOnPause: React.FC<ParagraphOnPauseProps> = React.memo(
  ({ descriptionMode = "tooltip", grouped = false }) => {
    const { t } = useTranslation();
    const { getSetting, updateSetting, isUpdating } = useSettings();

    const enabled = getSetting("paragraph_on_pause") ?? false;

    return (
      <ToggleSwitch
        checked={enabled}
        onChange={(enabled) => updateSetting("paragraph_on_pause", enabled)}
        isUpdating={isUpdating("paragraph_on_pause")}
        label={t("settings.advanced.paragraphOnPause.label")}
        description={t("settings.advanced.paragraphOnPause.description")}
        descriptionMode={descriptionMode}
        grouped={grouped}
      />
    );
  },
);
