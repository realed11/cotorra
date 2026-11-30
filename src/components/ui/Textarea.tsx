import React from "react";

interface TextareaProps
  extends React.TextareaHTMLAttributes<HTMLTextAreaElement> {
  variant?: "default" | "compact";
}

export const Textarea: React.FC<TextareaProps> = ({
  className = "",
  variant = "default",
  ...props
}) => {
  const baseClasses =
    "text-[13px] leading-relaxed bg-field rounded-[12px] text-start outline-none select-text placeholder:text-ink-3 transition-[background-color,box-shadow] duration-150 hover:bg-line focus:bg-card focus:shadow-[0_0_0_1.5px_var(--color-primary)] resize-y";

  const variantClasses = {
    default: "px-3.5 py-2.5 min-h-[100px]",
    compact: "px-3 py-2 min-h-[80px]",
  };

  return (
    <textarea
      className={`${baseClasses} ${variantClasses[variant]} ${className}`}
      {...props}
    />
  );
};
