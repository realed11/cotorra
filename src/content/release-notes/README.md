# Release Notes

Cotorra has no release notes yet, so What's New shows nothing. Add a note as a
Markdown file named by the app version it belongs to:

```text
src/content/release-notes/0.2.0.md
```

After an update, the app shows the highest bundled note newer than the
persisted `whats_new_last_seen_version` and not newer than the running app
version, unless the user turned What's New off in About. Debug → What's New
previews the latest one.

Keep these files to the headline changes a user would notice. Notes support
paragraphs, headings, lists, links, code, quotes, separators, hard line breaks,
and local images under `/release-notes/...`. Raw HTML is ignored before
rendering.

A link opens in the browser only if its exact address is listed under
`opener:allow-open-url` in `src-tauri/capabilities/default.json` (and in the
test in `src-tauri/src/window_permissions.rs`). Add each address a note links
to.

Place image assets in `public/release-notes/{version}/` and reference them from
Markdown with absolute paths:

```md
![The new indicator](/release-notes/0.2.0/indicator.png)
```
