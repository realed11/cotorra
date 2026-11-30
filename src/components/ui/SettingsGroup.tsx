import React from "react";

interface SettingsGroupProps {
  title?: string;
  description?: string;
  children: React.ReactNode;
}

/** A labelled section of settings rows, straight on the page: a heading,
 *  then the rows between hairlines. No card around it. */
export const SettingsGroup: React.FC<SettingsGroupProps> = ({
  title,
  description,
  children,
}) => {
  return (
    <section>
      {title && (
        <div className="pb-2">
          <h2 className="text-[12.5px] font-medium text-ink-3">{title}</h2>
          {description && (
            <p className="mt-0.5 text-[12.5px] text-ink-2">{description}</p>
          )}
        </div>
      )}
      <div className="divide-y divide-line border-y border-line">
        {children}
      </div>
    </section>
  );
};
