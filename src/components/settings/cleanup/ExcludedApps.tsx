import React, { useState } from "react";
import { useTranslation } from "react-i18next";
import { Cancel01Icon } from "@hugeicons/core-free-icons";
import { commands, type ExcludedApp } from "@/bindings";
import { SettingsGroup } from "@/components/ui";
import { Dropdown } from "../../ui/Dropdown";
import { Icon } from "../../ui/Icon";
import { useSettings } from "../../../hooks/useSettings";

const removeButton =
  "grid size-7 shrink-0 cursor-pointer place-items-center rounded-full text-ink-3 transition-colors duration-150 hover:bg-field hover:text-text focus:outline-none focus-visible:ring-2 focus-visible:ring-primary/40";

/** The apps whose content the context never reads: one row each, and a menu
 *  of the apps open now to add one. */
export const ExcludedApps: React.FC<{ disabled: boolean }> = ({
  disabled,
}) => {
  const { t } = useTranslation();
  const { getSetting, updateSetting } = useSettings();
  const [running, setRunning] = useState<ExcludedApp[]>([]);
  const excluded = getSetting("context_excluded_apps") ?? [];

  const loadRunning = async () => {
    const result = await commands.getRunningApps();
    if (result.status === "ok") setRunning(result.data);
  };

  const add = (bundleId: string) => {
    const app = running.find((candidate) => candidate.bundle_id === bundleId);
    if (app) updateSetting("context_excluded_apps", [...excluded, app]);
  };

  const remove = (bundleId: string) =>
    updateSetting(
      "context_excluded_apps",
      excluded.filter((app) => app.bundle_id !== bundleId),
    );

  const options = running
    .filter((app) => !excluded.some((e) => e.bundle_id === app.bundle_id))
    .map((app) => ({ value: app.bundle_id, label: app.name }));

  return (
    <SettingsGroup
      title={t("cleanup.excluded.title")}
      description={t("cleanup.excluded.description")}
    >
      {excluded.map((app) => (
        <div
          key={app.bundle_id}
          className="flex min-h-[48px] items-center justify-between gap-3 py-2.5"
        >
          <div className="min-w-0">
            <p className="truncate text-[14px] font-medium leading-snug">
              {app.name}
            </p>
            <p className="truncate text-[12.5px] leading-snug text-ink-3">
              {app.bundle_id}
            </p>
          </div>
          <button
            type="button"
            onClick={() => remove(app.bundle_id)}
            title={t("cleanup.excluded.remove", { app: app.name })}
            aria-label={t("cleanup.excluded.remove", { app: app.name })}
            className={removeButton}
          >
            <Icon icon={Cancel01Icon} size={14} strokeWidth={2} />
          </button>
        </div>
      ))}
      <div className="flex min-h-[48px] items-center py-2.5">
        <Dropdown
          options={options}
          selectedValue={null}
          onSelect={add}
          onOpen={loadRunning}
          placeholder={t("cleanup.excluded.add")}
          disabled={disabled}
          tone="neutral"
          className="w-64"
        />
      </div>
    </SettingsGroup>
  );
};
