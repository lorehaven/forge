//! Devices that run a pulley agent: machines Gantry cannot reach, which call it instead (see `pulley-wire`).
//!
//! A device is added here and gets a key, shown once; only the key's SHA-256 is kept. The agent sends the key with every
//! call, and each call is contact: `last_seen` is Gantry's own clock at the last one, so whether a device is up does not
//! depend on the device's clock. Removing a device is revoking its key.

use crate::domain::{GantryError, pool, schema};
use pulley_wire::{KEY_PREFIX, OFFLINE_AFTER_SECS, Report};
use quench_core::async_trait;
use quench_core::time::Time;
use quench_db::prelude::Db;
use std::collections::BTreeMap;
use std::sync::Mutex;

/// A device, as stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub created_by: String,
    pub created_at: Time,
    /// Gantry's clock at the device's last call; `None` until its first.
    pub last_seen: Option<Time>,
    /// The latest report, and when it came.
    pub report: Option<Report>,
    pub reported_at: Option<Time>,
    /// Until when its enrollment code works; `None` when it has none (used, or replaced by the key's first use).
    pub enroll_until: Option<Time>,
}

impl Device {
    /// Seconds since the device was last heard from, as of `now`; `None` if it never was.
    #[must_use]
    pub fn silent_for(&self, now: Time) -> Option<i64> {
        self.last_seen
            .map(|seen| (now.timestamp() - seen.timestamp()).max(0))
    }

    /// Whether it was heard from recently enough to count as up.
    #[must_use]
    pub fn online(&self, now: Time) -> bool {
        self.silent_for(now)
            .is_some_and(|secs| secs < OFFLINE_AFTER_SECS)
    }
}

#[async_trait]
pub trait DeviceStore: Send + Sync {
    /// Adds a device with this key and enrollment code (working for [`pulley_wire::ENROLL_VALID_SECS`]). `false` when
    /// the id is taken.
    async fn add(
        &self,
        id: &str,
        key_hash: &str,
        code_hash: &str,
        by: &str,
    ) -> Result<bool, GantryError>;
    /// Gives a device a new key and enrollment code; the old ones stop working. `false` when there is no such device.
    async fn rekey(&self, id: &str, key_hash: &str, code_hash: &str) -> Result<bool, GantryError>;
    /// Trades a working enrollment code for a new key: the device it was for, now with that key and no code. `None`
    /// when no device has that code, or it expired.
    async fn enroll(&self, code_hash: &str, key_hash: &str) -> Result<Option<String>, GantryError>;
    /// `false` when there was no such device.
    async fn remove(&self, id: &str) -> Result<bool, GantryError>;
    async fn list(&self) -> Result<Vec<Device>, GantryError>;
    async fn get(&self, id: &str) -> Result<Option<Device>, GantryError>;
    /// The device a key belongs to, marking it seen: every call an agent makes starts here.
    async fn contact(&self, key_hash: &str) -> Result<Option<String>, GantryError>;
    /// Keeps a device's latest report.
    async fn report(&self, id: &str, report: &Report) -> Result<(), GantryError>;
}

/// A new key: the prefix and 64 hex digits (256 random bits).
#[must_use]
pub fn new_key() -> String {
    let bytes = quench_core::random::bytes::<32>();
    format!("{KEY_PREFIX}{}", hex(&bytes))
}

/// A new enrollment code, as typed (no dash): [`pulley_wire::CODE_LEN`] letters of [`pulley_wire::CODE_ALPHABET`]. The
/// alphabet has 32 letters, so a random byte picks one without bias.
#[must_use]
pub fn new_code() -> String {
    quench_core::random::bytes::<{ pulley_wire::CODE_LEN }>()
        .iter()
        .map(|b| char::from(pulley_wire::CODE_ALPHABET[usize::from(*b) % 32]))
        .collect()
}

/// What is stored of a key.
#[must_use]
pub fn hash_key(key: &str) -> String {
    hex(&quench_crypto::hash::sha256(key.as_bytes()))
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        })
}

/// The devices in Postgres.
#[derive(Debug)]
pub struct PgDevices {
    db: Db,
}

impl PgDevices {
    #[must_use]
    pub const fn new(db: Db) -> Self {
        Self { db }
    }
}

const COLUMNS: &str = "id, created_by, created_at, last_seen, report, reported_at, enroll_until";

fn from_row(row: &quench_pg::Row) -> Result<Device, GantryError> {
    let report: Option<quench_serde::Value> = row.get("report")?;
    Ok(Device {
        id: row.get("id")?,
        created_by: row.get("created_by")?,
        created_at: row.get("created_at")?,
        last_seen: row.get("last_seen")?,
        // A report this Gantry cannot read (written by a newer one) is no report, not a broken page.
        report: report.and_then(|value| quench_serde::from_value(&value).ok()),
        reported_at: row.get("reported_at")?,
        enroll_until: row.get("enroll_until")?,
    })
}

#[async_trait]
impl DeviceStore for PgDevices {
    async fn add(
        &self,
        id: &str,
        key_hash: &str,
        code_hash: &str,
        by: &str,
    ) -> Result<bool, GantryError> {
        let pool = pool(&self.db)?;
        let schema = schema();
        let sql = format!(
            "INSERT INTO {schema}.pulley_devices (id, key_hash, created_by, enroll_hash, enroll_until) \
             VALUES ($1, $2, $3, $4, NOW() + make_interval(secs => $5::text::int)) ON CONFLICT (id) DO NOTHING"
        );
        let valid = pulley_wire::ENROLL_VALID_SECS.to_string();
        Ok(pool
            .execute(&sql, &[&id, &key_hash, &by, &code_hash, &valid])
            .await?
            == 1)
    }

    async fn rekey(&self, id: &str, key_hash: &str, code_hash: &str) -> Result<bool, GantryError> {
        let pool = pool(&self.db)?;
        let schema = schema();
        let sql = format!(
            "UPDATE {schema}.pulley_devices SET key_hash = $2, enroll_hash = $3, \
             enroll_until = NOW() + make_interval(secs => $4::text::int) WHERE id = $1"
        );
        let valid = pulley_wire::ENROLL_VALID_SECS.to_string();
        Ok(pool
            .execute(&sql, &[&id, &key_hash, &code_hash, &valid])
            .await?
            == 1)
    }

    async fn enroll(&self, code_hash: &str, key_hash: &str) -> Result<Option<String>, GantryError> {
        let pool = pool(&self.db)?;
        let schema = schema();
        let sql = format!(
            "UPDATE {schema}.pulley_devices SET key_hash = $2, enroll_hash = NULL, enroll_until = NULL \
             WHERE enroll_hash = $1 AND enroll_until > NOW() RETURNING id"
        );
        let row = pool.query_opt(&sql, &[&code_hash, &key_hash]).await?;
        row.map(|row| row.get("id")).transpose().map_err(Into::into)
    }

    async fn remove(&self, id: &str) -> Result<bool, GantryError> {
        let pool = pool(&self.db)?;
        let schema = schema();
        let sql = format!("DELETE FROM {schema}.pulley_devices WHERE id = $1");
        Ok(pool.execute(&sql, &[&id]).await? == 1)
    }

    async fn list(&self) -> Result<Vec<Device>, GantryError> {
        let pool = pool(&self.db)?;
        let schema = schema();
        let sql = format!("SELECT {COLUMNS} FROM {schema}.pulley_devices ORDER BY id");
        let rows = pool.query(&sql, &[]).await?;
        rows.iter().map(from_row).collect()
    }

    async fn get(&self, id: &str) -> Result<Option<Device>, GantryError> {
        let pool = pool(&self.db)?;
        let schema = schema();
        let sql = format!("SELECT {COLUMNS} FROM {schema}.pulley_devices WHERE id = $1");
        let row = pool.query_opt(&sql, &[&id]).await?;
        row.as_ref().map(from_row).transpose()
    }

    async fn contact(&self, key_hash: &str) -> Result<Option<String>, GantryError> {
        let pool = pool(&self.db)?;
        let schema = schema();
        let sql = format!(
            "UPDATE {schema}.pulley_devices SET last_seen = NOW(), enroll_hash = NULL, enroll_until = NULL \
             WHERE key_hash = $1 RETURNING id"
        );
        let row = pool.query_opt(&sql, &[&key_hash]).await?;
        row.map(|row| row.get("id")).transpose().map_err(Into::into)
    }

    async fn report(&self, id: &str, report: &Report) -> Result<(), GantryError> {
        let pool = pool(&self.db)?;
        let schema = schema();
        let sql = format!(
            "UPDATE {schema}.pulley_devices SET report = $2, reported_at = NOW(), last_seen = NOW() \
             WHERE id = $1"
        );
        pool.execute(&sql, &[&id, &quench_serde::to_value(report)])
            .await?;
        Ok(())
    }
}

/// The devices in memory: for tests, and a Gantry run without a database.
#[derive(Debug, Default)]
pub struct MemoryDevices {
    rows: Mutex<BTreeMap<String, (String, Device)>>,
    /// Enrollment code hashes, by device.
    codes: Mutex<BTreeMap<String, String>>,
}

impl MemoryDevices {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn rows(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, (String, Device)>> {
        self.rows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn codes(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, String>> {
        self.codes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn set_code(&self, id: &str, code_hash: &str) {
        self.codes().insert(id.to_string(), code_hash.to_string());
        if let Some((_, device)) = self.rows().get_mut(id) {
            device.enroll_until = Some(Time::from_unix(
                Time::now().timestamp() + pulley_wire::ENROLL_VALID_SECS,
            ));
        }
    }

    /// Sets until when a device's enrollment code works, as a test needs it.
    pub fn set_enroll_until(&self, id: &str, at: Option<Time>) {
        if let Some((_, device)) = self.rows().get_mut(id) {
            device.enroll_until = at;
        }
    }

    /// Sets when a device was last heard from, as a test needs it.
    pub fn set_last_seen(&self, id: &str, at: Option<Time>) {
        if let Some((_, device)) = self.rows().get_mut(id) {
            device.last_seen = at;
        }
    }
}

#[async_trait]
impl DeviceStore for MemoryDevices {
    async fn add(
        &self,
        id: &str,
        key_hash: &str,
        code_hash: &str,
        by: &str,
    ) -> Result<bool, GantryError> {
        let device = Device {
            id: id.to_string(),
            created_by: by.to_string(),
            created_at: Time::now(),
            last_seen: None,
            report: None,
            reported_at: None,
            enroll_until: None,
        };
        let mut rows = self.rows();
        let taken = rows.contains_key(id) || rows.values().any(|(hash, _)| hash == key_hash);
        if !taken {
            rows.insert(id.to_string(), (key_hash.to_string(), device));
        }
        drop(rows);
        if !taken {
            self.set_code(id, code_hash);
        }
        Ok(!taken)
    }

    async fn rekey(&self, id: &str, key_hash: &str, code_hash: &str) -> Result<bool, GantryError> {
        let found = self.rows().get_mut(id).is_some_and(|(hash, _)| {
            *hash = key_hash.to_string();
            true
        });
        if found {
            self.set_code(id, code_hash);
        }
        Ok(found)
    }

    async fn enroll(&self, code_hash: &str, key_hash: &str) -> Result<Option<String>, GantryError> {
        let found = self
            .codes()
            .iter()
            .find(|(_, hash)| *hash == code_hash)
            .map(|(id, _)| id.clone());
        let Some(id) = found else {
            return Ok(None);
        };
        let now = Time::now().timestamp();
        let traded = self.rows().get_mut(&id).is_some_and(|(hash, device)| {
            let works = device
                .enroll_until
                .is_some_and(|until| until.timestamp() > now);
            if works {
                *hash = key_hash.to_string();
                device.enroll_until = None;
            }
            works
        });
        if !traded {
            return Ok(None);
        }
        self.codes().remove(&id);
        Ok(Some(id))
    }

    async fn remove(&self, id: &str) -> Result<bool, GantryError> {
        self.codes().remove(id);
        Ok(self.rows().remove(id).is_some())
    }

    async fn list(&self) -> Result<Vec<Device>, GantryError> {
        Ok(self.rows().values().map(|(_, d)| d.clone()).collect())
    }

    async fn get(&self, id: &str) -> Result<Option<Device>, GantryError> {
        Ok(self.rows().get(id).map(|(_, d)| d.clone()))
    }

    async fn contact(&self, key_hash: &str) -> Result<Option<String>, GantryError> {
        let id = self
            .rows()
            .values_mut()
            .find(|(hash, _)| hash == key_hash)
            .map(|(_, device)| {
                device.last_seen = Some(Time::now());
                device.enroll_until = None;
                device.id.clone()
            });
        if let Some(id) = &id {
            self.codes().remove(id);
        }
        Ok(id)
    }

    async fn report(&self, id: &str, report: &Report) -> Result<(), GantryError> {
        if let Some((_, device)) = self.rows().get_mut(id) {
            device.report = Some(report.clone());
            device.reported_at = Some(Time::now());
            device.last_seen = device.reported_at;
        }
        Ok(())
    }
}

/// What the Pulley routes are given: the devices and their commands, wherever they are kept.
pub struct Pulley {
    pub devices: std::sync::Arc<dyn DeviceStore>,
    pub commands: std::sync::Arc<dyn crate::domain::pulley_commands::CommandStore>,
    /// How long a wait at `next` is held open, at most. [`pulley_wire::POLL_WAIT_SECS`], less in tests.
    pub max_wait: std::time::Duration,
    /// Gantry's path prefix (`/gantry`, or empty), for the address a new device is told to call.
    pub base_path: String,
    /// Woken when a command is queued, so a device waiting at `next` gets it at once.
    pub wake: tokio::sync::Notify,
    /// Wrong enrollment codes in the current minute: when it started, and how many.
    enroll_misses: Mutex<(std::time::Instant, u32)>,
}

impl Pulley {
    #[must_use]
    pub fn new(
        devices: std::sync::Arc<dyn DeviceStore>,
        commands: std::sync::Arc<dyn crate::domain::pulley_commands::CommandStore>,
    ) -> Self {
        Self {
            devices,
            commands,
            max_wait: std::time::Duration::from_secs(pulley_wire::POLL_WAIT_SECS),
            base_path: String::new(),
            wake: tokio::sync::Notify::new(),
            enroll_misses: Mutex::new((std::time::Instant::now(), 0)),
        }
    }

    /// Whether another enrollment attempt may be made now: no more than [`ENROLL_MISSES_PER_MINUTE`] wrong codes a
    /// minute, from anyone. With 40-bit codes that work 15 minutes, guessing is hopeless either way; this keeps it so.
    pub fn may_try_enroll(&self) -> bool {
        let mut misses = self
            .enroll_misses
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if misses.0.elapsed() >= std::time::Duration::from_secs(60) {
            *misses = (std::time::Instant::now(), 0);
        }
        misses.1 < ENROLL_MISSES_PER_MINUTE
    }

    /// Counts a wrong enrollment code.
    pub fn missed_enroll(&self) {
        let mut misses = self
            .enroll_misses
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        misses.1 = misses.1.saturating_add(1);
    }
}

/// Wrong enrollment codes Gantry takes in a minute, from anyone, before it answers `429`.
pub const ENROLL_MISSES_PER_MINUTE: u32 = 20;

impl std::fmt::Debug for Pulley {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Pulley { .. }")
    }
}
