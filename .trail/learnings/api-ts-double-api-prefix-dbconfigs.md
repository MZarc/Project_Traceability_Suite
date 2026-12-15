---
title: api.ts normalizePath double /api prefix broke DatabaseSettings db-configs
date: 2026-12-15
---

# api.ts double `/api` prefix broke the Settings → Database page

Covers: `rust-tauri/ui-src/client/src/api.ts`, `rust-tauri/ui-src/client/src/components/DatabaseSettings.tsx`

## Decided

axios builds `baseURL + url` BEFORE the custom adapter runs, so
`axios.get('/api/db-configs')` with `baseURL: '/api'` reaches the adapter as
`/api/api/db-configs`, and the route table rejected it. Every db-config action in
DatabaseSettings (list, save, test, activate, delete) failed that way while the rest
of the app kept working — the other components use absolute
`http://localhost:5000/api/…` URLs, which normalise cleanly.

`normalizePath` now strips repeated `api/` prefixes, and DatabaseSettings uses
baseURL-relative `/db-configs/…` paths. Editing a config carries `is_active` so the
active backend stays active.

## Watch out

`rust-tauri/src-tauri/ui` holds the built bundle embedded in the exe.
`ui-src/build-ui.ps1` copies without deleting, so stale hashed assets pile up
(~1.5 MB each) into the binary. Wipe `assets/`, `index.html`, `favicon*`,
`icons.svg` before copying — but keep `splash.html` and `splash-icon.png`, they
exist only there.