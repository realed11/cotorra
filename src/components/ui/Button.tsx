import React from "react";

interface ButtonProps extends React.ButtonHTMLAttributes<HTMLButtonElement> {
  variant?:
    | "primary"
    | "primary-soft"
    | "secondary"
    | "outline"
    | "warning"
    | "danger"
    | "danger-ghost"
    | "ghost";
  size?: "sm" | "md" | "lg";
}

export const Button: React.FC<ButtonProps> = ({
  children,
  className = "",
  variant = "primary",
  size = "md",
  ...props
}) => {
  const baseClasses =
    "font-semibold rounded-full border focus:outline-none transition-[background-color,border-color,transform] duration-150 active:scale-[0.97] disabled:opacity-50 disabled:cursor-not-allowed disabled:active:scale-100 cursor-pointer";

  const variantClasses = {
    primary:
      "text-primary-ink bg-primary border-primary shadow-press hover:brightness-105 focus-visible:ring-2 focus-visible:ring-primary/40",
    "primary-soft":
      "text-mint-ink bg-mint border-transparent hover:brightness-[0.97] focus-visible:ring-2 focus-visible:ring-primary/40",
    secondary:
      "text-text bg-field border-transparent hover:bg-line focus-visible:ring-2 focus-visible:ring-primary/40",
    // For screens where secondary's grey fill reads as disabled (onboarding)
    outline:
      "text-text bg-background border-line-strong hover:border-ink-3 focus-visible:ring-2 focus-visible:ring-primary/40",
    // Secondary's neutral resting look, but hover/focus use the semantic
    // --color-warning token (theme.css) instead of the pink accent — for
    // buttons sitting on warning surfaces like SecureInputWarning
    warning:
      "text-text bg-wash border-line hover:bg-warning-wash hover:border-warning focus:ring-1 focus:ring-warning",
    danger:
      "text-background bg-error border-error hover:bg-error/80 hover:border-error/80 focus:ring-1 focus:ring-error",
    "danger-ghost":
      "text-error border-transparent hover:bg-error-wash focus:bg-error-wash",
    ghost:
      "text-current border-transparent hover:bg-field focus-visible:bg-field",
  };

  const sizeClasses = {
    sm: "px-3 py-1 text-[12.5px]",
    md: "px-4 py-[6px] text-[13px]",
    lg: "px-5 py-2 text-[14px]",
  };

  return (
    <button
      className={`${baseClasses} ${variantClasses[variant]} ${sizeClasses[size]} ${className}`}
      {...props}
    >
      {children}
    </button>
  );
};
