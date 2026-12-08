use forge_appstyle::STYLE;

/// The rules after the token blocks.
fn rules() -> &'static str {
    let at = STYLE
        .find("body{user-select")
        .expect("the base rules follow the tokens");
    &STYLE[at..]
}

#[quench_test::test]
fn every_token_a_rule_uses_is_defined() {
    let defined: Vec<&str> = STYLE
        .split("--fa-")
        .skip(1)
        .filter_map(|s| s.split_once(':').map(|(name, _)| name))
        .filter(|n| n.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .collect();
    for used in rules().split("var(--fa-").skip(1) {
        let name = used.split([')', ',']).next().unwrap();
        assert!(
            defined.contains(&name),
            "--fa-{name} is used but not defined"
        );
    }
}

#[quench_test::test]
fn the_rules_write_no_colour_of_their_own() {
    // Colours live in the tokens; the only literal a rule may have is white on a brand fill.
    for (i, _) in rules().match_indices('#') {
        let hex: String = rules()[i + 1..]
            .chars()
            .take_while(char::is_ascii_hexdigit)
            .collect();
        assert!(
            hex == "fff" || hex.len() < 3,
            "a literal colour #{hex} outside the tokens"
        );
    }
}

#[quench_test::test]
fn both_palettes_are_there() {
    assert!(STYLE.contains("prefers-color-scheme:light"));
    assert!(STYLE.contains("--fa-bg:var(--fui-bg,#0d0e10)"));
    assert!(STYLE.contains("--fa-bg:var(--fui-bg,#f9fafb)"));
}

#[quench_test::test]
fn the_sheet_keeps_to_what_a_phone_paints_quickly() {
    // The native renderer draws every frame in software: a blurred shadow is drawn over the whole element, and a border all
    // round (or a clip on) a rounded box that fills the screen is as dear. Only the button that floats has a shadow.
    for rule in rules().split('}') {
        let Some((selector, body)) = rule.rsplit_once('{') else {
            continue;
        };
        let selector = selector
            .rsplit(['{', ';', '/'])
            .next()
            .unwrap_or(selector)
            .trim();
        if body.contains("box-shadow") && !body.contains("box-shadow:none") {
            assert_eq!(selector, ".q-fab", "{selector} has a shadow");
        }
        if selector == ".fa-list" {
            assert!(
                !body
                    .split(';')
                    .any(|d| d.trim_start().starts_with("border:")),
                ".fa-list has a border all round"
            );
            assert!(!body.contains("overflow"), ".fa-list has a clip");
        }
    }
}

quench_test::main!();
