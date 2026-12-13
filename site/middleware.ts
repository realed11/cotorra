// Serves `/` in the visitor's language.
//
// Vercel runs this before the cache for the home address alone. Every
// language has a page of its own (`/es/`, `/fr/`...); this shows the right
// one without changing the address, so there is nothing for the visitor to
// pick. `src/i18n/negotiate.ts` holds the choice and its tests. A request
// without a language to go by (a crawler, a link preview) gets English.
// It does not run under `astro dev` or `astro preview`, where `/` is English.

import { next, rewrite } from "@vercel/functions";
import { pick } from "./src/i18n/negotiate.js";

export const config = { matcher: "/" };

export default function middleware(request: Request) {
  const lang = pick(
    request.headers.get("accept-language"),
    request.headers.get("x-vercel-ip-country"),
  );
  const headers = { "Content-Language": lang, Vary: "Accept-Language" };
  if (lang === "en") return next({ headers });
  return rewrite(new URL(`/${lang}/`, request.url), { headers });
}
