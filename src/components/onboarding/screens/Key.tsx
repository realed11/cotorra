import {
  Globe02Icon,
  KeyboardIcon,
  Mic01Icon,
} from "@hugeicons/core-free-icons";
import React, { useEffect, useState } from "react";
import { Trans, useTranslation } from "react-i18next";
import { commands } from "@/bindings";
import { useSettings } from "@/hooks/useSettings";
import { useShortcutCapture } from "@/hooks/useShortcutCapture";
import { bindingKeys } from "@/lib/utils/keyboard";
import { notify } from "@/stores/noticeStore";
import { Button } from "../../ui/Button";
import { Dropdown } from "../../ui/Dropdown";
import { Icon } from "../../ui/Icon";
import { CapturedKeys, Keycaps } from "../../shared/Keycaps";
import { MainButton, Row, Rows, Step, StepActions } from "../OnboardingShell";
import { useOnboardingStore } from "../onboardingStore";
import { useMicLevel } from "../useMicLevel";

/** The key for keyboards without Fn: under the right thumb, and free. */
const RIGHT_OPTION = "option_right";

const SEGMENTS = 14;

/** The microphone's level as a row of segments that light up from the start. */
const Meter: React.FC<{ level: number }> = ({ level }) => (
  <span className="inline-flex items-center gap-[2px]" aria-hidden="true">
    {Array.from({ length: SEGMENTS }, (_, i) => (
      <i
        key={i}
        className={`h-3 w-[3px] rounded-full transition-colors duration-75 ${
          level * SEGMENTS > i + 0.5 ? "bg-primary" : "bg-line-strong"
        }`}
      />
    ))}
  </span>
);

/** Screen 4: the key that dictates, what macOS must not do with it, another
 *  key for keyboards without it, and the microphone it listens to. */
export const Key: React.FC<{ onContinue: () => void }> = ({ onContinue }) => {
  const { t } = useTranslation();
  const preview = useOnboardingStore((s) => s.preview);
  const {
    getSetting,
    updateSetting,
    updateBinding,
    resetBinding,
    audioDevices,
    refreshAudioDevices,
  } = useSettings();

  const binding = getSetting("bindings")?.transcribe?.current_binding ?? "fn";
  const fallback = getSetting("bindings")?.transcribe?.default_binding ?? "fn";
  const usesFn = bindingKeys(binding).includes("fn");
  const capture = useShortcutCapture("transcribe", "macos", {
    inert: preview,
    escapeCancels: true,
  });

  // The list isn't loaded until onboarding ends; load it for the picker.
  useEffect(() => {
    if (!preview) void refreshAudioDevices();
  }, [preview, refreshAudioDevices]);

  const selected = getSetting("selected_microphone") || "Default";
  // Bumped once a new microphone is saved, so the meter reopens on it.
  const [micChoice, setMicChoice] = useState(0);
  const mic = useMicLevel(!preview, micChoice);

  const change = async (to: string) => {
    if (preview) return;
    try {
      await updateBinding("transcribe", to);
    } catch (error) {
      notify({
        title: t("settings.general.shortcut.errors.set", {
          error: String(error),
        }),
      });
    }
  };

  return (
    <Step
      title={
        <span className="inline-flex flex-wrap items-center justify-center gap-x-2.5 gap-y-2">
          <Trans
            i18nKey="onboarding.key.title"
            components={{
              keys: capture.capturing ? (
                <CapturedKeys
                  partial={capture.partial}
                  size="title"
                  prompt={t("onboarding.key.capture.prompt")}
                />
              ) : (
                <Keycaps binding={binding} size="title" />
              ),
            }}
          />
        </span>
      }
      sub={
        <>
          <span className="block">{t("onboarding.key.hold")}</span>
          <span className="block">{t("onboarding.key.doubleTap")}</span>
        </>
      }
    >
      <Rows>
        {usesFn && (
          <Row
            icon={Globe02Icon}
            title={t("onboarding.key.globe.title")}
            detail={
              <Trans
                i18nKey="onboarding.key.globe.detail"
                components={{
                  globe: (
                    <Icon
                      icon={Globe02Icon}
                      size={14}
                      className="mx-px inline align-[-2px]"
                    />
                  ),
                }}
              />
            }
          >
            <Button
              variant="secondary"
              size="md"
              onClick={() => {
                if (!preview) void commands.openKeyboardSettings();
              }}
            >
              {t("onboarding.key.globe.open")}
            </Button>
          </Row>
        )}
        <Row
          icon={KeyboardIcon}
          title={t(
            capture.capturing
              ? "onboarding.key.capture.title"
              : usesFn
                ? "onboarding.key.other.title"
                : "onboarding.key.other.titleChanged",
          )}
          detail={t(
            capture.capturing
              ? "onboarding.key.capture.detail"
              : usesFn
                ? "onboarding.key.other.detail"
                : "onboarding.key.other.detailChanged",
          )}
        >
          {capture.capturing ? (
            <Button variant="secondary" size="md" onClick={capture.cancel}>
              {t("onboarding.key.capture.cancel")}
            </Button>
          ) : (
            <>
              {usesFn ? (
                <Button
                  variant="secondary"
                  size="md"
                  onClick={() => change(RIGHT_OPTION)}
                >
                  {t("onboarding.key.other.rightOption")}
                </Button>
              ) : (
                <Button
                  variant="secondary"
                  size="md"
                  onClick={() => {
                    if (!preview) void resetBinding("transcribe");
                  }}
                >
                  {t("onboarding.key.other.back", {
                    key: fallback === "fn" ? "Fn" : fallback,
                  })}
                </Button>
              )}
              <Button variant="secondary" size="md" onClick={capture.start}>
                {t("onboarding.key.other.pick")}
              </Button>
            </>
          )}
        </Row>
        <Row
          icon={Mic01Icon}
          title={
            <span className="flex items-center gap-3">
              {t("onboarding.key.mic.title")}
              {!mic.failed && <Meter level={mic.level} />}
            </span>
          }
          detail={t(
            mic.failed
              ? "onboarding.key.mic.failed"
              : "onboarding.key.mic.test",
          )}
        >
          <Dropdown
            className="w-[230px]"
            tone="neutral"
            options={audioDevices.map((device) => ({
              value: device.name,
              label:
                device.name === "Default"
                  ? mic.name && selected === "Default"
                    ? t("onboarding.key.mic.automaticNamed", {
                        name: mic.name,
                      })
                    : t("onboarding.key.mic.automatic")
                  : device.name,
            }))}
            selectedValue={selected === "default" ? "Default" : selected}
            placeholder={t("onboarding.key.mic.automatic")}
            disabled={preview}
            onOpen={refreshAudioDevices}
            onSelect={async (name) => {
              await updateSetting("selected_microphone", name);
              setMicChoice((n) => n + 1);
            }}
          />
        </Row>
      </Rows>

      <StepActions>
        <MainButton onClick={onContinue}>
          {t("onboarding.shell.continue")}
        </MainButton>
      </StepActions>
    </Step>
  );
};
