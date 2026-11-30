import React from "react";

interface SettingContainerProps {
  title: string;
  description: string;
  children: React.ReactNode;
  /** Kept for callers; the description is always shown under the title. */
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
  layout?: "horizontal" | "stacked";
  disabled?: boolean;
  /** Kept for callers; there is no tooltip any more. */
  tooltipPosition?: "top" | "bottom";
  /** Horizontal only: the control takes the row's free width, for content that fits itself to it. */
  grow?: boolean;
}

/** One settings row: a title, a line of grey explanation under it, and the
 *  control on the right. Rows sit in a SettingsGroup, between hairlines;
 *  nothing frames a row, grouped or not. */
export const SettingContainer: React.FC<SettingContainerProps> = ({
  title,
  description,
  children,
  grouped = false,
  layout = "horizontal",
  disabled = false,
  grow = false,
}) => {
  // A row outside a group still reads as one: hairlines, never a card.
  const frame = grouped ? "" : " border-y border-line";
  const dim = disabled ? " opacity-50" : "";

  const text = (
    <>
      <h3 className={`text-[14px] font-medium leading-snug${dim}`}>{title}</h3>
      {description && (
        <p
          className={`mt-0.5 select-text text-[12.5px] leading-snug text-ink-2${dim}`}
        >
          {description}
        </p>
      )}
    </>
  );

  if (layout === "stacked") {
    return (
      <div className={`py-3.5${frame}`}>
        <div className="mb-2.5">{text}</div>
        <div className="w-full">{children}</div>
      </div>
    );
  }

  return (
    <div
      className={`flex min-h-[60px] items-center justify-between gap-6 py-3${frame}`}
    >
      <div className={grow ? "max-w-[58%] shrink-0" : "min-w-0 max-w-[62%]"}>
        {text}
      </div>
      <div
        className={
          grow
            ? "relative flex min-w-0 flex-1 justify-end"
            : "relative shrink-0"
        }
      >
        {children}
      </div>
    </div>
  );
};
