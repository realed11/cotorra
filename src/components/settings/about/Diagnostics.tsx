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

type CopyState = "idle" | "copying" | "copied" | "failed";

/** How long the button says how the copy went. */
const RESULT_SHOWN_MS = 1400;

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
  const [state, setState] = useState<CopyState>("idle");
  const mounted = useRef(true);
  const resetTimer = useRef<ReturnType<typeof setTimeout>>(undefined);

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      clearTimeout(resetTimer.current);
    };
  }, []);

  const copy = async () => {
    if (state === "copying") return;
    clearTimeout(resetTimer.current);
    setState("copying");
    let outcome: CopyState = "copied";
    try {
      const [accessibility, microphone] = await Promise.all([
        checkAccessibilityPermission(),
        checkMicrophonePermission(),
      ]);
      const text = await commands.getDiagnostics(accessibility, microphone);
      // Closed meanwhile: a later copy must not be overwritten by this one.
      if (!mounted.current) return;
      await writeText(text);
    } catch (error) {
      console.error("Failed to copy diagnostics:", error);
      outcome = "failed";
    }
    // The settings may have been closed while this ran.
    if (!mounted.current) return;
    setState(outcome);
    resetTimer.current = setTimeout(() => setState("idle"), RESULT_SHOWN_MS);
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
      {/* Capped, so that longer labels stack instead of squeezing the text. */}
      <div className="flex max-w-[23rem] flex-wrap justify-end gap-2">
        <Button
          variant="secondary"
          size="md"
          onClick={copy}
          disabled={state === "copying"}
        >
          <span aria-live="polite">
            {state === "copied"
              ? t("settings.about.diagnostics.copied")
              : state === "failed"
                ? t("settings.about.diagnostics.failed")
                : t("settings.about.diagnostics.copy")}
          </span>
        </Button>
        <Button variant="secondary" size="md" onClick={report}>
          {t("settings.about.diagnostics.report")}
        </Button>
      </div>
    </SettingContainer>
  );
};
