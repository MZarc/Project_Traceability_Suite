## UI source (React + Tailwind)

This folder holds the source of the app's user interface — the same React 19 +
TypeScript + Tailwind v4 client the original version shipped. It is a **build
input**, not part of the running application: Vite compiles it once into plain
HTML/CSS/JS, and that static bundle is copied into `../src-tauri/ui/` where Tauri
embeds it in the `.exe`.

The shipped executable contains **no Node, no TypeScript and no Electron** — only
the Rust binary and the static assets.

### Files that glue the UI to the Rust backend

| File | Purpose |
| :--- | :--- |
| `client/src/api.ts` | axios adapter that turns the old `localhost:5000/api` calls into `invoke` commands (route table mirrors the original Node server's routes). |
| `client/src/desktop.ts` | implements the `window.electronAPI` surface the UI expects — window controls, native notifications, tray stats — over Tauri, plus a working save dialog for Excel exports. |
| `client/src/invoke.ts` | thin `invoke` wrapper for one-off calls (e.g. the app version). |
| `client/src/components/DatabaseSettings.tsx` | the Settings → Database page: plug in PostgreSQL / Supabase / Firebase, test the connection, activate. |

### Rebuild after a UI change

```powershell
./build-ui.ps1                 # installs deps once, builds, copies into src-tauri/ui
cd ..\src-tauri
npx --yes @tauri-apps/cli@1 build --features custom-protocol   # → NSIS setup exe
```

For the portable single exe instead, run `cargo build --release --features custom-protocol`
from `rust-tauri/` — see the root README for the full build matrix.

### Build from scratch on a new machine

```powershell
cd ui-src
npm install
./build-ui.ps1
```