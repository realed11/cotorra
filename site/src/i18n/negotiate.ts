// Which language the page at `/` is shown in.
//
// The visitor's browser says which languages they read, in order
// (`Accept-Language`, which follows the system or browser language). The first
// of them the site has wins; a language without a page of its own takes the
// one its readers follow best (Catalan reads Spanish). Only when none of them
// is ours, English included, does the country of the request decide, and
// English is what is left. A request that names no language at all is a
// crawler or a link preview, not a reader: it gets English wherever its
// server is, so a shared link looks the same to everyone. A page asked for by
// its own address (`/fr/`) is never negotiated.

// Vercel compiles this file with the middleware under Node's module
// resolution, which wants the extension written out.
import { langs, type Lang } from "./copy.js";

/** Languages with no page, and the one of ours their readers follow. */
const nearest: Record<string, Lang> = {
  ca: "es",
  gl: "es",
  eu: "es",
  ast: "es",
  oc: "fr",
  yue: "zh",
  wuu: "zh",
  bho: "hi",
  mai: "hi",
  awa: "hi",
};

/** Where a language of ours is the one most people read. India is not
    here: its readers of other languages follow English better than Hindi. */
const countries: Partial<Record<Lang, string>> = {
  es: "ES MX AR CO CL PE VE EC GT CU BO DO HN PY SV NI CR PA UY PR GQ",
  fr: "FR MC SN CI ML BF NE TG BJ GA CG CD CM MG GN TD HT",
  pt: "BR PT AO MZ CV GW ST",
  zh: "CN",
  ar: "SA EG AE DZ MA IQ SD SY YE JO TN LY LB OM KW QA BH PS MR",
};

const ours = (code: string): Lang | undefined =>
  (langs as readonly string[]).includes(code) ? (code as Lang) : nearest[code];

/** The tags of an `Accept-Language` header, most wanted first. */
function wanted(header: string) {
  return header
    .split(",")
    .map((part, place) => {
      const [name, ...params] = part.trim().split(";");
      const q = params.map((param) => param.trim().match(/^q=(.+)$/i)?.[1])[0];
      const weight = q === undefined ? 1 : Number(q);
      return { name: name.trim().toLowerCase(), weight, place };
    })
    .filter(({ name, weight }) => name && name !== "*" && weight > 0)
    .sort((a, b) => b.weight - a.weight || a.place - b.place)
    .map(({ name }) => name);
}

export function pick(
  acceptLanguage: string | null | undefined,
  country?: string | null,
): Lang {
  const names = wanted(acceptLanguage ?? "");
  if (!names.length) return "en";
  for (const name of names) {
    const lang = ours(name) ?? ours(name.split("-")[0]);
    if (lang) return lang;
  }
  const code = country?.toUpperCase();
  if (code)
    for (const lang of langs)
      if (countries[lang]?.split(" ").includes(code)) return lang;
  return "en";
}
