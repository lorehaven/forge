//! `PgStore` against a real database. Skipped unless `GANTRY_TEST_DATABASE_URL` points at one with the
//! gantry module installed (`foundry-service apply -i gantry`).
// The custom harness does not set `cfg(test)`, so clippy no longer treats these files as test code.
#![allow(clippy::wildcard_imports)]

use gantry_service::domain::operation::*;
use gantry_service::domain::steps::Plan;
use quench_db::prelude::Db;

#[quench_test::test]
async fn pg_store_round_trip() {
    let Ok(url) = std::env::var("GANTRY_TEST_DATABASE_URL") else {
        return;
    };
    let db = Db::connect(&url).await.unwrap();
    let store = PgStore::new(db);
    let plan = Plan {
        title: "t".into(),
        summary: vec!["a".into()],
        touches: vec!["ml".into()],
        ..Plan::default()
    };
    let op = store
        .create(&NewOperation {
            kind: "k".into(),
            title: "T".into(),
            scope: format!("s{}", quench_core::uuid::Uuid::new_v4()),
            plan: plan.clone(),
            requested_by: "me".into(),
        })
        .await
        .unwrap();
    assert_eq!(op.plan, plan);
    assert!(store.get(&op.id).await.unwrap().is_some());
    assert!(!store.list(10).await.unwrap().is_empty());
    let claimed = store.claim_next().await.unwrap();
    assert!(claimed.is_some());
    store
        .finish(
            &op.id,
            State::Succeeded,
            None,
            Some("log"),
            Some(quench_serde::json!({"ok": true})),
        )
        .await
        .unwrap();
    let done = store.get(&op.id).await.unwrap().unwrap();
    assert_eq!(done.result, Some(quench_serde::json!({"ok": true})));
    store
        .set_inventory(
            "ml",
            &Inventory {
                version: "1.0.0".into(),
                resources: vec![],
            },
        )
        .await
        .unwrap();
    assert_eq!(
        store.all_inventories().await.unwrap()["ml"].version,
        "1.0.0"
    );
    store
        .set_deployment_state("d", "stopped", "me")
        .await
        .unwrap();
    assert_eq!(store.deployment_states().await.unwrap()["d"], "stopped");
    let saved = store
        .save_plan(&NewPlan {
            target: "ml".into(),
            action: "upgrade".into(),
            version: Some("1".into()),
            basis: None,
            plan,
            created_by: "me".into(),
        })
        .await
        .unwrap();
    assert!(store.claim_plan(&saved.id).await.unwrap());
    assert!(!store.claim_plan(&saved.id).await.unwrap());
    store.settle_plan(&saved.id, Some(&op.id)).await.unwrap();
    assert_eq!(
        store
            .plan(&saved.id)
            .await
            .unwrap()
            .unwrap()
            .operation_id
            .as_deref(),
        Some(op.id.as_str())
    );
}

#[quench_test::test]
async fn pg_devices_round_trip() {
    use gantry_service::domain::pulley::{DeviceStore, PgDevices, hash_key, new_code, new_key};
    let Ok(url) = std::env::var("GANTRY_TEST_DATABASE_URL") else {
        return;
    };
    let devices = PgDevices::new(Db::connect(&url).await.unwrap());
    let id = format!(
        "t{}",
        &quench_core::uuid::Uuid::new_v4().simple().to_string()[..12]
    );
    let (first, code) = (new_key(), new_code());
    assert!(
        devices
            .add(&id, &hash_key(&first), &hash_key(&code), "me")
            .await
            .unwrap()
    );
    assert!(
        !devices
            .add(&id, &hash_key(&new_key()), &hash_key(&new_code()), "me")
            .await
            .unwrap()
    );
    let added = devices.get(&id).await.unwrap().unwrap();
    assert!(added.last_seen.is_none());
    assert!(
        added.enroll_until.is_some_and(
            |until| until.timestamp() > quench_core::time::Time::now().timestamp() + 800
        )
    );

    // The code is traded once for a new key; the key shown at the add stops working.
    let key = new_key();
    assert_eq!(
        devices
            .enroll(&hash_key(&new_code()), &hash_key(&key))
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        devices
            .enroll(&hash_key(&code), &hash_key(&key))
            .await
            .unwrap()
            .as_deref(),
        Some(id.as_str())
    );
    assert_eq!(
        devices
            .enroll(&hash_key(&code), &hash_key(&new_key()))
            .await
            .unwrap(),
        None,
        "once only"
    );
    assert_eq!(devices.contact(&hash_key(&first)).await.unwrap(), None);
    assert!(
        devices
            .get(&id)
            .await
            .unwrap()
            .unwrap()
            .enroll_until
            .is_none()
    );

    assert_eq!(
        devices.contact(&hash_key(&key)).await.unwrap().as_deref(),
        Some(id.as_str())
    );
    assert_eq!(devices.contact(&hash_key(&new_key())).await.unwrap(), None);
    let report = pulley_wire::Report {
        agent: pulley_wire::Agent {
            hostname: "nas".into(),
            ..pulley_wire::Agent::default()
        },
        ..pulley_wire::Report::default()
    };
    devices.report(&id, &report).await.unwrap();
    let device = devices.get(&id).await.unwrap().unwrap();
    assert_eq!(device.report, Some(report));
    assert!(device.online(quench_core::time::Time::now()));
    assert!(devices.list().await.unwrap().iter().any(|d| d.id == id));

    let (fresh, code) = (new_key(), new_code());
    assert!(
        devices
            .rekey(&id, &hash_key(&fresh), &hash_key(&code))
            .await
            .unwrap()
    );
    assert_eq!(devices.contact(&hash_key(&key)).await.unwrap(), None);
    // Using the new key first spends the new code.
    assert!(devices.contact(&hash_key(&fresh)).await.unwrap().is_some());
    assert_eq!(
        devices
            .enroll(&hash_key(&code), &hash_key(&new_key()))
            .await
            .unwrap(),
        None
    );
    assert!(devices.remove(&id).await.unwrap());
    assert!(!devices.remove(&id).await.unwrap());
}

#[quench_test::test]
async fn pg_commands_round_trip() {
    use gantry_service::domain::pulley::{DeviceStore, PgDevices, hash_key, new_code, new_key};
    use gantry_service::domain::pulley_commands::{CommandStore, PgCommands};
    use pulley_wire::{Command, CommandUpdate, MAX_OUTPUT_BYTES};
    use quench_core::time::Time;
    let Ok(url) = std::env::var("GANTRY_TEST_DATABASE_URL") else {
        return;
    };
    let db = Db::connect(&url).await.unwrap();
    let devices = PgDevices::new(db.clone());
    let commands = PgCommands::new(db);
    let id = format!(
        "t{}",
        &quench_core::uuid::Uuid::new_v4().simple().to_string()[..12]
    );
    assert!(
        devices
            .add(&id, &hash_key(&new_key()), &hash_key(&new_code()), "me")
            .await
            .unwrap()
    );
    let give = |kind: &str| Command {
        kind: kind.to_string(),
        job: "docs".to_string(),
        ..Command::default()
    };

    let first = commands.queue(&id, give("run"), "ana").await.unwrap();
    let second = commands.queue(&id, give("dry_run"), "ana").await.unwrap();
    assert_eq!(first.state, "queued");
    assert_eq!(first.command.id, first.id);

    let taken = commands.claim(&id).await.unwrap().unwrap();
    assert_eq!(
        (taken.id.as_str(), taken.state.as_str()),
        (first.id.as_str(), "sent")
    );
    assert!(taken.sent_at.is_some());
    assert!(
        !commands.cancel(&first.id).await.unwrap(),
        "taken is not cancellable"
    );
    assert!(commands.cancel(&second.id).await.unwrap());
    assert!(commands.claim(&id).await.unwrap().is_none());

    let say = |output: &str, state: Option<&str>| CommandUpdate {
        output: output.to_string(),
        state: state.map(str::to_string),
        error: None,
    };
    assert!(
        commands
            .progress(&id, &first.id, &say("a\n", Some("running")))
            .await
            .unwrap()
    );
    assert!(
        !commands
            .progress("other", &first.id, &say("x", None))
            .await
            .unwrap()
    );
    let big = "y".repeat(MAX_OUTPUT_BYTES);
    assert!(
        commands
            .progress(&id, &first.id, &say(&big, None))
            .await
            .unwrap()
    );
    let row = commands.get(&first.id).await.unwrap().unwrap();
    assert_eq!(row.output.len(), MAX_OUTPUT_BYTES, "the end is kept");
    assert_eq!(row.state, "running");

    // Listed as running: kept. Not listed, handed out before the cutoff: lost.
    let later = Time::from_unix(Time::now().timestamp() + 60);
    assert_eq!(
        commands
            .lose(&id, std::slice::from_ref(&first.id), later)
            .await
            .unwrap(),
        0
    );
    assert_eq!(commands.lose(&id, &[], later).await.unwrap(), 1);
    let lost = commands.get(&first.id).await.unwrap().unwrap();
    assert_eq!(lost.state, "lost");
    assert!(lost.finished_at.is_some());
    assert!(
        !commands
            .progress(&id, &first.id, &say("late", Some("succeeded")))
            .await
            .unwrap()
    );

    let third = commands.queue(&id, give("reload"), "ana").await.unwrap();
    commands.claim(&id).await.unwrap();
    assert!(
        commands
            .progress(&id, &third.id, &say("done", Some("failed")))
            .await
            .unwrap()
    );
    let failed = commands.get(&third.id).await.unwrap().unwrap();
    assert_eq!(failed.state, "failed");
    assert!(failed.finished_at.is_some());

    // Handed out and never taken: waiting again; taken (said running) it is not.
    let fourth = commands.queue(&id, give("reload"), "ana").await.unwrap();
    commands.claim(&id).await.unwrap();
    assert_eq!(commands.requeue(&id, &[], later).await.unwrap(), 1);
    let again = commands.get(&fourth.id).await.unwrap().unwrap();
    assert_eq!((again.state.as_str(), again.sent_at), ("queued", None));
    assert!(
        commands
            .progress(&id, &fourth.id, &say("", Some("running")))
            .await
            .unwrap(),
        "a late word that it runs counts"
    );
    let taken = commands.get(&fourth.id).await.unwrap().unwrap();
    assert_eq!(taken.state, "running");
    assert!(taken.sent_at.is_some());
    assert_eq!(commands.requeue(&id, &[], later).await.unwrap(), 0);
    commands
        .progress(&id, &fourth.id, &say("", Some("succeeded")))
        .await
        .unwrap();

    let recent = commands.recent(&id, 10).await.unwrap();
    assert_eq!(
        recent.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        [
            fourth.id.as_str(),
            third.id.as_str(),
            second.id.as_str(),
            first.id.as_str()
        ]
    );
    assert!(devices.remove(&id).await.unwrap());
    assert!(
        commands.get(&first.id).await.unwrap().is_none(),
        "removed with the device"
    );
}

quench_test::main!();
