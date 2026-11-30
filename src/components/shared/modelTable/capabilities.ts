import { LiveStreaming02Icon, TranslateIcon } from "@hugeicons/core-free-icons";
import { iconComponent, type IconSvgElement } from "@/components/ui/Icon";

/**
 * What a model can do besides transcribe: its Hugeicon (`icon` for
 * `<Icon icon />`, `Icon` as a component), and its flag on a table model and
 * in the catalog's `capabilities`. Words under `modelTable.tags`.
 */
export const CAPABILITIES = {
  preview: {
    icon: LiveStreaming02Icon as IconSvgElement,
    Icon: iconComponent(LiveStreaming02Icon),
    flag: "streaming",
  },
  translate: {
    icon: TranslateIcon as IconSvgElement,
    Icon: iconComponent(TranslateIcon),
    flag: "translate",
  },
} as const;

export type Capability = keyof typeof CAPABILITIES;

export const CAPABILITY_KEYS = Object.keys(CAPABILITIES) as Capability[];
