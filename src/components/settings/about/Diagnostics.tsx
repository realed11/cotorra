import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { openUrl } from "@tauri-apps/plugin-opener";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import {
  checkAccessibilityPermission,
  checkMicrophonePermission,
} from "tauri-plugin-macos-permissions-api";
import { commands } from "@/bindings";
import { SettingContainer } from "../../ui/SettingContainer";
import { Button } from "../../ui/Button";

interface DiagnosticsProps {
  /** Where a problem is reported. */
  issuesUrl: string;
  grouped?: boolean;
}

/**
 * Cotorra sends nothing anywhere, so a problem reaches us only if the person
 * tells us: this copies what we would ask them for and opens the place to
 * paste it.
 */
export const Diagnostics: React.FC<DiagnosticsProps> = ({
  issuesUrl,
  grouped = false,
}) => {
  const { t } = useTranslation();
  const [copied, setCopied] = useState(false);
  const copiedTimer = useRef<ReturnType<typeof setTimeout>>(undefined);

  useEffect(() => () => clearTimeout(copiedTimer.current), []);

  const copy = async () => {
    try {
      const [accessibility, microphone] = await Promise.all([
        checkAccessibilityPermission(),
        checkMicrophonePermission(),
      ]);
      await writeText(await commands.getDiagnostics(accessibility, microphone));
      setCopied(true);
      clearTimeout(copiedTimer.current);
      copiedTimer.current = setTimeout(() => setCopied(false), 1400);
    } catch (error) {
      console.error("Failed to copy diagnostics:", error);
    }
  };

  const report = () => {
    openUrl(issuesUrl).catch((error) =>
      console.error(`Failed to open ${issuesUrl}:`, error),
    );
  };

  return (
    <SettingContainer
      title={t("settings.about.diagnostics.title")}
      description={t("settings.about.diagnostics.description")}
      grouped={grouped}
    >
      <div className="flex gap-2">
        <Button variant="secondary" size="md" onClick={copy}>
          {copied
            ? t("settings.about.diagnostics.copied")
            : t("settings.about.diagnostics.copy")}
        </Button>
        <Button variant="secondary" size="md" onClick={report}>
          {t("settings.about.diagnostics.report")}
        </Button>
      </div>
    </SettingContainer>
  );
};
