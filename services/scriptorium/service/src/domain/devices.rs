//! The devices a person reads on, what each holds, and the sync that keeps it and the library in step.

use crate::domain::db::{ScriptoriumError, pool, schema};
use crate::domain::progress;
use quench_core::uuid::Uuid;
use quench_db::prelude::Db;
use scriptorium_core::device::{pick_format, valid_kind};
use scriptorium_core::{
    BookDevice, Device, DeviceDetail, Holding, NewDevice, QueueBook, SetProgress, Status,
    SyncReply, SyncRequest, Wanted,
};

/// How many devices a person may have, and how many books one sync may list.
pub const MAX_DEVICES: i64 = 20;
pub const MAX_HOLDINGS: usize = 5000;

/// What was refused about a new device.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    Name,
    Kind,
    TooMany,
    Taken,
}

impl Refused {
    #[must_use]
    pub const fn text(&self) -> &'static str {
        match self {
            Self::Name => "a device needs a name of 1 to 60 characters",
            Self::Kind => "kind is one of phone, tablet, eink",
            Self::TooMany => "that is as many devices as one person can have",
            Self::Taken => "you have a device with that name already",
        }
    }
}

/// The result of putting a book on a device.
#[derive(Debug, PartialEq, Eq)]
pub enum Queued {
    NoDevice,
    NoBook,
    NoFormat,
    Done(Box<Holding>),
}

fn device_sql(schema: &str) -> String {
    format!(
        "SELECT d.id, d.name, d.kind, d.last_seen_at::text AS last_seen, \
                (SELECT count(*) FROM {schema}.device_books x WHERE x.device_id = d.id AND x.state <> 'queued') AS books, \
                (SELECT count(*) FROM {schema}.device_books x WHERE x.device_id = d.id AND x.state = 'queued') AS queued \
           FROM {schema}.devices d"
    )
}

fn device_of(row: &quench_pg::Row) -> Result<Device, ScriptoriumError> {
    Ok(Device {
        id: row.get("id")?,
        name: row.get("name")?,
        kind: row.get("kind")?,
        last_seen: row.get("last_seen")?,
        books: row.get("books")?,
        queued: row.get("queued")?,
    })
}

/// A person's devices, by name.
pub async fn list(db: &Db, user: &str) -> Result<Vec<Device>, ScriptoriumError> {
    let pool = pool(db)?;
    let schema = schema();
    let rows = pool
        .query(
            &format!(
                "{} WHERE d.username = $1 ORDER BY lower(d.name), d.id",
                device_sql(&schema)
            ),
            &[&user],
        )
        .await?;
    rows.iter().map(device_of).collect()
}

async fn one(db: &Db, user: &str, id: &str) -> Result<Option<Device>, ScriptoriumError> {
    let pool = pool(db)?;
    let schema = schema();
    let row = pool
        .query_opt(
            &format!(
                "{} WHERE d.username = $1 AND d.id = $2",
                device_sql(&schema)
            ),
            &[&user, &id],
        )
        .await?;
    row.as_ref().map(device_of).transpose()
}

/// Registers a device.
pub async fn create(
    db: &Db,
    user: &str,
    new: &NewDevice,
) -> Result<Result<Device, Refused>, ScriptoriumError> {
    let name = new.name.trim();
    if name.is_empty() || name.chars().count() > 60 || name.chars().any(char::is_control) {
        return Ok(Err(Refused::Name));
    }
    if !valid_kind(&new.kind) {
        return Ok(Err(Refused::Kind));
    }
    let pool = pool(db)?;
    let schema = schema();
    let count: i64 = pool
        .query_one(
            &format!("SELECT count(*) AS n FROM {schema}.devices WHERE username = $1"),
            &[&user],
        )
        .await?
        .get("n")?;
    if count >= MAX_DEVICES {
        return Ok(Err(Refused::TooMany));
    }
    let id = Uuid::new_v4().to_string();
    let added = pool
        .execute(
            &format!(
                "INSERT INTO {schema}.devices (id, username, name, kind) VALUES ($1, $2, $3, $4) \
                 ON CONFLICT (username, name) DO NOTHING"
            ),
            &[&id, &user, &name, &new.kind],
        )
        .await?;
    if added == 0 {
        return Ok(Err(Refused::Taken));
    }
    Ok(Ok(one(db, user, &id)
        .await?
        .expect("the device was just added")))
}

/// Removes a device and what it holds (the books stay in the library). False when it is not the person's.
pub async fn delete(db: &Db, user: &str, id: &str) -> Result<bool, ScriptoriumError> {
    let pool = pool(db)?;
    let schema = schema();
    Ok(pool
        .execute(
            &format!("DELETE FROM {schema}.devices WHERE username = $1 AND id = $2"),
            &[&user, &id],
        )
        .await?
        > 0)
}

fn holding_of(row: &quench_pg::Row) -> Result<Holding, ScriptoriumError> {
    Ok(Holding {
        book_id: row.get("book_id")?,
        title: row.get("title")?,
        format: row.get("format")?,
        state: row.get("state")?,
        percent: row.get("percent")?,
        status: row.get("status")?,
        updated_at: row.get("updated_at")?,
    })
}

const HOLDING: &str = "SELECT x.book_id, b.title, x.format, x.state, x.percent, x.status, x.updated_at::text AS updated_at";

/// A device with its books: the waiting ones first, then by title.
pub async fn detail(
    db: &Db,
    user: &str,
    id: &str,
) -> Result<Option<DeviceDetail>, ScriptoriumError> {
    let Some(device) = one(db, user, id).await? else {
        return Ok(None);
    };
    let pool = pool(db)?;
    let schema = schema();
    let rows = pool
        .query(
            &format!(
                "{HOLDING} FROM {schema}.device_books x JOIN {schema}.books b ON b.id = x.book_id \
                  WHERE x.device_id = $1 \
                  ORDER BY (x.state = 'queued') DESC, b.sort_key, b.id"
            ),
            &[&id],
        )
        .await?;
    let books = rows.iter().map(holding_of).collect::<Result<_, _>>()?;
    Ok(Some(DeviceDetail { device, books }))
}

/// Each of the person's devices and whether it has the book (queued, present or being removed), by device name. For the
/// book's page.
pub async fn of_book(
    db: &Db,
    user: &str,
    book_id: &str,
) -> Result<Vec<BookDevice>, ScriptoriumError> {
    let pool = pool(db)?;
    let schema = schema();
    let rows = pool
        .query(
            &format!(
                "SELECT d.id, d.name, d.kind, x.state FROM {schema}.devices d \
                   LEFT JOIN {schema}.device_books x ON x.device_id = d.id AND x.book_id = $2 \
                  WHERE d.username = $1 ORDER BY lower(d.name), d.id"
            ),
            &[&user, &book_id],
        )
        .await?;
    rows.iter()
        .map(|r| {
            Ok(BookDevice {
                id: r.get("id")?,
                name: r.get("name")?,
                kind: r.get("kind")?,
                state: r.get("state")?,
            })
        })
        .collect()
}

/// Puts a book on a device's queue; the device fetches it at its next sync.
pub async fn queue(
    db: &Db,
    user: &str,
    device_id: &str,
    book: &QueueBook,
) -> Result<Queued, ScriptoriumError> {
    let Some(device) = one(db, user, device_id).await? else {
        return Ok(Queued::NoDevice);
    };
    let pool = pool(db)?;
    let schema = schema();
    let formats = pool
        .query(
            &format!("SELECT format FROM {schema}.book_files WHERE book_id = $1 ORDER BY format"),
            &[&book.book_id],
        )
        .await?
        .iter()
        .map(|r| r.get::<String, _>("format").map_err(Into::into))
        .collect::<Result<Vec<_>, ScriptoriumError>>()?;
    if formats.is_empty() {
        let known = pool
            .query_opt(
                &format!("SELECT 1 AS one FROM {schema}.books WHERE id = $1"),
                &[&book.book_id],
            )
            .await?
            .is_some();
        return Ok(if known {
            Queued::NoFormat
        } else {
            Queued::NoBook
        });
    }
    let Some(format) = pick_format(&device.kind, &formats, book.format.as_deref()) else {
        return Ok(Queued::NoFormat);
    };
    // What the device already holds stays as it is; only a book it does not have is queued.
    pool.execute(
        &format!(
            "INSERT INTO {schema}.device_books (device_id, book_id, format, state) VALUES ($1, $2, $3, 'queued') \
             ON CONFLICT (device_id, book_id) DO UPDATE SET \
               state = CASE WHEN {schema}.device_books.state = 'remove' THEN 'present' ELSE {schema}.device_books.state END, \
               updated_at = NOW()"
        ),
        &[&device_id, &book.book_id, &format],
    )
    .await?;
    let row = pool
        .query_one(
            &format!(
                "{HOLDING} FROM {schema}.device_books x JOIN {schema}.books b ON b.id = x.book_id \
                  WHERE x.device_id = $1 AND x.book_id = $2"
            ),
            &[&device_id, &book.book_id],
        )
        .await?;
    Ok(Queued::Done(Box::new(holding_of(&row)?)))
}

/// Takes a book off a device: a queued one is dropped, one the device holds is marked for the device to delete at its next
/// sync. False when the device does not have it.
pub async fn unqueue(
    db: &Db,
    user: &str,
    device_id: &str,
    book_id: &str,
) -> Result<bool, ScriptoriumError> {
    if one(db, user, device_id).await?.is_none() {
        return Ok(false);
    }
    let pool = pool(db)?;
    let schema = schema();
    let dropped = pool
        .execute(
            &format!("DELETE FROM {schema}.device_books WHERE device_id = $1 AND book_id = $2 AND state = 'queued'"),
            &[&device_id, &book_id],
        )
        .await?;
    if dropped > 0 {
        return Ok(true);
    }
    Ok(pool
        .execute(
            &format!("UPDATE {schema}.device_books SET state = 'remove', updated_at = NOW() WHERE device_id = $1 AND book_id = $2"),
            &[&device_id, &book_id],
        )
        .await?
        > 0)
}

/// The service's clock, in seconds since 1970.
#[must_use]
pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|since| i64::try_from(since.as_secs()).ok())
        .unwrap_or(0)
}

/// The time a device gives for a change, if it can be believed.
///
/// One in the future (a clock that is wrong) counts as now, so a device cannot hold the last word against everything the
/// person does later; nonsense is no time at all.
#[must_use]
pub fn trusted_at(at: Option<i64>, now: i64) -> Option<i64> {
    at.filter(|at| *at >= 0).map(|at| at.min(now))
}

/// Whether what a device reports should replace what the person has: the change the device dates newer wins; an undated one
/// only moves the person forward.
#[must_use]
pub fn device_wins(
    held: Option<(&str, i32, i64)>,
    reported_percent: Option<i32>,
    reported_status: Option<&str>,
    at: Option<i64>,
) -> bool {
    if reported_percent.is_none() && reported_status.is_none() {
        return false;
    }
    let Some((status, percent, changed)) = held else {
        return reported_percent.is_some_and(|p| p > 0)
            || reported_status.is_some_and(|s| s != "unread");
    };
    at.map_or_else(
        || {
            reported_percent.is_some_and(|p| p > percent)
                || (reported_status == Some("read") && status != "read")
        },
        |at| at > changed,
    )
}

/// A device's sync: what it holds is recorded, what the person did there is merged into their progress, and the reply says
/// what to fetch and what to delete. None when the device is not the person's.
pub async fn sync(
    db: &Db,
    user: &str,
    device_id: &str,
    request: &SyncRequest,
) -> Result<Option<SyncReply>, ScriptoriumError> {
    let Some(device) = one(db, user, device_id).await? else {
        return Ok(None);
    };
    let pool = pool(db)?;
    let schema = schema();
    pool.execute(
        &format!("UPDATE {schema}.devices SET last_seen_at = NOW() WHERE id = $1"),
        &[&device_id],
    )
    .await?;
    let mut listed: Vec<&str> = Vec::new();
    for held in request.holdings.iter().take(MAX_HOLDINGS) {
        let id = held.book_id.as_str();
        if listed.contains(&id) {
            continue;
        }
        let formats = pool
            .query(
                &format!(
                    "SELECT format FROM {schema}.book_files WHERE book_id = $1 ORDER BY format"
                ),
                &[&id],
            )
            .await?
            .iter()
            .map(|r| r.get::<String, _>("format").map_err(Into::into))
            .collect::<Result<Vec<_>, ScriptoriumError>>()?;
        // A book the library does not have (or no longer has a file of) is not recorded.
        let Some(format) = pick_format(&device.kind, &formats, held.format.as_deref())
            .or_else(|| pick_format(&device.kind, &formats, None))
        else {
            continue;
        };
        listed.push(id);
        let percent = held.percent.map(|p| p.clamp(0, 100));
        // A device that reports only how far the person got still says whether that is reading or read.
        let status = held
            .status
            .as_deref()
            .and_then(Status::parse)
            .or(match percent {
                Some(100..) => Some(Status::Read),
                Some(1..) => Some(Status::Reading),
                _ => None,
            })
            .map(Status::as_str);
        pool.execute(
            &format!(
                "INSERT INTO {schema}.device_books (device_id, book_id, format, state, percent, status) \
                 VALUES ($1, $2, $3, 'present', COALESCE($4, 0), COALESCE($5, 'unread')) \
                 ON CONFLICT (device_id, book_id) DO UPDATE SET \
                   state = CASE WHEN {schema}.device_books.state = 'remove' THEN 'remove' ELSE 'present' END, \
                   format = EXCLUDED.format, \
                   percent = COALESCE($4, {schema}.device_books.percent), \
                   status = COALESCE($5, {schema}.device_books.status), \
                   updated_at = NOW()"
            ),
            &[&device_id, &id, &format, &percent, &status],
        )
        .await?;
        merge_progress(db, user, held, percent, status).await?;
    }
    // What the device no longer lists is gone from it: fetched-and-deleted, or removed as asked. Queued books are not
    // listed yet and stay.
    let held = pool
        .query(
            &format!("SELECT book_id FROM {schema}.device_books WHERE device_id = $1 AND state <> 'queued'"),
            &[&device_id],
        )
        .await?;
    for row in &held {
        let id: String = row.get("book_id")?;
        if !listed.contains(&id.as_str()) {
            pool.execute(
                &format!("DELETE FROM {schema}.device_books WHERE device_id = $1 AND book_id = $2"),
                &[&device_id, &id],
            )
            .await?;
        }
    }
    Ok(Some(reply(db, device_id).await?))
}

/// What a device is to fetch and what it is to delete.
async fn reply(db: &Db, device_id: &str) -> Result<SyncReply, ScriptoriumError> {
    let pool = pool(db)?;
    let schema = schema();
    let download = pool
        .query(
            &format!(
                "SELECT x.book_id, b.title, x.format FROM {schema}.device_books x \
                   JOIN {schema}.books b ON b.id = x.book_id \
                  WHERE x.device_id = $1 AND x.state = 'queued' ORDER BY x.updated_at, b.id"
            ),
            &[&device_id],
        )
        .await?
        .iter()
        .map(|r| {
            Ok(Wanted {
                book_id: r.get("book_id")?,
                title: r.get("title")?,
                format: r.get("format")?,
            })
        })
        .collect::<Result<_, ScriptoriumError>>()?;
    let remove = pool
        .query(
            &format!("SELECT book_id FROM {schema}.device_books WHERE device_id = $1 AND state = 'remove' ORDER BY book_id"),
            &[&device_id],
        )
        .await?
        .iter()
        .map(|r| r.get::<String, _>("book_id").map_err(Into::into))
        .collect::<Result<_, ScriptoriumError>>()?;
    Ok(SyncReply {
        download,
        remove,
        now: now(),
    })
}

/// Applies what a device reports for one book to the person's progress when the device is the one that is ahead.
async fn merge_progress(
    db: &Db,
    user: &str,
    held: &scriptorium_core::SyncHolding,
    percent: Option<i32>,
    status: Option<&str>,
) -> Result<(), ScriptoriumError> {
    let pool = pool(db)?;
    let schema = schema();
    let current = pool
        .query_opt(
            &format!(
                "SELECT status, percent, EXTRACT(EPOCH FROM updated_at)::bigint AS changed \
                   FROM {schema}.progress WHERE username = $1 AND book_id = $2"
            ),
            &[&user, &held.book_id],
        )
        .await?;
    let current = match &current {
        Some(row) => Some((
            row.get::<String, _>("status")?,
            row.get::<i32, _>("percent")?,
            row.get::<i64, _>("changed")?,
        )),
        None => None,
    };
    let at = trusted_at(held.at, now());
    let wins = device_wins(
        current.as_ref().map(|(s, p, c)| (s.as_str(), *p, *c)),
        percent,
        status,
        at,
    );
    if wins {
        progress::set(
            db,
            user,
            &held.book_id,
            &SetProgress {
                status: status.map(str::to_string),
                percent,
                locator: held.locator.clone(),
            },
        )
        .await?;
    }
    Ok(())
}
