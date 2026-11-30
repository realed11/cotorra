import React from "react";
import {
  Alert02Icon,
  AlertCircleIcon,
  CheckmarkCircle02Icon,
  InformationCircleIcon,
} from "@hugeicons/core-free-icons";
import { Icon, type IconSvgElement } from "./Icon";

type AlertVariant = "error" | "warning" | "info" | "success";

interface AlertProps {
  variant?: AlertVariant;
  /** When true, removes rounded corners for use inside containers */
  contained?: boolean;
  children: React.ReactNode;
  className?: string;
}

const variantStyles: Record<
  AlertVariant,
  { container: string; icon: string; text: string }
> = {
  error: {
    container: "bg-error-wash",
    icon: "text-error",
    text: "text-error",
  },
  warning: {
    container: "bg-warning-wash",
    icon: "text-warning",
    text: "text-warning",
  },
  info: {
    container: "bg-wash",
    icon: "text-ink-2",
    text: "text-ink-2",
  },
  success: {
    container: "bg-moss-wash",
    icon: "text-moss",
    text: "text-moss",
  },
};

const variantIcons: Record<AlertVariant, IconSvgElement> = {
  error: AlertCircleIcon,
  warning: Alert02Icon,
  info: InformationCircleIcon,
  success: CheckmarkCircle02Icon,
};

export const Alert: React.FC<AlertProps> = ({
  variant = "error",
  contained = false,
  children,
  className = "",
}) => {
  const styles = variantStyles[variant];

  return (
    <div
      className={`flex items-start gap-2.5 px-3.5 py-3 ${styles.container} ${contained ? "" : "rounded-[12px]"} ${className}`}
    >
      <Icon
        icon={variantIcons[variant]}
        size={16}
        className={`mt-px shrink-0 ${styles.icon}`}
      />
      <p className={`text-[13px] leading-snug ${styles.text}`}>{children}</p>
    </div>
  );
};
