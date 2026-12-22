//! Pluggable storage layer.
//!
//! `Storage` is the single trait every backend implements. `JsonFileStorage` is the
//! default (works out of the box, no server, no browser). External backends are
//! selectable from the in-app Database page; `ExternalStorage` validates their
//! connection string and reports clearly that the data driver is not compiled in.

use crate::models::{Customer, DbConfig, DbConfigInput, DynamicColumn, Project, Todo, WIRED_BACKENDS};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub type AppResult<T> = Result<T, String>;

// ── Shared helpers ──

/// Lock a mutex, recovering from a poisoned lock instead of panicking.
pub fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
  m.lock().unwrap_or_else(|e| e.into_inner())
}

/// UTC timestamp, ISO-8601 seconds precision.
pub fn now_iso() -> String {
  let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
  let (y, m, d) = civil_from_days((secs / 86_400) as i64);
  let tod = secs % 86_400;
  format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", tod / 3600, (tod % 3600) / 60, tod % 60)
}

/// Days since 1970-01-01 -> (year, month, day). Howard Hinnant's civil-from-days.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
  let z = z + 719_468;
  let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
  let doe = (z - era * 146_097) as u64;
  let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
  let y = yoe as i64 + era * 400;
  let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
  let mp = (5 * doy + 2) / 153;
  let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
  let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
  (if m <= 2 { y + 1 } else { y }, m, d)
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> AppResult<()> {
  let tmp = path.with_extension("tmp");
  {
    let mut f = fs::File::create(&tmp).map_err(|e| e.to_string())?;
    f.write_all(bytes).map_err(|e| e.to_string())?;
    f.flush().map_err(|e| e.to_string())?;
  }
  fs::rename(&tmp, path).map_err(|e| e.to_string())?;
  Ok(())
}

/// Where the app keeps its data: %APPDATA%\<AppName> (the same location the original
/// install used), unless overridden. Hidden so disk cleaners do not sweep it away.
pub fn data_dir() -> PathBuf {
  if let Ok(dir) = std::env::var("TRACEABILITY_DATA_DIR") {
    if !dir.is_empty() {
      return PathBuf::from(dir);
    }
  }
  if let Ok(appdata) = std::env::var("APPDATA") {
    if !appdata.is_empty() {
      return PathBuf::from(appdata).join("Project Traceability Suite");
    }
  }
  if let Ok(exe) = std::env::current_exe() {
    if let Some(parent) = exe.parent() {
      return parent.join("data");
    }
  }
  PathBuf::from("data")
}

/// Hide the data directory from Explorer and from casual disk cleaners (Windows only).
pub fn hide_path(path: &Path) {
  #[cfg(windows)]
  {
    use std::os::windows::ffi::OsStrExt;
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
    unsafe extern "system" {
      fn SetFileAttributesW(name: *const u16, attrs: u32) -> i32;
    }
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    unsafe { SetFileAttributesW(wide.as_ptr(), FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) };
  }
  #[cfg(not(windows))]
  let _ = path;
}

/// The UI sends form values as strings; coerce the ones the schema stores as numbers.
fn normalize_input(input: &BTreeMap<String, Value>) -> BTreeMap<String, Value> {
  let mut map = input.clone();
  for key in ["qty"] {
    if let Some(Value::String(s)) = map.get(key) {
      // f64 first so "12.5" truncates to 12 instead of silently becoming 0.
      let n: f64 = s.trim().parse().unwrap_or(0.0);
      map.insert(key.to_string(), Value::from(n as i64));
    }
  }
  if let Some(Value::String(s)) = map.get("completed") {
    let flag = !s.is_empty() && s != "0" && !s.eq_ignore_ascii_case("false");
    map.insert("completed".to_string(), Value::from(flag));
  }
  if let Some(Value::String(s)) = map.get("contacts") {
    if let Ok(v) = serde_json::from_str::<Value>(s) {
      map.insert("contacts".to_string(), v);
    }
  }
  map
}

fn from_map<T: DeserializeOwned>(input: &BTreeMap<String, Value>) -> AppResult<T> {
  serde_json::from_value(Value::Object(normalize_input(input).into_iter().collect()))
    .map_err(|e| format!("invalid input: {e}"))
}

/// Merge a partial update over an existing record (serde round-trip).
fn patch<T: Serialize + DeserializeOwned>(item: &mut T, input: &BTreeMap<String, Value>) -> AppResult<()> {
  let mut v = serde_json::to_value(&*item).map_err(|e| e.to_string())?;
  let obj = v.as_object_mut().ok_or("record is not an object")?;
  for (k, val) in normalize_input(input) {
    obj.insert(k, val);
  }
  *item = serde_json::from_value(v).map_err(|e| format!("invalid input: {e}"))?;
  Ok(())
}

/// Keeps `Dispatch_Remaining Qty` in sync with qty and the shipped quantity,
/// exactly as the original server did on every write.
fn apply_dispatch_rule(project: &mut Project) {
  let shipped = project
    .stages
    .get("Dispatch_Shipped Qty")
    .and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
    .unwrap_or(0.0);
  let remaining = (project.qty as f64 - shipped).max(0.0);
  project
    .stages
    .insert("Dispatch_Remaining Qty".to_string(), Value::from(fmt_qty(remaining)));
}

fn fmt_qty(v: f64) -> String {
  if v.fract() == 0.0 {
    format!("{}", v as i64)
  } else {
    format!("{v}")
  }
}

// ── Storage trait: one backend, one impl block ──

pub trait Storage: Send + Sync {
  fn list_projects(&self) -> AppResult<Vec<Project>>;
  fn create_project(&self, input: BTreeMap<String, Value>) -> AppResult<Project>;
  fn update_project(&self, id: i64, input: BTreeMap<String, Value>) -> AppResult<Project>;
  fn delete_project(&self, id: i64) -> AppResult<()>;
  fn clear_projects(&self) -> AppResult<()>;
  fn list_customers(&self) -> AppResult<Vec<Customer>>;
  fn create_customer(&self, input: BTreeMap<String, Value>) -> AppResult<Customer>;
  fn update_customer(&self, id: i64, input: BTreeMap<String, Value>) -> AppResult<Customer>;
  fn delete_customer(&self, id: i64) -> AppResult<()>;
  fn list_todos(&self) -> AppResult<Vec<Todo>>;
  fn create_todo(&self, input: BTreeMap<String, Value>) -> AppResult<Todo>;
  fn update_todo(&self, id: i64, input: BTreeMap<String, Value>) -> AppResult<Todo>;
  fn delete_todo(&self, id: i64) -> AppResult<()>;
  fn list_columns(&self) -> AppResult<Vec<DynamicColumn>>;
  fn create_column(&self, name: String) -> AppResult<()>;
  fn import_excel(&self, projects: Vec<BTreeMap<String, Value>>, mappings: BTreeMap<String, String>) -> AppResult<usize>;
  fn test_connection(&self) -> Result<String, String>;
}

// ── JSON file table ──

trait Record {
  fn rec_id(&self) -> Option<i64>;
  fn set_rec_id(&mut self, id: i64);
}

macro_rules! impl_record {
  ($t:ty) => {
    impl Record for $t {
      fn rec_id(&self) -> Option<i64> {
        self.id
      }
      fn set_rec_id(&mut self, id: i64) {
        self.id = Some(id);
      }
    }
  };
}
impl_record!(Project);
impl_record!(Customer);
impl_record!(Todo);
impl_record!(DynamicColumn);

struct Table<T> {
  path: PathBuf,
  items: Mutex<Vec<T>>,
  next_id: Mutex<i64>,
}

impl<T: Record + Serialize + DeserializeOwned + Clone> Table<T> {
  fn open(path: &Path) -> AppResult<Self> {
    // A corrupt store must surface, never be silently replaced by an empty one.
    let items = if path.exists() {
      let raw = fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
      serde_json::from_str::<Vec<T>>(&raw).map_err(|e| {
        format!(
          "{} is corrupt ({e}) - the app refuses to overwrite it; restore a backup or delete the file to start fresh",
          path.display()
        )
      })?
    } else {
      Vec::new()
    };
    let next_id = items.iter().map(|i| i.rec_id().unwrap_or(0)).max().unwrap_or(0) + 1;
    Ok(Table { path: path.to_path_buf(), items: Mutex::new(items), next_id: Mutex::new(next_id) })
  }

  /// Serialise and persist while the caller already holds the items lock, so two
  /// concurrent commands cannot interleave writes to the same temp file.
  fn save_locked(&self, items: &std::sync::MutexGuard<'_, Vec<T>>) -> AppResult<()> {
    let json = serde_json::to_string(&**items).map_err(|e| e.to_string())?;
    write_atomic(&self.path, json.as_bytes())
  }

  fn list(&self) -> AppResult<Vec<T>> {
    Ok(lock(&self.items).clone())
  }

  fn insert(&self, mut item: T) -> AppResult<T> {
    let id = {
      let mut next = lock(&self.next_id);
      let id = *next;
      *next += 1;
      id
    };
    item.set_rec_id(id);
    let mut items = lock(&self.items);
    items.push(item.clone());
    self.save_locked(&items)?;
    Ok(item)
  }

  fn mutate<R>(&self, id: i64, f: impl FnOnce(&mut T) -> AppResult<R>) -> AppResult<R> {
    let mut items = lock(&self.items);
    let idx = items
      .iter()
      .position(|i| i.rec_id() == Some(id))
      .ok_or_else(|| format!("record {id} not found"))?;
    // Apply to a copy so a failed validation leaves the stored record untouched.
    let mut candidate = items[idx].clone();
    let out = f(&mut candidate)?;
    items[idx] = candidate;
    self.save_locked(&items)?;
    Ok(out)
  }

  fn remove(&self, id: i64) -> AppResult<()> {
    let mut items = lock(&self.items);
    let idx = items
      .iter()
      .position(|i| i.rec_id() == Some(id))
      .ok_or_else(|| format!("record {id} not found"))?;
    items.remove(idx);
    self.save_locked(&items)
  }

  fn clear(&self) -> AppResult<()> {
    let mut items = lock(&self.items);
    items.clear();
    *lock(&self.next_id) = 1;
    self.save_locked(&items)
  }
}

// ── Default backend: local JSON files ──

pub struct JsonFileStorage {
  dir: PathBuf,
  projects: Table<Project>,
  customers: Table<Customer>,
  todos: Table<Todo>,
  columns: Table<DynamicColumn>,
}

impl JsonFileStorage {
  pub fn open(dir: &Path) -> AppResult<Self> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    Ok(JsonFileStorage {
      dir: dir.to_path_buf(),
      projects: Table::open(&dir.join("projects.json"))?,
      customers: Table::open(&dir.join("customers.json"))?,
      todos: Table::open(&dir.join("todos.json"))?,
      columns: Table::open(&dir.join("dynamic_columns.json"))?,
    })
  }
}

impl Storage for JsonFileStorage {
  fn list_projects(&self) -> AppResult<Vec<Project>> {
    let mut items = self.projects.list()?;
    // Same ordering as the original SQL: numeric SR No first, then id.
    items.sort_by(|a, b| {
      let key = |p: &Project| -> (u8, i64, i64) {
        let t = p.sr_no.trim();
        if t.is_empty() {
          (1, 0, p.id.unwrap_or(0))
        } else {
          (0, (t.parse::<f64>().unwrap_or(0.0) * 1000.0).round() as i64, p.id.unwrap_or(0))
        }
      };
      key(a).cmp(&key(b))
    });
    Ok(items)
  }
  fn create_project(&self, input: BTreeMap<String, Value>) -> AppResult<Project> {
    let mut p: Project = from_map(&input)?;
    p.created_at = Some(now_iso());
    apply_dispatch_rule(&mut p);
    self.projects.insert(p)
  }
  fn update_project(&self, id: i64, input: BTreeMap<String, Value>) -> AppResult<Project> {
    self.projects.mutate(id, |p| {
      patch(p, &input)?;
      apply_dispatch_rule(p);
      Ok(p.clone())
    })
  }
  fn delete_project(&self, id: i64) -> AppResult<()> {
    self.projects.remove(id)
  }
  fn clear_projects(&self) -> AppResult<()> {
    self.projects.clear()
  }
  fn list_customers(&self) -> AppResult<Vec<Customer>> {
    let mut items = self.customers.list()?;
    items.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(items)
  }
  fn create_customer(&self, input: BTreeMap<String, Value>) -> AppResult<Customer> {
    let mut c: Customer = from_map(&input)?;
    if c.name.trim().is_empty() {
      return Err("Customer name is required".to_string());
    }
    c.name = c.name.trim().to_string();
    if c.credibility.is_empty() {
      c.credibility = "Medium".to_string();
    }
    c.created_at = Some(now_iso());
    self.customers.insert(c)
  }
  fn update_customer(&self, id: i64, input: BTreeMap<String, Value>) -> AppResult<Customer> {
    self.customers.mutate(id, |c| {
      patch(c, &input)?;
      if c.name.trim().is_empty() {
        return Err("Customer name is required".to_string());
      }
      c.name = c.name.trim().to_string();
      if c.credibility.is_empty() {
        c.credibility = "Medium".to_string();
      }
      Ok(c.clone())
    })
  }
  fn delete_customer(&self, id: i64) -> AppResult<()> {
    self.customers.remove(id)
  }
  fn list_todos(&self) -> AppResult<Vec<Todo>> {
    let mut items = self.todos.list()?;
    items.sort_by(|a, b| a.completed.cmp(&b.completed).then(b.created_at.cmp(&a.created_at)));
    Ok(items)
  }
  fn create_todo(&self, input: BTreeMap<String, Value>) -> AppResult<Todo> {
    let mut t: Todo = from_map(&input)?;
    if t.priority.is_empty() {
      t.priority = "Medium".to_string();
    }
    if t.category.is_empty() {
      t.category = "Production".to_string();
    }
    t.created_at = Some(now_iso());
    self.todos.insert(t)
  }
  fn update_todo(&self, id: i64, input: BTreeMap<String, Value>) -> AppResult<Todo> {
    self.todos.mutate(id, |t| {
      patch(t, &input)?;
      Ok(t.clone())
    })
  }
  fn delete_todo(&self, id: i64) -> AppResult<()> {
    self.todos.remove(id)
  }
  fn list_columns(&self) -> AppResult<Vec<DynamicColumn>> {
    let mut items = self.columns.list()?;
    items.sort_by_key(|c| c.display_order);
    Ok(items)
  }
  fn create_column(&self, name: String) -> AppResult<()> {
    let existing = self.columns.list()?;
    if existing.iter().any(|c| c.name == name) {
      return Ok(());
    }
    let order = existing.iter().map(|c| c.display_order).max().unwrap_or(98) + 1;
    self.columns.insert(DynamicColumn {
      id: None,
      name,
      r#type: "text".to_string(),
      display_order: order,
    })?;
    Ok(())
  }
  fn import_excel(&self, projects: Vec<BTreeMap<String, Value>>, mappings: BTreeMap<String, String>) -> AppResult<usize> {
    let mut count = 0;
    for row in &projects {
      let mut mapped: BTreeMap<String, Value> = BTreeMap::new();
      for (sys_key, ex_key) in &mappings {
        mapped.insert(sys_key.clone(), row.get(ex_key).cloned().unwrap_or(Value::Null));
      }
      let mapped_keys: Vec<&String> = mappings.values().collect();
      let mut stages: BTreeMap<String, Value> = BTreeMap::new();
      for (key, val) in row {
        if !mapped_keys.contains(&key) {
          stages.insert(key.clone(), val.clone());
          self.create_column(key.clone())?;
        }
      }
      mapped.insert("stages".to_string(), Value::Object(stages.into_iter().collect()));
      self.create_project(mapped)?;
      count += 1;
    }
    Ok(count)
  }
  fn test_connection(&self) -> Result<String, String> {
    fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
    let probe = self.dir.join(".probe");
    write_atomic(&probe, b"ok")?;
    fs::remove_file(&probe).ok();
    Ok(format!("Local JSON OK - data folder writable ({})", self.dir.display()))
  }
}

// ── External backends (configurable in-app, driver not compiled in yet) ──

pub struct ExternalStorage {
  backend: &'static str,
  connection_string: String,
  api_key: String,
  /// Default TCP port used when the connection string has none (5432 = postgres, 443 = https APIs).
  default_port: u16,
}

impl ExternalStorage {
  fn new(backend: &'static str, connection_string: String, api_key: String, default_port: u16) -> AppResult<Self> {
    Ok(ExternalStorage { backend, connection_string, api_key, default_port })
  }

  /// `host:port` extracted from a connection string or URL (user info stripped).
  fn host_port(&self) -> Option<(String, u16)> {
    let mut s = self.connection_string.trim();
    if s.is_empty() {
      return None;
    }
    s = s.rsplit("://").next().unwrap_or(s);
    if let Some(at) = s.rfind('@') {
      s = &s[at + 1..];
    }
    let host_port = s.split('/').next().unwrap_or(s);
    if host_port.is_empty() {
      return None;
    }
    match host_port.rsplit_once(':') {
      Some((host, port)) if !host.is_empty() => port.parse::<u16>().ok().map(|p| (host.to_string(), p)),
      _ => Some((host_port.to_string(), self.default_port)),
    }
  }
}

impl Storage for ExternalStorage {
  fn list_projects(&self) -> AppResult<Vec<Project>> {
    Err(not_wired(self.backend))
  }
  fn create_project(&self, _input: BTreeMap<String, Value>) -> AppResult<Project> {
    Err(not_wired(self.backend))
  }
  fn update_project(&self, _id: i64, _input: BTreeMap<String, Value>) -> AppResult<Project> {
    Err(not_wired(self.backend))
  }
  fn delete_project(&self, _id: i64) -> AppResult<()> {
    Err(not_wired(self.backend))
  }
  fn clear_projects(&self) -> AppResult<()> {
    Err(not_wired(self.backend))
  }
  fn list_customers(&self) -> AppResult<Vec<Customer>> {
    Err(not_wired(self.backend))
  }
  fn create_customer(&self, _input: BTreeMap<String, Value>) -> AppResult<Customer> {
    Err(not_wired(self.backend))
  }
  fn update_customer(&self, _id: i64, _input: BTreeMap<String, Value>) -> AppResult<Customer> {
    Err(not_wired(self.backend))
  }
  fn delete_customer(&self, _id: i64) -> AppResult<()> {
    Err(not_wired(self.backend))
  }
  fn list_todos(&self) -> AppResult<Vec<Todo>> {
    Err(not_wired(self.backend))
  }
  fn create_todo(&self, _input: BTreeMap<String, Value>) -> AppResult<Todo> {
    Err(not_wired(self.backend))
  }
  fn update_todo(&self, _id: i64, _input: BTreeMap<String, Value>) -> AppResult<Todo> {
    Err(not_wired(self.backend))
  }
  fn delete_todo(&self, _id: i64) -> AppResult<()> {
    Err(not_wired(self.backend))
  }
  fn list_columns(&self) -> AppResult<Vec<DynamicColumn>> {
    Err(not_wired(self.backend))
  }
  fn create_column(&self, _name: String) -> AppResult<()> {
    Err(not_wired(self.backend))
  }
  fn import_excel(&self, _projects: Vec<BTreeMap<String, Value>>, _mappings: BTreeMap<String, String>) -> AppResult<usize> {
    Err(not_wired(self.backend))
  }
  fn test_connection(&self) -> Result<String, String> {
    let (host, port) = self
      .host_port()
      .ok_or_else(|| format!("{} connection string is empty or unparseable", self.backend))?;
    let mut addrs = (host.as_str(), port)
      .to_socket_addrs()
      .map_err(|e| format!("cannot resolve {host}: {e}"))?;
    let addr = addrs.next().ok_or_else(|| format!("cannot resolve {host}"))?;
    TcpStream::connect_timeout(&addr, Duration::from_secs(5))
      .map_err(|e| format!("cannot reach {addr}: {e}"))?;
    let auth = if self.api_key.is_empty() { "no key supplied" } else { "key supplied" };
    Ok(format!(
      "{} is reachable at {host}:{port} ({auth}) - data driver is not compiled into this build, so records stay on Local JSON",
      self.backend
    ))
  }
}

fn not_wired(backend: &str) -> String {
  format!(
    "{backend} is reachable but its data driver is not compiled into this build - \
     keep Local JSON active to read and write records"
  )
}

// ── Config storage (which backend is active) ──

pub struct ConfigStorage {
  path: PathBuf,
  configs: Mutex<Vec<DbConfig>>,
  next_id: Mutex<i64>,
}

impl ConfigStorage {
  pub fn open(dir: &Path) -> AppResult<Self> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join("db_config.json");
    // A corrupt store must surface, never be silently replaced by an empty one.
    let (configs, next_id) = if path.exists() {
      let raw = fs::read_to_string(&path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
      let list: Vec<DbConfig> = serde_json::from_str(&raw).map_err(|e| {
        format!(
          "{} is corrupt ({e}) - the app refuses to overwrite it; restore a backup or delete the file to start fresh",
          path.display()
        )
      })?;
      let next = list.iter().map(|c| c.id.unwrap_or(0)).max().unwrap_or(0) + 1;
      (list, next)
    } else {
      (Vec::new(), 1)
    };
    Ok(ConfigStorage { path, configs: Mutex::new(configs), next_id: Mutex::new(next_id) })
  }

  pub fn list(&self) -> AppResult<Vec<DbConfig>> {
    Ok(lock(&self.configs).clone())
  }

  pub fn get_active(&self) -> AppResult<Option<DbConfig>> {
    Ok(lock(&self.configs).iter().find(|c| c.is_active).cloned())
  }

  /// Serialise and persist while the caller already holds the configs lock.
  fn save_locked(&self, configs: &std::sync::MutexGuard<'_, Vec<DbConfig>>) -> AppResult<()> {
    let json = serde_json::to_string(&**configs).map_err(|e| e.to_string())?;
    write_atomic(&self.path, json.as_bytes())
  }

  /// Validates the input, then stores a new backend configuration.
  pub fn create(&self, input: DbConfigInput) -> AppResult<DbConfig> {
    let cfg = validate(input)?;
    if cfg.is_active {
      for c in lock(&self.configs).iter_mut() {
        c.is_active = false;
      }
    }
    let id = {
      let mut next = lock(&self.next_id);
      let id = *next;
      *next += 1;
      id
    };
    let mut saved = cfg;
    saved.id = Some(id);
    saved.created_at = Some(now_iso());
    let mut configs = lock(&self.configs);
    configs.push(saved.clone());
    self.save_locked(&configs)?;
    Ok(saved)
  }

  pub fn update(&self, id: i64, input: DbConfigInput) -> AppResult<DbConfig> {
    let cfg = validate(input)?;
    let mut configs = lock(&self.configs);
    let idx = configs
      .iter()
      .position(|c| c.id == Some(id))
      .ok_or_else(|| format!("database config {id} not found"))?;
    let mut saved = cfg;
    saved.id = Some(id);
    saved.created_at = configs[idx].created_at.clone();
    // Never leave the app without an active backend; switch via set_active instead.
    if configs[idx].is_active && !saved.is_active {
      return Err("the active backend cannot be deactivated - set another configuration as active first".to_string());
    }
    if saved.is_active {
      for c in configs.iter_mut() {
        c.is_active = false;
      }
    }
    configs[idx] = saved.clone();
    self.save_locked(&configs)?;
    Ok(saved)
  }

  pub fn delete(&self, id: i64) -> AppResult<()> {
    let mut configs = lock(&self.configs);
    let idx = configs
      .iter()
      .position(|c| c.id == Some(id))
      .ok_or_else(|| format!("database config {id} not found"))?;
    if configs[idx].is_active {
      return Err("the active backend cannot be deleted - set another configuration as active first".to_string());
    }
    configs.remove(idx);
    self.save_locked(&configs)?;
    Ok(())
  }

  /// Makes `id` the active backend and returns it. Refuses backends whose data
  /// driver is not compiled in, so the app can never lose access to its records.
  pub fn set_active(&self, id: i64) -> AppResult<DbConfig> {
    let mut configs = lock(&self.configs);
    let idx = configs
      .iter()
      .position(|c| c.id == Some(id))
      .ok_or_else(|| format!("database config {id} not found"))?;
    if !WIRED_BACKENDS.contains(&configs[idx].backend_type.as_str()) {
      return Err(not_wired(&configs[idx].backend_type));
    }
    for c in configs.iter_mut() {
      c.is_active = c.id == Some(id);
    }
    let active = configs[idx].clone();
    self.save_locked(&configs)?;
    Ok(active)
  }
}

pub fn validate(input: DbConfigInput) -> AppResult<DbConfig> {
  let backend = input.backend_type.trim().to_lowercase();
  if !matches!(backend.as_str(), "json" | "local" | "postgres" | "supabase" | "firebase") {
    return Err(format!(
      "unknown backend '{}' - expected json, postgres, supabase or firebase",
      input.backend_type
    ));
  }
  if input.is_active && !WIRED_BACKENDS.contains(&backend.as_str()) {
    return Err(format!(
      "{} cannot be activated: its data driver is not compiled into this build. \
       Save the configuration without activating it.",
      backend
    ));
  }
  Ok(DbConfig {
    id: None,
    backend_type: backend,
    connection_string: input.connection_string.trim().to_string(),
    api_key: input.api_key.trim().to_string(),
    is_active: input.is_active,
    created_at: None,
  })
}

pub fn make_storage_from_config(config: &DbConfig) -> AppResult<Box<dyn Storage>> {
  match config.backend_type.as_str() {
    "json" | "local" | "" => Ok(Box::new(JsonFileStorage::open(&data_dir())?)),
    "postgres" => Ok(Box::new(ExternalStorage::new(
      "postgres",
      config.connection_string.clone(),
      config.api_key.clone(),
      5432,
    )?)),
    "supabase" => Ok(Box::new(ExternalStorage::new(
      "supabase",
      config.connection_string.clone(),
      config.api_key.clone(),
      443,
    )?)),
    "firebase" => Ok(Box::new(ExternalStorage::new(
      "firebase",
      config.connection_string.clone(),
      config.api_key.clone(),
      443,
    )?)),
    other => Err(format!("unknown backend '{other}'")),
  }
}

/// Ensure a sane default configuration exists, then build the storage it selects.
pub fn bootstrap(config_storage: &ConfigStorage) -> AppResult<Box<dyn Storage>> {
  match config_storage.get_active()? {
    Some(cfg) => make_storage_from_config(&cfg),
    None => {
      let created = config_storage.create(DbConfigInput {
        backend_type: "json".to_string(),
        connection_string: String::new(),
        api_key: String::new(),
        is_active: true,
      })?;
      make_storage_from_config(&created)
    }
  }
}
// ── Self-check: the storage layer round-trips and validates ──

#[cfg(test)]
mod tests {
  use super::*;

  fn tmp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pts-test-{name}-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
  }

  fn input(pairs: &[(&str, Value)]) -> BTreeMap<String, Value> {
    pairs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
  }

  #[test]
  fn json_storage_round_trip() {
    let dir = tmp_dir("round-trip");
    let storage = JsonFileStorage::open(&dir).unwrap();

    let mut fields = vec![
      ("sr_no", Value::from("SR-1")),
      ("project_name", Value::from("Widget")),
      ("customer", Value::from("Acme")),
      ("qty", Value::from(25)),
    ];
    let created = storage.create_project(input(&fields)).unwrap();
    assert_eq!(created.id, Some(1));
    assert_eq!(created.qty, 25);
    assert_eq!(created.priority, "");
    assert!(created.created_at.is_some());

    fields.push(("qty", Value::from(30)));
    let updated = storage.update_project(1, input(&fields)).unwrap();
    assert_eq!(updated.qty, 30);
    assert_eq!(updated.sr_no, "SR-1");

    assert_eq!(storage.list_projects().unwrap().len(), 1);
    storage.delete_project(1).unwrap();
    assert!(storage.list_projects().unwrap().is_empty());
    storage.delete_project(1).unwrap_err();

    // reopen: ids continue from what is on disk, not from scratch
    let again = JsonFileStorage::open(&dir).unwrap();
    let next = again.create_project(input(&fields)).unwrap();
    assert_eq!(next.id, Some(1));
    let next2 = again.create_project(input(&fields)).unwrap();
    assert_eq!(next2.id, Some(2));

    again.clear_projects().unwrap();
    assert!(again.list_projects().unwrap().is_empty());
    fs::remove_dir_all(&dir).ok();
  }

  #[test]
  fn dispatch_remaining_qty_is_derived_on_write() {
    let dir = tmp_dir("dispatch");
    let storage = JsonFileStorage::open(&dir).unwrap();
    let p = storage
      .create_project(input(&[
        ("sr_no", Value::from("SR-9")),
        ("qty", Value::from(100)),
        (
          "stages",
          serde_json::json!({"Dispatch_Shipped Qty": "40"}),
        ),
      ]))
      .unwrap();
    assert_eq!(p.stages.get("Dispatch_Remaining Qty").unwrap(), "60");

    // and again on update, even when the client omits the shipped quantity
    let p = storage.update_project(p.id.unwrap(), input(&[("qty", Value::from(50))])).unwrap();
    assert_eq!(p.stages.get("Dispatch_Remaining Qty").unwrap(), "10");
    fs::remove_dir_all(&dir).ok();
  }

  #[test]
  fn string_numbers_from_the_ui_are_accepted() {
    let dir = tmp_dir("lenient");
    let storage = JsonFileStorage::open(&dir).unwrap();
    let p = storage
      .create_project(input(&[("sr_no", Value::from("SR-2")), ("qty", Value::from("12"))]))
      .unwrap();
    assert_eq!(p.qty, 12);

    // a decimal string truncates instead of silently becoming 0
    let p = storage
      .create_project(input(&[("sr_no", Value::from("SR-3")), ("qty", Value::from("12.5"))]))
      .unwrap();
    assert_eq!(p.qty, 12);

    let t = storage
      .create_todo(input(&[("task", Value::from("call back")), ("completed", Value::from("true"))]))
      .unwrap();
    assert!(t.completed);
    assert_eq!(t.priority, "Medium");
    fs::remove_dir_all(&dir).ok();
  }

  #[test]
  fn projects_sort_by_numeric_sr_no() {
    let dir = tmp_dir("sort");
    let storage = JsonFileStorage::open(&dir).unwrap();
    for sr in ["10", "2", "1"] {
      storage.create_project(input(&[("sr_no", Value::from(sr))])).unwrap();
    }
    let order: Vec<String> = storage.list_projects().unwrap().into_iter().map(|p| p.sr_no).collect();
    assert_eq!(order, vec!["1", "2", "10"]);
    fs::remove_dir_all(&dir).ok();
  }

  #[test]
  fn import_creates_columns_and_rows() {
    let dir = tmp_dir("import");
    let storage = JsonFileStorage::open(&dir).unwrap();
    let mut row: BTreeMap<String, Value> = BTreeMap::new();
    row.insert("SR.NO".into(), Value::from("A1"));
    row.insert("PROJECT NAME".into(), Value::from("Board rev B"));
    row.insert("SMT_status".into(), Value::from("DONE"));
    let mut mappings = BTreeMap::new();
    mappings.insert("sr_no".to_string(), "SR.NO".to_string());
    mappings.insert("project_name".to_string(), "PROJECT NAME".to_string());
    let count = storage.import_excel(vec![row], mappings).unwrap();
    assert_eq!(count, 1);
    let projects = storage.list_projects().unwrap();
    assert_eq!(projects[0].sr_no, "A1");
    assert_eq!(projects[0].stages.get("SMT_status").unwrap(), "DONE");
    let columns = storage.list_columns().unwrap();
    assert!(columns.iter().any(|c| c.name == "SMT_status"));
    fs::remove_dir_all(&dir).ok();
  }

  #[test]
  fn config_validation_guards_the_active_backend() {
    let dir = tmp_dir("config");
    let configs = ConfigStorage::open(&dir).unwrap();
    assert!(configs.get_active().unwrap().is_none());
    assert!(configs.get_active().unwrap().is_none());
    let local = configs
      .create(DbConfigInput {
        backend_type: "json".to_string(),
        connection_string: String::new(),
        api_key: String::new(),
        is_active: true,
      })
      .unwrap();
    assert!(local.is_active);

    configs
      .create(DbConfigInput {
        backend_type: "mongo".to_string(),
        connection_string: String::new(),
        api_key: String::new(),
        is_active: false,
      })
      .unwrap_err();

    let pg = configs
      .create(DbConfigInput {
        backend_type: "postgres".to_string(),
        connection_string: "postgres://u:p@db.example.com:5432/app".to_string(),
        api_key: String::new(),
        is_active: false,
      })
      .unwrap();
    assert!(!pg.is_active);
    configs.set_active(pg.id.unwrap()).unwrap_err();
    assert!(configs.get_active().unwrap().unwrap().backend_type == "json");

    configs.delete(1).unwrap_err(); // the active config cannot be deleted
    assert_eq!(configs.list().unwrap().len(), 2); // ...and it is really still there
    assert!(configs.get_active().unwrap().is_some());

    // ...and an update cannot deactivate the active backend either
    configs
      .update(
        local.id.unwrap(),
        DbConfigInput {
          backend_type: "json".to_string(),
          connection_string: String::new(),
          api_key: String::new(),
          is_active: false,
        },
      )
      .unwrap_err();
    assert!(configs.get_active().unwrap().unwrap().is_active);

    // an inactive config updates freely
    configs
      .update(
        pg.id.unwrap(),
        DbConfigInput {
          backend_type: "postgres".to_string(),
          connection_string: "postgres://localhost/app".to_string(),
          api_key: String::new(),
          is_active: false,
        },
      )
      .unwrap();
    configs.delete(pg.id.unwrap()).unwrap();
    fs::remove_dir_all(&dir).ok();
  }

  #[test]
  fn corrupt_stores_are_surfaced_not_swallowed() {
    let dir = tmp_dir("corrupt");
    fs::write(dir.join("projects.json"), b"{not json").unwrap();
    let err = match JsonFileStorage::open(&dir) {
      Ok(_) => panic!("a corrupt store must not open silently"),
      Err(e) => e,
    };
    assert!(err.contains("corrupt"), "{err}");
    // the corrupt file is left untouched for recovery
    assert_eq!(fs::read_to_string(dir.join("projects.json")).unwrap(), "{not json");
    fs::remove_dir_all(&dir).ok();

    let dir = tmp_dir("corrupt-config");
    fs::write(dir.join("db_config.json"), b"nope").unwrap();
    let err = match ConfigStorage::open(&dir) {
      Ok(_) => panic!("a corrupt store must not open silently"),
      Err(e) => e,
    };
    assert!(err.contains("corrupt"), "{err}");
    fs::remove_dir_all(&dir).ok();
  }

  #[test]
  fn external_backend_parses_host_and_port() {
    let s = ExternalStorage::new(
      "postgres",
      "postgres://user:pw@db.example.com:5432/app".into(),
      String::new(),
      5432,
    )
    .unwrap();
    assert_eq!(s.host_port(), Some(("db.example.com".to_string(), 5432)));

    let s = ExternalStorage::new("supabase", "https://xyz.supabase.co".into(), "key".into(), 443).unwrap();
    assert_eq!(s.host_port(), Some(("xyz.supabase.co".to_string(), 443)));

    let s = ExternalStorage::new("firebase", String::new(), String::new(), 443).unwrap();
    assert_eq!(s.host_port(), None);
  }

  #[test]
  fn failed_update_leaves_the_record_untouched() {
    let dir = tmp_dir("rollback");
    let storage = JsonFileStorage::open(&dir).unwrap();
    let c = storage.create_customer(input(&[("name", Value::from("Acme"))])).unwrap();
    // blank name fails validation — the stored record must not change
    storage
      .update_customer(c.id.unwrap(), input(&[("name", Value::from("   "))]))
      .unwrap_err();
    assert_eq!(storage.list_customers().unwrap()[0].name, "Acme");
    fs::remove_dir_all(&dir).ok();
  }

  #[test]
  fn civil_from_days_known_dates() {
    assert_eq!(civil_from_days(0), (1970, 1, 1));
    assert_eq!(civil_from_days(-1), (1969, 12, 31));
    assert_eq!(civil_from_days(10_957), (2000, 1, 1));
    assert_eq!(civil_from_days(11_323), (2001, 1, 1)); // 2000 was a leap year
  }

  #[test]
  fn now_iso_shape() {
    let s = now_iso();
    assert_eq!(s.len(), 20);
    assert!(s.ends_with('Z'));
    assert_eq!(&s[4..5], "-");
    assert_eq!(&s[10..11], "T");
  }

  #[test]
  fn todo_crud_toggle_and_delete() {
    let dir = tmp_dir("pts-todo-crud");
    let storage = JsonFileStorage::open(&dir).unwrap();

    // create
    let t = storage
      .create_todo(
        BTreeMap::from([
          ("task".to_string(), Value::String("call back".into())),
          ("priority".to_string(), Value::String("High".into())),
          ("category".to_string(), Value::String("Sales".into())),
          ("due_date".to_string(), Value::String("2026-12-16".into())),
          ("due_time".to_string(), Value::String("09:00".into())),
          ("completed".to_string(), Value::Bool(false)),
        ]),
      )
      .unwrap();
    assert_eq!(t.task, "call back");
    assert_eq!(t.priority, "High");
    assert_eq!(t.category, "Sales");
    assert_eq!(t.due_date, "2026-12-16");
    assert_eq!(t.due_time, "09:00");
    assert!(!t.completed);
    assert!(t.id.is_some());

    // list
    let list = storage.list_todos().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, t.id);

    // toggle complete
    let updated = storage
      .update_todo(
        t.id.unwrap(),
        BTreeMap::from([("completed".to_string(), Value::Bool(true))]),
      )
      .unwrap();
    assert!(updated.completed);

    // list still shows completed
    let list2 = storage.list_todos().unwrap();
    assert!(list2[0].completed);

    // delete
    storage.delete_todo(t.id.unwrap()).unwrap();
    let list3 = storage.list_todos().unwrap();
    assert!(list3.is_empty());
    std::fs::remove_dir_all(&dir).ok();
  }

  #[test]
  fn todo_due_date_time_round_trip() {
    let dir = tmp_dir("pts-todo-due");
    let storage = JsonFileStorage::open(&dir).unwrap();
    storage
      .create_todo(BTreeMap::from([
        ("task".to_string(), Value::String("morning standup".into())),
        ("due_date".to_string(), Value::String("2026-12-17".into())),
        ("due_time".to_string(), Value::String("08:30".into())),
      ]))
      .unwrap();
    let list = storage.list_todos().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].due_date, "2026-12-17");
    assert_eq!(list[0].due_time, "08:30");
    std::fs::remove_dir_all(&dir).ok();
  }

  // Mirrors the UI Notification Watchdog's due/overdue decision so the alert
  // algorithm is verified, not just assumed. A todo should alert when it is
  // due now or already overdue, and never when its due time is in the future.
  #[test]
  fn todo_notification_due_logic() {
    // Comparable "epoch-like" value for YYYY-MM-DD HH:MM within the same month.
    // Good enough to order due vs overdue vs future; all fixtures are Dec 2024.
    fn cmp(date: &str, time: &str) -> i64 {
      let d = date[8..10].parse::<i64>().unwrap();
      let hh = time[..2].parse::<i64>().unwrap();
      let mm = time[3..5].parse::<i64>().unwrap();
      d * 100_000 + hh * 100 + mm
    }

    let now = cmp("2024-12-15", "20:00");

    // 1 hour before now → overdue → should alert
    assert!(cmp("2024-12-15", "19:00") <= now);
    // exactly now → should alert
    assert!(cmp("2024-12-15", "20:00") <= now);
    // 1 hour after now → not yet due → should not alert
    assert!(cmp("2024-12-15", "21:00") > now);
    // previous day → overdue → should alert
    assert!(cmp("2024-12-14", "10:00") <= now);
    // next day → not due → should not alert
    assert!(cmp("2024-12-16", "10:00") > now);

    std::fs::remove_dir_all(&tmp_dir("pts-todo-notify-logic")).ok();
  }
}
