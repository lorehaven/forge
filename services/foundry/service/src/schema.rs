//! Comparing what the applied migrations declare with what the database has, and taking back a migration
//! that only added things.

use crate::ddl::{self, Op, Table};
use quench_core::{Context, Result, bail};
use quench_db::prelude::{
    MigrationOutcome, MigrationPlan, MigrationRunner, PlannedMigration, PostgresDb,
};
use quench_db::runner::advisory_lock_key;
use quench_pg::{Connection, ToSql};
use std::collections::{BTreeMap, BTreeSet};

pub type Tables = BTreeMap<Table, BTreeSet<String>>;

/// The tables and columns left after running these operations.
#[must_use]
pub fn declared(ops: &[Op]) -> Tables {
    let mut tables = Tables::new();
    for op in ops {
        match op {
            Op::CreateTable { table, columns } => {
                tables
                    .entry(table.clone())
                    .or_insert_with(|| columns.iter().cloned().collect());
            }
            // A table altered but not created here (another module's) is not one this compares.
            Op::AddColumn { table, column, .. } => {
                if let Some(columns) = tables.get_mut(table) {
                    columns.insert(column.clone());
                }
            }
            Op::DropColumn { table, column } => {
                if let Some(columns) = tables.get_mut(table) {
                    columns.remove(column);
                }
            }
            Op::RenameColumn { table, from, to } => {
                if let Some(columns) = tables.get_mut(table)
                    && columns.remove(from)
                {
                    columns.insert(to.clone());
                }
            }
            Op::DropTable { table } => {
                tables.remove(table);
            }
            Op::RenameTable { table, to } => {
                if let Some(columns) = tables.remove(table) {
                    let renamed = Table {
                        schema: table.schema.clone(),
                        name: to.clone(),
                    };
                    tables.insert(renamed, columns);
                }
            }
            Op::CreateIndex { .. } | Op::Other(_) => {}
        }
    }
    tables
}

/// How `actual` differs from `declared`, a line each. Tables nobody declared are only reported in schemas
/// the migrations own (not `public`, where extensions put theirs).
#[must_use]
pub fn drift(declared: &Tables, actual: &Tables, ignored: &BTreeSet<Table>) -> Vec<String> {
    let mut lines = Vec::new();
    for (table, columns) in declared {
        let Some(have) = actual.get(table) else {
            lines.push(format!("table {table} is missing"));
            continue;
        };
        for column in columns.difference(have) {
            lines.push(format!("column {table}.{column} is missing"));
        }
        for column in have.difference(columns) {
            lines.push(format!(
                "column {table}.{column} is not declared by any migration"
            ));
        }
    }
    let owned: BTreeSet<&str> = declared
        .keys()
        .map(|t| t.schema.as_str())
        .filter(|schema| *schema != "public")
        .collect();
    for table in actual.keys() {
        if owned.contains(table.schema.as_str())
            && !declared.contains_key(table)
            && !ignored.contains(table)
        {
            lines.push(format!("table {table} is not declared by any migration"));
        }
    }
    lines
}

/// The migrations of the plan that the ledger records as applied, in plan order.
async fn applied<'a>(
    runner: MigrationRunner,
    db: &PostgresDb,
    plan: &'a MigrationPlan,
) -> Result<Vec<&'a PlannedMigration>> {
    let report = runner
        .dry_run(true)
        .allow_drift(true)
        .apply(db, plan)
        .await?;
    let done: BTreeSet<&str> = report
        .results
        .iter()
        .filter(|r| r.outcome == MigrationOutcome::Skipped)
        .map(|r| r.id.as_str())
        .collect();
    Ok(plan
        .migrations
        .iter()
        .filter(|m| done.contains(m.id.as_str()))
        .collect())
}

/// What the comparison found.
#[derive(Debug, Default)]
pub struct Drift {
    pub lines: Vec<String>,
    /// Statements of applied migrations this does not read (`DO` blocks, type changes, ...): what they do
    /// may show up above as drift, or hide it.
    pub unread: usize,
}

/// Compares the applied migrations of `plan` with `information_schema`. `ledger` names the runner's own
/// tables, which no migration declares.
pub async fn compare(
    runner: MigrationRunner,
    db: &PostgresDb,
    plan: &MigrationPlan,
    ledger: &[Table],
) -> Result<Drift> {
    let ops: Vec<Op> = applied(runner, db, plan)
        .await?
        .iter()
        .flat_map(|m| ddl::ops(&m.statements))
        .collect();
    let declared = declared(&ops);
    let schemas: Vec<String> = declared.keys().map(|t| t.schema.clone()).collect();

    let rows = db
        .pool()
        .get()
        .await?
        .query(
            "SELECT table_schema::text, table_name::text, column_name::text \
             FROM information_schema.columns WHERE table_schema = ANY($1)",
            &[&quench_pg::PgArray(schemas) as &dyn ToSql],
        )
        .await?;
    let mut actual = Tables::new();
    for row in &rows {
        let table = Table {
            schema: row.get(&0_usize)?,
            name: row.get(&1_usize)?,
        };
        actual.entry(table).or_default().insert(row.get(&2_usize)?);
    }
    // Views are listed with tables; a view nobody declared is not a table that drifted.
    let views = db
        .pool()
        .get()
        .await?
        .query(
            "SELECT table_schema::text, table_name::text FROM information_schema.views",
            &[],
        )
        .await?;
    let mut ignored: BTreeSet<Table> = ledger.iter().cloned().collect();
    for row in &views {
        ignored.insert(Table {
            schema: row.get(&0_usize)?,
            name: row.get(&1_usize)?,
        });
    }

    Ok(Drift {
        lines: drift(&declared, &actual, &ignored),
        unread: ops.iter().filter(|op| matches!(op, Op::Other(_))).count(),
    })
}

/// The statements that take these operations back, newest first.
///
/// # Errors
/// Any operation other than a new table, a new nullable column or a new index.
pub fn down(ops: &[Op]) -> Result<Vec<String>> {
    ops.iter()
        .rev()
        .map(|op| match op {
            Op::CreateTable { table, .. } => Ok(format!("DROP TABLE IF EXISTS {table}")),
            Op::AddColumn {
                table,
                column,
                nullable: true,
            } => Ok(format!("ALTER TABLE {table} DROP COLUMN IF EXISTS {column}")),
            Op::CreateIndex { table, name } => {
                Ok(format!("DROP INDEX IF EXISTS {}.{name}", table.schema))
            }
            Op::AddColumn { table, column, .. } => {
                bail!("cannot revert: {table}.{column} is not nullable")
            }
            Op::Other(statement) => bail!(
                "cannot revert: only new tables, new nullable columns and new indexes can be, not `{}`",
                statement.lines().next().unwrap_or_default()
            ),
            _ => bail!("cannot revert a migration that drops or renames something"),
        })
        .collect()
}

/// Whether a later migration builds on what `ops` added.
fn builds_on(later: &[Op], ops: &[Op]) -> bool {
    let tables: BTreeSet<&Table> = ops
        .iter()
        .filter_map(|op| match op {
            Op::CreateTable { table, .. } => Some(table),
            _ => None,
        })
        .collect();
    let columns: Vec<(&Table, &str)> = ops
        .iter()
        .filter_map(|op| match op {
            Op::AddColumn { table, column, .. } => Some((table, column.as_str())),
            _ => None,
        })
        .collect();
    later.iter().any(|op| match op {
        Op::Other(statement) => {
            let text = statement.to_ascii_lowercase();
            tables.iter().any(|t| text.contains(&t.to_string()))
                || columns
                    .iter()
                    .any(|(t, c)| text.contains(&t.to_string()) && text.contains(c))
        }
        Op::CreateTable { table, .. }
        | Op::AddColumn { table, .. }
        | Op::DropTable { table }
        | Op::RenameTable { table, .. }
        | Op::CreateIndex { table, .. } => tables.contains(table),
        Op::DropColumn { table, column }
        | Op::RenameColumn {
            table,
            from: column,
            ..
        } => tables.contains(table) || columns.contains(&(table, column.as_str())),
    })
}

/// How many rows would lose something.
async fn at_risk(conn: &mut Connection, ops: &[Op]) -> Result<Vec<String>> {
    let new_tables: BTreeSet<&Table> = ops
        .iter()
        .filter_map(|op| match op {
            Op::CreateTable { table, .. } => Some(table),
            _ => None,
        })
        .collect();
    let mut found = Vec::new();
    for op in ops {
        let (what, query) = match op {
            Op::CreateTable { table, .. } => {
                (table.to_string(), format!("SELECT count(*) FROM {table}"))
            }
            Op::AddColumn { table, column, .. } if !new_tables.contains(table) => (
                format!("{table}.{column}"),
                format!("SELECT count({column}) FROM {table}"),
            ),
            _ => continue,
        };
        let rows = conn
            .query(&query, &[])
            .await
            .with_context(|| format!("could not look at {what}"))?;
        let count: i64 = rows.first().context("no count")?.get(&0_usize)?;
        if count > 0 {
            found.push(format!("{what} holds {count} value(s)"));
        }
    }
    Ok(found)
}

/// A migration ready to be taken back.
#[derive(Debug)]
pub struct Revert {
    pub id: String,
    pub statements: Vec<String>,
    ops: Vec<Op>,
}

/// Works out how to take back the applied migration `id` (`module@schema:migration-id`), changing nothing.
///
/// # Errors
/// An unknown or unapplied migration, one that does more than add, or one a later migration builds on.
pub async fn plan_revert(
    runner: MigrationRunner,
    db: &PostgresDb,
    plan: &MigrationPlan,
    id: &str,
) -> Result<Revert> {
    let applied = applied(runner, db, plan).await?;
    let Some(at) = applied.iter().position(|m| m.id == id) else {
        bail!("{id} is not an applied migration of this plan (`plan` lists them by this id)");
    };
    let ops = ddl::ops(&applied[at].statements);
    let statements = down(&ops)?;
    for later in &applied[at + 1..] {
        if builds_on(&ddl::ops(&later.statements), &ops) {
            bail!(
                "cannot revert {id}: {} builds on it, revert that first",
                later.id
            );
        }
    }
    Ok(Revert {
        id: id.to_string(),
        statements,
        ops,
    })
}

/// Runs the statements and forgets the migration, in one transaction. `ledger` is the qualified ledger table.
///
/// # Errors
/// Data would be lost and `discard_data` is not set, or a statement fails (then nothing changes).
pub async fn revert(
    db: &PostgresDb,
    ledger: &str,
    revert: &Revert,
    discard_data: bool,
) -> Result<()> {
    let mut conn = db.pool().get().await?;
    conn.batch_execute("BEGIN").await?;
    let outcome = async {
        // The lock `apply` holds, so the two do not run into each other.
        conn.query(
            "SELECT pg_advisory_xact_lock($1)",
            &[&advisory_lock_key(ledger)],
        )
        .await?;
        if !discard_data {
            let lost = at_risk(&mut conn, &revert.ops).await?;
            if !lost.is_empty() {
                bail!("{}; pass --discard-data to lose it", lost.join(", "));
            }
        }
        for statement in &revert.statements {
            conn.batch_execute(statement).await?;
        }
        conn.query(
            &format!("DELETE FROM {ledger} WHERE id = $1 RETURNING id"),
            &[&revert.id],
        )
        .await?;
        Ok(())
    }
    .await;
    let end = if outcome.is_ok() {
        "COMMIT"
    } else {
        "ROLLBACK"
    };
    conn.batch_execute(end).await?;
    drop(conn);
    outcome
}
