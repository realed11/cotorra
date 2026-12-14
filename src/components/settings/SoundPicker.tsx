import React, { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../ui/Button";
import { Dropdown, DropdownOption } from "../ui/Dropdown";
import { PlayIcon } from "@hugeicons/core-free-icons";
import { Icon } from "../ui/Icon";
import { SettingContainer } from "../ui/SettingContainer";
import { useSettingsStore } from "../../stores/settingsStore";
import { useSettings } from "../../hooks/useSettings";

interface SoundPickerProps {
  label: string;
  description: string;
  disabled?: boolean;
}

export const SoundPicker: React.FC<SoundPickerProps> = ({
  label,
  description,
  disabled = false,
}) => {
  const { t } = useTranslation();
  const { getSetting, updateSetting } = useSettings();
  const playTestSound = useSettingsStore((state) => state.playTestSound);
  const customSounds = useSettingsStore((state) => state.customSounds);
  const checkCustomSounds = useSettingsStore(
    (state) => state.checkCustomSounds,
  );

  const selectedTheme = getSetting("sound_theme") ?? "cotorra";

  useEffect(() => {
    checkCustomSounds();
  }, [checkCustomSounds]);

  const options: DropdownOption[] = [
    { value: "cotorra", label: t("settings.debug.soundTheme.options.cotorra") },
    { value: "marimba", label: t("settings.debug.soundTheme.options.marimba") },
    { value: "pop", label: t("settings.debug.soundTheme.options.pop") },
  ];

  // Only add Custom option if both custom sound files exist
  if (customSounds.start && customSounds.stop) {
    options.push({
      value: "custom",
      label: t("settings.debug.soundTheme.options.custom"),
    });
  }

  const handlePlayBothSounds = async () => {
    await playTestSound("start");
    await playTestSound("stop");
  };

  return (
    <SettingContainer
      title={label}
      description={description}
      grouped
      layout="horizontal"
    >
      <div className="flex items-center gap-2">
        <Dropdown
          selectedValue={selectedTheme}
          onSelect={(value) =>
            updateSetting(
              "sound_theme",
              value as "cotorra" | "marimba" | "pop" | "custom",
            )
          }
          options={options}
          onOpen={checkCustomSounds}
          disabled={disabled}
        />
        <Button
          variant="ghost"
          size="sm"
          onClick={handlePlayBothSounds}
          disabled={disabled}
          title={t("settings.debug.soundTheme.preview")}
          aria-label={t("settings.debug.soundTheme.preview")}
        >
          <Icon icon={PlayIcon} size={15} />
        </Button>
      </div>
    </SettingContainer>
  );
};
