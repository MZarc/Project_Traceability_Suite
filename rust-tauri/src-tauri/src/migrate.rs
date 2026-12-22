//! One-time, non-destructive migration of the previous version's SQLite store.
//!
//! The original app (Node + better-sqlite3) kept its database at
//! `%APPDATA%\Project Traceability Suite\data\database.sqlite`. This module copies
//! those rows into the JSON files this version uses, preserving every id so old
//! notes, exports and screenshots still line up with the same records.
//!
//! It runs exactly once (a marker file records completion) and never overwrites
//! records that already exist in the new store.

use crate::database::write_atomic;
use crate::models::{Customer, CustomerContact, DynamicColumn, Project, Todo};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

const MARKER: &str = "migrated-from-sqlite.json";

/// Where the previous version kept its SQLite database.
pub fn legacy_db_path() -> Option<std::path::PathBuf> {
  let appdata = std::env::var("APPDATA").ok().filter(|d| !d.is_empty())?;
  Some(
    std::path::PathBuf::from(appdata)
      .join("Project Traceability Suite")
      .join("data")
      .join("database.sqlite"),
  )
}

/// Reads the legacy database (if present) and writes its rows as JSON.
/// Returns the number of migrated projects/customers/todos.
pub fn migrate_if_needed(dir: &Path) -> Result<(usize, usize, usize), String> {
  let Some(path) = legacy_db_path() else { return Ok((0, 0, 0)) };
  if !path.exists() {
    return Ok((0, 0, 0));
  }
  let marker = dir.join(MARKER);
  if marker.exists() {
    return Ok((0, 0, 0)); // already migrated
  }
  // Only migrate into a store that has no records of its own yet.
  if dir.join("projects.json").exists() || dir.join("customers.json").exists() {
    write_atomic(&marker, b"{\"skipped\":true}").map_err(|e| e.to_string())?;
    return Ok((0, 0, 0));
  }

  let rows = read_legacy(&path)?;
  if rows.projects == 0 && rows.customers == 0 && rows.todos == 0 {
    write_atomic(&marker, b"{\"empty\":true}").map_err(|e| e.to_string())?;
    return Ok((0, 0, 0));
  }

  write_atomic(&dir.join("projects.json"), rows.projects_json.as_bytes()).map_err(|e| e.to_string())?;
  write_atomic(&dir.join("customers.json"), rows.customers_json.as_bytes()).map_err(|e| e.to_string())?;
  write_atomic(&dir.join("todos.json"), rows.todos_json.as_bytes()).map_err(|e| e.to_string())?;
  write_atomic(&dir.join("dynamic_columns.json"), rows.columns_json.as_bytes()).map_err(|e| e.to_string())?;
  write_atomic(
    &marker,
    serde_json::to_vec(&Marker {
      outcome: "completed",
      projects: rows.projects,
      customers: rows.customers,
      todos: rows.todos,
    })
    .map_err(|e| e.to_string())?
    .as_slice(),
  )
  .map_err(|e| e.to_string())?;

  Ok((rows.projects, rows.customers, rows.todos))
}

/// Counts recorded in the upgrade marker, for the UI's one-time "records imported" notice.
#[derive(serde::Deserialize, serde::Serialize)]
pub struct MigratedRecords {
  pub projects: usize,
  pub customers: usize,
  pub todos: usize,
}

/// Reads the upgrade marker; `None` when this install never migrated a legacy store.
pub fn migration_summary(dir: &Path) -> Option<MigratedRecords> {
  let raw = std::fs::read_to_string(dir.join(MARKER)).ok()?;
  let value: serde_json::Value = serde_json::from_str(&raw).ok()?;
  if value.get("outcome").and_then(|v| v.as_str()) != Some("completed") {
    return None;
  }
  Some(MigratedRecords {
    projects: value.get("projects").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
    customers: value.get("customers").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
    todos: value.get("todos").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
  })
}

#[derive(serde::Serialize)]
struct Marker<'a> {
  outcome: &'a str,
  projects: usize,
  customers: usize,
  todos: usize,
}



struct LegacyRows {
  projects: usize,
  customers: usize,
  todos: usize,
  projects_json: String,
  customers_json: String,
  todos_json: String,
  columns_json: String,
}


/// Reads every legacy table, mapping by column name so a schema that gained or
/// lost an optional column still migrates cleanly.
fn read_legacy(path: &Path) -> Result<LegacyRows, String> {
  use rusqlite::{Connection, OpenFlags};

  let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
    .map_err(|e| format!("cannot open the previous database: {e}"))?;

  let projects = read_projects(&conn)?;
  let customers = read_customers(&conn)?;
  let todos = read_todos(&conn)?;
  let columns = read_columns(&conn)?;

  Ok(LegacyRows {
    projects: projects.len(),
    customers: customers.len(),
    todos: todos.len(),
    projects_json: serde_json::to_string(&projects).map_err(|e| e.to_string())?,
    customers_json: serde_json::to_string(&customers).map_err(|e| e.to_string())?,
    todos_json: serde_json::to_string(&todos).map_err(|e| e.to_string())?,
    columns_json: serde_json::to_string(&columns).map_err(|e| e.to_string())?,
  })
}

fn text(row: &rusqlite::Row<'_>, name: &str) -> String {
  row.get::<_, Option<String>>(name).ok().flatten().unwrap_or_default()
}

fn int(row: &rusqlite::Row<'_>, name: &str) -> i32 {
  row
    .get::<_, Option<i64>>(name)
    .ok()
    .flatten()
    .or_else(|| row.get::<_, Option<f64>>(name).ok().flatten().map(|f| f.round() as i64))
    .unwrap_or(0) as i32
}

fn id(row: &rusqlite::Row<'_>, name: &str) -> Option<i64> {
  row.get::<_, Option<i64>>(name).ok().flatten()
}

fn parse_json_object(raw: &str) -> BTreeMap<String, Value> {
  serde_json::from_str::<Value>(raw)
    .ok()
    .and_then(|v| match v {
      Value::Object(map) => Some(map.into_iter().collect()),
      _ => None,
    })
    .unwrap_or_default()
}

fn read_projects(conn: &rusqlite::Connection) -> Result<Vec<Project>, String> {
  let mut stmt = conn
    .prepare("SELECT * FROM projects")
    .map_err(|e| format!("previous database has no projects table: {e}"))?;
  let rows = stmt
    .query_map([], |row| {
      let stages = parse_json_object(&text(row, "stages"));
      Ok(Project {
        id: id(row, "id"),
        sr_no: text(row, "sr_no"),
        customer: text(row, "customer"),
        project_name: text(row, "project_name"),
        qty: int(row, "qty"),
        priority: text(row, "priority"),
        due_date: text(row, "due_date"),
        completion_date: text(row, "completion_date"),
        remarks: text(row, "remarks"),
        stages,
        created_at: Some(text(row, "created_at")),
      })
    })
    .map_err(|e| e.to_string())?;
  rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

fn read_customers(conn: &rusqlite::Connection) -> Result<Vec<Customer>, String> {
  let mut stmt = conn
    .prepare("SELECT * FROM customers")
    .map_err(|e| format!("previous database has no customers table: {e}"))?;
  let rows = stmt
    .query_map([], |row| {
      let contacts: Vec<CustomerContact> =
        serde_json::from_str::<Vec<CustomerContact>>(&text(row, "contacts")).unwrap_or_default();
      Ok(Customer {
        id: id(row, "id"),
        name: text(row, "name"),
        address: text(row, "address"),
        credibility: text(row, "credibility"),
        gst_no: text(row, "gst_no"),
        remarks: text(row, "remarks"),
        contacts,
        created_at: Some(text(row, "created_at")),
      })
    })
    .map_err(|e| e.to_string())?;
  rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

fn read_todos(conn: &rusqlite::Connection) -> Result<Vec<Todo>, String> {
  let mut stmt = conn
    .prepare("SELECT * FROM todos")
    .map_err(|e| format!("previous database has no todos table: {e}"))?;
  let rows = stmt
    .query_map([], |row| {
      Ok(Todo {
        id: id(row, "id"),
        task: text(row, "task"),
        priority: text(row, "priority"),
        category: text(row, "category"),
        due_date: text(row, "due_date"),
        due_time: text(row, "due_time"),
        completed: int(row, "completed") != 0,
        created_at: Some(text(row, "created_at")),
      })
    })
    .map_err(|e| e.to_string())?;
  rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

fn read_columns(conn: &rusqlite::Connection) -> Result<Vec<DynamicColumn>, String> {
  let mut stmt = conn
    .prepare("SELECT * FROM dynamic_columns")
    .map_err(|e| format!("previous database has no dynamic_columns table: {e}"))?;
  let rows = stmt
    .query_map([], |row| {
      Ok(DynamicColumn {
        id: id(row, "id"),
        name: text(row, "name"),
        r#type: {
          let t = text(row, "type");
          if t.is_empty() {
            "text".to_string()
          } else {
            t
          }
        },
        display_order: int(row, "display_order"),
      })
    })
    .map_err(|e| e.to_string())?;
  rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
  use super::*;

  // APPDATA is process-wide state: the tests that swap it must not run in
  // parallel threads, or one test's remove_var can land inside another's run.
  static APPDATA_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

  /// Builds a database with the exact shape the previous version created.
  fn seed_legacy(path: &Path) {
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.execute_batch(
      "
      CREATE TABLE projects (
        id INTEGER PRIMARY KEY AUTOINCREMENT, sr_no TEXT, customer TEXT, project_name TEXT,
        qty INTEGER, priority TEXT, due_date TEXT, completion_date TEXT, remarks TEXT,
        stages JSON DEFAULT '{}', created_at DATETIME DEFAULT CURRENT_TIMESTAMP);
      CREATE TABLE customers (
        id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, address TEXT,
        credibility TEXT DEFAULT 'Medium', gst_no TEXT, remarks TEXT,
        contacts JSON DEFAULT '[]', created_at DATETIME DEFAULT CURRENT_TIMESTAMP);
      CREATE TABLE todos (
        id INTEGER PRIMARY KEY AUTOINCREMENT, task TEXT NOT NULL, priority TEXT DEFAULT 'Medium',
        category TEXT DEFAULT 'Production', due_date TEXT, due_time TEXT,
        completed INTEGER DEFAULT 0, created_at DATETIME DEFAULT CURRENT_TIMESTAMP);
      CREATE TABLE dynamic_columns (
        id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT UNIQUE, type TEXT DEFAULT 'text', display_order INTEGER);
      INSERT INTO projects (id, sr_no, customer, project_name, qty, priority, due_date, remarks, stages)
        VALUES (4, 'SR-4', 'Acme', 'Board rev B', 120, 'High', '2026-02-01', 'rush',
                '{\"SMT_status\":\"DONE\",\"Dispatch_Shipped Qty\":\"20\"}');
      INSERT INTO customers (id, name, address, gst_no, contacts)
        VALUES (7, 'Acme', 'Pune', '27ABCDE', '[{\"contact_person\":\"Asha\",\"contact_no\":\"999\"}]');
      INSERT INTO todos (id, task, priority, category, completed) VALUES (9, 'call back', 'High', 'Sales', 1);
      INSERT INTO dynamic_columns (id, name, type, display_order) VALUES (3, 'SMT_status', 'text', 99);
      ",
    )
    .unwrap();
  }

  #[test]
  fn migrates_rows_and_preserves_ids() {
    let _guard = APPDATA_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("pts-migrate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let legacy = dir.join("legacy.sqlite");
    seed_legacy(&legacy);

    // Point the migration at the seeded file via a temporary APPDATA layout.
    let appdata = dir.join("appdata");
    std::fs::create_dir_all(appdata.join("Project Traceability Suite").join("data")).unwrap();
    std::fs::copy(&legacy, appdata.join("Project Traceability Suite").join("data").join("database.sqlite")).unwrap();
    let target = appdata.join("Project Traceability Suite");

    std::env::set_var("APPDATA", &appdata);
    let (p, c, t) = migrate_if_needed(&target).unwrap();
    std::env::remove_var("APPDATA");
    assert_eq!((p, c, t), (1, 1, 1));

    let projects: Vec<Project> =
      serde_json::from_str(&std::fs::read_to_string(target.join("projects.json")).unwrap()).unwrap();
    assert_eq!(projects[0].id, Some(4));
    assert_eq!(projects[0].sr_no, "SR-4");
    assert_eq!(projects[0].qty, 120);
    assert_eq!(projects[0].stages.get("SMT_status").unwrap(), "DONE");

    let customers: Vec<Customer> =
      serde_json::from_str(&std::fs::read_to_string(target.join("customers.json")).unwrap()).unwrap();
    assert_eq!(customers[0].id, Some(7));
    assert_eq!(customers[0].contacts[0].contact_person, "Asha");

    let todos: Vec<Todo> =
      serde_json::from_str(&std::fs::read_to_string(target.join("todos.json")).unwrap()).unwrap();
    assert!(todos[0].completed);
    assert_eq!(todos[0].id, Some(9));

    let columns: Vec<DynamicColumn> =
      serde_json::from_str(&std::fs::read_to_string(target.join("dynamic_columns.json")).unwrap()).unwrap();
    assert_eq!(columns[0].name, "SMT_status");

    // a second run does nothing (marker file)
    assert_eq!(migrate_if_needed(&target).unwrap(), (0, 0, 0));

    // the marker records the counts the UI shows in its one-time upgrade notice
    let summary = migration_summary(&target).expect("marker written");
    assert_eq!((summary.projects, summary.customers, summary.todos), (1, 1, 1));
    std::fs::remove_dir_all(&dir).ok();
  }

  #[test]
  fn no_marker_means_no_upgrade_notice() {
    let dir = std::env::temp_dir().join(format!("pts-migrate-nomark-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    assert!(migration_summary(&dir).is_none());
    std::fs::remove_dir_all(&dir).ok();
  }

  #[test]
  fn never_overwrites_an_existing_store() {
    let _guard = APPDATA_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("pts-migrate-existing-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // The user has already used this version: records of its own are present.
    std::fs::write(dir.join("projects.json"), b"[]").unwrap();

    // A legacy database is still on disk, but it must not be imported over the live store.
    let appdata = dir.join("appdata");
    std::fs::create_dir_all(appdata.join("Project Traceability Suite").join("data")).unwrap();
    let legacy = appdata.join("Project Traceability Suite").join("data").join("database.sqlite");
    seed_legacy(&legacy);

    std::env::set_var("APPDATA", &appdata);
    let (p, _c, _t) = migrate_if_needed(&dir).unwrap();
    std::env::remove_var("APPDATA");
    assert_eq!(p, 0);
    assert_eq!(std::fs::read_to_string(dir.join("projects.json")).unwrap(), "[]");
    assert!(!dir.join("customers.json").exists());
    assert!(dir.join(MARKER).exists());
    std::fs::remove_dir_all(&dir).ok();
  }
}