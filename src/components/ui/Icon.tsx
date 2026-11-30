import { HugeiconsIcon, type IconSvgElement } from "@hugeicons/react";
import React from "react";

export type { IconSvgElement };

interface IconProps {
  icon: IconSvgElement;
  size?: number;
  /** Hugeicons are drawn at 1.5; lighter UI uses 1.5, emphasis 1.8. */
  strokeWidth?: number;
  className?: string;
}

/** The app's icon set is Hugeicons (stroke, rounded). Use this instead of
 *  importing an icon component from another library. */
export const Icon: React.FC<IconProps> = ({
  icon,
  size = 18,
  strokeWidth = 1.6,
  className,
}) => (
  <HugeiconsIcon
    icon={icon}
    size={size}
    strokeWidth={strokeWidth}
    className={className}
    aria-hidden="true"
  />
);

/** Wraps a Hugeicon as a component that takes `width`/`height`, for lists of
 *  sections that render `<Icon width height />`. A `className` that sets a
 *  size wins over `width`. */
export const iconComponent =
  (
    icon: IconSvgElement,
  ): React.FC<{
    width?: number | string;
    height?: number | string;
    strokeWidth?: number;
    className?: string;
  }> =>
  ({ width = 18, strokeWidth, className }) => (
    <Icon
      icon={icon}
      size={Number(width)}
      strokeWidth={strokeWidth}
      className={className}
    />
  );
