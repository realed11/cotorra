import { AnimatePresence, motion } from "motion/react";
import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands } from "@/bindings";
import type { InstalledApp } from "@/bindings";
import { useSettings } from "../../hooks/useSettings";
import { bindingKeys } from "../../lib/utils/keyboard";

// Where people dictate, each with the apps that stand for it. Only the ones
// installed on this Mac are shown, with their real icons, so the line always
// names apps the user has. Order within a place is preference.
const PLACES = [
  {
    id: "email",
    apps: [
      "com.apple.mail",
      "com.microsoft.Outlook",
      "com.readdle.SparkDesktop",
      "com.readdle.smartemail-Mac",
      "com.superhuman.electron",
    ],
  },
  {
    id: "web",
    apps: [
      "com.google.Chrome",
      "com.apple.Safari",
      "company.thebrowser.Browser",
      "company.thebrowser.dia",
      "com.brave.Browser",
      "org.mozilla.firefox",
      "com.microsoft.edgemac",
    ],
  },
  {
    id: "messages",
    apps: [
      "net.whatsapp.WhatsApp",
      "com.apple.MobileSMS",
      "ru.keepcoder.Telegram",
      "org.telegram.desktop",
      "com.hnc.Discord",
    ],
  },
  {
    id: "work",
    apps: [
      "com.tinyspeck.slackmacgap",
      "com.microsoft.teams2",
      "notion.id",
      "com.linear",
    ],
  },
  {
    id: "notes",
    apps: [
      "com.apple.Notes",
      "md.obsidian",
      "com.apple.iWork.Pages",
      "com.microsoft.Word",
    ],
  },
  {
    id: "code",
    apps: [
      "com.todesktop.230313mzl4w4u92",
      "com.microsoft.VSCode",
      "dev.zed.Zed",
      "com.apple.dt.Xcode",
      "com.googlecode.iterm2",
    ],
  },
] as const;

type PlaceId = (typeof PLACES)[number]["id"];

const ICONS_PER_PLACE = 3;
const ROTATE_MS = 3200;

// The word and its icons leave upwards and arrive from below, blurred, on a
// short spring; the icons follow one after another.
const SPRING = { type: "spring", stiffness: 420, damping: 34 } as const;

const useInstalledPlaces = () => {
  const [places, setPlaces] = useState<{ id: PlaceId; apps: InstalledApp[] }[]>(
    [],
  );
  useEffect(() => {
    let active = true;
    void commands
      .getInstalledApps(PLACES.flatMap((place) => [...place.apps]))
      .then((result) => {
        if (!active || result.status !== "ok") return;
        const byId = new Map(result.data.map((app) => [app.bundle_id, app]));
        setPlaces(
          PLACES.map((place) => ({
            id: place.id,
            apps: place.apps
              .map((bundle) => byId.get(bundle))
              .filter((app): app is InstalledApp => !!app?.icon)
              .slice(0, ICONS_PER_PLACE),
          })).filter((place) => place.apps.length > 0),
        );
      });
    return () => {
      active = false;
    };
  }, []);
  return places;
};

/** "Hold Fn to dictate in …", cycling through the places the user can
 *  dictate in, with the icons of their own apps. */
export const Hero: React.FC = () => {
  const { t } = useTranslation();
  const { getSetting } = useSettings();
  const places = useInstalledPlaces();
  const [index, setIndex] = useState(0);

  useEffect(() => {
    if (places.length < 2) return;
    const id = setInterval(
      () => setIndex((current) => (current + 1) % places.length),
      ROTATE_MS,
    );
    return () => clearInterval(id);
  }, [places.length]);

  const keys = bindingKeys(getSetting("bindings")?.transcribe?.current_binding);
  const place = places[index % Math.max(1, places.length)];

  return (
    <h1 className="flex min-h-[44px] flex-wrap items-center gap-x-2.5 gap-y-2 text-[26px] font-semibold tracking-[-0.02em]">
      <span>{t("home.hero.before")}</span>
      <span className="flex gap-1">
        {keys.map((key) => (
          <kbd
            key={key}
            className="rounded-[10px] bg-gradient-to-b from-mint to-[color-mix(in_srgb,var(--color-mint)_70%,var(--color-primary))] px-3 py-1 font-sans text-[21px] font-semibold text-mint-ink shadow-[inset_0_-1.5px_0_rgb(13_107_69/0.12)]"
          >
            {key.charAt(0).toUpperCase() + key.slice(1)}
          </kbd>
        ))}
      </span>
      <span>{place ? t("home.hero.in") : t("home.hero.after")}</span>
      <span className="relative inline-flex items-center">
        <AnimatePresence mode="popLayout" initial={false}>
          {place && (
            <motion.span
              key={place.id}
              className="inline-flex items-center gap-3"
              initial={{ opacity: 0, y: 14, filter: "blur(6px)" }}
              animate={{ opacity: 1, y: 0, filter: "blur(0px)" }}
              exit={{ opacity: 0, y: -14, filter: "blur(6px)" }}
              transition={{ ...SPRING, opacity: { duration: 0.18 } }}
            >
              <span className="text-primary">
                {t(`home.hero.places.${place.id}`)}
              </span>
              <span className="flex">
                {place.apps.map((app, i) => (
                  <motion.span
                    key={app.bundle_id}
                    title={app.name}
                    className="-ms-2.5 grid size-[38px] place-items-center rounded-full bg-card shadow-[0_0_0_1px_var(--color-line),0_2px_6px_rgb(16_40_30/0.08)] first:ms-0"
                    style={{ zIndex: ICONS_PER_PLACE - i }}
                    initial={{ opacity: 0, scale: 0.6 }}
                    animate={{ opacity: 1, scale: 1 }}
                    transition={{ ...SPRING, delay: 0.06 + i * 0.05 }}
                  >
                    <img
                      src={app.icon ?? undefined}
                      alt=""
                      className="size-[26px]"
                      draggable={false}
                    />
                  </motion.span>
                ))}
              </span>
            </motion.span>
          )}
        </AnimatePresence>
      </span>
    </h1>
  );
};
