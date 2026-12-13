# Cotorra website

Astro generates a static site in `dist/`. The English pages are at `/` and
`/privacy/`. The Spanish pages are at `/es/` and `/es/privacidad/`.

Run these commands from `site/` with Bun and Node 22.23.4 or newer.

```sh
bun install --frozen-lockfile
bun run dev
```

To check a change, run `bun run check` and `bun run build`. Use
`bun run preview` to inspect the generated site.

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

- GitHub and the build guide are the current installation paths. Once a signed,
  notarised DMG is public, link it from `src/components/Home.astro` and update
  the two READMEs. Verify the download from both language versions.
- The model sizes come from `src-tauri/src/catalog/catalog.json` and
  `src-tauri/src/cleanup/models.rs` in the app.
- Vercel Web Analytics is included only when the build environment has
  `VERCEL_ENV=production`. Fonts and icons are bundled locally.
- The two Summary screenshots use fictional dictations and statistics. Keep
  personal recordings, app data and provider keys out of published assets.
