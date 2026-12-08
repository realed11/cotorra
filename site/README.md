# The public site

Plain HTML, one stylesheet and one small script: no build step. English at the
root, Spanish under `es/`. To look at it:

```bash
python3 -m http.server --directory site 4000
```

It is not published anywhere yet. Before it is:

- The download buttons point at the repository's latest release, which does
  not exist while the repository is private.
- Every claim on the pages has to stay true of the app. The model sizes come
  from `src-tauri/src/catalog/catalog.json` and `src-tauri/src/cleanup/models.rs`,
  and the list of times the app goes online from the hosts named in
  `src-tauri/src`.
