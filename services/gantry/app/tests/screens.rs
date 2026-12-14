//! The screens with no host: mounted into a test tree, driven by events, read back as text.
#![allow(clippy::unwrap_used, clippy::too_many_lines)]

use std::cell::RefCell;
use std::rc::Rc;

use gantry_app::{Gantry, Msg, Request, Setup, gantry};
use gantry_core::{
    Busy, ClusterEntry, ClusterEvent, ClusterKind, ClusterObject, ClusterOverview, ClusterRef,
    DeploymentView, ExecRead, FacadeEntry, Group, Info, NewDevice, Operation, PackageVersion, Plan,
    PulleyCommand, PulleyDevice, PulleyGive, ResourceRef, ResourceYaml, Row, StoredPlan, Summary,
    TargetView, Unit,
};
use quench_ui::Event;
use quench_ui::prelude::*;
use quench_ui::router::{History, MemoryHistory};
use quench_ui::test_renderer::NodeId;

type Asked = Rc<RefCell<Vec<Request>>>;

thread_local! {
    static CLOCK: RefCell<Option<Rc<quench_ui::platform::ManualPlatform>>> = const { RefCell::new(None) };
}

/// Moves this test's clock on. Every test gets a clock of its own: the platform is per thread and the runner reuses
/// threads.
fn tick(ms: f64) {
    CLOCK
        .with(|c| c.borrow().clone())
        .expect("a test that ticks starts with `live`")
        .advance(ms);
}

fn find(r: &TestRenderer, tag: &str, attr: (&str, &str)) -> NodeId {
    r.document_order()
        .into_iter()
        .find(|n| {
            r.tag(*n).as_deref() == Some(tag) && r.attr(*n, attr.0).as_deref() == Some(attr.1)
        })
        .unwrap_or_else(|| panic!("no <{tag} {}={}>: {}", attr.0, attr.1, r.html()))
}

fn present(r: &TestRenderer, id: &str) -> bool {
    r.document_order()
        .into_iter()
        .any(|n| r.attr(n, "id").as_deref() == Some(id))
}

fn count(r: &TestRenderer, attr: &str) -> usize {
    r.document_order()
        .into_iter()
        .filter(|n| r.attr(*n, attr).is_some())
        .count()
}

struct Live {
    r: Rc<TestRenderer>,
    asked: Asked,
    deliver: Rc<dyn Fn(Msg)>,
    history: Rc<MemoryHistory>,
    _mount: quench_ui::Mount<TestRenderer>,
}

impl Live {
    fn click(&self, tag: &str, id: &str) {
        self.r.fire(find(&self.r, tag, ("id", id)), &Event::Click);
    }

    fn type_into(&self, tag: &str, id: &str, text: &str) {
        self.r
            .fire(find(&self.r, tag, ("id", id)), &Event::Input(text.into()));
    }

    fn submit(&self, id: &str) {
        self.r
            .fire(find(&self.r, "form", ("id", id)), &Event::Submit);
    }

    fn asked(&self) -> Vec<Request> {
        self.asked.borrow().clone()
    }

    fn last(&self) -> Request {
        self.asked().last().cloned().unwrap()
    }

    fn send(&self, m: Msg) {
        (self.deliver)(m);
    }

    fn text(&self) -> String {
        self.r.text()
    }
}

fn live(path: &str) -> Live {
    let fresh = Rc::new(quench_ui::platform::ManualPlatform::new());
    quench_ui::platform::install(fresh.clone());
    CLOCK.with(|c| *c.borrow_mut() = Some(fresh));
    let asked: Asked = Rc::default();
    let log = asked.clone();
    let history = Rc::new(MemoryHistory::new(path));
    let Gantry { view, deliver } = gantry(
        Rc::new(move |q| log.borrow_mut().push(q)),
        Setup {
            base: "/gantry".into(),
            language: "en-US".into(),
            login_url: "/gantry/ui/login".into(),
            history: history.clone(),
        },
    );
    let r = Rc::new(TestRenderer::new());
    let mount = mount(&r, &r.root(), view);
    Live {
        r,
        asked,
        deliver,
        history,
        _mount: mount,
    }
}

fn row(kind: &str, name: &str, state: &str, editable: bool) -> Row {
    Row {
        api_version: Some("v1".into()),
        kind: kind.into(),
        name: name.into(),
        namespace: Some("ml".into()),
        state: state.into(),
        ready: (kind == "Deployment" && state != "missing").then(|| "1/1".into()),
        workload: kind == "Deployment",
        editable,
        outdated: false,
    }
}

fn group(package: &str, sync: &str, can: &[&str]) -> Group {
    let rows = vec![
        row("Deployment", "sage", "synced", false),
        row("ConfigMap", "sage-config", "edited", true),
        row("Deployment", "trainer", "missing", false),
        row("Secret", "sage-secret", "hidden", false),
    ];
    Group {
        package: package.into(),
        description: Some(format!("About {package}")),
        installed: Some("1.0.0".into()),
        offered: Some("1.1.0".into()),
        status: "update_available".into(),
        inventoried: true,
        summary: Summary {
            sync: sync.into(),
            total: rows.len(),
            synced: 2,
            edited: 1,
            missing: 1,
            extra: 0,
            workloads: 2,
            not_ready: 0,
            update_to: Some("1.1.0".into()),
        },
        rows,
        can: can.iter().map(ToString::to_string).collect(),
    }
}

fn plain(package: &str, sync: &str) -> Group {
    Group {
        rows: vec![],
        summary: Summary {
            sync: sync.into(),
            ..Summary::default()
        },
        installed: None,
        offered: None,
        ..group(package, sync, &["read"])
    }
}

fn deployment(name: &str, observed: &str, conflicts: &[&str]) -> DeploymentView {
    DeploymentView {
        name: name.into(),
        declared: true,
        target: "ml".into(),
        description: None,
        observed: observed.into(),
        conflicts_with: conflicts.iter().map(ToString::to_string).collect(),
    }
}

fn operation(id: &str, state: &str) -> Operation {
    Operation {
        id: id.into(),
        kind: "upgrade".into(),
        title: "Upgrade ml → 1.1.0".into(),
        state: state.into(),
        requested_by: "ana".into(),
        error: (state == "failed").then(|| "the rollout timed out".into()),
        log: Some("kept log".into()),
        live_log: Some("runner output".into()),
        created_at: "2026-10-29T10:00:05Z".into(),
        plan: Plan::default(),
        step_lines: vec!["download ml 1.1.0".into(), "install ml 1.1.0".into()],
    }
}

fn everything(l: &Live) {
    l.send(Msg::Info(Info {
        actor: "ana".into(),
        version: "0.1".into(),
        can: vec!["read".into(), "deploy".into()],
    }));
    l.send(Msg::Groups(vec![
        group("ml", "missing", &["read", "deploy", "scale"]),
        plain("media", "synced"),
        plain("forge", "not_installed"),
    ]));
}

#[quench_test::test]
fn the_app_starts_by_asking_who_and_which_packages() {
    let l = live("/gantry/ui/home");
    assert_eq!(l.asked()[..2], [Request::Startup, Request::Packages]);
    assert!(present(&l.r, "waiting"));
}

#[quench_test::test]
fn the_sidebar_has_the_packages_and_the_history_and_marks_the_open_one() {
    let l = live("/gantry/ui/home");
    let packages = find(&l.r, "a", ("id", "nav-packages"));
    assert_eq!(
        l.r.attr(packages, "href").as_deref(),
        Some("/gantry/ui/home")
    );
    assert!(l.r.attr(packages, "class").unwrap().contains("gt-current"));
    let history = find(&l.r, "a", ("id", "nav-history"));
    assert!(!l.r.attr(history, "class").unwrap().contains("gt-current"));
    l.r.fire(history, &Event::Click);
    assert_eq!(l.history.location().path, "/gantry/ui/operations");
    let history = find(&l.r, "a", ("id", "nav-history"));
    assert!(l.r.attr(history, "class").unwrap().contains("gt-current"));
    let packages = find(&l.r, "a", ("id", "nav-packages"));
    assert!(!l.r.attr(packages, "class").unwrap().contains("gt-current"));
}

#[quench_test::test]
fn home_shows_a_card_per_package_those_needing_attention_first() {
    let l = live("/gantry/ui/home");
    everything(&l);
    let order: Vec<String> =
        l.r.document_order()
            .into_iter()
            .filter_map(|n| l.r.attr(n, "data-package"))
            .collect();
    assert_eq!(order, ["forge", "ml", "media"]);
    let card = find(&l.r, "a", ("data-package", "ml"));
    assert_eq!(
        l.r.attr(card, "href").as_deref(),
        Some("/gantry/ui/apps/ml")
    );
    let text = l.r.text_of(card);
    assert!(
        text.contains("1.0.0") && text.contains("→ 1.1.0") && text.contains("About ml"),
        "{text}"
    );
    assert!(text.contains("4 resources"), "{text}");
    assert!(
        text.contains("1 missing") && text.contains("1 edited"),
        "{text}"
    );
    assert!(text.contains("missing"), "{text}");

    l.send(Msg::Groups(vec![]));
    assert!(present(&l.r, "no-packages"));
    assert_eq!(count(&l.r, "data-package"), 0);
}

#[quench_test::test]
fn home_filters_by_sync_state_and_by_name() {
    let l = live("/gantry/ui/home");
    everything(&l);
    // A chip per state that has packages.
    assert!(present(&l.r, "chip-all") && present(&l.r, "chip-synced"));
    assert!(present(&l.r, "chip-missing") && present(&l.r, "chip-not_installed"));
    assert!(!present(&l.r, "chip-unlisted"));

    l.click("button", "chip-not_installed");
    assert_eq!(count(&l.r, "data-package"), 1);
    find(&l.r, "a", ("data-package", "forge"));
    let chip = find(&l.r, "button", ("id", "chip-not_installed"));
    assert!(l.r.attr(chip, "class").unwrap().contains("gt-chip-active"));
    l.click("button", "chip-all");
    assert_eq!(count(&l.r, "data-package"), 3);

    l.type_into("input", "home-q", "MED");
    assert_eq!(count(&l.r, "data-package"), 1);
    find(&l.r, "a", ("data-package", "media"));
    l.type_into("input", "home-q", "nothing");
    assert!(present(&l.r, "no-match"));
    assert_eq!(count(&l.r, "data-package"), 0);
}

#[quench_test::test]
fn home_names_the_change_in_progress() {
    let l = live("/gantry/ui/home");
    everything(&l);
    assert!(!present(&l.r, "busy"));
    l.send(Msg::Busy(Some(Busy {
        id: "o9".into(),
        title: "Upgrade ml".into(),
    })));
    let busy = find(&l.r, "p", ("id", "busy"));
    assert!(l.r.text_of(busy).contains("Upgrade ml …"));
    let link = find(&l.r, "a", ("href", "/gantry/ui/operations/o9"));
    assert!(l.r.text_of(link).contains("Upgrade ml"));
}

#[quench_test::test]
fn a_cluster_that_cannot_be_read_is_said_not_hidden() {
    let l = live("/gantry/ui/home");
    l.send(Msg::Failed("cluster: connection refused".into()));
    assert!(l.text().contains("cluster: connection refused"));
    assert!(!present(&l.r, "waiting") && !present(&l.r, "no-packages"));
    everything(&l);
    assert!(!present(&l.r, "problem"));
}

#[quench_test::test]
fn a_signed_out_visitor_gets_a_way_to_sign_in() {
    let l = live("/gantry/ui/home");
    l.send(Msg::SignedOut);
    let link = find(&l.r, "a", ("id", "sign-in"));
    assert_eq!(l.r.attr(link, "href").as_deref(), Some("/gantry/ui/login"));
}

fn open_ml(l: &Live) {
    everything(l);
    l.send(Msg::Deployments(vec![
        deployment("inference", "running", &["training"]),
        deployment("training", "stopped", &[]),
    ]));
}

#[quench_test::test]
fn the_package_page_shows_its_state_its_counts_and_its_resources() {
    let l = live("/gantry/ui/apps/ml");
    open_ml(&l);
    assert_eq!(l.last(), Request::Package("ml".into()));
    let text = l.text();
    assert!(
        text.contains("ml") && text.contains("1.0.0 → 1.1.0") && text.contains("About ml"),
        "{text}"
    );
    for id in ["count-synced", "count-edited", "count-missing"] {
        assert!(present(&l.r, id), "{id}");
    }
    assert!(!present(&l.r, "count-extra"));
    assert_eq!(count(&l.r, "data-resource"), 4);
    assert!(l.text().contains("4 / 4"));
    let trainer = find(&l.r, "tr", ("data-resource", "Deployment-trainer"));
    assert!(l.r.text_of(trainer).contains("missing"));
    let sage = find(&l.r, "tr", ("data-resource", "Deployment-sage"));
    assert!(l.r.text_of(sage).contains("1/1"));
}

#[quench_test::test]
fn the_buttons_follow_what_the_caller_may_do_and_the_state_of_each_resource() {
    let l = live("/gantry/ui/apps/ml");
    open_ml(&l);
    // Missing: apply. Present: delete. Edited and editable: edit. A secret: none of the writes.
    assert!(
        present(&l.r, "apply-Deployment-trainer") && !present(&l.r, "delete-Deployment-trainer")
    );
    assert!(present(&l.r, "delete-Deployment-sage") && !present(&l.r, "apply-Deployment-sage"));
    assert!(present(&l.r, "edit-ConfigMap-sage-config") && !present(&l.r, "edit-Deployment-sage"));
    assert!(
        !present(&l.r, "delete-Secret-sage-secret") && !present(&l.r, "apply-Secret-sage-secret")
    );
    let edit = find(&l.r, "a", ("id", "edit-ConfigMap-sage-config"));
    assert_eq!(
        l.r.attr(edit, "href").as_deref(),
        Some(
            "/gantry/ui/resource?package=ml&kind=ConfigMap&name=sage-config&namespace=ml&api_version=v1"
        )
    );
    // The package-wide ones.
    assert!(
        present(&l.r, "upgrade") && present(&l.r, "apply-missing") && present(&l.r, "versions")
    );
    assert!(!present(&l.r, "refresh"));

    // A caller who may only read gets no write buttons.
    l.send(Msg::Groups(vec![group("ml", "missing", &["read"])]));
    for id in [
        "upgrade",
        "apply-missing",
        "apply-Deployment-trainer",
        "delete-Deployment-sage",
        "edit-ConfigMap-sage-config",
        "start-training",
        "stop-inference",
    ] {
        assert!(!present(&l.r, id), "{id}");
    }
    assert!(present(&l.r, "versions"));
}

#[quench_test::test]
fn a_package_without_an_inventory_can_be_refreshed() {
    let l = live("/gantry/ui/apps/ml");
    let mut g = group("ml", "synced", &["read"]);
    g.inventoried = false;
    l.send(Msg::Groups(vec![g]));
    l.click("button", "refresh");
    assert_eq!(l.last(), Request::Refresh("ml".into()));
}

#[quench_test::test]
fn upgrading_asks_first_naming_the_version_and_the_no_cancels() {
    let l = live("/gantry/ui/apps/ml");
    open_ml(&l);
    let before = l.asked().len();
    l.click("button", "upgrade");
    assert_eq!(l.asked().len(), before, "nothing is asked yet");
    let question = find(&l.r, "span", ("id", "confirm-question"));
    assert_eq!(l.r.text_of(question), "Upgrade ml to 1.1.0?");
    l.click("button", "confirm-no");
    assert!(!present(&l.r, "confirm"));
    assert_eq!(l.asked().len(), before);

    l.click("button", "upgrade");
    l.click("button", "confirm-yes");
    assert_eq!(
        l.last(),
        Request::Sync {
            package: "ml".into(),
            version: Some("1.1.0".into())
        }
    );
    assert!(!present(&l.r, "confirm"));
}

#[quench_test::test]
fn deleting_asks_first_applying_and_applying_missing_do_not() {
    let l = live("/gantry/ui/apps/ml");
    open_ml(&l);
    l.click("button", "delete-Deployment-sage");
    let question = find(&l.r, "span", ("id", "confirm-question"));
    assert_eq!(l.r.text_of(question), "Delete Deployment/sage?");
    l.click("button", "confirm-yes");
    let Request::DeleteResource(resource) = l.last() else {
        panic!("{:?}", l.last());
    };
    assert_eq!(
        (
            resource.package.as_str(),
            resource.kind.as_str(),
            resource.name.as_str()
        ),
        ("ml", "Deployment", "sage")
    );

    l.click("button", "apply-Deployment-trainer");
    assert!(matches!(l.last(), Request::ApplyResource(r) if r.name == "trainer"));
    l.click("button", "apply-missing");
    assert_eq!(l.last(), Request::ApplyMissing("ml".into()));
}

#[quench_test::test]
fn deployments_are_started_at_once_and_stopped_after_a_question() {
    let l = live("/gantry/ui/apps/ml");
    open_ml(&l);
    let panel = find(&l.r, "div", ("id", "deployments"));
    let text = l.r.text_of(panel);
    assert!(
        text.contains("inference") && text.contains("⇄ training"),
        "{text}"
    );
    assert!(present(&l.r, "stop-inference") && !present(&l.r, "start-inference"));
    assert!(present(&l.r, "start-training") && !present(&l.r, "stop-training"));

    l.click("button", "start-training");
    assert_eq!(l.last(), Request::Start("training".into()));
    l.click("button", "stop-inference");
    let question = find(&l.r, "span", ("id", "confirm-question"));
    assert_eq!(
        l.r.text_of(question),
        "Stop inference? Its workloads are deleted."
    );
    l.click("button", "confirm-yes");
    assert_eq!(l.last(), Request::Stop("inference".into()));

    // A partly up one can be stopped and started; one not installed has neither.
    l.send(Msg::Deployments(vec![
        deployment("inference", "partial", &[]),
        deployment("training", "absent", &[]),
    ]));
    assert!(present(&l.r, "stop-inference") && present(&l.r, "start-inference"));
    assert!(!present(&l.r, "stop-training") && !present(&l.r, "start-training"));
}

#[quench_test::test]
fn the_resource_filter_narrows_by_name_kind_and_state_and_clears() {
    let l = live("/gantry/ui/apps/ml");
    open_ml(&l);
    assert!(!present(&l.r, "clear"));
    l.type_into("input", "app-q", "SAGE");
    assert_eq!(count(&l.r, "data-resource"), 3);
    assert!(l.text().contains("3 / 4"));
    l.type_into("select", "app-kind", "Secret");
    assert_eq!(count(&l.r, "data-resource"), 1);
    find(&l.r, "tr", ("data-resource", "Secret-sage-secret"));
    l.type_into("select", "app-kind", "ConfigMap");
    l.type_into("select", "app-state", "missing");
    assert_eq!(count(&l.r, "data-resource"), 0);
    assert!(present(&l.r, "no-match"));
    l.click("button", "clear");
    assert_eq!(count(&l.r, "data-resource"), 4);
    assert!(!present(&l.r, "clear") && !present(&l.r, "no-match"));

    // The counts are the quickest filters.
    l.click("button", "count-edited");
    assert_eq!(count(&l.r, "data-resource"), 1);
    find(&l.r, "tr", ("data-resource", "ConfigMap-sage-config"));
}

#[quench_test::test]
fn an_unknown_package_and_an_empty_one_say_so() {
    let l = live("/gantry/ui/apps/nope");
    everything(&l);
    assert!(present(&l.r, "waiting"));
    l.send(Msg::NotFound);
    assert!(present(&l.r, "not-found"));

    let l = live("/gantry/ui/apps/forge");
    everything(&l);
    assert!(present(&l.r, "no-units"));
}

fn target_view() -> TargetView {
    let unit = |name: &str, ready: i32| Unit {
        kind: "deployment".into(),
        name: name.into(),
        namespace: "ml".into(),
        version: Some("1.0.0".into()),
        desired: 1,
        ready,
    };
    TargetView {
        name: "ml".into(),
        description: Some("Models".into()),
        installed: Some("1.0.0".into()),
        offered: Some("1.1.0".into()),
        status: "update_available".into(),
        units: vec![unit("sage", 1), unit("trainer", 0)],
        versions: vec![
            PackageVersion {
                name: "ml".into(),
                version: "1.1.0".into(),
                description: Some("new".into()),
                yanked: false,
            },
            PackageVersion {
                name: "ml".into(),
                version: "1.0.5".into(),
                description: None,
                yanked: true,
            },
            PackageVersion {
                name: "ml".into(),
                version: "1.0.0".into(),
                description: None,
                yanked: false,
            },
        ],
    }
}

#[quench_test::test]
fn the_target_page_shows_what_runs_what_is_published_and_syncs_to_a_chosen_version() {
    let l = live("/gantry/ui/targets/ml");
    assert_eq!(l.last(), Request::Target("ml".into()));
    l.send(Msg::Target(Box::new(target_view())));
    let line = find(&l.r, "p", ("id", "versions-line"));
    assert_eq!(l.r.text_of(line), "1.0.0 → 1.1.0");
    assert!(l.text().contains("Models") && l.text().contains("update available"));
    find(&l.r, "tr", ("data-unit", "ml/sage"));
    assert!(
        l.r.text_of(find(&l.r, "tr", ("data-unit", "ml/trainer")))
            .contains("0/1")
    );
    let yanked = find(&l.r, "tr", ("data-version", "1.0.5"));
    assert!(l.r.text_of(yanked).contains("yanked"));
    assert!(l.text().contains("Versions (3)"));

    // The newest by default; a yanked version cannot be picked.
    l.submit("sync-form");
    assert_eq!(
        l.last(),
        Request::Sync {
            package: "ml".into(),
            version: None
        }
    );
    l.type_into("select", "gt-version", "1.0.0");
    l.submit("sync-form");
    assert_eq!(
        l.last(),
        Request::Sync {
            package: "ml".into(),
            version: Some("1.0.0".into())
        }
    );
    let options: Vec<(String, bool)> =
        l.r.document_order()
            .into_iter()
            .filter(|n| l.r.tag(*n).as_deref() == Some("option"))
            .skip(5) // the languages in the top bar
            .map(|n| {
                (
                    l.r.attr(n, "value").unwrap(),
                    l.r.attr(n, "disabled").is_some(),
                )
            })
            .collect();
    assert_eq!(
        options,
        [
            (String::new(), false),
            ("1.1.0".into(), false),
            ("1.0.5".into(), true),
            ("1.0.0".into(), false)
        ]
    );
}

#[quench_test::test]
fn a_package_with_nothing_running_says_so() {
    let l = live("/gantry/ui/targets/ml");
    let mut view = target_view();
    view.units.clear();
    view.installed = None;
    view.status = "not_installed".into();
    l.send(Msg::Target(Box::new(view)));
    assert!(present(&l.r, "no-units"));
    let line = find(&l.r, "p", ("id", "versions-line"));
    assert_eq!(l.r.text_of(line), "— → 1.1.0");
}

#[quench_test::test]
fn the_history_lists_operations_and_says_when_there_are_none() {
    let l = live("/gantry/ui/operations");
    assert_eq!(l.last(), Request::Operations);
    assert!(present(&l.r, "waiting"));
    l.send(Msg::Operations(vec![]));
    assert!(present(&l.r, "no-operations"));
    l.send(Msg::Operations(vec![
        operation("o2", "running"),
        operation("o1", "succeeded"),
    ]));
    assert!(!present(&l.r, "no-operations"));
    let first = find(&l.r, "tr", ("data-operation", "o2"));
    let text = l.r.text_of(first);
    assert!(
        text.contains("Upgrade ml → 1.1.0") && text.contains("running") && text.contains("ana"),
        "{text}"
    );
    assert!(text.contains("2026-10-29 10:00:05"), "{text}");
    assert!(
        l.r.text_of(find(&l.r, "tr", ("data-operation", "o1")))
            .contains("done")
    );
    find(&l.r, "a", ("href", "/gantry/ui/operations/o2"));
}

#[quench_test::test]
fn a_running_operation_shows_the_live_log_and_can_be_cancelled() {
    let l = live("/gantry/ui/operations/o2");
    assert_eq!(l.last(), Request::Operation("o2".into()));
    l.send(Msg::Info(Info {
        actor: "ana".into(),
        version: String::new(),
        can: vec!["read".into(), "deploy".into()],
    }));
    l.send(Msg::Operation(Box::new(operation("o2", "running"))));
    assert_eq!(
        l.r.text_of(find(&l.r, "pre", ("id", "log"))),
        "runner output"
    );
    assert!(l.text().contains("Steps (2)") && l.text().contains("install ml 1.1.0"));
    l.click("button", "cancel");
    assert_eq!(l.last(), Request::Cancel("o2".into()));

    l.send(Msg::Done("cancelling".into()));
    assert!(
        l.r.text_of(find(&l.r, "p", ("id", "notice")))
            .contains("cancelling")
    );

    // Over: the kept log, the error, no cancel.
    l.send(Msg::Operation(Box::new(operation("o2", "failed"))));
    assert_eq!(l.r.text_of(find(&l.r, "pre", ("id", "log"))), "kept log");
    assert!(
        l.r.text_of(find(&l.r, "p", ("id", "operation-error")))
            .contains("rollout timed out")
    );
    assert!(!present(&l.r, "cancel"));
}

#[quench_test::test]
fn cancelling_needs_deploy_and_an_empty_log_shows_a_dash() {
    let l = live("/gantry/ui/operations/o2");
    l.send(Msg::Info(Info {
        actor: "ana".into(),
        version: String::new(),
        can: vec!["read".into()],
    }));
    let mut op = operation("o2", "queued");
    op.live_log = None;
    l.send(Msg::Operation(Box::new(op)));
    assert!(!present(&l.r, "cancel"));
    assert_eq!(l.r.text_of(find(&l.r, "pre", ("id", "log"))), "—");
}

#[quench_test::test]
fn an_operation_that_was_queued_is_opened() {
    let l = live("/gantry/ui/apps/ml");
    open_ml(&l);
    l.send(Msg::Started("o7".into()));
    assert_eq!(l.history.location().path, "/gantry/ui/operations/o7");
    assert_eq!(l.last(), Request::Operation("o7".into()));
}

fn stored(operation_id: Option<&str>, can_confirm: bool, deployments: &[&str]) -> StoredPlan {
    StoredPlan {
        id: "p1".into(),
        target: "ml".into(),
        action: "upgrade".into(),
        version: Some("1.1.0".into()),
        plan: Plan {
            title: "Upgrade ml".into(),
            summary: vec!["ml 1.0.0 → 1.1.0".into(), "sage restarts".into()],
            touches: vec!["ml".into()],
            deployments: deployments.iter().map(ToString::to_string).collect(),
            careful: Vec::new(),
        },
        operation_id: operation_id.map(str::to_string),
        step_lines: vec!["download ml 1.1.0".into()],
        can_confirm,
    }
}

#[quench_test::test]
fn a_plan_says_what_would_happen_and_runs_on_confirmation() {
    let l = live("/gantry/ui/plans/p1");
    assert_eq!(l.last(), Request::Plan("p1".into()));
    l.send(Msg::Plan(Box::new(stored(None, true, &[]))));
    assert_eq!(
        l.r.text_of(find(&l.r, "h3", ("id", "plan-action"))),
        "Upgrade"
    );
    let text = l.text();
    assert!(
        text.contains("ml 1.0.0 → 1.1.0")
            && text.contains("sage restarts")
            && text.contains("1.1.0"),
        "{text}"
    );
    assert!(text.contains("Steps (1)") && text.contains("download ml 1.1.0"));
    // A package change goes back to the package.
    find(&l.r, "a", ("href", "/gantry/ui/targets/ml"));
    l.click("button", "confirm-plan");
    assert_eq!(l.last(), Request::Confirm("p1".into()));
}

#[quench_test::test]
fn a_plan_that_cannot_be_run_or_was_run_says_so() {
    let l = live("/gantry/ui/plans/p1");
    l.send(Msg::Plan(Box::new(stored(None, false, &["inference"]))));
    assert!(present(&l.r, "not-allowed") && !present(&l.r, "confirm-plan"));
    // A start or a swap goes back to the packages.
    find(&l.r, "a", ("href", "/gantry/ui/home"));

    l.send(Msg::Plan(Box::new(stored(Some("claiming"), true, &[]))));
    assert!(
        present(&l.r, "confirm-plan"),
        "a claim in progress is not an operation"
    );
    l.send(Msg::Plan(Box::new(stored(Some("o3"), true, &[]))));
    assert!(!present(&l.r, "confirm-plan"));
    let link = find(&l.r, "a", ("id", "confirmed"));
    assert_eq!(
        l.r.attr(link, "href").as_deref(),
        Some("/gantry/ui/operations/o3")
    );
}

fn resource() -> ResourceRef {
    ResourceRef {
        package: "ml".into(),
        api_version: "v1".into(),
        kind: "ConfigMap".into(),
        name: "sage-config".into(),
        namespace: "ml".into(),
    }
}

const ADDRESS: &str =
    "/gantry/ui/resource?package=ml&kind=ConfigMap&name=sage-config&namespace=ml&api_version=v1";

#[quench_test::test]
fn the_editor_asks_for_the_live_yaml_shows_it_and_applies_what_was_typed() {
    let l = live(ADDRESS);
    assert_eq!(l.last(), Request::Yaml(resource()));
    l.send(Msg::Yaml(Box::new(ResourceYaml {
        yaml: "kind: ConfigMap\nLEVEL: info\n".into(),
        editable: true,
    })));
    assert_eq!(
        l.r.text_of(find(&l.r, "h3", ("id", "resource-title"))),
        "ConfigMap/sage-config"
    );
    assert!(l.text().contains("overwrites it"));
    let area = find(&l.r, "textarea", ("id", "yaml"));
    assert_eq!(l.r.attr(area, "readonly"), None);

    l.type_into("textarea", "yaml", "kind: ConfigMap\nLEVEL: debug\n");
    l.submit("edit-form");
    assert_eq!(
        l.last(),
        Request::Edit {
            resource: resource(),
            yaml: "kind: ConfigMap\nLEVEL: debug\n".into()
        }
    );

    // Refused: the reason is shown and the text stays.
    l.send(Msg::Rejected("that describes a different resource".into()));
    assert!(l.text().contains("different resource"));
    assert!(present(&l.r, "save"));
}

#[quench_test::test]
fn blank_yaml_is_not_sent_and_a_reader_gets_a_read_only_editor() {
    let l = live(ADDRESS);
    l.send(Msg::Yaml(Box::new(ResourceYaml {
        yaml: "x: 1\n".into(),
        editable: true,
    })));
    let sent = l.asked().len();
    l.type_into("textarea", "yaml", "  ");
    l.submit("edit-form");
    assert!(l.text().contains("the YAML is empty"));
    assert_eq!(l.asked().len(), sent);

    let l = live(ADDRESS);
    l.send(Msg::Yaml(Box::new(ResourceYaml {
        yaml: "x: 1\n".into(),
        editable: false,
    })));
    let area = find(&l.r, "textarea", ("id", "yaml"));
    assert!(l.r.attr(area, "readonly").is_some());
    assert!(!present(&l.r, "save"));
}

#[quench_test::test]
fn an_address_without_a_resource_is_not_found() {
    let l = live("/gantry/ui/resource?package=ml");
    assert!(present(&l.r, "not-found"));
}

#[quench_test::test]
fn a_refused_change_shows_its_reason_and_the_next_screen_clears_it() {
    let l = live("/gantry/ui/apps/ml");
    open_ml(&l);
    l.send(Msg::Rejected("no scale access to ml".into()));
    assert!(
        l.r.text_of(find(&l.r, "p", ("id", "notice")))
            .contains("no scale access")
    );
    l.r.fire(find(&l.r, "a", ("id", "nav-history")), &Event::Click);
    assert!(!present(&l.r, "notice"));
}

#[quench_test::test]
fn an_unknown_address_is_not_found_with_a_way_home() {
    let l = live("/gantry/ui/nowhere");
    assert!(present(&l.r, "not-found"));
}

#[quench_test::test]
fn a_running_operation_is_asked_for_again_until_it_is_over() {
    let l = live("/gantry/ui/operations/o2");
    let asks = |l: &Live| {
        l.asked()
            .iter()
            .filter(|r| **r == Request::Operation("o2".into()))
            .count()
    };
    assert_eq!(asks(&l), 1);
    l.send(Msg::Operation(Box::new(operation("o2", "running"))));
    tick(3000.0);
    assert_eq!(asks(&l), 2);
    tick(3000.0);
    assert_eq!(asks(&l), 3);

    // Over: no more asking.
    l.send(Msg::Operation(Box::new(operation("o2", "succeeded"))));
    tick(3000.0);
    tick(3000.0);
    assert_eq!(asks(&l), 3);
}

#[quench_test::test]
fn leaving_the_operation_stops_the_asking() {
    let l = live("/gantry/ui/operations/o2");
    l.send(Msg::Operation(Box::new(operation("o2", "running"))));
    l.r.fire(find(&l.r, "a", ("id", "nav-packages")), &Event::Click);
    let before = l.asked().len();
    tick(3000.0);
    tick(3000.0);
    let again = l
        .asked()
        .iter()
        .filter(|r| matches!(r, Request::Operation(_)))
        .count();
    assert_eq!(
        again, 1,
        "no operation is asked for after leaving: {before}"
    );
}

quench_test::main!();

// ── the cluster as it is ────────────────────────────────────────────────────

fn entry(name: &str, ns: &str, status: &str, attention: bool) -> ClusterEntry {
    ClusterEntry {
        kind: "Pod".into(),
        name: name.into(),
        namespace: Some(ns.into()),
        status: status.into(),
        detail: "1/1 · 0 restarts · n1".into(),
        created: Some("2026-11-20T10:00:05Z".into()),
        attention,
        usage: "12m · 100Mi".into(),
    }
}

#[quench_test::test]
fn the_cluster_lists_its_kinds_under_headings_and_the_sidebar_leads_there() {
    let l = live("/gantry/ui/cluster");
    assert!(l.asked.borrow().contains(&Request::ClusterKinds));
    assert!(present(&l.r, "waiting"));
    l.send(Msg::ClusterKinds(vec![
        ClusterKind {
            kind: "Node".into(),
            api_version: "v1".into(),
            namespaced: false,
            group: "Cluster".into(),
        },
        ClusterKind {
            kind: "Pod".into(),
            api_version: "v1".into(),
            namespaced: true,
            group: "Workloads".into(),
        },
    ]));
    find(&l.r, "a", ("href", "/gantry/ui/cluster/Pod"));
    assert!(l.text().contains("Workloads"), "{}", l.text());
    find(&l.r, "a", ("id", "nav-cluster"));
}

#[quench_test::test]
fn a_list_of_pods_filters_by_name_and_marks_what_needs_attention() {
    let l = live("/gantry/ui/cluster/Pod");
    assert!(l.asked.borrow().contains(&Request::ClusterList {
        kind: "Pod".into(),
        namespace: String::new()
    }));
    l.send(Msg::ClusterList(vec![]));
    assert!(present(&l.r, "no-objects"));
    l.send(Msg::ClusterList(vec![
        entry("web-1", "ml", "Running", false),
        entry("db-1", "data", "CrashLoopBackOff", true),
    ]));
    assert!(!present(&l.r, "no-objects"));
    let web = l.r.text_of(find(&l.r, "tr", ("data-object", "web-1")));
    assert!(
        web.contains("ml") && web.contains("Running") && web.contains("2026-11-20 10:00:05"),
        "{web}"
    );
    assert!(l.r.html().contains("gt-state-failed"));
    find(
        &l.r,
        "a",
        (
            "href",
            "/gantry/ui/cluster/Pod/view?namespace=ml&name=web-1",
        ),
    );
}

#[quench_test::test]
fn a_list_is_asked_for_again_while_it_is_open() {
    let l = live("/gantry/ui/cluster/Pod");
    let before = l.asked.borrow().len();
    tick(5100.0);
    assert!(l.asked.borrow().len() > before);
}

#[quench_test::test]
fn a_pod_shows_its_events_yaml_and_loads_a_log_on_request() {
    let l = live("/gantry/ui/cluster/Pod/view?namespace=ml&name=web-1");
    assert!(
        l.asked
            .borrow()
            .contains(&Request::ClusterObject(ClusterRef {
                kind: "Pod".into(),
                namespace: "ml".into(),
                name: "web-1".into()
            }))
    );
    l.send(Msg::ClusterObject(Box::new(ClusterObject {
        yaml: "kind: Pod\n".into(),
        events: vec![ClusterEvent {
            kind: "Warning".into(),
            reason: "BackOff".into(),
            message: "restarting".into(),
            count: 4,
            last: Some("2026-11-20T10:00:05Z".into()),
            object: "Pod/web-1".into(),
        }],
        containers: vec!["app".into()],
        related: vec![],
        edit_yaml: String::new(),
    })));
    assert!(
        l.r.text_of(find(&l.r, "tr", ("data-event", "BackOff")))
            .contains("restarting")
    );
    assert!(l.text().contains("kind: Pod"));
    l.click("button", "log-load");
    assert_eq!(
        l.last(),
        Request::ClusterLog {
            namespace: "ml".into(),
            pod: "web-1".into(),
            container: "app".into(),
            previous: false
        }
    );
    l.send(Msg::ClusterLog("line one".into()));
    assert_eq!(
        l.r.text_of(find(&l.r, "pre", ("id", "cluster-log"))),
        "line one"
    );
}

#[quench_test::test]
fn the_cluster_page_opens_with_the_numbers_and_what_needs_attention() {
    let l = live("/gantry/ui/cluster");
    assert!(l.asked.borrow().contains(&Request::ClusterOverview));
    l.send(Msg::ClusterOverview(Box::new(ClusterOverview {
        nodes_ready: 1,
        nodes_total: 1,
        cpu_used_m: 500,
        cpu_total_m: 4000,
        memory_used: 2 * 1024 * 1024 * 1024,
        memory_total: 8 * 1024 * 1024 * 1024,
        pods_running: 9,
        pods_total: 10,
        pods_attention: vec![entry("db-1", "data", "CrashLoopBackOff", true)],
        warnings: vec![ClusterEvent {
            kind: "Warning".into(),
            reason: "BackOff".into(),
            message: "restarting".into(),
            count: 3,
            last: None,
            object: "Pod/db-1".into(),
        }],
        metrics: true,
    })));
    let cpu = l.r.text_of(find(&l.r, "div", ("id", "stat-cpu")));
    assert!(cpu.contains("500 / 4000m") && cpu.contains("12%"), "{cpu}");
    assert!(
        l.r.text_of(find(&l.r, "div", ("id", "stat-pods")))
            .contains("9 / 10")
    );
    find(&l.r, "tr", ("data-attention", "db-1"));
    find(&l.r, "tr", ("data-warning", "BackOff"));
    // The numbers are asked for again while the page is open.
    let before = l.asked.borrow().len();
    tick(5100.0);
    assert!(l.asked.borrow().len() > before);
}

#[quench_test::test]
fn a_workload_lists_the_pods_that_belong_to_it() {
    let l = live("/gantry/ui/cluster/Deployment/view?namespace=ml&name=web");
    l.send(Msg::ClusterObject(Box::new(ClusterObject {
        yaml: "kind: Deployment\n".into(),
        events: vec![],
        containers: vec![],
        related: vec![entry("web-1", "ml", "Running", false)],
        edit_yaml: String::new(),
    })));
    let row = l.r.text_of(find(&l.r, "tr", ("data-related", "web-1")));
    assert!(row.contains("Running") && row.contains("12m"), "{row}");
    find(
        &l.r,
        "a",
        (
            "href",
            "/gantry/ui/cluster/Pod/view?namespace=ml&name=web-1",
        ),
    );
}

fn opened_workload(l: &Live, can: &[&str]) {
    l.send(Msg::Info(Info {
        actor: "ana".into(),
        version: String::new(),
        can: can.iter().map(ToString::to_string).collect(),
    }));
    l.send(Msg::ClusterObject(Box::new(ClusterObject {
        yaml: "kind: Deployment\nstatus: {}\n".into(),
        edit_yaml: "kind: Deployment\nspec:\n  replicas: 1\n".into(),
        ..ClusterObject::default()
    })));
}

fn web_ref() -> ClusterRef {
    ClusterRef {
        kind: "Deployment".into(),
        namespace: "ml".into(),
        name: "web".into(),
    }
}

#[quench_test::test]
fn a_reader_sees_no_buttons_and_a_read_only_yaml() {
    let l = live("/gantry/ui/cluster/Deployment/view?namespace=ml&name=web");
    opened_workload(&l, &["read"]);
    assert!(!present(&l.r, "cluster-actions"));
    assert!(!present(&l.r, "cluster-edit"));
    assert!(present(&l.r, "cluster-yaml"));
}

#[quench_test::test]
fn deleting_an_object_asks_first_and_scaling_asks_for_the_number() {
    let l = live("/gantry/ui/cluster/Deployment/view?namespace=ml&name=web");
    opened_workload(&l, &["read", "scale"]);
    let before = l.asked().len();
    l.click("button", "delete");
    assert_eq!(l.asked().len(), before, "nothing is asked yet");
    assert!(l.text().contains("Delete Deployment/web?"), "{}", l.text());
    l.click("button", "confirm-yes");
    assert_eq!(l.last(), Request::ClusterDelete(web_ref()));

    l.type_into("input", "scale-replicas", "3");
    l.click("button", "scale");
    assert_eq!(
        l.last(),
        Request::ClusterScale {
            object: web_ref(),
            replicas: 3
        }
    );
}

#[quench_test::test]
fn whoever_may_deploy_edits_the_yaml_and_applies_it() {
    let l = live("/gantry/ui/cluster/Deployment/view?namespace=ml&name=web");
    opened_workload(&l, &["read", "deploy"]);
    l.type_into(
        "textarea",
        "cluster-yaml",
        "kind: Deployment\nspec:\n  replicas: 2\n",
    );
    l.submit("cluster-edit");
    assert_eq!(
        l.last(),
        Request::ClusterEdit {
            object: web_ref(),
            yaml: "kind: Deployment\nspec:\n  replicas: 2\n".into()
        }
    );
}

#[quench_test::test]
fn what_takes_data_with_it_has_no_delete_button() {
    let l = live("/gantry/ui/cluster/PersistentVolumeClaim/view?namespace=ml&name=data");
    l.send(Msg::Info(Info {
        actor: "ana".into(),
        version: String::new(),
        can: vec!["read".into(), "scale".into()],
    }));
    l.send(Msg::ClusterObject(Box::default()));
    assert!(!present(&l.r, "delete"));
}

#[quench_test::test]
fn the_services_page_links_what_runs_and_greys_what_does_not() {
    let l = live("/gantry/ui/services");
    assert!(l.asked.borrow().contains(&Request::Facade));
    assert!(present(&l.r, "waiting"));
    l.send(Msg::Facade(vec![
        FacadeEntry {
            name: "sage".into(),
            namespace: "forge".into(),
            url: "https://ennor.ddns.net/sage".into(),
            available: true,
        },
        FacadeEntry {
            name: "old".into(),
            namespace: "forge".into(),
            url: "https://ennor.ddns.net/old".into(),
            available: false,
        },
    ]));
    let up = find(&l.r, "a", ("data-service", "https://ennor.ddns.net/sage"));
    assert_eq!(
        l.r.attr(up, "href").as_deref(),
        Some("https://ennor.ddns.net/sage")
    );
    let down = find(&l.r, "a", ("data-service", "https://ennor.ddns.net/old"));
    assert!(l.r.attr(down, "href").is_none());
    assert!(l.r.html().contains("gt-state-failed"));
    let before = l.asked.borrow().len();
    tick(10_100.0);
    assert!(l.asked.borrow().len() > before);
}

#[quench_test::test]
fn the_profile_says_who_and_what_they_may_do() {
    let l = live("/gantry/ui/profile");
    l.send(Msg::Info(Info {
        actor: "ana".into(),
        version: "0.2.13".into(),
        can: vec!["read".into(), "scale".into()],
    }));
    assert_eq!(l.r.text_of(find(&l.r, "p", ("id", "profile-actor"))), "ana");
    let can = l.r.text_of(find(&l.r, "div", ("id", "profile-can")));
    assert!(can.contains("read") && can.contains("scale"), "{can}");
    find(&l.r, "a", ("id", "nav-services"));
    find(&l.r, "a", ("id", "nav-profile"));
}

fn opened_pod(l: &Live, can: &[&str]) {
    l.send(Msg::Info(Info {
        actor: "ana".into(),
        version: String::new(),
        can: can.iter().map(ToString::to_string).collect(),
    }));
    l.send(Msg::ClusterObject(Box::new(ClusterObject {
        yaml: "kind: Pod\n".into(),
        containers: vec!["app".into()],
        ..ClusterObject::default()
    })));
}

fn web_pod() -> ClusterRef {
    ClusterRef {
        kind: "Pod".into(),
        namespace: "ml".into(),
        name: "web-1".into(),
    }
}

#[quench_test::test]
fn a_shell_is_offered_only_where_it_is_turned_on_and_to_whoever_may_deploy() {
    let l = live("/gantry/ui/cluster/Pod/view?namespace=ml&name=web-1");
    assert!(l.asked.borrow().contains(&Request::ExecEnabled));
    opened_pod(&l, &["read", "deploy"]);
    assert!(
        !present(&l.r, "exec-open"),
        "off until the service says where"
    );
    l.send(Msg::ExecEnabled(vec!["other".into()]));
    assert!(!present(&l.r, "exec-open"));
    l.send(Msg::ExecEnabled(vec!["ml".into()]));
    assert!(present(&l.r, "exec-open"));

    let reader = live("/gantry/ui/cluster/Pod/view?namespace=ml&name=web-1");
    opened_pod(&reader, &["read"]);
    reader.send(Msg::ExecEnabled(vec!["ml".into()]));
    assert!(!present(&reader.r, "exec-open"));
}

#[quench_test::test]
fn a_shell_opens_shows_what_it_prints_takes_a_line_and_closes() {
    let l = live("/gantry/ui/cluster/Pod/view?namespace=ml&name=web-1");
    opened_pod(&l, &["read", "deploy"]);
    l.send(Msg::ExecEnabled(vec!["ml".into()]));
    l.click("button", "exec-open");
    assert_eq!(
        l.last(),
        Request::ExecOpen {
            object: web_pod(),
            container: String::new()
        }
    );

    l.send(Msg::ExecOpened("s1".into()));
    l.send(Msg::ExecOutput(ExecRead {
        data: "\u{1b}[32m$ \u{1b}[0m".into(),
        next: 12,
        ..ExecRead::default()
    }));
    assert_eq!(l.r.text_of(find(&l.r, "pre", ("id", "exec-screen"))), "$ ");

    // While it is open it is asked what it printed, from where it left off.
    tick(800.0);
    assert!(l.asked.borrow().contains(&Request::ExecPoll {
        id: "s1".into(),
        since: 12
    }));

    l.type_into("input", "exec-line", "ls");
    l.submit("exec-form");
    assert_eq!(
        l.last(),
        Request::ExecInput {
            id: "s1".into(),
            data: "ls\n".into()
        }
    );

    l.send(Msg::ExecOutput(ExecRead {
        ended: true,
        next: 20,
        ..ExecRead::default()
    }));
    assert!(present(&l.r, "exec-over"));
    let before = l.asked.borrow().len();
    tick(800.0);
    assert_eq!(
        l.asked.borrow().len(),
        before,
        "an ended shell is not asked again"
    );

    l.click("button", "exec-close");
    assert_eq!(l.last(), Request::ExecClose("s1".into()));
    assert!(present(&l.r, "exec-open"));
}

fn kinds_msg() -> Msg {
    Msg::ClusterKinds(
        [
            ("Node", "Cluster"),
            ("Pod", "Workloads"),
            ("Deployment", "Workloads"),
            ("Service", "Network"),
        ]
        .into_iter()
        .map(|(kind, group)| ClusterKind {
            kind: kind.into(),
            api_version: "v1".into(),
            namespaced: true,
            group: group.into(),
        })
        .collect(),
    )
}

#[quench_test::test]
fn the_cluster_submenu_opens_only_the_heading_being_looked_at_and_the_rest_on_a_click() {
    let l = live("/gantry/ui/cluster/Pod");
    l.send(kinds_msg());
    find(&l.r, "a", ("id", "sub-overview"));
    // Every heading is there; only the one holding the open kind shows its kinds.
    for heading in ["Cluster", "Workloads", "Network"] {
        find(&l.r, "button", ("id", &format!("group-{heading}")));
    }
    let pod = find(&l.r, "a", ("id", "sub-Pod"));
    assert!(l.r.attr(pod, "class").unwrap().contains("gt-current"));
    find(&l.r, "a", ("id", "sub-Deployment"));
    assert!(
        !present(&l.r, "sub-Node"),
        "a closed heading hides its kinds"
    );
    assert!(!present(&l.r, "sub-Service"));
    let workloads = find(&l.r, "button", ("id", "group-Workloads"));
    assert_eq!(
        l.r.attr(workloads, "aria-expanded").as_deref(),
        Some("true")
    );

    l.click("button", "group-Network");
    let service = find(&l.r, "a", ("id", "sub-Service"));
    assert_eq!(
        l.r.attr(service, "href").as_deref(),
        Some("/gantry/ui/cluster/Service")
    );
    l.click("button", "group-Network");
    assert!(
        !present(&l.r, "sub-Service"),
        "a second click closes it again"
    );

    // The heading of the open kind can be closed too.
    l.click("button", "group-Workloads");
    assert!(!present(&l.r, "sub-Deployment"));

    // Outside the cluster pages there is no submenu.
    let home = live("/gantry/ui/home");
    home.send(kinds_msg());
    assert!(!present(&home.r, "cluster-nav"));
}

#[quench_test::test]
fn choosing_another_kind_in_the_submenu_switches_the_page() {
    let l = live("/gantry/ui/cluster/Pod");
    l.send(kinds_msg());
    l.send(Msg::ClusterList(vec![entry(
        "web-1", "ml", "Running", false,
    )]));
    assert_eq!(
        l.r.text_of(find(&l.r, "h3", ("id", "cluster-title"))),
        "Pod"
    );

    l.click("button", "group-Cluster");
    l.click("a", "sub-Node");
    assert_eq!(l.history.location().path, "/gantry/ui/cluster/Node");
    assert!(l.asked.borrow().contains(&Request::ClusterList {
        kind: "Node".into(),
        namespace: String::new()
    }));
    assert_eq!(
        l.r.text_of(find(&l.r, "h3", ("id", "cluster-title"))),
        "Node"
    );
    assert!(!present(&l.r, "no-objects") || l.text().contains("Nothing here"));
}

#[quench_test::test]
fn moving_from_a_workload_to_one_of_its_pods_loads_the_pod_on_the_same_route() {
    let l = live("/gantry/ui/cluster/Deployment/view?namespace=ml&name=web");
    l.send(Msg::ClusterObject(Box::new(ClusterObject {
        yaml: "kind: Deployment\n".into(),
        related: vec![entry("web-1", "ml", "Running", false)],
        ..ClusterObject::default()
    })));
    let link = find(
        &l.r,
        "a",
        (
            "href",
            "/gantry/ui/cluster/Pod/view?namespace=ml&name=web-1",
        ),
    );
    l.r.fire(link, &Event::Click);
    assert!(
        l.asked
            .borrow()
            .contains(&Request::ClusterObject(ClusterRef {
                kind: "Pod".into(),
                namespace: "ml".into(),
                name: "web-1".into()
            }))
    );
    // The deployment's page is gone while the pod's loads.
    assert!(present(&l.r, "waiting"));
    l.send(Msg::ClusterObject(Box::default()));
    assert_eq!(
        l.r.text_of(find(&l.r, "h3", ("id", "cluster-object-title"))),
        "web-1"
    );
}

// ── Pulley ───────────────────────────────────────────────────────────────────

fn device_report(sent: i64) -> gantry_core::wire::Report {
    use gantry_core::wire::{Agent, ConfigFile, JobReport, Report, RunReport, Source};
    Report {
        agent: Agent {
            version: "0.3.0".into(),
            hostname: "nas-box".into(),
            os: "windows".into(),
            arch: "x86_64".into(),
            booted: None,
            started: sent - 86_400,
            sent,
        },
        configs: vec![ConfigFile {
            path: "C:\\Users\\me\\.config\\pulley\\jobs.toml".into(),
            sha256: "0123456789abcdef".into(),
            bytes: 9,
            content: Some("[[jobs]]\n".into()),
            error: None,
            name: Some("jobs.toml".into()),
        }],
        jobs: vec![
            JobReport {
                id: "photos".into(),
                desc: "Photos to the server".into(),
                src: "D:/Photos".into(),
                dest: "me@ossiriand:/srv/photos".into(),
                interval: Some(3600),
                state: "idle".into(),
                source: Some(Source {
                    state: "ready".into(),
                    since: sent - 3600,
                    ..Source::default()
                }),
                runs: vec![RunReport {
                    started: sent - 700,
                    finished: sent - 600,
                    outcome: "failed".into(),
                    error: "rsync exited 23".into(),
                    ..RunReport::default()
                }],
                ..JobReport::default()
            },
            JobReport {
                id: "docs".into(),
                src: "D:/Docs".into(),
                dest: "me@ossiriand:/srv/docs".into(),
                state: "idle".into(),
                runs: vec![RunReport {
                    outcome: "synced".into(),
                    finished: sent - 60,
                    files: 3,
                    bytes: 2048,
                    ..RunReport::default()
                }],
                ..JobReport::default()
            },
        ],
        ..Report::default()
    }
}

fn devices() -> Vec<PulleyDevice> {
    vec![
        PulleyDevice {
            id: "nas".into(),
            online: true,
            silent_secs: Some(5),
            reported_secs: Some(5),
            report: Some(device_report(1_000_000)),
            ..PulleyDevice::default()
        },
        PulleyDevice {
            id: "office".into(),
            online: false,
            silent_secs: Some(3 * 3600 + 12 * 60),
            reported_secs: Some(3 * 3600 + 12 * 60),
            report: Some(device_report(1_000_000)),
            ..PulleyDevice::default()
        },
        PulleyDevice {
            id: "new".into(),
            ..PulleyDevice::default()
        },
    ]
}

fn may(l: &Live, can: &[&str]) {
    l.send(Msg::Info(Info {
        actor: "ana".into(),
        version: String::new(),
        can: can.iter().map(ToString::to_string).collect(),
    }));
}

#[quench_test::test]
fn the_pulley_page_shows_each_device_up_down_or_never_seen_and_looks_again() {
    let l = live("/gantry/ui/pulley");
    assert!(l.asked().contains(&Request::PulleyDevices));
    assert!(present(&l.r, "waiting"));
    let nav = find(&l.r, "a", ("id", "nav-pulley"));
    assert_eq!(l.r.attr(nav, "aria-current").as_deref(), Some("page"));

    l.send(Msg::PulleyDevices(devices()));
    let status = |id: &str| {
        l.r.attr(find(&l.r, "a", ("data-device", id)), "data-status")
            .unwrap()
    };
    assert_eq!(status("nas"), "online");
    assert_eq!(status("office"), "offline");
    assert_eq!(status("new"), "never");
    let office = l.r.text_of(find(&l.r, "a", ("data-device", "office")));
    assert!(office.contains("last seen 3h 12m ago"), "{office}");
    assert!(office.contains("Offline"), "{office}");
    assert!(!office.contains("not heard from"), "{office}");
    let nas = l.r.text_of(find(&l.r, "a", ("data-device", "nas")));
    assert!(nas.contains("nas-box · windows · pulley 0.3.0"), "{nas}");
    assert!(nas.contains("Jobs: 2 · failing: 1"), "{nas}");
    assert_eq!(
        l.r.attr(find(&l.r, "a", ("data-device", "nas")), "href")
            .as_deref(),
        Some("/gantry/ui/pulley/nas")
    );

    let before = l.asked().len();
    tick(10_100.0);
    assert!(l.asked().len() > before);
    assert_eq!(l.last(), Request::PulleyDevices);
}

#[quench_test::test]
fn a_device_is_added_by_name_and_its_key_is_shown_once_as_the_agent_file() {
    let l = live("/gantry/ui/pulley");
    may(&l, &["read"]);
    assert!(!present(&l.r, "pulley-add"));

    may(&l, &["read", "deploy"]);
    l.type_into("input", "pulley-name", "nas");
    l.submit("pulley-add");
    assert_eq!(l.last(), Request::PulleyAdd("nas".into()));

    l.send(Msg::PulleyKey(NewDevice {
        id: "nas".into(),
        key: "pdk_secret".into(),
        server: "https://ennor.ddns.net/gantry".into(),
        code: "K7QM-4XPR".into(),
    }));
    assert_eq!(
        l.r.text_of(find(&l.r, "pre", ("id", "pulley-enroll-command"))),
        "pulley agent enroll https://ennor.ddns.net/gantry K7QM-4XPR"
    );
    assert!(
        present(&l.r, "pulley-key-file"),
        "the settings file is there too, folded"
    );
    let toml = l.r.text_of(find(&l.r, "pre", ("id", "pulley-agent-toml")));
    assert!(
        toml.contains("server = \"https://ennor.ddns.net/gantry\""),
        "{toml}"
    );
    assert!(toml.contains("key = \"pdk_secret\""), "{toml}");
    l.click("button", "pulley-key-done");
    assert!(!present(&l.r, "pulley-key"));
    assert!(!l.text().contains("pdk_secret"));
}

#[quench_test::test]
fn a_device_page_puts_its_notes_first_then_its_jobs_and_files() {
    let l = live("/gantry/ui/pulley/office");
    assert!(l.asked().contains(&Request::PulleyDevice("office".into())));
    l.send(Msg::PulleyDevice(Box::new(devices().remove(1))));

    let notes = find(&l.r, "div", ("id", "pulley-notes"));
    let first = l.r.children(notes)[0];
    assert_eq!(
        l.r.attr(first, "data-note").as_deref(),
        Some("ui_pulley_note_offline")
    );
    assert!(
        l.r.attr(first, "class")
            .unwrap()
            .contains("fui-notice-error")
    );
    let all = l.r.text_of(notes);
    assert!(
        all.contains("photos: the last run failed 10m ago: rsync exited 23"),
        "{all}"
    );

    let facts = l.r.text_of(find(&l.r, "table", ("id", "pulley-facts")));
    assert!(
        facts.contains("nas-box") && facts.contains("windows (x86_64)"),
        "{facts}"
    );
    // The device's times are as old as the report: 600 s before it was sent, and it was sent 3h 12m ago.
    let photos = l.r.text_of(find(&l.r, "tr", ("data-job", "photos")));
    assert!(photos.contains("failed · 3h 22m"), "{photos}");
    assert!(photos.contains("1h 00m"), "{photos}");
    let docs = l.r.text_of(find(&l.r, "tr", ("data-job", "docs")));
    assert!(
        docs.contains("by hand") && docs.contains("3 files") && docs.contains("2.0 KB"),
        "{docs}"
    );
    find(
        &l.r,
        "details",
        ("data-config", "C:\\Users\\me\\.config\\pulley\\jobs.toml"),
    );

    let before = l.asked().len();
    tick(10_100.0);
    assert!(l.asked().len() > before);
    assert_eq!(l.last(), Request::PulleyDevice("office".into()));
}

#[quench_test::test]
fn removing_a_device_asks_first_and_goes_back_to_the_list() {
    let l = live("/gantry/ui/pulley/nas");
    may(&l, &["read"]);
    l.send(Msg::PulleyDevice(Box::new(devices().remove(0))));
    assert!(!present(&l.r, "pulley-remove"));

    may(&l, &["read", "deploy"]);
    l.send(Msg::PulleyDevice(Box::new(devices().remove(0))));
    l.click("button", "pulley-remove");
    let question = l.r.text_of(find(&l.r, "span", ("id", "confirm-question")));
    assert!(question.starts_with("Remove nas?"), "{question}");
    l.click("button", "confirm-yes");
    assert_eq!(l.last(), Request::PulleyRemove("nas".into()));

    l.send(Msg::PulleyRemoved("nas".into()));
    assert_eq!(l.history.location().path, "/gantry/ui/pulley");
    assert!(l.text().contains("nas removed"));
}

#[quench_test::test]
fn a_new_key_is_asked_for_first_and_shown_on_the_device_page() {
    let l = live("/gantry/ui/pulley/nas");
    may(&l, &["read", "deploy"]);
    l.send(Msg::PulleyDevice(Box::new(devices().remove(0))));
    l.click("button", "pulley-rekey");
    l.click("button", "confirm-yes");
    assert_eq!(l.last(), Request::PulleyRekey("nas".into()));
    l.send(Msg::PulleyKey(NewDevice {
        id: "nas".into(),
        key: "pdk_fresh".into(),
        server: "https://ennor.ddns.net/gantry".into(),
        code: "ABCD-EFGH".into(),
    }));
    assert!(
        l.r.text_of(find(&l.r, "pre", ("id", "pulley-agent-toml")))
            .contains("pdk_fresh")
    );
}

/// The first device, letting Gantry do what `run` and `config` say.
fn allowing(run: bool, config: bool) -> PulleyDevice {
    let mut device = devices().remove(0);
    if let Some(report) = device.report.as_mut() {
        report.allow.run = run;
        report.allow.config = config;
    }
    device
}

fn given(give: PulleyGive) -> Request {
    Request::PulleyGive {
        device: "nas".into(),
        give,
    }
}

#[quench_test::test]
fn jobs_are_run_from_the_page_only_by_people_who_may_on_devices_that_allow_it() {
    let l = live("/gantry/ui/pulley/nas");
    may(&l, &["read"]);
    l.send(Msg::PulleyDevice(Box::new(allowing(true, true))));
    assert!(!present(&l.r, "pulley-run-all"));
    assert!(!present(&l.r, "pulley-run-photos"));
    assert!(!present(&l.r, "pulley-new-config"));

    may(&l, &["read", "deploy"]);
    l.send(Msg::PulleyDevice(Box::new(allowing(false, false))));
    assert!(!present(&l.r, "pulley-run-photos"));
    assert!(
        l.r.text_of(find(&l.r, "p", ("id", "pulley-no-run")))
            .contains("run = true")
    );
    assert!(present(&l.r, "pulley-no-config"));
    assert!(!present(&l.r, "pulley-edit-jobs.toml"));

    l.send(Msg::PulleyDevice(Box::new(allowing(true, false))));
    l.click("button", "pulley-run-photos");
    assert_eq!(l.last(), given(PulleyGive::job("run", "photos")));
    l.click("button", "pulley-dry-docs");
    assert_eq!(l.last(), given(PulleyGive::job("dry_run", "docs")));
    l.click("button", "pulley-run-all");
    assert_eq!(l.last(), given(PulleyGive::job("run", "all")));
    l.click("button", "pulley-reload");
    assert_eq!(l.last(), given(PulleyGive::job("reload", "")));
}

#[quench_test::test]
fn a_configuration_file_is_edited_from_the_version_shown_and_survives_the_page_refreshing() {
    let l = live("/gantry/ui/pulley/nas");
    may(&l, &["read", "deploy"]);
    l.send(Msg::PulleyDevice(Box::new(allowing(false, true))));
    l.click("button", "pulley-edit-jobs.toml");
    assert!(present(&l.r, "pulley-editor"));
    assert!(
        !present(&l.r, "pulley-config-name"),
        "an existing file keeps its name"
    );

    l.type_into("textarea", "pulley-config-text", "[[jobs]]\nid = \"x\"\n");
    // The device is asked for again while the person types: what they typed stays.
    l.send(Msg::PulleyDevice(Box::new(allowing(false, true))));
    l.submit("pulley-editor");
    assert_eq!(
        l.last(),
        given(PulleyGive::write(
            "jobs.toml",
            Some("[[jobs]]\nid = \"x\"\n".into()),
            "0123456789abcdef"
        ))
    );
    assert!(!present(&l.r, "pulley-editor"), "closed once sent");

    l.click("button", "pulley-edit-jobs.toml");
    l.click("button", "pulley-editor-cancel");
    assert!(!present(&l.r, "pulley-editor"));
}

#[quench_test::test]
fn a_new_configuration_file_needs_a_plain_toml_name() {
    let l = live("/gantry/ui/pulley/nas");
    may(&l, &["read", "deploy"]);
    l.send(Msg::PulleyDevice(Box::new(allowing(false, true))));
    l.click("button", "pulley-new-config");
    let before = l.asked().len();
    l.type_into("input", "pulley-config-name", "../evil.toml");
    l.submit("pulley-editor");
    assert_eq!(l.asked().len(), before, "nothing was sent");
    assert!(l.text().contains("ending in .toml"));

    l.type_into("input", "pulley-config-name", "usb.toml");
    l.submit("pulley-editor");
    let Request::PulleyGive { give, .. } = l.last() else {
        panic!("not a command: {:?}", l.last());
    };
    assert_eq!(
        (
            give.kind.as_str(),
            give.name.as_str(),
            give.base_sha256.as_str()
        ),
        ("write_config", "usb.toml", "")
    );
    assert!(give.content.unwrap().starts_with("[[jobs]]"));
}

#[quench_test::test]
fn deleting_a_configuration_file_asks_first() {
    let l = live("/gantry/ui/pulley/nas");
    may(&l, &["read", "deploy"]);
    l.send(Msg::PulleyDevice(Box::new(allowing(false, true))));
    l.click("button", "pulley-delete-jobs.toml");
    let question = l.r.text_of(find(&l.r, "span", ("id", "confirm-question")));
    assert!(
        question.starts_with("Delete jobs.toml on nas?"),
        "{question}"
    );
    l.click("button", "confirm-yes");
    assert_eq!(
        l.last(),
        given(PulleyGive::write("jobs.toml", None, "0123456789abcdef"))
    );
}

fn command(id: &str, kind: &str, state: &str) -> PulleyCommand {
    PulleyCommand {
        id: id.into(),
        device: "nas".into(),
        kind: kind.into(),
        job: "photos".into(),
        state: state.into(),
        requested_by: "ana".into(),
        age_secs: 30,
        ..PulleyCommand::default()
    }
}

#[quench_test::test]
fn the_commands_show_how_each_went_with_its_output_and_are_asked_for_often() {
    let l = live("/gantry/ui/pulley/nas");
    may(&l, &["read", "deploy"]);
    assert!(l.asked().contains(&Request::PulleyCommands("nas".into())));
    l.send(Msg::PulleyDevice(Box::new(allowing(true, true))));
    l.send(Msg::PulleyCommands(Vec::new()));
    assert!(l.text().contains("Nothing asked of this device yet."));

    let waiting = command("c3", "run", "queued");
    let running = PulleyCommand {
        output: "running job\nchanges detected\n".into(),
        ..command("c2", "dry_run", "running")
    };
    let failed = PulleyCommand {
        kind: "write_config".into(),
        name: "jobs.toml".into(),
        error: Some("jobs.toml was changed on the device".into()),
        ..command("c1", "write_config", "failed")
    };
    l.send(Msg::PulleyCommands(vec![waiting, running, failed]));
    let entry = |id: &str| find(&l.r, "details", ("data-command", id));
    let first = l.r.text_of(entry("c3"));
    assert!(
        first.contains("Run photos")
            && first.contains("waiting for the device")
            && first.contains("ana"),
        "{first}"
    );
    assert!(first.contains("within half a minute"), "{first}");
    assert_eq!(
        l.r.attr(entry("c2"), "open").as_deref(),
        Some("true"),
        "what runs is open"
    );
    assert!(l.r.text_of(entry("c2")).contains("changes detected"));
    let last = l.r.text_of(entry("c1"));
    assert!(
        last.contains("Write jobs.toml") && last.contains("changed on the device"),
        "{last}"
    );
    assert_eq!(
        l.r.attr(entry("c1"), "open"),
        None,
        "what is over and not newest is closed"
    );

    l.click("button", "pulley-cancel-c3");
    assert_eq!(
        l.last(),
        Request::PulleyCancel {
            device: "nas".into(),
            id: "c3".into()
        }
    );
    assert!(
        !present(&l.r, "pulley-cancel-c2"),
        "only what waits can be cancelled"
    );

    let before = l.asked().len();
    tick(2_100.0);
    assert!(l.asked().len() > before);
    assert_eq!(l.last(), Request::PulleyCommands("nas".into()));
}

#[quench_test::test]
fn an_update_is_offered_where_the_device_allows_it_and_asks_first() {
    let l = live("/gantry/ui/pulley/nas");
    may(&l, &["read", "deploy"]);
    l.send(Msg::PulleyDevice(Box::new(allowing(true, true))));
    assert!(!present(&l.r, "pulley-update"));
    assert!(
        l.r.text_of(find(&l.r, "p", ("id", "pulley-no-update")))
            .contains("update = true")
    );

    let mut updating = allowing(false, false);
    if let Some(report) = updating.report.as_mut() {
        report.allow.update = true;
    }
    l.send(Msg::PulleyDevice(Box::new(updating)));
    l.click("button", "pulley-update");
    let question = l.r.text_of(find(&l.r, "span", ("id", "confirm-question")));
    assert!(
        question.starts_with("Update pulley on nas? It runs pulley 0.3.0 now."),
        "{question}"
    );
    l.click("button", "confirm-yes");
    assert_eq!(l.last(), given(PulleyGive::job("update", "")));

    l.send(Msg::PulleyCommands(vec![command(
        "u1", "update", "running",
    )]));
    assert!(
        l.r.text_of(find(&l.r, "details", ("data-command", "u1")))
            .contains("Update pulley")
    );
}
