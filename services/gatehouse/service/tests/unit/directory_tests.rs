use gatehouse_service::catalog::PermissionCatalog;
use gatehouse_service::directory::parse_listing;

#[quench_test::test]
fn warehouse_lists_the_fixed_storages_and_the_dynamic_ones_with_their_owner() {
    let body =
        r#"[{"name":"media"},{"name":"photos","owner":"ola"},{"name":"backup","owner":"admin"}]"#;
    let found = parse_listing("warehouse", body).unwrap();
    let labels: Vec<&str> = found.iter().map(|c| c.label.as_str()).collect();
    // Sorted by what is read; a fixed storage has no owner to show.
    assert_eq!(labels, ["backup (admin)", "media", "photos (ola)"]);
    assert_eq!(found[1].id, "media");
}

#[quench_test::test]
fn gatehouse_offers_repository_grants_where_the_catalog_declares_them() {
    let catalog = PermissionCatalog::load_from("config/permissions.toml").unwrap();
    assert!(catalog.is_known_action("warehouse", "repository:team-a/app:read"));
    assert!(catalog.is_known_action("warehouse", "repository:team-a/app:write"));
    assert!(!catalog.is_known_action("warehouse", "repository:team-a/app:delete"));
}

#[quench_test::test]
fn workbench_projects_are_chosen_by_id_and_read_by_key_and_name() {
    let body =
        r#"[{"id":"p-2","key":"WB","name":"Workbench"},{"id":"p-1","key":"AB","name":"Alpha"}]"#;
    let found = parse_listing("workbench", body).unwrap();
    assert_eq!(found[0].id, "p-1");
    assert_eq!(found[0].label, "AB · Alpha");
    assert_eq!(found[1].id, "p-2");
}

#[quench_test::test]
fn conveyor_projects_and_gantry_targets_are_listed() {
    let conveyor = parse_listing(
        "conveyor",
        r#"[{"id":"c1","name":"lorehaven","parent_id":null}]"#,
    )
    .unwrap();
    assert_eq!(
        (conveyor[0].id.as_str(), conveyor[0].label.as_str()),
        ("c1", "lorehaven")
    );
    let gantry = parse_listing("gantry", r#"[{"name":"media","namespace":"media"}]"#).unwrap();
    assert_eq!(
        (gantry[0].id.as_str(), gantry[0].label.as_str()),
        ("media", "media")
    );
}

#[quench_test::test]
fn genevia_trees_are_chosen_by_id_and_read_by_name() {
    let body = r#"[{"id":"walus","name":"Rodzina Walus","people":3,"manage":false}]"#;
    let found = parse_listing("genevia", body).unwrap();
    assert_eq!(
        (found[0].id.as_str(), found[0].label.as_str()),
        ("walus", "Rodzina Walus")
    );
}

#[quench_test::test]
fn an_entry_without_an_id_is_left_out_and_a_bad_body_says_so() {
    let found = parse_listing(
        "workbench",
        r#"[{"name":"no id"},{"id":"","name":"empty"}]"#,
    )
    .unwrap();
    assert_eq!(found, []);
    assert!(
        parse_listing("workbench", "<html>")
            .unwrap_err()
            .contains("unreadable")
    );
    assert!(
        parse_listing("sage", "[]")
            .unwrap_err()
            .contains("no listing")
    );
}
