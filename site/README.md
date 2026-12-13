# Cotorra website

Astro generates a static site in `dist/`. The English pages are at `/` and
`/privacy/`. The Spanish pages are at `/es/` and `/es/privacidad/`.

Run these commands from `site/` with Bun and Node 22.23.4 or newer.

```sh
bun install --frozen-lockfile
bun run dev
```

To check a change, run `bun run check` and `bun run build`. Use
`bun run preview` to inspect the generated site. The dictation demo plays a
scripted example. Test pause and resume, reduced motion and the static result
with JavaScript off. It never requests microphone access.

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
