import React from "react";
import { useTranslation } from "react-i18next";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { useSettings } from "../../hooks/useSettings";

interface EmailLayoutProps {
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
}

/** Whether a dictation into an email app is laid out as an email. */
export const EmailLayout: React.FC<EmailLayoutProps> = React.memo(
  ({ descriptionMode = "tooltip", grouped = false }) => {
    const { t } = useTranslation();
    const { getSetting, updateSetting, isUpdating } = useSettings();

    const enabled = getSetting("email_layout") ?? true;

    return (
      <ToggleSwitch
        checked={enabled}
        onChange={(enabled) => updateSetting("email_layout", enabled)}
        isUpdating={isUpdating("email_layout")}
        label={t("settings.advanced.emailLayout.label")}
        description={t("settings.advanced.emailLayout.description")}
        descriptionMode={descriptionMode}
        grouped={grouped}
      />
    );
  },
);
