import { Cancel01Icon } from "@hugeicons/core-free-icons";
import { Icon } from "../ui/Icon";
import { motion, AnimatePresence } from "motion/react";
import React, { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { useSettings } from "../../hooks/useSettings";
import { SECTIONS_CONFIG, type SettingsSection } from "../settings/sections";

interface SettingsModalProps {
  section: SettingsSection | null;
  onSectionChange: (section: SettingsSection | null) => void;
  renderSettings: (section: SettingsSection) => React.ReactNode;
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
    .map(([id, config]) => ({ id: id as SettingsSection, ...config }));

  return (
    <AnimatePresence>
      {section && (
        <motion.div
          className="fixed inset-0 z-40 flex items-center justify-center bg-[rgb(10_24_18/0.32)] p-8"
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
            className="relative flex h-full max-h-[640px] w-full max-w-[880px] overflow-hidden rounded-[20px] bg-background shadow-float"
            initial={{ opacity: 0, scale: 0.97, y: 6 }}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={{ opacity: 0, scale: 0.98 }}
            transition={{ type: "spring", stiffness: 520, damping: 38 }}
          >
            <nav className="flex w-[204px] shrink-0 flex-col gap-1 bg-sidebar p-3 pt-5">
              {sections.map(({ id, labelKey, icon: SectionIcon }) => (
                <button
                  key={id}
                  type="button"
                  className={`flex w-full items-center gap-2.5 rounded-[12px] px-3 py-2 text-start text-[14px] font-medium transition-[background-color,color] duration-150 ${
                    section === id
                      ? "bg-mint text-mint-ink"
                      : "text-ink-2 hover:bg-line hover:text-text"
                  }`}
                  onClick={() => onSectionChange(id)}
                >
                  <SectionIcon width={17} height={17} className="shrink-0" />
                  <span className="truncate">{t(labelKey)}</span>
                </button>
              ))}
            </nav>
            <div className="min-w-0 flex-1 overflow-y-auto">
              <div
                className={`flex flex-col gap-5 px-7 pb-7 pt-6 ${section === "models" ? "h-full" : ""}`}
              >
                {/* Stays put while the section scrolls, so rows never slide
                    under the close button. */}
                <h1 className="sticky top-0 z-10 -mx-7 -mt-6 bg-background px-7 pb-1 pt-6 text-[18px] font-semibold tracking-tight">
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
              className="absolute end-4 top-4 z-20 grid size-8 place-items-center rounded-full bg-field text-ink-2 transition-[background-color,color,transform] duration-150 hover:bg-line hover:text-text active:scale-95"
              onClick={() => onSectionChange(null)}
            >
              <Icon icon={Cancel01Icon} size={15} strokeWidth={2} />
            </button>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
};
