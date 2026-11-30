import React from "react";

/** What a page opens with: its name, one line about it, and the page's own
 *  controls at the far end. Plain text on the page, nothing around it. */
export const PageHeader: React.FC<{
  title: string;
  subtitle?: string;
  children?: React.ReactNode;
}> = ({ title, subtitle, children }) => (
  <header className="mb-8 flex items-start gap-6">
    <div className="min-w-0 flex-1">
      <h1 className="text-[22px] font-semibold tracking-tight">{title}</h1>
      {subtitle && <p className="mt-1 text-[14.5px] text-ink-2">{subtitle}</p>}
    </div>
    {children}
  </header>
);
