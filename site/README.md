# Cotorra website

Astro generates a static site in `dist/`, in seven languages: English at `/`
and `/privacy/`, Spanish at `/es/` and `/es/privacidad/`, and French,
Portuguese, Chinese, Hindi and Arabic at `/<code>/` and `/<code>/privacy/`.

Run these commands from `site/` with Bun and Node 22.23.4 or newer.

```sh
bun install --frozen-lockfile
bun run dev
```

To check a change, run `bun run check`, `bun run test` and `bun run build`. Use
`bun run preview` to inspect the generated site.

## Languages

Each language is one file in `src/i18n/`, typed by `Copy` in `copy.ts`. To add
one, write its file, add its code to `langs` in `copy.ts` and to `copy` and
`tag` in `index.ts`, and name the countries that read it in `negotiate.ts`.

- **A page shows only what the app does in its language.** The scenes are
  optional in `Copy`: Chinese has no cleanup examples because the cleanup does
  not run on Chinese text, and only English and Spanish show the spoken
  commands. Before an example sentence goes in, run it through the app (a debug
  build's `cotorra --clean-text FILE --json`, with the page's vocabulary or
  names) and write what it pasted. The tone samples are the exception: they
  follow the examples on the app's own Tone page, which the cleanup model does
  not always reproduce to the letter.
- **The model lines name what setup recommends** for that language
  (`catalog.recommend` in `@handy-computer/models`), and a language whose best
  model errs on more than one word in five gets no page: Bengali was written
  and dropped for that reason.
- **There is no language picker.** `middleware.ts` serves `/` in the visitor's
  language: the first language of `Accept-Language` the site has, then the
  country of the request, then English (`src/i18n/negotiate.ts`, with its
  tests). A request that names no language is a crawler or a link preview and
  gets English. The address stays `/`, and a page asked for by its own address
  (`/fr/`) is never changed. The middleware runs on Vercel only: `bun run dev`
  and `bun run preview` always show English at `/`. A preview deployment sits
  behind Vercel's login, so check the negotiation on production with
  `curl -H "Accept-Language: fr" -D - -o /dev/null https://cotorra-mac.vercel.app/`
  and read `content-language`.
- Arabic is right to left: use logical properties (`inset-inline-start`,
  `padding-inline`) and multiply a horizontal offset by `var(--dir)`.
- Inter draws Latin only. Chinese, Hindi and Arabic use the system's fonts,
  with no letter-spacing and more room between lines (`base.css`).

## Animated scenes

The home page explains each feature with a short scripted scene instead of
text. None of them requests microphone access. `src/scripts/scenes.ts` plays
them and documents the markup: a scene lists how long each step lasts in
`data-steps`, and an element inside it carries the steps it shows in as
`data-at`. `src/styles/motion.css` holds the shared pieces (the window, the
indicator, how a part comes in).

The styles hide or move something only while `<html>` has the class `anim`. The
page sets it before the first paint when motion is allowed, and removes it if
the script never loads. Without it every scene shows its result, so after a
change to a scene test three things: pause and resume, reduced motion, and the
page with JavaScript off. The tone, format and model pickers are radio buttons
and must keep working from the keyboard in all three.

Astro's HTML compression drops a line break between an expression and a tag,
so write the space between them as `{" "}`.

## Deployment

Deploy the `site/` directory to the Cotorra project on Vercel. The production
URL is [cotorra-mac.vercel.app](https://cotorra-mac.vercel.app/). If the domain
changes, update `astro.config.mjs`, `public/robots.txt` and both project READMEs.
The canonical URLs and sitemap use the Astro site setting.

- The download buttons lead to the Homebrew tap's page (`tap` in
  `src/links.ts`) rather than start a download. The install section gives the
  cask's line (`brew`) and, as its second way, the disk image of the latest
  GitHub release under a name without the version (`dmg`). Every release must
  carry the image as `Cotorra.dmg` too, or that link breaks:
  `scripts/release.sh` makes that copy and prints what to change in the tap.
- The model sizes come from `src-tauri/src/catalog/catalog.json` and
  `src-tauri/src/cleanup/models.rs` in the app.
- Vercel Web Analytics is included only when the build environment has
  `VERCEL_ENV=production`. Fonts and icons are bundled locally.
- The two Summary screenshots use fictional dictations and statistics. Keep
  personal recordings, app data and provider keys out of published assets.
