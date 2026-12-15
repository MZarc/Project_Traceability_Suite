<div align="center">

<img src="rust-tauri/src-tauri/icons/icon.png" width="120" height="120" alt="Project Traceability Suite" />

# Project Traceability Suite

### Real-time production traceability for **Electronics & PCBA manufacturing**

Track every **project / job** from order sheet to dispatch — across an 11-stage shop-floor
pipeline — with a local-first storage engine, Excel import/export, and a native Windows shell.

<br />

<a href="#-what-changed"><img src="https://img.shields.io/badge/Version-2.0.0-2563EB?style=for-the-badge" alt="Version" /></a>
<a href="#-tech-stack"><img src="https://img.shields.io/badge/Domain-Electronics_%26_PCBA_Manufacturing-0052CC?style=for-the-badge&logo=microchip&logoColor=white" alt="Domain" /></a>
<a href="#-tech-stack"><img src="https://img.shields.io/badge/Platform-Windows_10%2F11-0078D4?style=for-the-badge&logo=windows&logoColor=white" alt="Platform" /></a>
<img src="https://img.shields.io/badge/Rust-2021-DEA584?style=for-the-badge&logo=rust&logoColor=black" alt="Rust" />
<img src="https://img.shields.io/badge/Tauri-1.x-FFC131?style=for-the-badge&logo=tauri&logoColor=black" alt="Tauri" />
<img src="https://img.shields.io/badge/License-MIT-emerald?style=for-the-badge" alt="License" />

</div>

---

## 🚀 What changed

Version **2.0.0** is a full rewrite of the application shell and backend:

| | Before (v1.4) | Now (v2.0.0) |
| :--- | :--- | :--- |
| **Backend** | Node.js + Express 5 on `localhost:5000` | Rust binary — the shell *is* the app |
| **Database** | SQLite (`better-sqlite3`, native module) | Append-only JSON documents, atomic writes, no native modules |
| **Shell** | Electron 41 (Chromium ~180 MB) | Tauri 1.x + system WebView2 — **~10 MB install** |
| **Runtime** | Node + npm + bundled Chromium | Nothing — one standalone `.exe` |
| **Startup** | backend child process + Vite bundle | embedded assets, splash → main window |
| **Packaging** | electron-builder NSIS | `cargo build --release` → `project-traceability-suite.exe` |

The **user interface is unchanged** — same screens, same fonts (Montserrat), same dark
chrome, same filters, same grid, same dialogs. The React/Tailwind client is compiled once
into static assets and embedded in the Rust binary, so nothing needs a browser or a server.

### Why it matters on a shop floor

- **Single file to deploy.** One `.exe`. No installer-time downloads, no `node_modules`,
  no runtime to patch.
- **No localhost server.** Data no longer travels over an HTTP loopback hop; the UI calls
  Rust commands directly through Tauri's IPC bridge.
- **Memory-safe storage.** Rust's type system plus atomic (write-then-rename) file writes
  mean a crash mid-save cannot corrupt a record — and SQLite's native build, the single
  hardest thing to ship in the old stack, is gone entirely.
- **Cleaner proof.** Tests cover the storage engine: record round-trips, dispatch quantity
  arithmetic, numeric sorting, Excel import mapping, config validation, and the upgrade
  migration.

---

## ✨ Key features

### Production traceability
- **11-stage shop-floor pipeline** per project — procurement to dispatch, each with
  Status, Start, Due and Done tracking. (`FG` is now spelled **Finished Goods**.)
- **Dispatch quantity control** — shipped vs remaining quantity derived automatically
  on every save, never stored stale.
- **Dynamic custom columns** — extend the grid with plant-specific fields with no schema
  migration; unmapped Excel columns become columns on import.

### Live analytics & monitoring
- **Stage aging analysis** — days spent in each stage, flagging bottlenecks.
- **Live statistics** — active, completed and overdue counts plus due-date alerts.
- **Per-project analytics modal** — a full timeline breakdown of where a job's time went.

### Business data
- **Customer database** — multi-contact records, searchable.
- **To-Do engine** — dated tasks with a due-date counter, in-app reminders and native
  Windows toast notifications.
- **Due-date alert system** — surfaces at-risk projects with snooze windows.

### Excel synchronisation
- **High-throughput import** — parse and map production workbooks into the store.
- **Rich export** — styled, print-ready work orders and status sheets, saved via the
  native save dialog.
- **Automatic upgrade migration** — installing v2 over v1.4 copies your existing records
  across, ids included, one time, without overwriting anything.

### Desktop experience
- Frameless native shell with the original branded splash screen.
- System tray with live pending / completed / overdue counters.
- Native toast notifications for due alerts and reminders.
- Session-scoped zoom, single-instance lock, close-to-tray.
- **Settings → Database**: connect PostgreSQL, Supabase or Firebase from the UI and test the
  connection before activating.

---

## 🏭 Shop-floor pipeline

Every project flows through the same eleven stages. Each stage records **Status**,
**Start date**, **Due date** and **Done date**; **Dispatch** additionally records
**Shipped Qty** and **Remaining Qty**.

```mermaid
flowchart LR
  S1["1 · Procurement"] --> S2["2 · Kitting"] --> S3["3 · SMT"] --> S4["4 · AOI"]
  S4 --> S5["5 · TH"] --> S6["6 · QC"] --> S7["7 · Programming"] --> S8["8 · Testing"]
  S8 --> S9["9 · Coating"] --> S10["10 · Finished Goods"] --> S11["11 · Dispatch<br/>+ Shipped / Remaining Qty"]
```

Status is **derived automatically** — a job that passes its dispatch due date before
completion is flagged **Overdue** in real time.

---

## 🧱 Architecture

```mermaid
flowchart TB
  subgraph Shell["Desktop shell — Rust / Tauri"]
    Win["Frameless window<br/>splash · maximize · close-to-tray"]
    Tray["System tray<br/>live counters"]
    Note["Native toast notifications"]
    Lock["Single-instance lock"]
    Mig["Upgrade migration<br/>SQLite → JSON"]
  end

  subgraph UI["Renderer — static bundle embedded in the exe"]
    Grid["Traceability grid"]
    An["Analytics"]
    Cust["Customers"]
    Todo["To-Dos"]
    DBp["Settings → Database"]
  end

  subgraph Core["Storage — Rust"]
    Trait["Storage trait"]
    Json["JsonFileStorage<br/>(default, offline)"]
    Ext["External connectors<br/>Postgres · Supabase · Firebase"]
    Cfg["db_config.json"]
  end

  UI -- "Tauri IPC (invoke)" --> Shell
  Shell --> Core
  DBp --> Cfg
```

Everything the old app did over `localhost:5000/api` is now a typed Rust command called
through `invoke` — see `rust-tauri/ui-src/client/src/api.ts` for the exact mapping.

---

## 🧰 Tech stack

| Layer | Technologies |
| :--- | :--- |
| **Desktop shell** | Rust, Tauri 1.x (system tray, notifications, save dialog), a direct Win32 call marks the data folder hidden |
| **Renderer** | React 19 + TypeScript + Tailwind v4, Vite — compiled once into static assets |
| **Storage** | Rust `serde` + atomic JSON documents; `rusqlite` reads the old SQLite file during migration |
| **Testing** | `cargo test` — storage engine and migration suite |

---

## 📁 Repository structure

```
rust-tauri/
├── ui-src/                     # UI source (React + Tailwind) — build input only
│   ├── client/src/
│   │   ├── api.ts              # axios → Tauri invoke route table
│   │   ├── desktop.ts          # electronAPI surface → Tauri
│   │   ├── invoke.ts           # thin invoke wrapper
│   │   └── components/
│   │       └── DatabaseSettings.tsx
│   ├── build-ui.ps1            # one command to rebuild the embedded bundle
│   └── README.md
└── src-tauri/
    ├── src/
    │   ├── main.rs             # shell: window, splash, tray, notifications, commands
    │   ├── models.rs           # data shapes + the 11-stage structure
    │   ├── database.rs         # storage trait, JSON backend, config validation
    │   └── migrate.rs          # one-time SQLite → JSON upgrade path
    ├── ui/                     # built UI bundle (embedded at compile time)
    ├── icons/                  # app + installer icons
    ├── tauri.conf.json         # window, bundle, allowlist
    └── build.rs
```

---

## 🚀 Getting started

### Build the desktop app

```powershell
cd rust-tauri
cargo build --release
# → rust-tauri\target\release\project-traceability-suite.exe
```

Run it: `.\target\release\project-traceability-suite.exe` (no installer, no companion files).

### Rebuild the UI after an interface change

```powershell
cd rust-tauri\ui-src
./build-ui.ps1
```

### Run the test suite

```powershell
cd rust-tauri
cargo test --release
```

---

## 💾 Data & storage

Records live in `%APPDATA%\Project Traceability Suite\`:

| File | Contents |
| :--- | :--- |
| `projects.json` | every project with its full 11-stage timeline |
| `customers.json` | customer and contact records |
| `todos.json` | to-do items |
| `dynamic_columns.json` | plant-specific columns added by imports |
| `db_config.json` | which storage backend is active |
| `migrated-from-sqlite.json` | marker written after the upgrade migration |

The folder is marked **hidden + system** so disk cleaners and bulk-delete tools leave it
alone, and each write is atomic (write to a temporary file, then rename), so a power cut
mid-save can never leave a half-written record.

> Upgrading from v1.4? The app copies `…\Project Traceability Suite\data\database.sqlite`
> into these JSON files on first launch — ids included, nothing overwritten, and it only
> runs once.

### External databases

Settings → Database can add a PostgreSQL, Supabase or Firebase configuration and verify the
server is reachable. Only backends whose driver is compiled into the binary can be made
active, so the app can never lose access to its records — **Local JSON** is the default and
always available.

---

## 📜 Credits

Designed and engineered by **Meet Mistry**. Ported to Rust + Tauri in v2.0.0.