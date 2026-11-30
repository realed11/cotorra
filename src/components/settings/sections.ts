import type React from "react";
import {
  AiMagicIcon,
  Bug01Icon,
  Clock01Icon,
  CpuIcon,
  InformationCircleIcon,
  Settings02Icon,
  SlidersHorizontalIcon,
  SparklesIcon,
} from "@hugeicons/core-free-icons";
import { iconComponent } from "../ui/Icon";
import { GeneralSettings } from "./general/GeneralSettings";
import { HistorySettings } from "./history/HistorySettings";
import { ModelsSettings } from "./models/ModelsSettings";
import { CleanupSettings } from "./cleanup/CleanupSettings";
import { AdvancedSettings } from "./advanced/AdvancedSettings";
import { PostProcessingSettings } from "./post-processing/PostProcessingSettings";
import { AboutSettings } from "./about/AboutSettings";

export type SettingsSection = keyof typeof SECTIONS_CONFIG;

interface SectionConfig {
  labelKey: string;
  icon: ReturnType<typeof iconComponent>;
  /** `null` when App renders the section itself (Debug, with its handlers). */
  component: React.ComponentType | null;
  enabled: (
    settings: { post_process_enabled?: boolean; debug_mode?: boolean } | null,
  ) => boolean;
}

/** The settings sections, in the order the modal lists them. */
export const SECTIONS_CONFIG = {
  general: {
    labelKey: "sidebar.general",
    icon: iconComponent(Settings02Icon),
    component: GeneralSettings,
    enabled: () => true,
  },
  history: {
    labelKey: "sidebar.history",
    icon: iconComponent(Clock01Icon),
    component: HistorySettings,
    enabled: () => true,
  },
  models: {
    labelKey: "sidebar.models",
    icon: iconComponent(CpuIcon),
    component: ModelsSettings,
    enabled: () => true,
  },
  cleanup: {
    labelKey: "sidebar.cleanup",
    icon: iconComponent(AiMagicIcon),
    component: CleanupSettings,
    enabled: () => true,
  },
  advanced: {
    labelKey: "sidebar.advanced",
    icon: iconComponent(SlidersHorizontalIcon),
    component: AdvancedSettings,
    enabled: () => true,
  },
  postprocessing: {
    labelKey: "sidebar.postProcessing",
    icon: iconComponent(SparklesIcon),
    component: PostProcessingSettings,
    enabled: (settings) => settings?.post_process_enabled ?? false,
  },
  debug: {
    labelKey: "sidebar.debug",
    icon: iconComponent(Bug01Icon),
    component: null,
    enabled: (settings) => settings?.debug_mode ?? false,
  },
  about: {
    labelKey: "sidebar.about",
    icon: iconComponent(InformationCircleIcon),
    component: AboutSettings,
    enabled: () => true,
  },
} as const satisfies Record<string, SectionConfig>;
