import { Mic01Icon, UniversalAccessIcon } from "@hugeicons/core-free-icons";
import React, { useState } from "react";
import { Trans, useTranslation } from "react-i18next";
import { relaunch } from "@tauri-apps/plugin-process";
import { Button } from "../../ui/Button";
import { Spinner } from "../../ui/Spinner";
import { TextLink } from "../../ui/TextLink";
import {
  Done,
  MainButton,
  Row,
  Rows,
  Step,
  StepActions,
} from "../OnboardingShell";
import { useOnboardingStore } from "../onboardingStore";
import type { Permissions as PermissionsState } from "../usePermissions";

/** A permission's far end: the button that asks, the wait for the answer,
 *  then the grant. */
const Grant: React.FC<{
  status: PermissionsState["microphone"];
  /** Asked already, so the button now leads to System Settings. */
  asked: boolean;
  /** Its turn: they are allowed in order. */
  next: boolean;
  onRequest: () => void;
}> = ({ status, asked, next, onRequest }) => {
  const { t } = useTranslation();
  if (status === "granted")
    return <Done>{t("onboarding.permissions.allowed")}</Done>;
  if (status === "waiting")
    return (
      <span className="inline-flex items-center gap-2 text-[13.5px] text-ink-3">
        <Spinner />
        {t("onboarding.permissions.waiting")}
      </span>
    );
  return (
    <Button
      variant={next ? "primary" : "secondary"}
      size="md"
      disabled={!next}
      onClick={onRequest}
    >
      {t(
        asked
          ? "onboarding.permissions.openSettings"
          : "onboarding.permissions.allow",
      )}
    </Button>
  );
};

interface PermissionsProps {
  permissions: PermissionsState;
  onContinue: () => void;
}

/** Screen 2: the microphone, then Accessibility, each with why and a state
 *  that turns green by itself. Also shown alone to someone whose permission
 *  was taken away. */
export const Permissions: React.FC<PermissionsProps> = ({
  permissions,
  onContinue,
}) => {
  const { t } = useTranslation();
  const { welcomeBack, preview, set } = useOnboardingStore();
  const next = (["microphone", "accessibility"] as const).find(
    (p) => permissions[p] !== "granted",
  );
  // The first ask is macOS's own prompt; only once it has been answered does
  // the row say what to switch on in System Settings.
  const [micInSettings, setMicInSettings] = useState(false);

  const relaunchApp = async () => {
    if (preview) return;
    set({ step: "permissions", welcomeBack: true });
    await relaunch();
  };

  return (
    <Step
      above={
        welcomeBack && (
          <div className="mb-4">
            <Done>{t("onboarding.permissions.welcomeBack")}</Done>
          </div>
        )
      }
      title={t("onboarding.permissions.title")}
      sub={t("onboarding.permissions.subtitle")}
    >
      <Rows>
        <Row
          icon={Mic01Icon}
          title={t("onboarding.permissions.microphone.name")}
          detail={t(
            permissions.microphone !== "granted" &&
              (micInSettings ||
                (permissions.microphoneAsked &&
                  permissions.microphone === "needed"))
              ? "onboarding.permissions.microphone.turnOn"
              : "onboarding.permissions.microphone.why",
          )}
        >
          <Grant
            status={permissions.microphone}
            asked={permissions.microphoneAsked}
            next={next === "microphone"}
            onRequest={() => {
              setMicInSettings(permissions.microphoneAsked);
              void permissions.requestMicrophone();
            }}
          />
        </Row>
        <Row
          icon={UniversalAccessIcon}
          title={t("onboarding.permissions.accessibility.name")}
          detail={t(
            permissions.accessibility !== "granted" &&
              permissions.accessibilityAsked
              ? "onboarding.permissions.accessibility.turnOn"
              : "onboarding.permissions.accessibility.why",
          )}
        >
          <Grant
            status={permissions.accessibility}
            asked={permissions.accessibilityAsked}
            next={next === "accessibility"}
            onRequest={permissions.requestAccessibility}
          />
        </Row>
      </Rows>

      <StepActions
        hint={
          permissions.allGranted && (
            <Trans
              i18nKey="onboarding.permissions.relaunch"
              components={{ relaunch: <TextLink onClick={relaunchApp} /> }}
            />
          )
        }
      >
        <MainButton
          disabled={!permissions.allGranted}
          onClick={() => {
            if (welcomeBack) set({ welcomeBack: false });
            onContinue();
          }}
        >
          {t("onboarding.shell.continue")}
        </MainButton>
      </StepActions>
    </Step>
  );
};
