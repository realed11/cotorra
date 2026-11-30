import React from "react";

interface SwitchProps {
  checked: boolean;
  onChange: (checked: boolean) => void;
  disabled?: boolean;
  /** Names the switch for assistive tech when no visible label points at it. */
  ariaLabel?: string;
  /** The id of a visible label that names the switch. */
  ariaLabelledBy?: string;
}

/** The on/off switch on its own; ToggleSwitch puts it in a settings row. */
export const Switch: React.FC<SwitchProps> = ({
  checked,
  onChange,
  disabled = false,
  ariaLabel,
  ariaLabelledBy,
}) => {
  return (
    <label
      className={`flex items-center ${disabled ? "cursor-not-allowed" : "cursor-pointer"}`}
    >
      <input
        type="checkbox"
        aria-label={ariaLabel}
        aria-labelledby={ariaLabelledBy}
        value=""
        className="sr-only peer"
        checked={checked}
        disabled={disabled}
        onChange={(e) => onChange(e.target.checked)}
      />
      <div className="peer relative h-[22px] w-[38px] rounded-full bg-line-strong transition-colors duration-200 after:absolute after:start-[2px] after:top-[2px] after:size-[18px] after:rounded-full after:bg-white after:shadow-[0_1px_2px_rgb(0_0_0/0.25)] after:transition-transform after:duration-200 after:ease-[cubic-bezier(0.3,1.3,0.5,1)] after:content-[''] peer-checked:bg-background-ui peer-checked:after:translate-x-4 peer-focus-visible:ring-2 peer-focus-visible:ring-logo-primary/50 peer-disabled:opacity-50 rtl:peer-checked:after:-translate-x-4"></div>
    </label>
  );
};
