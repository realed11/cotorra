import { useTranslation } from "react-i18next";
import { BYTES_PER_MB, formatModelSize } from "@/lib/utils/format";
import type { DownloadState } from "./useOnboardingModels";

type Downloading = Extract<DownloadState, { state: "downloading" }>;

/** Formatters for a download's size, time left and speed. */
export const useDownloadWords = () => {
  const { t, i18n } = useTranslation();
  // At least a byte: formatModelSize calls 0 an unknown size.
  const bytes = (n: number) => formatModelSize(Math.max(n, 1) / BYTES_PER_MB);
  return {
    /** Never 100 before it's done. */
    percent: (d: Downloading) => Math.min(99, Math.floor(d.progress * 100)),
    /** Falls back to the catalog size until the download knows the total. */
    sizes: (d: Downloading, sizeMb: number | undefined) => ({
      done: bytes(d.downloaded),
      total: d.total > 0 ? bytes(d.total) : formatModelSize(sizeMb),
    }),
    time: (etaSeconds: number | null) => {
      if (etaSeconds == null) return null;
      const minutes = etaSeconds >= 60;
      return new Intl.NumberFormat(i18n.language, {
        style: "unit",
        unit: minutes ? "minute" : "second",
        unitDisplay: "short",
      }).format(Math.ceil(minutes ? etaSeconds / 60 : etaSeconds));
    },
    speed: (bytesPerSec: number | null) =>
      bytesPerSec == null
        ? null
        : t("modelSelector.downloadSpeed", {
            speed: (bytesPerSec / BYTES_PER_MB).toFixed(1),
          }),
  };
};
