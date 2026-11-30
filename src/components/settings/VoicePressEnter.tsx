import React from "react";
import { useTranslation } from "react-i18next";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { useSettings } from "../../hooks/useSettings";

interface VoicePressEnterProps {
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
}

/** Whether a dictation that ends with "press enter" presses the key. */
export const VoicePressEnter: React.FC<VoicePressEnterProps> = React.memo(
  ({ descriptionMode = "tooltip", grouped = false }) => {
    const { t } = useTranslation();
    const { getSetting, updateSetting, isUpdating } = useSettings();

    const enabled = getSetting("voice_press_enter") ?? false;

    return (
      <ToggleSwitch
        checked={enabled}
        onChange={(enabled) => updateSetting("voice_press_enter", enabled)}
        isUpdating={isUpdating("voice_press_enter")}
        label={t("settings.advanced.voicePressEnter.label")}
        description={t("settings.advanced.voicePressEnter.description")}
        descriptionMode={descriptionMode}
        grouped={grouped}
      />
    );
  },
);
