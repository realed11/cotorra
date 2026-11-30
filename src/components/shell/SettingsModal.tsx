import { XIcon } from "@phosphor-icons/react";
import { motion, AnimatePresence } from "motion/react";
import React, { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { useSettings } from "../../hooks/useSettings";
import { SECTIONS_CONFIG, type SidebarSection } from "../Sidebar";

interface SettingsModalProps {
  section: SidebarSection | null;
  onSectionChange: (section: SidebarSection | null) => void;
  renderSettings: (section: SidebarSection) => React.ReactNode;
}

/** Settings, as a modal over the dimmed window with its own list of sections. */
export const SettingsModal: React.FC<SettingsModalProps> = ({
  section,
  onSectionChange,
  renderSettings,
}) => {
  const { t } = useTranslation();
  const { settings } = useSettings();

  useEffect(() => {
    if (!section) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onSectionChange(null);
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [section, onSectionChange]);

  const sections = Object.entries(SECTIONS_CONFIG)
    .filter(([, config]) => config.enabled(settings))
    .map(([id, config]) => ({ id: id as SidebarSection, ...config }));

  return (
    <AnimatePresence>
      {section && (
        <motion.div
          className="fixed inset-0 z-40 flex items-center justify-center bg-black/35 p-8"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0.15 }}
          onPointerDown={(event) => {
            if (event.target === event.currentTarget) onSectionChange(null);
          }}
        >
          <motion.div
            role="dialog"
            aria-modal="true"
            aria-label={t("shell.nav.settings")}
            className="relative flex h-full max-h-[620px] w-full max-w-[860px] overflow-hidden rounded-[18px] bg-background shadow-[0_24px_60px_rgb(0_0_0/0.28)]"
            initial={{ opacity: 0, scale: 0.97, y: 6 }}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={{ opacity: 0, scale: 0.98 }}
            transition={{ type: "spring", stiffness: 520, damping: 38 }}
          >
            <nav className="flex w-[196px] shrink-0 flex-col gap-0.5 border-e border-line p-3 pt-5">
              {sections.map(({ id, labelKey, icon: Icon }) => (
                <button
                  key={id}
                  type="button"
                  className={`flex w-full items-center gap-2.5 rounded-[9px] px-2.5 py-[7px] text-start text-[14px] font-medium transition-colors duration-150 ${
                    section === id
                      ? "bg-wash text-text"
                      : "text-text/85 hover:bg-wash"
                  }`}
                  onClick={() => onSectionChange(id)}
                >
                  <Icon width={17} height={17} className="shrink-0" />
                  <span className="truncate">{t(labelKey)}</span>
                </button>
              ))}
            </nav>
            <div className="min-w-0 flex-1 overflow-y-auto">
              <div
                className={`flex flex-col gap-5 px-7 pb-7 pt-6 ${section === "models" ? "h-full" : ""}`}
              >
                <h1 className="text-[18px] font-semibold tracking-tight">
                  {t(SECTIONS_CONFIG[section].labelKey)}
                </h1>
                <div className="flex min-h-0 flex-1 flex-col items-center gap-4">
                  {renderSettings(section)}
                </div>
              </div>
            </div>
            <button
              type="button"
              aria-label={t("shell.close")}
              className="absolute end-4 top-4 grid size-7 place-items-center rounded-full bg-wash text-text/80 transition-[background-color,transform] duration-150 hover:bg-line active:scale-95"
              onClick={() => onSectionChange(null)}
            >
              <XIcon size={13} weight="bold" />
            </button>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
};
