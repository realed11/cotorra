import React, { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../../ui/Button";
import { Input } from "../../ui/Input";

interface ApiKeyFieldProps {
  /** Whether the Keychain has a key for this provider. The key itself never
   *  reaches the window. */
  saved: boolean;
  /** Resolves to whether the key was kept, so a refused one stays typed. */
  onSave: (key: string) => Promise<boolean>;
  onRemove: () => void;
  disabled: boolean;
}

/** Where a provider's key is typed. It empties once the key is kept; typing
 *  another replaces it. Mount one per provider (`key`), so what was typed for
 *  one is never saved for the next. */
export const ApiKeyField: React.FC<ApiKeyFieldProps> = ({
  saved,
  onSave,
  onRemove,
  disabled,
}) => {
  const { t } = useTranslation();
  const [typed, setTyped] = useState("");

  const save = async () => {
    const key = typed.trim();
    if (key && (await onSave(key))) setTyped("");
  };

  return (
    <>
      <Input
        type="password"
        value={typed}
        onChange={(event) => setTyped(event.target.value)}
        onBlur={() => void save()}
        autoComplete="off"
        aria-label={t("settings.postProcessing.api.apiKey.title")}
        placeholder={
          saved
            ? t("settings.postProcessing.api.apiKey.saved")
            : t("settings.postProcessing.api.apiKey.placeholder")
        }
        variant="compact"
        disabled={disabled}
        className="flex-1 min-w-[320px]"
      />
      {saved && (
        <Button
          variant="secondary"
          size="sm"
          onClick={onRemove}
          disabled={disabled}
        >
          {t("settings.postProcessing.api.apiKey.remove")}
        </Button>
      )}
    </>
  );
};
