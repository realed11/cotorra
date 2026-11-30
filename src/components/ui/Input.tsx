import React from "react";

interface InputProps extends React.InputHTMLAttributes<HTMLInputElement> {
  variant?: "default" | "compact";
}

export const Input: React.FC<InputProps> = ({
  className = "",
  variant = "default",
  disabled,
  ...props
}) => {
  const baseClasses =
    "text-[13px] bg-field rounded-[10px] text-start outline-none select-text placeholder:text-ink-3 transition-[background-color,box-shadow] duration-150";

  const interactiveClasses = disabled
    ? "opacity-50 cursor-not-allowed"
    : "hover:bg-line focus:bg-card focus:shadow-[0_0_0_1.5px_var(--color-primary)]";

  const variantClasses = {
    default: "px-3 py-[7px]",
    compact: "px-2.5 py-1",
  } as const;

  return (
    <input
      className={`${baseClasses} ${variantClasses[variant]} ${interactiveClasses} ${className}`}
      disabled={disabled}
      {...props}
    />
  );
};
