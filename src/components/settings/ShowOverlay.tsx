import React from "react";
import { useTranslation } from "react-i18next";
import { Dropdown } from "../ui/Dropdown";
import { SettingContainer } from "../ui/SettingContainer";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { useSettings } from "../../hooks/useSettings";
import type { OverlayAlign, OverlayPosition, OverlayStyle } from "@/bindings";

interface ShowOverlayProps {
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
}

export const ShowOverlay: React.FC<ShowOverlayProps> = React.memo(
  ({ descriptionMode = "tooltip", grouped = false }) => {
    const { t } = useTranslation();
    const { getSetting, updateSetting, isUpdating } = useSettings();

    const styleOptions = [
      {
        value: "pill",
        label: t("settings.advanced.overlay.style.options.pill"),
      },
      {
        value: "none",
        label: t("settings.advanced.overlay.style.options.none"),
      },
    ];

    const alignOptions = (["left", "center", "right"] as const).map(
      (value) => ({
        value,
        label: t(`settings.advanced.overlay.align.options.${value}`),
      }),
    );

    const positionOptions = [
      {
        value: "bottom",
        label: t("settings.advanced.overlay.position.options.bottom"),
      },
      {
        value: "top",
        label: t("settings.advanced.overlay.position.options.top"),
      },
    ];

    const selectedStyle = (getSetting("overlay_style") ||
      "pill") as OverlayStyle;
    const selectedAlign = (getSetting("overlay_align") ||
      "center") as OverlayAlign;
    // Only "top" and "bottom" are selectable; anything else (empty, or a legacy
    // "none" from before the position was retired) falls back to "bottom".
    const selectedPosition: OverlayPosition =
      getSetting("overlay_position") === "top" ? "top" : "bottom";

    return (
      <>
        <SettingContainer
          title={t("settings.advanced.overlay.style.title")}
          description={t("settings.advanced.overlay.style.description")}
          descriptionMode={descriptionMode}
          grouped={grouped}
        >
          <Dropdown
            options={styleOptions}
            selectedValue={selectedStyle}
            onSelect={(value) =>
              updateSetting("overlay_style", value as OverlayStyle)
            }
            disabled={isUpdating("overlay_style")}
          />
        </SettingContainer>

        {selectedStyle === "pill" && (
          <SettingContainer
            title={t("settings.advanced.overlay.position.title")}
            description={t("settings.advanced.overlay.position.description")}
            descriptionMode={descriptionMode}
            grouped={grouped}
          >
            <Dropdown
              options={positionOptions}
              selectedValue={selectedPosition}
              onSelect={(value) =>
                updateSetting("overlay_position", value as OverlayPosition)
              }
              disabled={isUpdating("overlay_position")}
            />
          </SettingContainer>
        )}

        {selectedStyle === "pill" && (
          <SettingContainer
            title={t("settings.advanced.overlay.align.title")}
            description={t("settings.advanced.overlay.align.description")}
            descriptionMode={descriptionMode}
            grouped={grouped}
          >
            <Dropdown
              options={alignOptions}
              selectedValue={selectedAlign}
              onSelect={(value) =>
                updateSetting("overlay_align", value as OverlayAlign)
              }
              disabled={isUpdating("overlay_align")}
            />
          </SettingContainer>
        )}

        {selectedStyle === "pill" && (
          <ToggleSwitch
            checked={getSetting("overlay_hover_actions") ?? true}
            onChange={(enabled) =>
              updateSetting("overlay_hover_actions", enabled)
            }
            isUpdating={isUpdating("overlay_hover_actions")}
            label={t("settings.advanced.overlay.hoverActions.label")}
            description={t(
              "settings.advanced.overlay.hoverActions.description",
            )}
            descriptionMode={descriptionMode}
            grouped={grouped}
          />
        )}
      </>
    );
  },
);
