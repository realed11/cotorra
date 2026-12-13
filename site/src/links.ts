import type { Lang } from "./i18n/copy";

export const repo = "https://github.com/realed11/cotorra";
export const license = repo + "/blob/main/LICENSE";
export const author = "https://github.com/realed11";
export const handy = "https://github.com/cjpais/Handy";
export const analytics = "https://vercel.com/docs/analytics/privacy-policy";
export const buildGuide = (lang: Lang) =>
  lang === "es" ? repo + "/blob/main/README.es.md#compilar" : repo + "#build";

/** The disk image of the latest release, under a name that never changes. */
export const dmg = repo + "/releases/latest/download/Cotorra.dmg";
/** Where Homebrew gets the app from. Its page says how to install it, and
    is where the download buttons lead: the owner would rather not have a
    click start a download. */
export const tap = "https://github.com/realed11/homebrew-cotorra";
/** The cask's full name, which Homebrew installs without adding the tap. */
export const brew = "brew install --cask realed11/cotorra/cotorra";
