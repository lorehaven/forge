use gatehouse_auth::Credentials;
use quench_core::tmp::TempDir;
use warehouse_cli::auth::{TOOL, credentials_from};

fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
    move |name| {
        pairs
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| (*v).to_string())
    }
}

fn stored(dir: &std::path::Path) {
    let credentials = Credentials {
        gatehouse_url: "https://stored/gatehouse".into(),
        app_token: "lht_stored".into(),
    };
    gatehouse_auth::save(TOOL, dir, &credentials).unwrap();
}

#[quench_test::test]
fn there_are_no_credentials_until_somebody_signs_in() {
    let dir = TempDir::new().unwrap();
    assert_eq!(credentials_from(dir.path(), env(&[])).unwrap(), None);
    // half of the pair is not a pair
    let half = env(&[("WAREHOUSE_APP_TOKEN", "lht_x")]);
    assert_eq!(credentials_from(dir.path(), half).unwrap(), None);
}

#[quench_test::test]
fn the_stored_credentials_are_found_from_a_folder_below_them() {
    let dir = TempDir::new().unwrap();
    stored(dir.path());
    let below = dir.path().join("a/b");
    std::fs::create_dir_all(&below).unwrap();
    let found = credentials_from(&below, env(&[])).unwrap().unwrap();
    assert_eq!(found.gatehouse_url, "https://stored/gatehouse");
    assert_eq!(found.app_token, "lht_stored");
}

#[quench_test::test]
fn the_environment_wins_over_the_stored_credentials() {
    let dir = TempDir::new().unwrap();
    stored(dir.path());
    let vars = env(&[
        ("WAREHOUSE_APP_TOKEN", " lht_ci "),
        ("WAREHOUSE_GATEHOUSE_URL", "https://ci/gatehouse"),
    ]);
    let found = credentials_from(dir.path(), vars).unwrap().unwrap();
    assert_eq!(found.app_token, "lht_ci", "trimmed");
    assert_eq!(found.gatehouse_url, "https://ci/gatehouse");
}
