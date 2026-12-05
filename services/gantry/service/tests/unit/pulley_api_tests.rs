use crate::support;
use gantry_service::domain::pulley::{MemoryDevices, Pulley};
use gantry_service::domain::pulley_commands::MemoryCommands;
use pulley_wire::{Agent, Allow, ConfigFile, JobReport, Report};
use quench_auth::domain::jwt::Claims;
use quench_core::bytes::Bytes;
use quench_core::time::Time;
use quench_db::{Db, InMemoryDb};
use quench_http::endpoint::Endpoint;
use quench_http::http::{HeaderMap, Method, StatusCode, Uri};
use quench_http::request::Request;
use std::sync::Arc;
use std::time::Duration;

struct Rig {
    app: Arc<dyn Endpoint>,
    container: Arc<quench_http::di::Container>,
    devices: Arc<MemoryDevices>,
    commands: Arc<MemoryCommands>,
}

async fn rig(auth_enabled: bool) -> Rig {
    gantry_service::routers::api::register_routes();
    gantry_service::routers::agent::register_routes();
    let devices = Arc::new(MemoryDevices::new());
    let commands = Arc::new(MemoryCommands::new());
    let mut pulley = Pulley::new(devices.clone(), commands.clone());
    pulley.max_wait = Duration::from_millis(50);
    let container = quench_http::di::ContainerBuilder::new()
        .provide(support::jwt_config(auth_enabled))
        .provide(Db::InMemory(InMemoryDb::new()))
        .provide(pulley)
        .build()
        .await
        .unwrap();
    let (app, container) = support::app(container);
    Rig {
        app,
        container,
        devices,
        commands,
    }
}

fn token(scope: &str) -> Claims {
    Claims::for_audiences(
        "ana".to_string(),
        vec!["gantry".to_string()],
        scope.to_string(),
        None,
        3600,
    )
}

fn as_person(scope: &str, mut request: Request) -> Request {
    request.extensions_mut().insert(token(scope));
    request
}

/// A call as an agent: the key in `Authorization`, a JSON body if there is one.
fn as_device(
    method: Method,
    path: &str,
    key: &str,
    body: Option<&str>,
    container: &Arc<quench_http::di::Container>,
) -> Request {
    let mut headers = HeaderMap::new();
    headers.insert("authorization", format!("Bearer {key}").parse().unwrap());
    if body.is_some() {
        headers.insert("content-type", "application/json".parse().unwrap());
    }
    Request::new(
        method,
        path.parse::<Uri>().unwrap(),
        headers,
        quench_http::body::InboundBody::from_bytes(Bytes::from(
            body.unwrap_or_default().to_string(),
        )),
        container.clone(),
    )
}

fn report() -> Report {
    Report {
        agent: Agent {
            version: "0.3.0".into(),
            hostname: "nas".into(),
            os: "windows".into(),
            started: 1,
            sent: 2,
            ..Agent::default()
        },
        configs: vec![ConfigFile {
            path: "jobs.toml".into(),
            sha256: "ab".into(),
            bytes: 8,
            content: Some("[[jobs]]".into()),
            error: None,
            name: Some("jobs.toml".into()),
        }],
        jobs: vec![JobReport {
            id: "docs".into(),
            ..JobReport::default()
        }],
        allow: Allow {
            run: true,
            config: true,
            update: false,
            roots: Vec::new(),
        },
        ..Report::default()
    }
}

/// Adds a device as someone who may, and answers its key.
async fn add(rig: &Rig, id: &str) -> String {
    let response = rig
        .app
        .call(as_person(
            "gantry:deploy",
            support::req_json(
                Method::POST,
                "/api/v1/pulley/devices",
                &rig.container,
                &format!(r#"{{"id":"{id}"}}"#),
            ),
        ))
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let body = support::json_body(response).await;
    assert_eq!(body["id"], id);
    body["key"].as_str().unwrap().to_string()
}

async fn send_report(rig: &Rig, key: &str) -> StatusCode {
    send(rig, key, &report()).await
}

async fn send(rig: &Rig, key: &str, report: &Report) -> StatusCode {
    let body = quench_serde::json::to_string(report);
    rig.app
        .call(as_device(
            Method::POST,
            "/agent/v1/pulley/report",
            key,
            Some(&body),
            &rig.container,
        ))
        .await
        .status()
}

#[quench_test::test]
async fn a_device_is_added_with_a_key_shown_once_and_kept_only_as_a_hash() {
    let rig = rig(true).await;
    let key = add(&rig, "nas").await;
    assert!(pulley_wire::is_key(&key), "{key}");

    let listed = support::json_body(
        rig.app
            .call(as_person(
                "gantry:read",
                support::req(Method::GET, "/api/v1/pulley/devices", &rig.container),
            ))
            .await,
    )
    .await;
    assert_eq!(listed[0]["id"], "nas");
    assert_eq!(listed[0]["created_by"], "ana");
    assert!(!listed.to_string().contains(&key));
    assert_eq!(listed[0]["online"], false);
    assert!(listed[0]["silent_secs"].is_null());
}

#[quench_test::test]
async fn a_new_device_is_told_to_call_gantry_where_the_person_reached_it() {
    let rig = rig(false).await;
    let mut headers = HeaderMap::new();
    headers.insert("content-type", "application/json".parse().unwrap());
    headers.insert("host", "ennor.ddns.net".parse().unwrap());
    headers.insert("x-forwarded-proto", "https".parse().unwrap());
    let request = Request::new(
        Method::POST,
        "/api/v1/pulley/devices".parse::<Uri>().unwrap(),
        headers,
        quench_http::body::InboundBody::from_bytes(Bytes::from(r#"{"id":"nas"}"#)),
        rig.container.clone(),
    );
    let body = support::json_body(rig.app.call(request).await).await;
    let added: gantry_core::NewDevice = quench_serde::from_value(&body).unwrap();
    assert_eq!(added.server, "https://ennor.ddns.net");
    let toml = added.agent_toml();
    assert!(
        toml.contains("server = \"https://ennor.ddns.net\""),
        "{toml}"
    );
    assert!(toml.contains("device = \"nas\""), "{toml}");
    assert!(toml.contains(&format!("key = \"{}\"", added.key)), "{toml}");
}

#[quench_test::test]
async fn adding_needs_deploy_and_a_plain_unused_name() {
    let rig = rig(true).await;
    let ask = |scope: &'static str, body: &'static str| {
        rig.app.call(as_person(
            scope,
            support::req_json(Method::POST, "/api/v1/pulley/devices", &rig.container, body),
        ))
    };
    assert_eq!(
        ask("gantry:read", r#"{"id":"nas"}"#).await.status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        ask("gantry:deploy", r#"{"id":"Nas PC"}"#).await.status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        ask("gantry:deploy", r#"{"id":"nas"}"#).await.status(),
        StatusCode::CREATED
    );
    assert_eq!(
        ask("gantry:deploy", r#"{"id":"nas"}"#).await.status(),
        StatusCode::CONFLICT
    );
}

#[quench_test::test]
async fn a_report_marks_the_device_online_and_the_list_leaves_out_file_text() {
    let rig = rig(false).await;
    let key = add(&rig, "nas").await;
    assert_eq!(send_report(&rig, &key).await, StatusCode::NO_CONTENT);

    let listed = support::json_body(
        rig.app
            .call(support::req(
                Method::GET,
                "/api/v1/pulley/devices",
                &rig.container,
            ))
            .await,
    )
    .await;
    assert_eq!(listed[0]["online"], true);
    assert_eq!(listed[0]["report"]["agent"]["hostname"], "nas");
    assert!(listed[0]["report"]["configs"][0]["content"].is_null());
    assert_eq!(listed[0]["report"]["configs"][0]["sha256"], "ab");

    let one = support::json_body(
        rig.app
            .call(support::req(
                Method::GET,
                "/api/v1/pulley/devices/nas",
                &rig.container,
            ))
            .await,
    )
    .await;
    assert_eq!(one["report"]["configs"][0]["content"], "[[jobs]]");
    let parsed: gantry_core::PulleyDevice = quench_serde::from_value(&one).unwrap();
    assert_eq!(parsed.report.unwrap().agent.os, "windows");
}

#[quench_test::test]
async fn a_device_not_heard_from_for_90_seconds_is_offline() {
    let rig = rig(false).await;
    let key = add(&rig, "nas").await;
    send_report(&rig, &key).await;
    rig.devices.set_last_seen(
        "nas",
        Some(Time::now() - quench_core::time::Duration::seconds(120)),
    );

    let one = support::json_body(
        rig.app
            .call(support::req(
                Method::GET,
                "/api/v1/pulley/devices/nas",
                &rig.container,
            ))
            .await,
    )
    .await;
    assert_eq!(one["online"], false);
    assert!(one["silent_secs"].as_i64().unwrap() >= 120);
    // What it said last is still there to read.
    assert_eq!(one["report"]["agent"]["hostname"], "nas");
}

#[quench_test::test]
async fn waiting_for_work_is_contact_and_ends_with_nothing_to_do() {
    let rig = rig(false).await;
    let key = add(&rig, "nas").await;
    let started = std::time::Instant::now();
    let response = rig
        .app
        .call(as_device(
            Method::GET,
            "/agent/v1/pulley/next?wait=600",
            &key,
            None,
            &rig.container,
        ))
        .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    // Held open, but no longer than the service allows, whatever the agent asked for.
    let took = started.elapsed();
    assert!(
        took >= Duration::from_millis(50) && took < Duration::from_secs(5),
        "{took:?}"
    );
    let device = gantry_service::domain::pulley::DeviceStore::get(&*rig.devices, "nas")
        .await
        .unwrap()
        .unwrap();
    assert!(device.online(Time::now()));
    assert!(device.report.is_none());
}

#[quench_test::test]
async fn an_unknown_missing_or_revoked_key_is_refused() {
    let rig = rig(false).await;
    let key = add(&rig, "nas").await;
    let stranger = format!("pdk_{}", "0".repeat(64));
    assert_eq!(send_report(&rig, &stranger).await, StatusCode::UNAUTHORIZED);
    assert_eq!(
        send_report(&rig, "not-a-key").await,
        StatusCode::UNAUTHORIZED
    );

    // A new key: the old one stops working, the new one works.
    let rekeyed = support::json_body(
        rig.app
            .call(support::req(
                Method::POST,
                "/api/v1/pulley/devices/nas/key",
                &rig.container,
            ))
            .await,
    )
    .await;
    let fresh = rekeyed["key"].as_str().unwrap().to_string();
    assert_ne!(fresh, key);
    assert_eq!(send_report(&rig, &key).await, StatusCode::UNAUTHORIZED);
    assert_eq!(send_report(&rig, &fresh).await, StatusCode::NO_CONTENT);

    // Removed: nothing works.
    let removed = rig
        .app
        .call(support::req(
            Method::DELETE,
            "/api/v1/pulley/devices/nas",
            &rig.container,
        ))
        .await;
    assert_eq!(removed.status(), StatusCode::NO_CONTENT);
    assert_eq!(send_report(&rig, &fresh).await, StatusCode::UNAUTHORIZED);
    let gone = rig
        .app
        .call(support::req(
            Method::DELETE,
            "/api/v1/pulley/devices/nas",
            &rig.container,
        ))
        .await;
    assert_eq!(gone.status(), StatusCode::NOT_FOUND);
}

#[quench_test::test]
async fn rekeying_and_removing_need_deploy() {
    let rig = rig(true).await;
    add(&rig, "nas").await;
    for (method, path) in [
        (Method::POST, "/api/v1/pulley/devices/nas/key"),
        (Method::DELETE, "/api/v1/pulley/devices/nas"),
    ] {
        let response = rig
            .app
            .call(as_person(
                "gantry:read",
                support::req(method, path, &rig.container),
            ))
            .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{path}");
    }
}

#[quench_test::test]
async fn behind_the_realm_login_agents_get_through_with_their_key_and_people_need_a_token() {
    let rig = rig(true).await;
    let key = add(&rig, "nas").await;
    let app =
        gantry_service::routers::api::wrap_auth(rig.app.clone(), support::jwt_config(true), "/");

    let body = quench_serde::json::to_string(&report());
    let agent = app
        .call(as_device(
            Method::POST,
            "/agent/v1/pulley/report",
            &key,
            Some(&body),
            &rig.container,
        ))
        .await;
    assert_eq!(agent.status(), StatusCode::NO_CONTENT);

    // A device key is not a login: the people's API refuses it.
    let api = app
        .call(as_device(
            Method::GET,
            "/api/v1/pulley/devices",
            &key,
            None,
            &rig.container,
        ))
        .await;
    assert!(
        matches!(
            api.status(),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
        ),
        "{}",
        api.status()
    );
}

// --- commands ------------------------------------------------------------------------

/// Gives `device` a command as someone with `scope`; answers the status and body.
async fn give(
    rig: &Rig,
    scope: &str,
    device: &str,
    body: &str,
) -> (StatusCode, quench_serde::Value) {
    let response = rig
        .app
        .call(as_person(
            scope,
            support::req_json(
                Method::POST,
                &format!("/api/v1/pulley/devices/{device}/commands"),
                &rig.container,
                body,
            ),
        ))
        .await;
    let status = response.status();
    (status, support::json_body(response).await)
}

async fn next(rig: &Rig, key: &str) -> (StatusCode, String) {
    let response = rig
        .app
        .call(as_device(
            Method::GET,
            "/agent/v1/pulley/next?wait=5",
            key,
            None,
            &rig.container,
        ))
        .await;
    let status = response.status();
    (status, support::body_text(response).await)
}

async fn update(rig: &Rig, key: &str, id: &str, body: &str) -> StatusCode {
    rig.app
        .call(as_device(
            Method::POST,
            &format!("/agent/v1/pulley/commands/{id}"),
            key,
            Some(body),
            &rig.container,
        ))
        .await
        .status()
}

async fn read_command(rig: &Rig, id: &str) -> quench_serde::Value {
    let response = rig
        .app
        .call(as_person(
            "gantry:read",
            support::req(
                Method::GET,
                &format!("/api/v1/pulley/commands/{id}"),
                &rig.container,
            ),
        ))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    support::json_body(response).await
}

#[quench_test::test]
async fn a_command_goes_to_the_device_and_its_output_comes_back() {
    let rig = rig(true).await;
    let key = add(&rig, "nas").await;
    assert_eq!(send_report(&rig, &key).await, StatusCode::NO_CONTENT);

    let (status, given) = give(
        &rig,
        "gantry:deploy",
        "nas",
        r#"{"kind":"run","job":"docs"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{given}");
    assert_eq!(given["state"], "queued");
    assert_eq!(given["requested_by"], "ana");
    let id = given["id"].as_str().unwrap().to_string();

    let (status, body) = next(&rig, &key).await;
    assert_eq!(status, StatusCode::OK);
    let command: pulley_wire::Command = quench_serde::json::from_str(&body).unwrap();
    assert_eq!(
        (
            command.id.as_str(),
            command.kind.as_str(),
            command.job.as_str()
        ),
        (id.as_str(), "run", "docs")
    );
    assert_eq!(read_command(&rig, &id).await["state"], "sent");
    assert_eq!(
        next(&rig, &key).await.0,
        StatusCode::NO_CONTENT,
        "handed out once"
    );

    assert_eq!(
        update(&rig, &key, &id, r#"{"output":"one\n","state":"running"}"#).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        update(&rig, &key, &id, r#"{"output":"two\n","state":"succeeded"}"#).await,
        StatusCode::NO_CONTENT
    );
    let done = read_command(&rig, &id).await;
    assert_eq!(
        (done["state"].as_str(), done["output"].as_str()),
        (Some("succeeded"), Some("one\ntwo\n"))
    );
    assert_eq!(
        update(&rig, &key, &id, r#"{"output":"late"}"#).await,
        StatusCode::GONE,
        "over is over"
    );

    let other = add(&rig, "office").await;
    let (_, again) = give(&rig, "gantry:deploy", "nas", r#"{"kind":"reload"}"#).await;
    let again = again["id"].as_str().unwrap();
    assert_eq!(
        next(&rig, &other).await.0,
        StatusCode::NO_CONTENT,
        "another device never gets it"
    );
    assert_eq!(next(&rig, &key).await.0, StatusCode::OK);
    assert_eq!(
        update(&rig, &other, again, r#"{"state":"failed"}"#).await,
        StatusCode::GONE
    );
}

#[quench_test::test]
async fn a_waiting_device_gets_a_command_as_soon_as_it_is_given() {
    let rig = rig(true).await;
    let key = add(&rig, "nas").await;
    send_report(&rig, &key).await;
    // The rig holds a wait for 50 ms: long enough for a command given meanwhile to wake it.
    let waiting = next(&rig, &key);
    let giving = async {
        tokio::time::sleep(Duration::from_millis(10)).await;
        give(&rig, "gantry:deploy", "nas", r#"{"kind":"reload"}"#).await
    };
    let ((status, body), (given, _)) = tokio::join!(waiting, giving);
    assert_eq!(given, StatusCode::CREATED);
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[quench_test::test]
async fn commands_are_refused_unless_the_device_allows_them_and_they_make_sense() {
    let rig = rig(true).await;
    let key = add(&rig, "nas").await;

    let (status, body) = give(&rig, "gantry:deploy", "nas", r#"{"kind":"reload"}"#).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body.to_string().contains("not reported"), "{body}");

    let mut shy = report();
    shy.allow = Allow::default();
    send(&rig, &key, &shy).await;
    for (body, says) in [
        (r#"{"kind":"reload"}"#, "[allow] run"),
        (
            r#"{"kind":"write_config","name":"a.toml","content":"x"}"#,
            "[allow] config",
        ),
    ] {
        let (status, answer) = give(&rig, "gantry:deploy", "nas", body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert!(answer.to_string().contains(says), "{answer}");
    }

    send_report(&rig, &key).await;
    for body in [
        r#"{"kind":"format_disk"}"#,
        r#"{"kind":"run","job":"nope"}"#,
        r#"{"kind":"dry_run","job":"all"}"#,
        r#"{"kind":"write_config","name":"../x.toml","content":"x"}"#,
    ] {
        assert_eq!(
            give(&rig, "gantry:deploy", "nas", body).await.0,
            StatusCode::BAD_REQUEST,
            "{body}"
        );
    }
    assert_eq!(
        give(
            &rig,
            "gantry:deploy",
            "nas",
            r#"{"kind":"run","job":"all"}"#
        )
        .await
        .0,
        StatusCode::CREATED
    );
    assert_eq!(
        give(&rig, "gantry:read", "nas", r#"{"kind":"reload"}"#)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        give(&rig, "gantry:deploy", "gone", r#"{"kind":"reload"}"#)
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    // A write keeps only what a write needs.
    let (status, written) = give(
        &rig,
        "gantry:deploy",
        "nas",
        r#"{"kind":"write_config","job":"docs","name":"a.toml","content":"[[jobs]]","base_sha256":"ab"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(
        (
            written["job"].as_str(),
            written["name"].as_str(),
            written["deletes"].as_bool()
        ),
        (Some(""), Some("a.toml"), Some(false))
    );
}

#[quench_test::test]
async fn a_command_can_be_cancelled_until_the_device_takes_it() {
    let rig = rig(true).await;
    let key = add(&rig, "nas").await;
    send_report(&rig, &key).await;
    let cancel = |id: String| {
        rig.app.call(as_person(
            "gantry:deploy",
            support::req(
                Method::POST,
                &format!("/api/v1/pulley/commands/{id}/cancel"),
                &rig.container,
            ),
        ))
    };
    let (_, first) = give(&rig, "gantry:deploy", "nas", r#"{"kind":"reload"}"#).await;
    let first = first["id"].as_str().unwrap().to_string();
    assert_eq!(cancel(first.clone()).await.status(), StatusCode::NO_CONTENT);
    assert_eq!(read_command(&rig, &first).await["state"], "cancelled");
    assert_eq!(
        next(&rig, &key).await.0,
        StatusCode::NO_CONTENT,
        "a cancelled command is never handed out"
    );

    let (_, second) = give(&rig, "gantry:deploy", "nas", r#"{"kind":"reload"}"#).await;
    let second = second["id"].as_str().unwrap().to_string();
    next(&rig, &key).await;
    assert_eq!(cancel(second).await.status(), StatusCode::CONFLICT);
}

#[quench_test::test]
async fn a_command_the_device_stopped_running_is_marked_lost() {
    let rig = rig(true).await;
    let key = add(&rig, "nas").await;
    send_report(&rig, &key).await;
    let (_, kept) = give(
        &rig,
        "gantry:deploy",
        "nas",
        r#"{"kind":"run","job":"docs"}"#,
    )
    .await;
    let (_, dropped) = give(
        &rig,
        "gantry:deploy",
        "nas",
        r#"{"kind":"run","job":"docs"}"#,
    )
    .await;
    let (kept, dropped) = (
        kept["id"].as_str().unwrap().to_string(),
        dropped["id"].as_str().unwrap().to_string(),
    );
    for id in [&kept, &dropped] {
        next(&rig, &key).await;
        assert_eq!(
            update(&rig, &key, id, r#"{"state":"running"}"#).await,
            StatusCode::NO_CONTENT
        );
    }

    // Just handed out: not lost yet, even though no report lists it.
    send_report(&rig, &key).await;
    assert_eq!(read_command(&rig, &dropped).await["state"], "running");

    let long_ago = Time::from_unix(Time::now().timestamp() - 300);
    rig.commands.set_sent_at(&kept, long_ago);
    rig.commands.set_sent_at(&dropped, long_ago);
    let mut busy = report();
    busy.running = vec![kept.clone()];
    send(&rig, &key, &busy).await;
    assert_eq!(read_command(&rig, &kept).await["state"], "running");
    let lost = read_command(&rig, &dropped).await;
    assert_eq!(lost["state"], "lost");
    assert!(
        lost["error"]
            .as_str()
            .unwrap()
            .contains("stopped running it")
    );
}

#[quench_test::test]
async fn a_command_handed_to_a_device_that_never_took_it_is_handed_out_again() {
    let rig = rig(true).await;
    let key = add(&rig, "nas").await;
    send_report(&rig, &key).await;
    let (_, given) = give(&rig, "gantry:deploy", "nas", r#"{"kind":"reload"}"#).await;
    let id = given["id"].as_str().unwrap().to_string();
    // Handed to a wait whose agent was gone: nobody says they took it.
    assert_eq!(next(&rig, &key).await.0, StatusCode::OK);
    assert_eq!(
        next(&rig, &key).await.0,
        StatusCode::NO_CONTENT,
        "not yet: it may be on its way"
    );

    rig.commands
        .set_sent_at(&id, Time::from_unix(Time::now().timestamp() - 60));
    let (status, body) = next(&rig, &key).await;
    assert_eq!(status, StatusCode::OK, "handed out again");
    assert!(body.contains(&id));

    // One the device says it runs is not handed out again, however long it takes.
    assert_eq!(
        update(&rig, &key, &id, r#"{"state":"running"}"#).await,
        StatusCode::NO_CONTENT
    );
    rig.commands
        .set_sent_at(&id, Time::from_unix(Time::now().timestamp() - 600));
    assert_eq!(next(&rig, &key).await.0, StatusCode::NO_CONTENT);
}

#[quench_test::test]
async fn a_list_of_commands_carries_the_end_of_long_output() {
    let rig = rig(true).await;
    let key = add(&rig, "nas").await;
    send_report(&rig, &key).await;
    let (_, given) = give(
        &rig,
        "gantry:deploy",
        "nas",
        r#"{"kind":"dry_run","job":"docs"}"#,
    )
    .await;
    let id = given["id"].as_str().unwrap().to_string();
    next(&rig, &key).await;
    let long = format!("{}END", "x".repeat(10_000));
    let body = quench_serde::json::to_string(&pulley_wire::CommandUpdate {
        output: long,
        state: Some("succeeded".into()),
        error: None,
    });
    assert_eq!(update(&rig, &key, &id, &body).await, StatusCode::NO_CONTENT);

    let response = rig
        .app
        .call(as_person(
            "gantry:read",
            support::req(
                Method::GET,
                "/api/v1/pulley/devices/nas/commands",
                &rig.container,
            ),
        ))
        .await;
    let list = support::json_body(response).await;
    let listed = &list[0];
    assert_eq!(listed["truncated"], true);
    assert_eq!(listed["output"].as_str().unwrap().len(), 4096);
    assert!(listed["output"].as_str().unwrap().ends_with("END"));
    assert_eq!(
        read_command(&rig, &id).await["output"]
            .as_str()
            .unwrap()
            .len(),
        10_003
    );
}

#[quench_test::test]
async fn an_update_is_given_only_to_a_device_that_allows_updates() {
    let rig = rig(true).await;
    let key = add(&rig, "nas").await;
    send_report(&rig, &key).await;
    let (status, body) = give(&rig, "gantry:deploy", "nas", r#"{"kind":"update"}"#).await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "run and config are allowed, but not updates"
    );
    assert!(body.to_string().contains("[allow] update"), "{body}");

    let mut updating = report();
    updating.allow.update = true;
    send(&rig, &key, &updating).await;
    let (status, given) = give(
        &rig,
        "gantry:deploy",
        "nas",
        r#"{"kind":"update","job":"x"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(
        (given["kind"].as_str(), given["job"].as_str()),
        (Some("update"), Some(""))
    );
    assert_eq!(
        give(&rig, "gantry:read", "nas", r#"{"kind":"update"}"#)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
}

/// Adds a device and answers what the page gets: its key and its enrollment code.
async fn add_with_code(rig: &Rig, id: &str) -> (String, String) {
    let response = rig
        .app
        .call(as_person(
            "gantry:deploy",
            support::req_json(
                Method::POST,
                "/api/v1/pulley/devices",
                &rig.container,
                &format!(r#"{{"id":"{id}"}}"#),
            ),
        ))
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let body = support::json_body(response).await;
    (
        body["key"].as_str().unwrap().to_string(),
        body["code"].as_str().unwrap().to_string(),
    )
}

/// Calls the enrollment route, as a device with no key does.
async fn enroll(rig: &Rig, code: &str) -> (StatusCode, quench_serde::Value) {
    let response = rig
        .app
        .call(support::req_json(
            Method::POST,
            "/agent/v1/pulley/enroll",
            &rig.container,
            &format!(r#"{{"code":"{code}"}}"#),
        ))
        .await;
    let status = response.status();
    (status, support::json_body(response).await)
}

async fn enroll_secs(rig: &Rig, id: &str) -> quench_serde::Value {
    let device = support::json_body(
        rig.app
            .call(as_person(
                "gantry:read",
                support::req(
                    Method::GET,
                    &format!("/api/v1/pulley/devices/{id}"),
                    &rig.container,
                ),
            ))
            .await,
    )
    .await;
    device["enroll_secs"].clone()
}

#[quench_test::test]
async fn a_code_is_traded_once_for_a_key_of_the_devices_own() {
    let rig = rig(true).await;
    let (shown, code) = add_with_code(&rig, "nas").await;
    assert!(pulley_wire::normalize_code(&code).is_some(), "{code}");
    assert_eq!(code.len(), 9, "two groups of four: {code}");
    let left = enroll_secs(&rig, "nas").await.as_i64().unwrap();
    assert!((800..=900).contains(&left), "{left}");

    let (status, enrolled) = enroll(&rig, &code.to_lowercase()).await;
    assert_eq!(status, StatusCode::OK, "{enrolled}");
    assert_eq!(enrolled["device"], "nas");
    let key = enrolled["key"].as_str().unwrap().to_string();
    assert!(pulley_wire::is_key(&key));
    assert_ne!(key, shown);

    assert_eq!(send_report(&rig, &key).await, StatusCode::NO_CONTENT);
    assert_eq!(
        send_report(&rig, &shown).await,
        StatusCode::UNAUTHORIZED,
        "the shown key is replaced"
    );
    assert!(enroll_secs(&rig, "nas").await.is_null());
    let (again, said) = enroll(&rig, &code).await;
    assert_eq!(again, StatusCode::NOT_FOUND, "a code works once");
    assert!(said.to_string().contains("New key"), "{said}");
}

#[quench_test::test]
async fn using_the_shown_key_first_spends_the_code() {
    let rig = rig(true).await;
    let (shown, code) = add_with_code(&rig, "nas").await;
    assert_eq!(send_report(&rig, &shown).await, StatusCode::NO_CONTENT);
    assert_eq!(enroll(&rig, &code).await.0, StatusCode::NOT_FOUND);
    assert_eq!(
        send_report(&rig, &shown).await,
        StatusCode::NO_CONTENT,
        "the file keeps working"
    );
}

#[quench_test::test]
async fn an_expired_or_malformed_code_is_refused_and_a_new_key_gives_a_new_code() {
    let rig = rig(true).await;
    let (_, code) = add_with_code(&rig, "nas").await;
    rig.devices
        .set_enroll_until("nas", Some(Time::from_unix(Time::now().timestamp() - 1)));
    assert_eq!(enroll(&rig, &code).await.0, StatusCode::NOT_FOUND);
    assert!(
        enroll_secs(&rig, "nas").await.is_null(),
        "an expired code is not shown as waiting"
    );
    assert_eq!(enroll(&rig, "nonsense").await.0, StatusCode::NOT_FOUND);

    let rekeyed = support::json_body(
        rig.app
            .call(as_person(
                "gantry:deploy",
                support::req(
                    Method::POST,
                    "/api/v1/pulley/devices/nas/key",
                    &rig.container,
                ),
            ))
            .await,
    )
    .await;
    let fresh = rekeyed["code"].as_str().unwrap();
    assert_eq!(enroll(&rig, fresh).await.0, StatusCode::OK);
}

#[quench_test::test]
async fn wrong_codes_are_limited() {
    let rig = rig(true).await;
    let (_, code) = add_with_code(&rig, "nas").await;
    for _ in 0..gantry_service::domain::pulley::ENROLL_MISSES_PER_MINUTE {
        assert_eq!(enroll(&rig, "AAAA-AAAA").await.0, StatusCode::NOT_FOUND);
    }
    assert_eq!(
        enroll(&rig, "AAAA-AAAA").await.0,
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(
        enroll(&rig, &code).await.0,
        StatusCode::TOO_MANY_REQUESTS,
        "even the right one, until the minute is over"
    );
}
