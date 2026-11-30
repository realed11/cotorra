import {
  BookBookmarkIcon,
  GearSixIcon,
  HouseIcon,
  LightningIcon,
  PenNibIcon,
} from "@phosphor-icons/react";
import React, { useState } from "react";
import { useTranslation } from "react-i18next";
import CotorraWordmark from "../icons/CotorraWordmark";
import { SettingsModal } from "./SettingsModal";
import type { SidebarSection } from "../Sidebar";

export type Page = "home" | "style" | "dictionary" | "shortcuts";

const PAGES = [
  { id: "home", labelKey: "shell.nav.home", icon: HouseIcon },
  { id: "style", labelKey: "shell.nav.style", icon: PenNibIcon },
  {
    id: "dictionary",
    labelKey: "shell.nav.dictionary",
    icon: BookBookmarkIcon,
  },
  { id: "shortcuts", labelKey: "shell.nav.shortcuts", icon: LightningIcon },
] as const;

interface AppShellProps {
  page: Page;
  onPageChange: (page: Page) => void;
  /** Open on this settings section; null keeps the modal closed. */
  settingsSection: SidebarSection | null;
  onSettingsSectionChange: (section: SidebarSection | null) => void;
  renderSettings: (section: SidebarSection) => React.ReactNode;
  /** Shown under the page, inside the panel. */
  footer?: React.ReactNode;
  children: React.ReactNode;
}

/** The main window: a tinted sidebar and one rounded panel that holds the
 *  page. Settings open as a modal over it. The layout follows Willow's. */
export const AppShell: React.FC<AppShellProps> = ({
  page,
  onPageChange,
  settingsSection,
  onSettingsSectionChange,
  renderSettings,
  footer,
  children,
}) => {
  const { t } = useTranslation();
  const [pressed, setPressed] = useState<string | null>(null);

  const item = (active: boolean) =>
    `flex w-full items-center gap-2.5 rounded-[9px] px-2.5 py-[7px] text-[14.5px] font-medium transition-[background-color,transform] duration-150 ${
      active ? "bg-line text-text" : "text-text/85 hover:bg-wash"
    }`;

  return (
    <div className="flex h-screen cursor-default select-none bg-wash p-2 ps-0">
      <aside className="flex w-[186px] shrink-0 flex-col px-2.5 pb-1 pt-11">
        <CotorraWordmark width={118} className="mb-5 ms-1.5" />
        <nav className="flex flex-col gap-0.5">
          {PAGES.map(({ id, labelKey, icon: Icon }) => (
            <button
              key={id}
              type="button"
              className={item(page === id)}
              style={{ transform: pressed === id ? "scale(0.98)" : undefined }}
              onPointerDown={() => setPressed(id)}
              onPointerUp={() => setPressed(null)}
              onPointerLeave={() => setPressed(null)}
              onClick={() => onPageChange(id)}
            >
              <Icon size={18} weight={page === id ? "fill" : "regular"} />
              {t(labelKey)}
            </button>
          ))}
        </nav>
        <div className="flex-1" />
        <button
          type="button"
          className={item(false)}
          onClick={() => onSettingsSectionChange("general")}
        >
          <GearSixIcon size={18} />
          {t("shell.nav.settings")}
        </button>
      </aside>

      <main className="flex min-w-0 flex-1 flex-col overflow-hidden rounded-[14px] border border-line bg-background shadow-[0_1px_3px_rgb(0_0_0/0.06)]">
        <div className="min-h-0 flex-1 overflow-y-auto">
          <div className="mx-auto w-full max-w-[860px] px-10 pb-10 pt-9">
            {children}
          </div>
        </div>
        {footer}
      </main>

      <SettingsModal
        section={settingsSection}
        onSectionChange={onSettingsSectionChange}
        renderSettings={renderSettings}
      />
    </div>
  );
};
