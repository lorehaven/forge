use foreman::config::Config;
use foreman::estate::Estate;
use foreman::validate::{host_port, problems};
use std::path::PathBuf;

fn check(text: &str) -> Vec<String> {
    let config: Config = quench_serde::toml::from_str(text).unwrap();
    let estate = Estate::new(
        PathBuf::from("/nowhere"),
        PathBuf::from("/nowhere/foreman.toml"),
        config,
    )
    .unwrap();
    problems(&estate)
}

fn service(name: &str, port: u16, extra: &str) -> String {
    format!("[[services]]\nname = \"{name}\"\npackage = \"{name}-svc\"\nport = {port}\n{extra}\n")
}

#[quench_test::test]
fn a_sound_config_has_no_problems() {
    let text = service("auth", 8080, "env = { ADDR = \"0.0.0.0:${port}\" }")
        + &service("web", 8081, "needs = [\"auth\"]");
    assert!(check(&text).is_empty());
}

#[quench_test::test]
fn a_cycle_is_reported_with_its_path() {
    let text = service("a", 1, "needs = [\"b\"]")
        + &service("b", 2, "needs = [\"c\"]")
        + &service("c", 3, "needs = [\"b\"]");
    assert_eq!(
        check(&text),
        ["services need each other in a cycle: b -> c -> b"]
    );
}

#[quench_test::test]
fn a_service_that_needs_itself_is_a_cycle_and_fails_to_load() {
    let config: Config = quench_serde::toml::from_str(&service("a", 1, "needs = [\"a\"]")).unwrap();
    let error = config.validate().unwrap_err().to_string();
    assert!(error.contains("a -> a"), "{error}");
}

#[quench_test::test]
fn two_shared_dependencies_are_not_a_cycle() {
    let text = service("base", 1, "")
        + &service("a", 2, "needs = [\"base\"]")
        + &service("b", 3, "needs = [\"base\", \"a\"]");
    assert!(check(&text).is_empty());
}

#[quench_test::test]
fn every_problem_is_reported_at_once() {
    let text = service("a", 80, "needs = [\"gone\"]\nenv = { X = \"${nope}\" }")
        + &service(
            "b",
            80,
            "[[services.env_when]]\nenv_set = \"NEVER_SET\"\nenv = { Y = \"${other}\" }",
        )
        + "[[containers]]\nname = \"db\"\nimage = \"pg\"\nports = [\"127.0.0.1:80:5432\"]\n"
        + "[tasks.seed]\ncommand = [\"echo\", \"${missing}\"]\n";
    let found = check(&text).join("\n");
    for expected in [
        "needs 'gone'",
        "${nope}",
        "${other}",
        "${missing}",
        "service 'a' and service 'b' both use port 80",
        "service 'a' and container 'db' both use port 80",
    ] {
        assert!(found.contains(expected), "{expected} not in:\n{found}");
    }
}

#[quench_test::test]
fn the_host_port_is_the_one_before_the_container_port() {
    assert_eq!(host_port("5432:5432"), Some(5432));
    assert_eq!(host_port("127.0.0.1:15432:5432/tcp"), Some(15432));
    assert_eq!(host_port("5432"), None);
}
