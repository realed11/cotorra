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

## Before launch

- The Mac button is disabled. Once a signed, notarised DMG is public, link it
  from `src/components/Home.astro`. Check the repository URL, the model credits,
  the build instructions and the privacy pages in both languages.
- The model sizes come from `src-tauri/src/catalog/catalog.json` and
  `src-tauri/src/cleanup/models.rs` in the app.
- Vercel Web Analytics is included only when the build environment has
  `VERCEL_ENV=production`. Enable it in the hosting project at launch.
  Fonts and icons are bundled locally.
