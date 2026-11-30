import {
  Book02Icon,
  FlashIcon,
  Home01Icon,
  QuillWrite02Icon,
  Settings02Icon,
} from "@hugeicons/core-free-icons";
import React from "react";
import { useTranslation } from "react-i18next";
import CotorraWordmark from "../icons/CotorraWordmark";
import { Icon } from "../ui/Icon";
import { SettingsModal } from "./SettingsModal";
import type { SidebarSection } from "../Sidebar";

export type Page = "home" | "style" | "dictionary" | "shortcuts";

const PAGES = [
  { id: "home", labelKey: "shell.nav.home", icon: Home01Icon },
  { id: "style", labelKey: "shell.nav.style", icon: QuillWrite02Icon },
  { id: "dictionary", labelKey: "shell.nav.dictionary", icon: Book02Icon },
  { id: "shortcuts", labelKey: "shell.nav.shortcuts", icon: FlashIcon },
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

const navItem = (active: boolean) =>
  `flex w-full items-center gap-2.5 rounded-[12px] px-3 py-2 text-[14.5px] font-medium transition-[background-color,color,transform] duration-150 active:scale-[0.98] ${
    active
      ? "bg-mint text-mint-ink"
      : "text-ink-2 hover:bg-line hover:text-text"
  }`;

/** The main window, in the Menta design system: a pale frame with the
 *  sections, and one white page lifted off it. Settings open as a modal. */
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

  return (
    <div className="flex h-screen cursor-default select-none bg-sidebar p-2 ps-0">
      <aside className="flex w-[196px] shrink-0 flex-col px-3 pb-1 pt-11">
        <CotorraWordmark width={118} className="mb-5 ms-1.5" />
        <nav className="flex flex-col gap-1">
          {PAGES.map(({ id, labelKey, icon }) => (
            <button
              key={id}
              type="button"
              className={navItem(page === id)}
              onClick={() => onPageChange(id)}
            >
              <Icon icon={icon} strokeWidth={page === id ? 1.9 : 1.6} />
              {t(labelKey)}
            </button>
          ))}
        </nav>
        <div className="flex-1" />
        <button
          type="button"
          className={navItem(false)}
          onClick={() => onSettingsSectionChange("general")}
        >
          <Icon icon={Settings02Icon} />
          {t("shell.nav.settings")}
        </button>
      </aside>

      <main className="flex min-w-0 flex-1 flex-col overflow-hidden rounded-[16px] bg-background shadow-frame">
        <div className="min-h-0 flex-1 overflow-y-auto">
          <div className="mx-auto w-full max-w-[880px] px-10 pb-10 pt-9">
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
