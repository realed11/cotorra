import React from "react";

interface SettingsGroupProps {
  title?: string;
  description?: string;
  children: React.ReactNode;
}

/** A labelled card of settings rows separated by hairlines. */
export const SettingsGroup: React.FC<SettingsGroupProps> = ({
  title,
  description,
  children,
}) => {
  return (
    <div className="space-y-2">
      {title && (
        <div className="px-1">
          <h2 className="text-[13px] text-ink-2">{title}</h2>
          {description && (
            <p className="mt-0.5 text-[12.5px] text-ink-3">{description}</p>
          )}
        </div>
      )}
      <div className="overflow-visible rounded-[14px] border border-line bg-background">
        <div className="divide-y divide-line">{children}</div>
      </div>
    </div>
  );
};
