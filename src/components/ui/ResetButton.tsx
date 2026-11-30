import React from "react";
import { UndoIcon } from "@hugeicons/core-free-icons";
import { Icon } from "./Icon";

interface ResetButtonProps {
  onClick: () => void;
  disabled?: boolean;
  className?: string;
  ariaLabel?: string;
  children?: React.ReactNode;
}

/** A quiet round button beside a control that puts it back to its default. */
export const ResetButton: React.FC<ResetButtonProps> = React.memo(
  ({ onClick, disabled = false, className = "", ariaLabel, children }) => (
    <button
      type="button"
      aria-label={ariaLabel}
      className={`grid size-7 shrink-0 place-items-center rounded-full transition-[background-color,color,transform] duration-150 ${
        disabled
          ? "cursor-not-allowed text-ink-3 opacity-50"
          : "cursor-pointer text-ink-3 hover:bg-field hover:text-text active:scale-95"
      } ${className}`}
      onClick={onClick}
      disabled={disabled}
    >
      {children ?? <Icon icon={UndoIcon} size={16} />}
    </button>
  ),
);
