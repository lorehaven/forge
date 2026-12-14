//! Black-box CLI tests for the network-touching subcommands: each spawns the
//! real `warehouse` binary against a `quench_test` mock server, the same way
//! `cli_tests.rs` drives the config-only commands.

// The custom harness does not set `cfg(test)`, so clippy no longer treats these files as test code.
#![allow(clippy::wildcard_imports)]

use quench_core::tmp::TempDir;
use quench_test::cmd::Command;
use quench_test::mock::matchers::{header, method, path, path_regex, query_param};
use quench_test::mock::{Mock, MockServer, ResponseTemplate};
use quench_test::predicate::prelude::*;
use quench_test::predicate::str::contains;
use std::fs;

/// Registers one `local` registry, in the given temp dir, with its
/// docker/crates/files sections all pointing at `server`.
fn add_local_registry(dir: &std::path::Path, server: &MockServer) {
    let mut cmd = Command::cargo_bin("warehouse").unwrap();
    cmd.current_dir(dir);
    cmd.args([
        "docker",
        "registry",
        "add",
        "cli-net-test",
        "--url",
        &server.uri(),
        "--use",
    ])
    .assert()
    .success();

    let mut cmd = Command::cargo_bin("warehouse").unwrap();
    cmd.current_dir(dir);
    cmd.args([
        "crates",
        "registry",
        "add",
        "cli-net-test",
        "--url",
        &server.uri(),
        "--use",
    ])
    .assert()
    .success();

    let mut cmd = Command::cargo_bin("warehouse").unwrap();
    cmd.current_dir(dir);
    cmd.args([
        "files",
        "registry",
        "add",
        "cli-net-test",
        "--url",
        &server.uri(),
        "--use",
    ])
    .assert()
    .success();
}

#[quench_test::test]
async fn docker_catalog_and_tags_print_repositories_and_tags() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v2/_catalog"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            quench_serde::json::to_string(
                &(quench_serde::json!({
                    "repositories": ["a/b", "c/d"]
                })),
            ),
            "application/json",
        ))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v2/a/b/tags/list"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            quench_serde::json::to_string(
                &(quench_serde::json!({
                    "name": "a/b",
                    "tags": ["latest", "v1"]
                })),
            ),
            "application/json",
        ))
        .mount(&server)
        .await;

    let temp = TempDir::new().unwrap();
    add_local_registry(temp.path(), &server);

    let mut cmd = Command::cargo_bin("warehouse").unwrap();
    cmd.current_dir(temp.path());
    cmd.args(["docker", "catalog"])
        .assert()
        .success()
        .stdout(predicate::str::contains("a/b"));

    let mut cmd = Command::cargo_bin("warehouse").unwrap();
    cmd.current_dir(temp.path());
    cmd.args(["docker", "tags", "a/b"])
        .assert()
        .success()
        .stdout(predicate::str::contains("latest"));
}

#[quench_test::test]
async fn docker_login_saves_credentials() {
    let server = MockServer::start().await;
    let temp = TempDir::new().unwrap();
    add_local_registry(temp.path(), &server);

    let mut cmd = Command::cargo_bin("warehouse").unwrap();
    cmd.current_dir(temp.path());
    cmd.args([
        "docker",
        "login",
        "--username",
        "user",
        "--password",
        "pass",
    ])
    .assert()
    .success()
    .stdout(predicate::str::contains("credentials saved"));

    let saved =
        fs::read_to_string(temp.path().join(".warehouse/registries/cli-net-test.toml")).unwrap();
    assert!(saved.contains("user"));
}

#[quench_test::test]
async fn crates_login_search_yank_and_unyank() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/crates"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            quench_serde::json::to_string(
                &(quench_serde::json!({
                    "crates": [{ "name": "foo", "max_version": "1.2.3", "description": "a crate" }],
                    "meta": { "total": 1 }
                })),
            ),
            "application/json",
        ))
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/api/v1/crates/foo/1.2.3/yank"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            quench_serde::json::to_string(&(quench_serde::json!({ "ok": true }))),
            "application/json",
        ))
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path("/api/v1/crates/foo/1.2.3/unyank"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            quench_serde::json::to_string(&(quench_serde::json!({ "ok": true }))),
            "application/json",
        ))
        .mount(&server)
        .await;

    let temp = TempDir::new().unwrap();
    add_local_registry(temp.path(), &server);

    let mut cmd = Command::cargo_bin("warehouse").unwrap();
    cmd.current_dir(temp.path());
    cmd.args(["crates", "login", "--token", "tok"])
        .assert()
        .success()
        .stdout(predicate::str::contains("token saved"));

    let mut cmd = Command::cargo_bin("warehouse").unwrap();
    cmd.current_dir(temp.path());
    cmd.args(["crates", "search", "foo"])
        .assert()
        .success()
        .stdout(predicate::str::contains("foo"));

    let mut cmd = Command::cargo_bin("warehouse").unwrap();
    cmd.current_dir(temp.path());
    cmd.args(["crates", "yank", "foo", "1.2.3"])
        .assert()
        .success()
        .stdout(predicate::str::contains("yanked foo-1.2.3"));

    let mut cmd = Command::cargo_bin("warehouse").unwrap();
    cmd.current_dir(temp.path());
    cmd.args(["crates", "unyank", "foo", "1.2.3"])
        .assert()
        .success()
        .stdout(predicate::str::contains("unyanked foo-1.2.3"));
}

#[quench_test::test]
async fn crates_yank_without_a_token_fails_locally() {
    let server = MockServer::start().await;
    let temp = TempDir::new().unwrap();
    add_local_registry(temp.path(), &server);

    let mut cmd = Command::cargo_bin("warehouse").unwrap();
    cmd.current_dir(temp.path());
    cmd.args(["crates", "yank", "foo", "1.2.3"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("no token set"));
}

#[quench_test::test]
async fn crates_search_reports_when_nothing_is_found() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/crates"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            quench_serde::json::to_string(
                &(quench_serde::json!({
                    "crates": [],
                    "meta": { "total": 0 }
                })),
            ),
            "application/json",
        ))
        .mount(&server)
        .await;

    let temp = TempDir::new().unwrap();
    add_local_registry(temp.path(), &server);

    let mut cmd = Command::cargo_bin("warehouse").unwrap();
    cmd.current_dir(temp.path());
    cmd.args(["crates", "search", "nothing"])
        .assert()
        .success()
        .stdout(predicate::str::contains("no crates found"));
}

#[quench_test::test]
async fn crates_versions_lists_active_by_default_and_all_with_flag() {
    let server = MockServer::start().await;
    let body = format!(
        "{}\n{}\n",
        quench_serde::json!({
            "name": "foo", "vers": "1.0.0", "cksum": "abc", "yanked": false,
            "deps": [], "features": {}
        }),
        quench_serde::json!({
            "name": "foo", "vers": "1.1.0", "cksum": "def", "yanked": true,
            "deps": [], "features": {}
        }),
    );
    Mock::given(method("GET"))
        .and(path_regex(r"^/index/"))
        .respond_with(ResponseTemplate::new(200).set_body_string(body))
        .mount(&server)
        .await;

    let temp = TempDir::new().unwrap();
    add_local_registry(temp.path(), &server);

    let mut cmd = Command::cargo_bin("warehouse").unwrap();
    cmd.current_dir(temp.path());
    cmd.args(["crates", "versions", "foo"])
        .assert()
        .success()
        .stdout(predicate::str::contains("1.0.0").and(predicate::str::contains("1.1.0").not()));

    let mut cmd = Command::cargo_bin("warehouse").unwrap();
    cmd.current_dir(temp.path());
    cmd.args(["crates", "versions", "foo", "--all"])
        .assert()
        .success()
        .stdout(predicate::str::contains("1.0.0").and(predicate::str::contains("1.1.0")));
}

#[quench_test::test]
async fn files_storages_ls_upload_preview_and_download() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/files"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            quench_serde::json::to_string(
                &(quench_serde::json!([
                    { "name": "default" }
                ])),
            ),
            "application/json",
        ))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path_regex(r"^/api/v1/files/default$"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            quench_serde::json::to_string(
                &(quench_serde::json!({
                    "storage": "default",
                    "prefix": "",
                    "entries": [{ "name": "a.txt", "path": "a.txt", "kind": "file", "size": 5 }]
                })),
            ),
            "application/json",
        ))
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path_regex(r"^/api/v1/files/default/file$"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path_regex(r"^/api/v1/files/default/file$"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-disposition", r#"attachment; filename="a.txt""#)
                .set_body_bytes(b"contents".to_vec()),
        )
        .mount(&server)
        .await;

    let temp = TempDir::new().unwrap();
    add_local_registry(temp.path(), &server);

    let mut cmd = Command::cargo_bin("warehouse").unwrap();
    cmd.current_dir(temp.path());
    cmd.args(["files", "storages"])
        .assert()
        .success()
        .stdout(predicate::str::contains("default"));

    let mut cmd = Command::cargo_bin("warehouse").unwrap();
    cmd.current_dir(temp.path());
    cmd.args(["files", "ls", "default"])
        .assert()
        .success()
        .stdout(predicate::str::contains("a.txt"));

    let local_file = temp.path().join("upload.txt");
    fs::write(&local_file, b"hello").unwrap();
    let mut cmd = Command::cargo_bin("warehouse").unwrap();
    cmd.current_dir(temp.path());
    cmd.args(["files", "upload", "default", local_file.to_str().unwrap()])
        .assert()
        .success()
        .stdout(predicate::str::contains("uploaded"));

    let mut cmd = Command::cargo_bin("warehouse").unwrap();
    cmd.current_dir(temp.path());
    cmd.args(["files", "preview", "default", "a.txt"])
        .assert()
        .success()
        .stdout(predicate::str::contains("contents"));

    let mut cmd = Command::cargo_bin("warehouse").unwrap();
    cmd.current_dir(temp.path());
    cmd.args(["files", "download", "default", "a.txt"])
        .assert()
        .success()
        .stdout(predicate::str::contains("saved a.txt"));
    assert_eq!(
        fs::read(temp.path().join("a.txt")).unwrap(),
        b"contents".to_vec()
    );
}

#[quench_test::test]
async fn files_ls_reports_an_empty_directory() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path_regex(r"^/api/v1/files/default$"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            quench_serde::json::to_string(
                &(quench_serde::json!({
                    "storage": "default",
                    "prefix": "",
                    "entries": []
                })),
            ),
            "application/json",
        ))
        .mount(&server)
        .await;

    let temp = TempDir::new().unwrap();
    add_local_registry(temp.path(), &server);

    let mut cmd = Command::cargo_bin("warehouse").unwrap();
    cmd.current_dir(temp.path());
    cmd.args(["files", "ls", "default"])
        .assert()
        .success()
        .stdout(predicate::str::contains("(empty)"));
}

#[quench_test::test]
async fn files_delete_one_file() {
    let server = MockServer::start().await;
    Mock::given(method("DELETE"))
        .and(path_regex(r"^/api/v1/files/default/file$"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;

    let temp = TempDir::new().unwrap();
    add_local_registry(temp.path(), &server);

    let mut cmd = Command::cargo_bin("warehouse").unwrap();
    cmd.current_dir(temp.path());
    cmd.args(["files", "delete", "default", "a.txt"])
        .assert()
        .success()
        .stdout(predicate::str::contains("file deleted"));
}

#[quench_test::test]
async fn admin_gc_runs_both_docker_and_crates_by_default() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/admin/docker/gc"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            quench_serde::json::to_string(
                &(quench_serde::json!({
                    "deleted": 1,
                    "kept": 2
                })),
            ),
            "application/json",
        ))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/admin/crates/gc"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            quench_serde::json::to_string(
                &(quench_serde::json!({
                    "deleted_crates": 3,
                    "kept_crates": 4,
                    "removed_index_entries": 0,
                    "deleted_owner_files": 0,
                    "removed_empty_dirs": 0
                })),
            ),
            "application/json",
        ))
        .mount(&server)
        .await;

    let temp = TempDir::new().unwrap();
    add_local_registry(temp.path(), &server);

    let mut cmd = Command::cargo_bin("warehouse").unwrap();
    cmd.current_dir(temp.path());
    cmd.args(["admin", "gc"]).assert().success().stdout(
        predicate::str::contains("Docker GC completed")
            .and(predicate::str::contains("Crates GC completed")),
    );
}

#[quench_test::test]
async fn admin_gc_docker_only_skips_crates() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/admin/docker/gc"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            quench_serde::json::to_string(
                &(quench_serde::json!({
                    "deleted": 0,
                    "kept": 0
                })),
            ),
            "application/json",
        ))
        .mount(&server)
        .await;

    let temp = TempDir::new().unwrap();
    add_local_registry(temp.path(), &server);

    let mut cmd = Command::cargo_bin("warehouse").unwrap();
    cmd.current_dir(temp.path());
    cmd.args(["admin", "gc", "--docker"])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("Docker GC completed")
                .and(predicate::str::contains("Crates GC completed").not()),
        );
}

quench_test::main!();

/// With credentials in the environment the commands sign in to Gatehouse and send the access token.
#[quench_test::test]
async fn files_commands_send_the_gatehouse_access_token() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v1/token"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(r#"{"access_token":"tok-123"}"#, "application/json"),
        )
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/files"))
        .and(header("authorization", "Bearer tok-123"))
        .respond_with(
            ResponseTemplate::new(200).set_body_raw(r#"[{"name":"private"}]"#, "application/json"),
        )
        .expect(1)
        .mount(&server)
        .await;
    let temp = TempDir::new().unwrap();
    add_local_registry(temp.path(), &server);

    let mut cmd = Command::cargo_bin("warehouse").unwrap();
    cmd.current_dir(temp.path())
        .env("WAREHOUSE_APP_TOKEN", "lht_app")
        .env("WAREHOUSE_GATEHOUSE_URL", server.uri());
    cmd.args(["files", "storages"])
        .assert()
        .success()
        .stdout(predicate::str::contains("private"));
}

/// Without credentials nothing is sent; a service that wants a token answers 401 and the error says what to do.
#[quench_test::test]
async fn a_refused_request_says_to_sign_in() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/files"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;
    let temp = TempDir::new().unwrap();
    add_local_registry(temp.path(), &server);

    let mut cmd = Command::cargo_bin("warehouse").unwrap();
    cmd.current_dir(temp.path())
        .env_remove("WAREHOUSE_APP_TOKEN")
        .env_remove("WAREHOUSE_GATEHOUSE_URL");
    cmd.args(["files", "storages"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("401").and(predicate::str::contains("warehouse login")));
}

/// A long folder comes in pages: the second one is asked for after the last entry of the first.
#[quench_test::test]
async fn ls_follows_the_pages_of_a_long_folder() {
    let server = MockServer::start().await;
    let page =
        |entries: &str| format!(r#"{{"storage":"default","prefix":"","entries":[{entries}]}}"#);
    Mock::given(method("GET"))
        .and(path("/api/v1/files/default"))
        .and(query_param("last", "b.txt"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            page(r#"{"name":"c.txt","path":"c.txt","kind":"file","size":3}"#),
            "application/json",
        ))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/files/default"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("link", r#"</api/v1/files/default?prefix=&n=2&last=b.txt>; rel="next""#)
                .set_body_raw(
                    page(
                        r#"{"name":"a.txt","path":"a.txt","kind":"file","size":1},{"name":"b.txt","path":"b.txt","kind":"file","size":2}"#,
                    ),
                    "application/json",
                ),
        )
        .mount(&server)
        .await;
    let temp = TempDir::new().unwrap();
    add_local_registry(temp.path(), &server);

    let mut cmd = Command::cargo_bin("warehouse").unwrap();
    cmd.current_dir(temp.path());
    cmd.args(["files", "ls", "default"])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("a.txt")
                .and(predicate::str::contains("b.txt"))
                .and(predicate::str::contains("c.txt")),
        );
}

/// `warehouse <args>` in `dir`, which `add_local_registry` has set up, plus a files registry at `server`.
fn files_cli(dir: &std::path::Path, args: &[&str]) -> quench_test::cmd::Assert {
    let mut cmd = Command::cargo_bin("warehouse").unwrap();
    cmd.current_dir(dir).args(args).assert()
}

fn add_files_registry(dir: &std::path::Path, server: &MockServer) {
    files_cli(
        dir,
        &[
            "files",
            "registry",
            "add",
            "cli-net-test",
            "--url",
            &server.uri(),
            "--use",
        ],
    )
    .success();
}

#[quench_test::test]
async fn storage_create_update_delete_and_sync() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v1/files"))
        .respond_with(ResponseTemplate::new(201).set_body_json(quench_serde::json!({})))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("PATCH"))
        .and(path("/api/v1/files/notes"))
        .respond_with(ResponseTemplate::new(200).set_body_json(quench_serde::json!({})))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/api/v1/files/notes"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/files/notes/sync"))
        .and(query_param("since", "7"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(quench_serde::json!([
                { "id": 8, "path": "a/b.md", "op": "upload", "size": 12 }
            ])),
        )
        .mount(&server)
        .await;
    let dir = TempDir::new().unwrap();
    add_files_registry(dir.path(), &server);

    files_cli(
        dir.path(),
        &[
            "files", "storage", "create", "notes", "--owner", "ann", "--quota", "2G",
        ],
    )
    .success();
    files_cli(
        dir.path(),
        &["files", "storage", "update", "notes", "--sync", "true"],
    )
    .success();
    files_cli(dir.path(), &["files", "storage", "update", "notes"])
        .failure()
        .stderr(contains("nothing to change"));
    files_cli(dir.path(), &["files", "storage", "delete", "notes"])
        .failure()
        .stderr(contains("--yes"));
    files_cli(
        dir.path(),
        &["files", "storage", "delete", "notes", "--yes"],
    )
    .success();
    files_cli(dir.path(), &["files", "sync", "notes", "--since", "7"])
        .success()
        .stdout(contains("a/b.md"));
}

#[quench_test::test]
async fn artifact_publish_latest_and_yank() {
    let server = MockServer::start().await;
    Mock::given(method("PUT"))
        .and(path("/api/v1/artifacts/dev.app/linux/3"))
        .and(query_param("format", "deb"))
        .respond_with(ResponseTemplate::new(201))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/artifacts/dev.app/linux/latest"))
        .respond_with(ResponseTemplate::new(200).set_body_json(quench_serde::json!({
            "program": "dev.app", "platform": "linux", "format": "deb", "version_code": 3,
            "version_name": "1.2.0", "filename": "app.deb", "size_bytes": 4, "sha256": "abc", "yanked": false
        })))
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/api/v1/artifacts/dev.app/linux/3/yank"))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path("/api/v1/artifacts/dev.app/linux/3/unyank"))
        .respond_with(ResponseTemplate::new(404).set_body_string("program or version not found"))
        .mount(&server)
        .await;
    let dir = TempDir::new().unwrap();
    add_files_registry(dir.path(), &server);
    fs::write(dir.path().join("app.deb"), b"data").unwrap();

    let publish = [
        "artifact",
        "publish",
        "dev.app/linux/3",
        "app.deb",
        "--format",
        "deb",
    ];
    files_cli(dir.path(), &publish).success();
    files_cli(dir.path(), &["artifact", "latest", "dev.app/linux"])
        .success()
        .stdout(contains("1.2.0"));
    files_cli(dir.path(), &["artifact", "yank", "dev.app/linux/3"]).success();
    files_cli(dir.path(), &["artifact", "unyank", "dev.app/linux/3"])
        .failure()
        .stderr(contains("program or version not found"));
    files_cli(dir.path(), &["artifact", "yank", "dev.app/linux"])
        .failure()
        .stderr(contains("<version_code>"));
}
