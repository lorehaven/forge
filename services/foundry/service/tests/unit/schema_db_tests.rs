//! Against a real Postgres, in `FOUNDRY_TEST_DATABASE_URL`; skipped without one. Uses a schema of its own.

use foundry_service::ddl::Table;
use foundry_service::schema::{compare, plan_revert, revert};
use quench_db::prelude::{Catalog, InstallRequest, MigrationPlan, MigrationRunner, PostgresDb};

#[quench_test::test]
async fn drift_is_found_and_an_additive_migration_is_reverted() {
    let Ok(url) = std::env::var("FOUNDRY_TEST_DATABASE_URL") else {
        return;
    };
    let name = format!("fd{}", quench_core::uuid::Uuid::new_v4().simple());
    let dir = std::env::temp_dir().join(&name);
    std::fs::create_dir_all(dir.join("demo")).unwrap();
    std::fs::write(
        dir.join("demo/module.toml"),
        "name = \"demo\"\nversion = \"1.0.0\"\n",
    )
    .unwrap();
    for (file, sql) in [
        ("0001-a", "CREATE TABLE ${schema}.a (id INT)"),
        ("0002-b", "ALTER TABLE ${schema}.a ADD COLUMN due DATE"),
    ] {
        std::fs::write(
            dir.join(format!("demo/{file}.toml")),
            format!("[[migrations]]\nid = \"{file}\"\nauthor = \"t\"\n[[migrations.changes]]\nsql = \"{sql}\"\n"),
        )
        .unwrap();
    }
    let catalog = Catalog::load(&dir).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    let request = InstallRequest::parse(&format!("demo:{name}")).unwrap();
    let plan = MigrationPlan::resolve(&catalog, &[request]).unwrap();
    let runner = || MigrationRunner::new().ledger_schema(&name);
    let db = PostgresDb::new(&url).await.unwrap();
    db.pool()
        .batch_execute(&format!("CREATE SCHEMA {name}"))
        .await
        .unwrap();
    runner().apply(&db, &plan).await.unwrap();

    let ledger = ["forge_migrations", "forge_modules"].map(|table| Table {
        schema: name.clone(),
        name: table.into(),
    });
    let clean = compare(runner(), &db, &plan, &ledger).await.unwrap();
    assert_eq!(clean.lines, Vec::<String>::new());

    db.pool()
        .batch_execute(&format!(
            "ALTER TABLE {name}.a ADD COLUMN by_hand INT; INSERT INTO {name}.a (id, due) VALUES (1, '2026-01-01')"
        ))
        .await
        .unwrap();
    let dirty = compare(runner(), &db, &plan, &ledger).await.unwrap();
    assert_eq!(dirty.lines.len(), 1, "{:?}", dirty.lines);

    let first = format!("demo@{name}:0001-a");
    let second = format!("demo@{name}:0002-b");
    assert!(
        plan_revert(runner(), &db, &plan, &first).await.is_err(),
        "0002 builds on it"
    );
    let back = plan_revert(runner(), &db, &plan, &second).await.unwrap();
    let table = format!("{name}.forge_migrations");
    let kept = revert(&db, &table, &back, false).await.unwrap_err();
    assert!(kept.to_string().contains("holds 1 value"), "{kept}");
    revert(&db, &table, &back, true).await.unwrap();
    assert!(
        plan_revert(runner(), &db, &plan, &second).await.is_err(),
        "no longer applied"
    );
    // Applying again puts it back.
    runner().apply(&db, &plan).await.unwrap();

    db.pool()
        .batch_execute(&format!("DROP SCHEMA {name} CASCADE"))
        .await
        .unwrap();
}
