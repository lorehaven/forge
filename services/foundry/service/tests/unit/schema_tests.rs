use foundry_service::ddl::{self, Op, Table};
use foundry_service::schema::{declared, down, drift};
use std::collections::BTreeSet;

fn table(name: &str) -> Table {
    Table {
        schema: "app".into(),
        name: name.into(),
    }
}

fn ops(sql: &str) -> Vec<Op> {
    ddl::ops(&[sql.to_string()])
}

#[quench_test::test]
fn comments_strings_and_dollar_bodies_do_not_split_statements() {
    let found = ddl::statements(
        "-- a; b\nSELECT ';'; /* c; */ DO $$ BEGIN PERFORM 1; END $$; SELECT $tag$;$tag$",
    );
    assert_eq!(found.len(), 3, "{found:?}");
}

#[quench_test::test]
fn tables_and_columns_are_read_through_later_changes() {
    let all = ops(
        "CREATE TABLE IF NOT EXISTS app.a (id TEXT PRIMARY KEY, n NUMERIC(10, 2) DEFAULT 0, \
                   CONSTRAINT c CHECK (n > 0), UNIQUE (id, n));
         CREATE TABLE app.b (x INT);
         ALTER TABLE app.a ADD COLUMN IF NOT EXISTS due DATE, ADD note TEXT NOT NULL DEFAULT '';
         ALTER TABLE app.a RENAME COLUMN n TO amount;
         ALTER TABLE app.a DROP COLUMN IF EXISTS note;
         DROP TABLE IF EXISTS app.b;",
    );
    let tables = declared(&all);
    assert_eq!(tables.len(), 1);
    let columns: Vec<&str> = tables[&table("a")].iter().map(String::as_str).collect();
    assert_eq!(columns, ["amount", "due", "id"]);
}

#[quench_test::test]
fn drift_names_what_is_missing_and_what_is_extra() {
    let want = declared(&ops(
        "CREATE TABLE app.a (id INT, gone INT); CREATE TABLE app.lost (id INT)",
    ));
    let have = declared(&ops(
        "CREATE TABLE app.a (id INT, extra INT); CREATE TABLE app.hand (id INT); CREATE TABLE app.ledger (id INT)",
    ));
    let lines = drift(&want, &have, &BTreeSet::from([table("ledger")]));
    assert_eq!(
        lines,
        [
            "column app.a.gone is missing",
            "column app.a.extra is not declared by any migration",
            "table app.lost is missing",
            "table app.hand is not declared by any migration",
        ]
    );
}

#[quench_test::test]
fn only_additions_can_be_taken_back() {
    let added = ops("CREATE TABLE app.t (id INT);
         ALTER TABLE app.a ADD COLUMN due DATE;
         CREATE UNIQUE INDEX IF NOT EXISTS a_due ON app.a (due);");
    assert_eq!(
        down(&added).unwrap(),
        [
            "DROP INDEX IF EXISTS app.a_due",
            "ALTER TABLE app.a DROP COLUMN IF EXISTS due",
            "DROP TABLE IF EXISTS app.t",
        ]
    );
    for sql in [
        "ALTER TABLE app.a ADD COLUMN n INT NOT NULL DEFAULT 0",
        "ALTER TABLE app.a ADD CONSTRAINT u UNIQUE (n)",
        "ALTER TABLE app.a DROP COLUMN n",
        "UPDATE app.a SET n = 1",
        "CREATE TABLE app.c (LIKE app.a)",
    ] {
        assert!(down(&ops(sql)).is_err(), "{sql}");
    }
}
