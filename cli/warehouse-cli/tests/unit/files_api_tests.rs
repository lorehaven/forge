use quench_test::mock::matchers::{method, path as path_matcher, path_regex};
use quench_test::mock::{Mock, MockServer, ResponseTemplate};
use warehouse_cli::api::files_api::{
    FilesApi, artifact_target, base_url, filename_from_content_disposition, parse_size,
    remote_path_for_upload, url_encode,
};
use warehouse_cli::domain::{RegistryConfig, RegistryDockerConfig, RegistryFilesConfig};

fn registry(url: &str) -> RegistryConfig {
    RegistryConfig {
        base_path: String::new(),
        files: RegistryFilesConfig {
            url: url.to_string(),
            insecure_tls: false,
        },
        ..RegistryConfig::default()
    }
}

#[quench_test::test]
fn url_encode_keeps_or_escapes_the_slash_as_requested() {
    assert_eq!(url_encode("a/b c", true), "a/b%20c");
    assert_eq!(url_encode("a/b c", false), "a%2Fb%20c");
    assert_eq!(url_encode("safe-._~09AZaz", false), "safe-._~09AZaz");
}

#[quench_test::test]
fn filename_from_content_disposition_extracts_a_quoted_name() {
    assert_eq!(
        filename_from_content_disposition(Some(r#"attachment; filename="report.pdf""#)),
        Some("report.pdf".to_string())
    );
}

#[quench_test::test]
fn filename_from_content_disposition_is_none_without_a_filename_part() {
    assert_eq!(filename_from_content_disposition(Some("attachment")), None);
    assert_eq!(filename_from_content_disposition(None), None);
}

#[quench_test::test]
fn base_url_prefers_files_then_docker_then_crates() {
    let mut reg = registry("");
    reg.docker = RegistryDockerConfig {
        url: "https://docker.example.net".to_string(),
        ..RegistryDockerConfig::default()
    };
    assert_eq!(
        base_url(&reg, "/x").unwrap(),
        "https://docker.example.net/x"
    );

    reg.files.url = "https://files.example.net".to_string();
    assert_eq!(base_url(&reg, "/x").unwrap(), "https://files.example.net/x");
}

#[quench_test::test]
fn base_url_errors_when_every_url_is_empty() {
    assert!(base_url(&registry(""), "/x").is_err());
}

#[quench_test::test]
fn remote_path_for_upload_joins_the_filename_under_a_remote_dir() {
    assert_eq!(
        remote_path_for_upload("/local/report.pdf", Some("/backups/")).unwrap(),
        "backups/report.pdf"
    );
    assert_eq!(
        remote_path_for_upload("/local/report.pdf", None).unwrap(),
        "report.pdf"
    );
    assert_eq!(
        remote_path_for_upload("/local/report.pdf", Some("")).unwrap(),
        "report.pdf"
    );
}

#[quench_test::test]
fn remote_path_for_upload_errors_without_a_filename() {
    assert!(remote_path_for_upload("/", None).is_err());
}

#[quench_test::test]
async fn storages_parses_the_response_array() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path_matcher("/api/v1/files"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            quench_serde::json::to_string(
                &(quench_serde::json!([
                    { "name": "default", "owner": "me", "quota_bytes": 100, "used_bytes": 5, "sync_enabled": true }
                ])),
            ),
            "application/json",
        ))
        .mount(&server)
        .await;

    let reg = registry(&server.uri());
    let api = FilesApi::new(&reg).expect("build client");
    let storages = api.storages(&reg).await.expect("storages");
    assert_eq!(storages[0].name, "default");
    assert_eq!(storages[0].owner.as_deref(), Some("me"));
    assert_eq!(storages[0].quota_bytes, Some(100));
    assert_eq!(storages[0].used_bytes, Some(5));
    assert_eq!(storages[0].sync_enabled, Some(true));
}

#[quench_test::test]
async fn list_parses_directory_entries() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path_regex(r"^/api/v1/files/default$"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            quench_serde::json::to_string(
                &(quench_serde::json!({
                    "storage": "default",
                    "prefix": "",
                    "entries": [{ "name": "a.txt", "path": "a.txt", "kind": "file", "size": 10 }]
                })),
            ),
            "application/json",
        ))
        .mount(&server)
        .await;

    let reg = registry(&server.uri());
    let api = FilesApi::new(&reg).expect("build client");
    let listing = api.list(&reg, "default", "").await.expect("list");
    assert_eq!(listing.entries.len(), 1);
    assert_eq!(listing.entries[0].path, "a.txt");
    assert_eq!(listing.entries[0].kind, "file");
    assert_eq!(listing.entries[0].size, Some(10));
}

#[quench_test::test]
async fn upload_sends_the_bytes_as_octet_stream() {
    let server = MockServer::start().await;
    Mock::given(method("PUT"))
        .and(path_regex(r"^/api/v1/files/default/file$"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;

    let reg = registry(&server.uri());
    let api = FilesApi::new(&reg).expect("build client");
    api.upload(&reg, "default", "a.txt", b"hello".to_vec())
        .await
        .expect("upload");
}

#[quench_test::test]
async fn preview_reads_the_inline_file_body() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path_regex(r"^/api/v1/files/default/file$"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(b"hi".to_vec()))
        .mount(&server)
        .await;

    let reg = registry(&server.uri());
    let api = FilesApi::new(&reg).expect("build client");
    let bytes = api
        .preview(&reg, "default", "a.txt")
        .await
        .expect("preview");
    assert_eq!(bytes, b"hi".to_vec());
}

#[quench_test::test]
async fn delete_file_hits_the_file_endpoint() {
    let server = MockServer::start().await;
    Mock::given(method("DELETE"))
        .and(path_regex(r"^/api/v1/files/default/file$"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;

    let reg = registry(&server.uri());
    let api = FilesApi::new(&reg).expect("build client");
    api.delete_file(&reg, "default", "a.txt")
        .await
        .expect("delete");
}

#[quench_test::test]
async fn download_reads_the_body_and_filename_header() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path_regex(r"^/api/v1/files/default/file$"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-disposition", r#"attachment; filename="a.txt""#)
                .set_body_bytes(b"contents".to_vec()),
        )
        .mount(&server)
        .await;

    let reg = registry(&server.uri());
    let api = FilesApi::new(&reg).expect("build client");
    let (bytes, filename) = api
        .download(&reg, "default", "a.txt")
        .await
        .expect("download");
    assert_eq!(bytes, b"contents".to_vec());
    assert_eq!(filename.as_deref(), Some("a.txt"));
}

#[quench_test::test]
async fn download_reports_a_non_success_status() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path_regex(r"^/api/v1/files/default/file$"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;

    let reg = registry(&server.uri());
    let api = FilesApi::new(&reg).expect("build client");
    let error = api.download(&reg, "default", "missing").await.unwrap_err();
    assert!(error.to_string().contains("request failed"));
}

#[quench_test::test]
fn sizes_take_binary_units() {
    assert_eq!(parse_size("500").unwrap(), 500);
    assert_eq!(parse_size("64k").unwrap(), 65_536);
    assert_eq!(parse_size("2GB").unwrap(), 2 << 30);
    assert_eq!(parse_size("1 MiB").unwrap(), 1 << 20);
    for wrong in ["", "G", "-1", "1.5G", "3X", "99999999999T"] {
        assert!(parse_size(wrong).is_err(), "{wrong}");
    }
}

#[quench_test::test]
fn artifact_targets_need_their_parts_and_a_numeric_code() {
    assert_eq!(
        artifact_target("app/linux/3", 3).unwrap(),
        ["app", "linux", "3"]
    );
    assert_eq!(artifact_target("app", 1).unwrap(), ["app"]);
    for (wrong, parts) in [
        ("app", 2),
        ("app/linux", 3),
        ("app//3", 3),
        ("a/b/c", 3),
        ("a/b/1/2", 1),
    ] {
        assert!(artifact_target(wrong, parts).is_err(), "{wrong}");
    }
}
