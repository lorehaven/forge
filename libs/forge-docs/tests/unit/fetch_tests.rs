use forge_docs::fetch::*;

#[quench_test::test]
fn only_public_web_addresses_are_fetched() {
    for ok in [
        "https://example.com/a",
        "http://en.wikipedia.org/wiki/Cell",
        "https://8.8.8.8/",
    ] {
        assert!(is_public_url(ok), "{ok}");
    }
    for bad in [
        "http://localhost/x",
        "http://127.0.0.1:8080/",
        "http://10.0.0.5/",
        "http://192.168.1.1/",
        "http://169.254.169.254/latest/meta-data",
        "http://[::1]/",
        "http://[fd00::1]/",
        "http://intranet/",
        "http://switchboard-service.forge.svc/",
        "http://ossiriand.arda/",
        "http://user:pass@example.com/",
        "ftp://example.com/",
        "file:///etc/passwd",
        "http://100.64.0.1/",
        "http://0.0.0.0/",
        "not a url",
    ] {
        assert!(!is_public_url(bad), "{bad}");
    }
}

#[quench_test::test]
fn redirects_are_made_absolute() {
    assert_eq!(
        redirect_target("https://a.com/x/y", "https://b.com/z").as_deref(),
        Some("https://b.com/z")
    );
    assert_eq!(
        redirect_target("https://a.com/x/y", "/root").as_deref(),
        Some("https://a.com/root")
    );
    assert_eq!(
        redirect_target("https://a.com/x/y", "z").as_deref(),
        Some("https://a.com/x/z")
    );
    assert_eq!(
        redirect_target("https://a.com", "z").as_deref(),
        Some("https://a.com/z")
    );
    assert_eq!(
        redirect_target("https://a.com/x", "//evil.com/").as_deref(),
        None
    );
}

#[quench_test::test]
async fn a_private_address_is_refused_before_any_request() {
    let err = page("http://127.0.0.1:9/").await.unwrap_err();
    assert!(err.contains("public"), "{err}");
    assert!(page("http://localhost/").await.is_err());
}
