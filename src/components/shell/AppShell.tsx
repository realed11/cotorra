import {
  Book02Icon,
  CpuIcon,
  DashboardSquare01Icon,
  FlashIcon,
  InboxIcon,
  Mic01Icon,
  QuillWrite02Icon,
  Settings02Icon,
} from "@hugeicons/core-free-icons";
import React from "react";
import { useTranslation } from "react-i18next";
import CotorraWordmark from "../icons/CotorraWordmark";
import { Icon, type IconSvgElement } from "../ui/Icon";
import { SettingsModal } from "./SettingsModal";
import type { SettingsSection } from "../settings/sections";

export type Page = "home" | "dictations" | "style" | "dictionary" | "shortcuts";

interface NavEntry {
  labelKey: string;
  icon: IconSvgElement;
  /** A page of the window, or the settings section the entry opens. */
  page?: Page;
  settings?: SettingsSection;
}

// What you did, how Cotorra writes for you, and what runs on this Mac. The
// last group opens the matching settings: they have one home, not two.
const GROUPS: { labelKey?: string; entries: NavEntry[] }[] = [
  {
    entries: [
      { page: "home", labelKey: "shell.nav.home", icon: DashboardSquare01Icon },
      { page: "dictations", labelKey: "shell.nav.dictations", icon: InboxIcon },
    ],
  },
  {
    labelKey: "shell.groups.voice",
    entries: [
      { page: "style", labelKey: "shell.nav.style", icon: QuillWrite02Icon },
      {
        page: "dictionary",
        labelKey: "shell.nav.dictionary",
        icon: Book02Icon,
      },
      { page: "shortcuts", labelKey: "shell.nav.shortcuts", icon: FlashIcon },
    ],
  },
  {
    labelKey: "shell.groups.mac",
    entries: [
      { settings: "models", labelKey: "shell.nav.models", icon: CpuIcon },
      { settings: "general", labelKey: "shell.nav.input", icon: Mic01Icon },
    ],
  },
];

interface AppShellProps {
  page: Page;
  onPageChange: (page: Page) => void;
  /** Open on this settings section; null keeps the modal closed. */
  settingsSection: SettingsSection | null;
  onSettingsSectionChange: (section: SettingsSection | null) => void;
  renderSettings: (section: SettingsSection) => React.ReactNode;
  /** The model in use and anything that needs attention, above Settings. */
  status?: React.ReactNode;
  children: React.ReactNode;
}

const navItem = (active: boolean) =>
  `flex h-8 w-full items-center gap-2.5 rounded-[10px] px-2.5 text-[13.5px] transition-[background-color,color,transform] duration-150 active:scale-[0.98] ${
    active
      ? "bg-mint font-semibold text-mint-ink"
      : "font-medium text-ink-2 hover:bg-line hover:text-text"
  }`;

/** The main window: a pale frame with the sections in groups, and one page
 *  lifted off it, with its content straight on it: no cards. Settings open as a modal. */
export const AppShell: React.FC<AppShellProps> = ({
  page,
  onPageChange,
  settingsSection,
  onSettingsSectionChange,
  renderSettings,
  status,
  children,
}) => {
  const { t } = useTranslation();

  return (
    <div className="flex h-screen cursor-default select-none bg-sidebar p-2 ps-0">
      <aside className="flex w-[212px] shrink-0 flex-col px-2.5 pb-0.5 pt-11">
        <CotorraWordmark width={112} className="mb-4 ms-2" />
        <nav className="flex flex-col gap-0.5">
          {GROUPS.map((group, index) => (
            <React.Fragment key={group.labelKey ?? index}>
              {group.labelKey && (
                <div className="px-2.5 pb-1.5 pt-4 font-mono text-[10px] font-semibold uppercase tracking-[0.1em] text-ink-3">
                  {t(group.labelKey)}
                </div>
              )}
              {group.entries.map(
                ({ labelKey, icon, page: target, settings }) => {
                  const active = target !== undefined && page === target;
                  return (
                    <button
                      key={labelKey}
                      type="button"
                      className={navItem(active)}
                      onClick={() =>
                        target
                          ? onPageChange(target)
                          : onSettingsSectionChange(settings ?? "general")
                      }
                    >
                      <Icon icon={icon} strokeWidth={active ? 1.9 : 1.6} />
                      {t(labelKey)}
                    </button>
                  );
                },
              )}
            </React.Fragment>
          ))}
        </nav>
        <div className="flex-1" />
        {status}
        <button
          type="button"
          className={navItem(false)}
          onClick={() => onSettingsSectionChange("general")}
        >
          <Icon icon={Settings02Icon} />
          {t("shell.nav.settings")}
        </button>
      </aside>

      <main className="flex min-w-0 flex-1 flex-col overflow-hidden rounded-[14px] bg-background shadow-frame">
        <div className="min-h-0 flex-1 overflow-y-auto">
          <div className="mx-auto w-full max-w-[900px] px-10 pb-12 pt-9">
            {children}
          </div>
        </div>
      </main>

      <SettingsModal
        section={settingsSection}
        onSectionChange={onSettingsSectionChange}
        renderSettings={renderSettings}
      />
    </div>
  );
};
