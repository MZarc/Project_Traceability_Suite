//! Project Traceability Suite — Rust/Tauri desktop app.
//!
//! Native shell (frameless window, splash, system tray, native notifications)
//! plus the REST-equivalent commands the bundled UI calls over `invoke`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::collections::BTreeMap;
use std::sync::Mutex;
use tauri::{
  AppHandle, CustomMenuItem, Manager, State, SystemTray, SystemTrayEvent, SystemTrayMenu,
  SystemTrayMenuItem, SystemTraySubmenu, Window, WindowEvent,
};

mod database;
mod migrate;
mod models;

use database::*;
use models::*;
use std::sync::atomic::{AtomicBool, Ordering};

const MIN_SPLASH_MS: u64 = 2500;
/// Set by the single-instance watcher when another launch pings us.
static FOCUS_REQUEST: AtomicBool = AtomicBool::new(false);

pub struct AppState {
  config: Mutex<ConfigStorage>,
  storage: Mutex<Box<dyn Storage>>,
}

impl AppState {
  fn storage(&self) -> std::sync::MutexGuard<'_, Box<dyn Storage>> {
    lock(&self.storage)
  }
}

/// Rebuilds the active storage after the active backend changed.
fn rebuild_storage(state: &AppState) -> AppResult<()> {
  let cfg = lock(&state.config)
    .get_active()?
    .ok_or_else(|| "no active database configuration".to_string())?;
  let storage = make_storage_from_config(&cfg)?;
  *state.storage() = storage;
  Ok(())
}

// ── App metadata ──

#[tauri::command]
fn app_version(app: AppHandle) -> String {
  app.package_info().version.to_string()
}

/// Record counts the one-time upgrade migration imported, if it ran.
#[tauri::command]
fn migration_summary() -> Option<migrate::MigratedRecords> {
  migrate::migration_summary(&data_dir())
}

// ── Stages ──

#[tauri::command]
fn stage_structure() -> Vec<StageView> {
  stage_views()
}

// ── Projects (GET/POST /api/projects, PUT/DELETE /api/projects/:id, DELETE /api/projects-clear) ──

#[derive(serde::Serialize)]
struct OkReply {
  success: bool,
}

#[derive(serde::Serialize)]
struct OkId {
  success: bool,
  id: i64,
}

#[tauri::command]
fn projects_list(state: State<'_, AppState>) -> AppResult<Vec<Project>> {
  state.storage().list_projects()
}

#[tauri::command]
fn project_create(state: State<'_, AppState>, input: BTreeMap<String, serde_json::Value>) -> AppResult<Project> {
  state.storage().create_project(input)
}

#[tauri::command]
fn project_update(
  state: State<'_, AppState>,
  id: i64,
  input: BTreeMap<String, serde_json::Value>,
) -> AppResult<OkReply> {
  state.storage().update_project(id, input)?;
  Ok(OkReply { success: true })
}

#[tauri::command]
fn project_delete(state: State<'_, AppState>, id: i64) -> AppResult<OkId> {
  state.storage().delete_project(id)?;
  Ok(OkId { success: true, id })
}

#[tauri::command]
fn projects_clear(state: State<'_, AppState>) -> AppResult<OkReply> {
  state.storage().clear_projects()?;
  Ok(OkReply { success: true })
}

// ── Customers ──

#[tauri::command]
fn customers_list(state: State<'_, AppState>) -> AppResult<Vec<Customer>> {
  state.storage().list_customers()
}

#[tauri::command]
fn customer_create(state: State<'_, AppState>, input: BTreeMap<String, serde_json::Value>) -> AppResult<Customer> {
  state.storage().create_customer(input)
}

#[tauri::command]
fn customer_update(
  state: State<'_, AppState>,
  id: i64,
  input: BTreeMap<String, serde_json::Value>,
) -> AppResult<Customer> {
  state.storage().update_customer(id, input)
}

#[tauri::command]
fn customer_delete(state: State<'_, AppState>, id: i64) -> AppResult<OkId> {
  state.storage().delete_customer(id)?;
  Ok(OkId { success: true, id })
}

// ── To-Dos ──

#[tauri::command]
fn todos_list(state: State<'_, AppState>) -> AppResult<Vec<Todo>> {
  state.storage().list_todos()
}

#[tauri::command]
fn todo_create(state: State<'_, AppState>, input: BTreeMap<String, serde_json::Value>) -> AppResult<Todo> {
  state.storage().create_todo(input)
}

#[tauri::command]
fn todo_update(state: State<'_, AppState>, id: i64, input: BTreeMap<String, serde_json::Value>) -> AppResult<OkReply> {
  state.storage().update_todo(id, input)?;
  Ok(OkReply { success: true })
}

#[tauri::command]
fn todo_delete(state: State<'_, AppState>, id: i64) -> AppResult<OkId> {
  state.storage().delete_todo(id)?;
  Ok(OkId { success: true, id })
}

// ── Dynamic columns ──

#[tauri::command]
fn columns_list(state: State<'_, AppState>) -> AppResult<Vec<DynamicColumn>> {
  state.storage().list_columns()
}

#[tauri::command]
fn column_create(state: State<'_, AppState>, name: String) -> AppResult<OkReply> {
  state.storage().create_column(name)?;
  Ok(OkReply { success: true })
}

// ── Excel import ──

#[derive(serde::Deserialize)]
struct ImportPayload {
  projects: Vec<BTreeMap<String, serde_json::Value>>,
  mappings: BTreeMap<String, String>,
}

#[derive(serde::Serialize)]
struct ImportReply {
  success: bool,
  count: usize,
}

#[tauri::command]
fn import_excel(state: State<'_, AppState>, payload: ImportPayload) -> AppResult<ImportReply> {
  let count = state.storage().import_excel(payload.projects, payload.mappings)?;
  Ok(ImportReply { success: true, count })
}

// ── Database configuration ──

#[tauri::command]
fn db_config_list(state: State<'_, AppState>) -> AppResult<Vec<DbConfig>> {
  lock(&state.config).list()
}

#[tauri::command]
fn db_config_create(state: State<'_, AppState>, input: DbConfigInput) -> AppResult<DbConfig> {
  let saved = lock(&state.config).create(input)?;
  if saved.is_active {
    rebuild_storage(&state)?;
  }
  Ok(saved)
}

#[tauri::command]
fn db_config_update(state: State<'_, AppState>, id: i64, input: DbConfigInput) -> AppResult<DbConfig> {
  let saved = lock(&state.config).update(id, input)?;
  if saved.is_active {
    rebuild_storage(&state)?;
  }
  Ok(saved)
}

#[tauri::command]
fn db_config_delete(state: State<'_, AppState>, id: i64) -> AppResult<OkReply> {
  lock(&state.config).delete(id)?;
  Ok(OkReply { success: true })
}

#[tauri::command]
fn db_config_set_active(state: State<'_, AppState>, id: i64) -> AppResult<DbConfig> {
  let saved = lock(&state.config).set_active(id)?;
  rebuild_storage(&state)?;
  Ok(saved)
}

/// Reachability check for a configuration that has not been saved yet.
#[tauri::command]
fn db_config_test(input: DbConfigInput) -> Result<String, String> {
  let cfg = validate(DbConfigInput { is_active: false, ..input })?;
  make_storage_from_config(&cfg)?.test_connection()
}

// ── Window controls (the UI replaces the missing native frame) ──

#[tauri::command]
fn win_minimize(window: Window) {
  let _ = window.minimize();
}

#[tauri::command]
fn win_toggle_maximize(window: Window) {
  if window.is_maximized().unwrap_or(false) {
    let _ = window.unmaximize();
  } else {
    let _ = window.maximize();
  }
}

#[tauri::command]
fn win_is_maximized(window: Window) -> bool {
  window.is_maximized().unwrap_or(false)
}

/// "Close" hides the window into the tray, as the original app did.
#[tauri::command]
fn win_close(window: Window) {
  let _ = window.hide();
}

#[tauri::command]
fn win_quit(app: AppHandle) {
  app.exit(0);
}

#[tauri::command]
fn bring_to_front(app: AppHandle) {
  // The main window must stay hidden until the splash is gone: the UI's
  // startup deadline alert, a tray click or a second launch must not raise it
  // while the splash is still up.
  if app.get_window("splash").is_some() {
    return;
  }
  if let Some(window) = app.get_window("main") {
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
  }
}

// ── Native notifications ──

#[tauri::command]
fn notify(app: AppHandle, title: String, body: String) {
  let notification = tauri::api::notification::Notification::new(app.package_info().name.clone())
    .title(title)
    .body(body);
  notification.show().ok();
}

/// Opens external links (GitHub, portfolio, mail) in the system's default
/// browser / mail client. Scheme-whitelisted: only http(s) and mailto URLs
/// may leave the app, so the webview can never launch arbitrary programs.
#[tauri::command]
fn open_external(url: String) -> AppResult<OkReply> {
  if !(url.starts_with("https://") || url.starts_with("http://") || url.starts_with("mailto:")) {
    return Err("only http(s) and mailto links can be opened".to_string());
  }
  open::that(&url).map_err(|e| format!("could not open the link: {e}"))?;
  Ok(OkReply { success: true })
}

/// Live tray counters, refreshed by the UI whenever it recomputes statistics.
#[tauri::command]
fn update_tray_stats(app: AppHandle, pending: i64, completed: i64, overdue: i64) {
  let handle = app.tray_handle();
  handle.get_item("pending").set_title(format!("Pending: {pending}")).ok();
  handle.get_item("completed").set_title(format!("Completed: {completed}")).ok();
  handle.get_item("overdue").set_title(format!("Overdue: {overdue}")).ok();
}

fn build_tray(icon: Option<tauri::Icon>) -> SystemTray {
  let stats = SystemTrayMenu::new()
    .add_item(CustomMenuItem::new("pending".to_string(), "Pending: 0").disabled())
    .add_item(CustomMenuItem::new("completed".to_string(), "Completed: 0").disabled())
    .add_item(CustomMenuItem::new("overdue".to_string(), "Overdue: 0").disabled());

  let menu = SystemTrayMenu::new()
    .add_item(CustomMenuItem::new("app_name".to_string(), "Project Traceability Suite").disabled())
    .add_native_item(SystemTrayMenuItem::Separator)
    .add_item(CustomMenuItem::new("open".to_string(), "Open App"))
    .add_submenu(SystemTraySubmenu::new("Quick Stats", stats))
    .add_native_item(SystemTrayMenuItem::Separator)
    .add_item(CustomMenuItem::new("quit".to_string(), "Quit"));

  let tray = SystemTray::new().with_menu(menu).with_tooltip("Project Traceability Suite");
  match icon {
    Some(icon) => tray.with_icon(icon),
    None => tray,
  }
}

fn show_main_window(app: &AppHandle) {
  if let Some(window) = app.get_window("main") {
    let _ = window.maximize();
    let _ = window.show();
    let _ = window.set_focus();
  }
}

fn main() {
  // ── Single instance: a second launch tells the running one to come to the front ──
  match std::net::TcpListener::bind("127.0.0.1:47821") {
    Ok(listener) => {
      // Held for the whole session: the port stays owned by this process.
      std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
          drop(stream);
          FOCUS_REQUEST.store(true, Ordering::SeqCst);
        }
      });
    }
    Err(_) => {
      // Another instance is already listening: ping it so it comes to the front.
      if std::net::TcpStream::connect("127.0.0.1:47821").is_ok() {
        // Give the other instance a moment to raise the window before we exit.
        std::thread::sleep(std::time::Duration::from_millis(400));
      }
      return;
    }
  }

  let dir = data_dir();
  if let Err(e) = std::fs::create_dir_all(&dir) {
    eprintln!("failed to create the data folder {}: {e}", dir.display());
  }
  hide_path(&dir);

  // Bring records over from the previous version's SQLite store, once.
  if let Err(e) = migrate::migrate_if_needed(&dir) {
    eprintln!("upgrade migration skipped: {e}");
  }

  let config_storage = ConfigStorage::open(&dir).expect("failed to open the data folder");
  let storage = bootstrap(&config_storage).expect("failed to open local storage");
  let state = AppState { config: Mutex::new(config_storage), storage: Mutex::new(storage) };

  let context = tauri::generate_context!();
  let tray_icon = context.default_window_icon().cloned();

  tauri::Builder::default()
    .system_tray(build_tray(tray_icon))
    .on_system_tray_event(|app, event| match event {
      SystemTrayEvent::MenuItemClick { id, .. } => match id.as_str() {
        "open" => bring_to_front(app.clone()),
        "quit" => app.exit(0),
        _ => {}
      },
      SystemTrayEvent::LeftClick { .. } => bring_to_front(app.clone()),
      _ => {}
    })
    .setup(|app| {
      // Splash first; the main window starts invisible and is shown once the
      // splash has been up for MIN_SPLASH_MS.
      let splash = tauri::WindowBuilder::new(
        app,
        "splash",
        tauri::WindowUrl::App("splash.html".into()),
      )
      .title("Project Traceability Suite")
      .inner_size(500.0, 400.0)
      .decorations(false)
      .transparent(true)
      .always_on_top(true)
      .resizable(false)
      .skip_taskbar(true)
      .focused(true)
      .build()?;
      let _ = splash.center();

      let handle = app.handle();
      std::thread::spawn(move || {
        // The splash always stays up for its full minimum - a ping from a
        // second launch must not cut it short; it only raises the window a
        // moment later (the post-splash loop consumes the ping).
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(MIN_SPLASH_MS);
        while std::time::Instant::now() < deadline {
          std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if let Some(splash) = handle.get_window("splash") {
          let _ = splash.close();
        }
        show_main_window(&handle);
        // After startup, a ping from another launch raises the window.
        loop {
          std::thread::sleep(std::time::Duration::from_millis(100));
          if FOCUS_REQUEST.swap(false, Ordering::SeqCst) {
            bring_to_front(handle.clone());
          }
        }
      });
      Ok(())
    })
    .on_window_event(|event| {
      let window = event.window();
      match event.event() {
        WindowEvent::CloseRequested { api, .. } => {
          // Keep running in the tray instead of quitting.
          api.prevent_close();
          let _ = window.hide();
        }
        WindowEvent::Resized(_) => {
          let maximized = window.is_maximized().unwrap_or(false);
          let _ = window.emit_all("maximized-change", maximized);
        }
        _ => {}
      }
    })
    .manage(state)
    .invoke_handler(tauri::generate_handler![
      stage_structure,
      app_version,
      migration_summary,
      projects_list,
      project_create,
      project_update,
      project_delete,
      projects_clear,
      customers_list,
      customer_create,
      customer_update,
      customer_delete,
      todos_list,
      todo_create,
      todo_update,
      todo_delete,
      columns_list,
      column_create,
      import_excel,
      db_config_list,
      db_config_create,
      db_config_update,
      db_config_delete,
      db_config_set_active,
      db_config_test,
      win_minimize,
      win_toggle_maximize,
      win_is_maximized,
      win_close,
      win_quit,
      bring_to_front,
      notify,
      open_external,
      update_tray_stats,
    ])
    .run(context)
    .expect("error while running the application");
}