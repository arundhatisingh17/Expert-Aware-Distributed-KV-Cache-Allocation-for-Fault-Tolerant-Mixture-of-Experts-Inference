use rusqlite::{Connection, Result, params};
use std::path::Path;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Put {
    pub request_id: String,
    pub key: String,
    pub value: String,
    pub expected_version: i64,
}

impl Put {
    fn from_row(row: &rusqlite::Row<'_>) -> Result<Self> {
        Ok(Self {
            request_id: row.get("request_id")?,
            key: row.get("key")?,
            value: row.get("value")?,
            expected_version: row.get("expected_version")?,
        })
    }
}

pub struct Outbox(Connection);

impl Outbox {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let db = Connection::open(path)?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS pending (
            request_id TEXT PRIMARY KEY NOT NULL,
            key TEXT NOT NULL,
            value TEXT NOT NULL,
            expected_version INTEGER NOT NULL CHECK(expected_version >= 0)
        ) STRICT;
            CREATE UNIQUE INDEX IF NOT EXISTS pending_key ON pending(key);
            CREATE TABLE IF NOT EXISTS outcomes(id TEXT PRIMARY KEY, edit TEXT, result TEXT);
            CREATE TABLE IF NOT EXISTS cache(key TEXT PRIMARY KEY, value TEXT, version INTEGER);",
        )?;
        Ok(Self(db))
    }

    /// Queue a new edit. For retries, read the original command with pending().
    pub fn put(&mut self, key: &str, value: &str, expected_version: i64) -> Result<Put> {
        let tx = self.0.transaction()?;
        let put = tx.query_row(
            "INSERT INTO pending (request_id, key, value, expected_version)
             VALUES (lower(hex(randomblob(16))), ?, ?, ?)
             RETURNING request_id, key, value, expected_version",
            params![key, value, expected_version],
            Put::from_row,
        )?;
        tx.commit()?;
        Ok(put)
    }

    /// Load edits in insertion order, preserving their original request IDs.
    pub fn pending(&self) -> Result<Vec<Put>> {
        let mut stmt = self.0.prepare(
            "SELECT request_id, key, value, expected_version FROM pending ORDER BY rowid",
        )?;
        stmt.query_map([], Put::from_row)?.collect()
    }

    /// Store an edit with a caller-supplied ID.
    pub fn enqueue(
        &mut self,
        id: &str,
        key: &str,
        value: &str,
        expected_version: i64,
    ) -> Result<()> {
        let tx = self.0.transaction()?;
        tx.execute(
            "INSERT INTO pending (request_id, key, value, expected_version) VALUES (?, ?, ?, ?)",
            params![id, key, value, expected_version],
        )?;
        tx.commit()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_edit_survives_reopen() -> Result<()> {
        let path = std::env::temp_dir().join(format!("edge-raft-{}.sqlite", std::process::id()));
        let file = std::fs::File::create_new(&path).unwrap();
        drop(file);
        let original = Outbox::open(&path)?.put("milk", "done", 3)?;
        let pending = Outbox::open(&path)?.pending()?;
        std::fs::remove_file(path).unwrap();
        assert_eq!(pending, [original]);
        Ok(())
    }

    #[test]
    fn new_edits_get_distinct_ids_but_retries_keep_them() -> Result<()> {
        let mut outbox = Outbox::open(":memory:")?;
        let first = outbox.put("milk", "done", 3)?;
        assert!(outbox.put("milk", "other", 3).is_err());
        let second = outbox.put("bread", "done", 3)?;
        assert_ne!(first.request_id, second.request_id);
        assert_eq!(first.key, "milk");
        assert_eq!(first.value, "done");
        assert_eq!(first.expected_version, 3);
        let edits = [first, second];
        assert_eq!(outbox.pending()?, edits);
        assert_eq!(outbox.pending()?, edits);
        Ok(())
    }

    #[test]
    fn invalid_version_leaves_queue_empty() -> Result<()> {
        let mut outbox = Outbox::open(":memory:")?;
        assert!(outbox.put("milk", "done", -1).is_err());
        assert!(outbox.pending()?.is_empty());
        Ok(())
    }
}

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
pub type AnyResult<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Serialize, Deserialize, Debug, Clone)]
pub enum Command {
    Write(Put),
    Read(String),
    Local(String),
    Status,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct Item {
    pub value: Option<String>,
    pub version: i64,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Reply {
    pub status: String,
    pub item: Item,
}

#[derive(Default)]
pub struct Machine {
    items: HashMap<String, Item>,
    results: HashMap<String, (Put, Reply)>,
}

impl Machine {
    pub fn get(&self, key: &str) -> Item {
        self.items.get(key).cloned().unwrap_or_default()
    }

    // Only the Raft apply loop calls this. Restart rebuilds both maps from the committed prefix.
    pub fn apply(&mut self, cmd: Command) -> Reply {
        match cmd {
            Command::Read(key) => Reply {
                status: "read".into(),
                item: self.get(&key),
            },
            Command::Write(p) => {
                if let Some((original, r)) = self.results.get(&p.request_id) {
                    if original == &p {
                        return r.clone();
                    }
                    return Reply {
                        status: "id_collision".into(),
                        item: self.get(&p.key),
                    };
                }
                let mut item = self.get(&p.key);
                let status = if item.version == p.expected_version && item.version < i64::MAX {
                    item.version += 1;
                    item.value = Some(p.value.clone());
                    self.items.insert(p.key.clone(), item.clone());
                    "committed"
                } else {
                    "conflict"
                };
                let r = Reply {
                    status: status.into(),
                    item,
                };
                self.results.insert(p.request_id.clone(), (p, r.clone()));
                r
            }
            _ => unreachable!("local queries are never proposed"),
        }
    }
}

impl Outbox {
    pub fn remember(&self, key: &str, item: &Item) -> Result<()> {
        self.0.execute("INSERT INTO cache VALUES(?,?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value, version=excluded.version WHERE excluded.version>=cache.version",params![key,item.value,item.version])?;
        Ok(())
    }
    pub fn cached(&self, key: &str) -> Result<Option<Item>> {
        use rusqlite::OptionalExtension;
        self.0
            .query_row("SELECT value,version FROM cache WHERE key=?", [key], |r| {
                Ok(Item {
                    value: r.get(0)?,
                    version: r.get(1)?,
                })
            })
            .optional()
    }
    pub fn finish(&mut self, p: &Put, r: &Reply) -> AnyResult<()> {
        if !matches!(r.status.as_str(), "committed" | "conflict") {
            return Err("unexpected outcome".into());
        }
        let tx = self.0.unchecked_transaction()?;
        if tx.execute("DELETE FROM pending WHERE request_id=?", [&p.request_id])? == 1 {
            tx.execute(
                "INSERT INTO outcomes VALUES(?,?,?)",
                params![
                    p.request_id,
                    serde_json::to_string(p)?,
                    serde_json::to_string(r)?
                ],
            )?;
            self.remember(&p.key, &r.item)?;
        }
        tx.commit()?;
        Ok(())
    }
    pub fn history(&self) -> Result<Vec<String>> {
        self.0
            .prepare("SELECT edit,result FROM outcomes ORDER BY rowid")?
            .query_map([], |r| {
                Ok(format!(
                    "{} {}",
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?
                ))
            })?
            .collect()
    }
}
