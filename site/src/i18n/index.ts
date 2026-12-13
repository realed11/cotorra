import { analytics, buildGuide, handy, license } from "../links";
import ar from "./ar";
import { privacy, type Copy, type Lang } from "./copy";
import en from "./en";
import es from "./es";
import fr from "./fr";
import hi from "./hi";
import pt from "./pt";
import zh from "./zh";

export * from "./copy";

export const copy: Record<Lang, Copy> = { en, es, fr, pt, zh, hi, ar };

/** The tag a language's pages are published under (`lang`, `hreflang`). */
export const tag: Record<Lang, string> = {
  en: "en",
  es: "es",
  fr: "fr",
  pt: "pt",
  zh: "zh-Hans",
  hi: "hi",
  ar: "ar",
};

/** A piece of copy written as HTML, with its `{links}` filled in. */
export function rich(html: string, lang: Lang) {
  const links: Record<string, string> = {
    analytics,
    handy,
    license,
    build: buildGuide(lang),
    privacy: privacy(lang),
  };
  return html.replace(/\{(\w+)\}/g, (whole, key) => links[key] ?? whole);
}

/** A sentence cut where it is said word by word. Each piece carries the space
    after it; Chinese has none, so it is cut by its own word boundaries. */
export function spoken(text: string, lang: Lang) {
  if (lang !== "zh")
    return text
      .split(" ")
      .map((word, i, all) => (i < all.length - 1 ? word + " " : word));
  const words: string[] = [];
  const segments = new Intl.Segmenter("zh", { granularity: "word" });
  for (const { segment, isWordLike } of segments.segment(text))
    if (isWordLike || !words.length) words.push(segment);
    else words[words.length - 1] += segment;
  return words;
}
