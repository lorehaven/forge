//! Deterministic review of a diff: the things a model reviewer is asked about, minus the guessing.

fn is_header(line: &str) -> bool {
    line.starts_with("+++") || line.starts_with("---")
}

/// The file a diff section is about: `diff --git a/P b/P` (git) or `--- P` / `--- P (new file)` (plain directories).
fn section_path(line: &str) -> Option<String> {
    if let Some(rest) = line.strip_prefix("diff --git a/") {
        return rest.split(" b/").next().map(str::to_string);
    }
    let rest = line.strip_prefix("--- ")?;
    if rest.starts_with("a/") || rest.starts_with("/dev/null") {
        return None; // the git header of a section we already named
    }
    Some(
        rest.trim_end_matches(" (new file)")
            .trim_end_matches(" (deleted)")
            .to_string(),
    )
}

/// Problems with a diff (unified or the plain-directory format): placeholders, ignored or removed tests. With
/// `tests_are_provided`, new tests are a problem too: the acceptance tests already specify the behaviour, and tests the
/// worker writes for itself tend to encode its own mistakes.
pub fn check_diff(diff: &str, tests_are_provided: bool) -> Vec<String> {
    let mut problems = Vec::new();
    let (mut tests_added, mut tests_removed) = (0usize, 0usize);
    // The planner's own test files live under tests/ and are put in place by the pipeline: they are not the worker's work.
    let mut in_tests_dir = false;
    for line in diff.lines() {
        if let Some(path) = section_path(line) {
            in_tests_dir = path.starts_with("tests/");
        }
        if in_tests_dir || is_header(line) {
            continue;
        }
        let (sign, body) = match line.split_at_checked(1) {
            Some((s @ ("+" | "-"), rest)) => (s, rest.trim()),
            _ => continue,
        };
        if sign == "+" {
            for needle in ["todo!(", "unimplemented!(", "todo!()", "unimplemented!()"] {
                if body.contains(needle) && !body.starts_with("//") {
                    problems.push(format!(
                        "placeholder code `{body}`: implement it instead of using {needle}"
                    ));
                    break;
                }
            }
            if body.starts_with("//")
                && (body.contains("rest of")
                    || body.contains("unchanged")
                    || body.contains("implement me"))
            {
                problems.push(format!("placeholder comment `{body}`: write the real code"));
            }
            if body == "..." || body == "// ..." {
                problems.push("a line containing only `...`: write the real code".to_string());
            }
            if body.starts_with("#[ignore") {
                problems.push(
                    "an #[ignore]d test: make the test pass instead of ignoring it".to_string(),
                );
            }
            if body.starts_with("#[test]") {
                tests_added += 1;
            }
        } else if body.starts_with("#[test]") {
            tests_removed += 1;
        }
    }
    // Net counts: rewriting or renaming an existing test (which shows up as one removal and one addition) is neutral.
    if tests_are_provided && tests_added > tests_removed {
        problems.push(format!(
            "{} new #[test] function(s) were added; do not write tests, the acceptance tests are provided: remove them",
            tests_added - tests_removed
        ));
    }
    if tests_removed > tests_added {
        problems.push(format!(
            "{} test(s) were removed; existing tests must stay",
            tests_removed - tests_added
        ));
    }
    problems.dedup();
    problems
}

/// Count of `#[test]` functions and of assertion macros in a test file.
fn test_shape(text: &str) -> (usize, usize) {
    let tests = text.lines().filter(|l| l.trim() == "#[test]").count();
    let asserts = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with("//"))
        .map(|l| {
            [
                "assert!(",
                "assert_eq!(",
                "assert_ne!(",
                "debug_assert!(",
                "debug_assert_eq!(",
                "debug_assert_ne!(",
            ]
            .iter()
            .map(|m| l.matches(m).count())
            .sum::<usize>()
        })
        .sum();
    (tests, asserts)
}

/// Every `assert...!(...)` call and `let expected...`/`let want...` line of a test file, with whitespace removed: what the
/// tests expect.
pub fn expectations(source: &str) -> Vec<String> {
    let chars: Vec<char> = source.chars().collect();
    let mut found = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if let Some(end) = skip_literal_or_comment(&chars, i) {
            i = end;
            continue;
        }
        let rest: String = chars[i..chars.len().min(i + 16)].iter().collect();
        let name = ["assert_eq!", "assert_ne!", "assert!"]
            .iter()
            .find(|n| rest.starts_with(**n));
        if let Some(name) = name {
            let mut j = i + name.len();
            let mut depth = 0i32;
            while j < chars.len() {
                if let Some(end) = skip_literal_or_comment(&chars, j) {
                    j = end;
                    continue;
                }
                match chars[j] {
                    '(' | '[' | '{' => depth += 1,
                    ')' | ']' | '}' => {
                        depth -= 1;
                        if depth <= 0 {
                            j += 1;
                            break;
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            found.push(squeeze(&chars[i..j.min(chars.len())]).replace(",)", ")"));
            i = j.max(i + 1);
            continue;
        }
        if rest.starts_with("let expected") || rest.starts_with("let want") {
            let mut j = i;
            while j < chars.len() && chars[j] != ';' {
                j = skip_literal_or_comment(&chars, j).unwrap_or(j + 1);
            }
            found.push(squeeze(&chars[i..j]));
            i = j;
            continue;
        }
        i += 1;
    }
    found
}

/// Code without its layout: whitespace and comments go, string and char literals stay exactly as written (the spaces in
/// an expected output are the point of it).
fn squeeze(c: &[char]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        match skip_literal_or_comment(c, i) {
            Some(end) => {
                if c[i] != '/' {
                    out.extend(&c[i..end]);
                }
                i = end;
            }
            None => {
                if !c[i].is_whitespace() {
                    out.push(c[i]);
                }
                i += 1;
            }
        }
    }
    out
}

/// The top-level items of a Rust source (a `use`, a function, an `impl` block ...), each with the comments and
/// attributes above it.
pub fn items(source: &str) -> Vec<String> {
    let chars: Vec<char> = source.chars().collect();
    let mut found = Vec::new();
    let (mut start, mut depth, mut i) = (0usize, 0i32, 0usize);
    while i < chars.len() {
        if let Some(end) = skip_literal_or_comment(&chars, i) {
            i = end;
            continue;
        }
        let mut ends = false;
        match chars[i] {
            '{' | '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            '}' => {
                depth -= 1;
                // `use a::{b, c};` ends at the semicolon, not at the brace
                let next = chars[i + 1..].iter().find(|c| !c.is_whitespace());
                ends = depth == 0 && next != Some(&';');
            }
            ';' => ends = depth == 0,
            _ => {}
        }
        i += 1;
        if ends {
            let item: String = chars[start..i].iter().collect();
            found.push(item.trim_matches('\n').to_string());
            start = i;
        }
    }
    let rest: String = chars[start..].iter().collect();
    if !rest.trim().is_empty() {
        found.push(rest.trim_matches('\n').to_string());
    }
    found
}

/// The byte ranges of the two compared arguments of every `assert_eq!` call, trimmed.
pub fn assert_eq_arguments(source: &str) -> Vec<(std::ops::Range<usize>, std::ops::Range<usize>)> {
    let chars: Vec<char> = source.chars().collect();
    // byte offset of every char, and of the end
    let mut at: Vec<usize> = source.char_indices().map(|(i, _)| i).collect();
    at.push(source.len());
    let trimmed = |from: usize, to: usize| {
        let text = &source[at[from]..at[to]];
        let start = at[from] + (text.len() - text.trim_start().len());
        start..start + text.trim().len()
    };
    let mut found = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if let Some(end) = skip_literal_or_comment(&chars, i) {
            i = end;
            continue;
        }
        let name: String = chars[i..chars.len().min(i + 11)].iter().collect();
        if name != "assert_eq!(" {
            i += 1;
            continue;
        }
        let (mut j, mut depth, mut from) = (i + 11, 0i32, i + 11);
        let mut parts = Vec::new();
        while j < chars.len() {
            if let Some(end) = skip_literal_or_comment(&chars, j) {
                j = end;
                continue;
            }
            match chars[j] {
                '(' | '[' | '{' => depth += 1,
                ')' if depth == 0 => {
                    parts.push(trimmed(from, j));
                    break;
                }
                ')' | ']' | '}' => depth -= 1,
                ',' if depth == 0 => {
                    parts.push(trimmed(from, j));
                    from = j + 1;
                }
                _ => {}
            }
            j += 1;
        }
        if parts.len() >= 2 && !parts[0].is_empty() && !parts[1].is_empty() {
            found.push((parts[0].clone(), parts[1].clone()));
        }
        i = j.max(i + 1);
    }
    found
}

/// The byte position of the `)` that closes the `(` at byte `open`.
pub fn closing(source: &str, open: usize) -> Option<usize> {
    let chars: Vec<char> = source[open..].chars().collect();
    let (mut i, mut depth, mut bytes) = (0, 0i32, open);
    while i < chars.len() {
        if let Some(end) = skip_literal_or_comment(&chars, i) {
            bytes += chars[i..end].iter().map(|c| c.len_utf8()).sum::<usize>();
            i = end;
            continue;
        }
        match chars[i] {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(bytes);
                }
            }
            _ => {}
        }
        bytes += chars[i].len_utf8();
        i += 1;
    }
    None
}

/// Code with its string and char literals and comments left out.
pub fn without_strings(source: &str) -> String {
    let chars: Vec<char> = source.chars().collect();
    let (mut out, mut i) = (String::new(), 0);
    while i < chars.len() {
        match skip_literal_or_comment(&chars, i) {
            Some(end) => {
                out.push(' ');
                i = end;
            }
            None => {
                out.push(chars[i]);
                i += 1;
            }
        }
    }
    out
}

/// Code with its `//` comments left out; lines that held nothing else go.
pub fn without_comments(source: &str) -> String {
    let chars: Vec<char> = source.chars().collect();
    let (mut out, mut i) = (String::new(), 0);
    while i < chars.len() {
        match skip_literal_or_comment(&chars, i) {
            Some(end) => {
                if chars[i] != '/' {
                    out.extend(&chars[i..end]);
                } else {
                    while out.ends_with([' ', '\t']) {
                        out.pop();
                    }
                    // a line that was only a comment goes with its line break
                    let alone = out.is_empty() || out.ends_with('\n');
                    if alone && chars.get(end) == Some(&'\n') {
                        i = end + 1;
                        continue;
                    }
                }
                i = end;
            }
            None => {
                out.push(chars[i]);
                i += 1;
            }
        }
    }
    out
}

/// Code without its layout, as [`expectations`] reports assertions: for finding an assertion in a piece of source.
pub fn without_layout(source: &str) -> String {
    squeeze(&source.chars().collect::<Vec<_>>()).replace(",)", ")")
}

/// `new` without the `#[cfg(test)] mod name { ... }` blocks holding tests that `old` did not have. Coders add unit tests
/// however firmly they are told not to; cutting them out costs nothing, another attempt costs a whole reply.
pub fn strip_added_test_modules(old: &str, new: &str) -> Option<String> {
    let had: Vec<String> = test_modules(&old.chars().collect::<Vec<_>>())
        .into_iter()
        .map(|m| m.0)
        .collect();
    let chars: Vec<char> = new.chars().collect();
    let mut kept = String::new();
    let mut from = 0;
    for (name, start, end) in test_modules(&chars) {
        let body: String = chars[start..end].iter().collect();
        if had.contains(&name) || !body.contains("#[test]") {
            continue;
        }
        kept.extend(&chars[from..start]);
        from = end;
    }
    if from == 0 {
        return None;
    }
    kept.extend(&chars[from..]);
    Some(format!("{}\n", kept.trim_end()))
}

/// `(name, start, end)` of every `#[cfg(test)] mod name { ... }`: from the start of the attribute's line to just past the
/// closing brace and its newline.
fn test_modules(c: &[char]) -> Vec<(String, usize, usize)> {
    const ATTRIBUTE: &str = "#[cfg(test)]";
    let mut found = Vec::new();
    let mut i = 0;
    while i < c.len() {
        if let Some(end) = skip_literal_or_comment(c, i) {
            i = end;
            continue;
        }
        if !c[i..]
            .iter()
            .copied()
            .take(ATTRIBUTE.len())
            .eq(ATTRIBUTE.chars())
        {
            i += 1;
            continue;
        }
        let mut j = i + ATTRIBUTE.len();
        // further attributes and comments may sit between this one and the `mod`
        loop {
            while j < c.len() && c[j].is_whitespace() {
                j += 1;
            }
            if j < c.len() && c[j] == '#' {
                while j < c.len() && c[j] != ']' {
                    j = skip_literal_or_comment(c, j).unwrap_or(j + 1);
                }
                j += 1;
            } else if j < c.len() && c[j] == '/' {
                match skip_literal_or_comment(c, j) {
                    Some(end) => j = end,
                    None => break,
                }
            } else {
                break;
            }
        }
        let header: String = c[j.min(c.len())..]
            .iter()
            .take_while(|&&x| x != '{' && x != ';')
            .collect();
        let name = header
            .trim()
            .trim_start_matches("pub ")
            .strip_prefix("mod ")
            .map(|n| n.trim().to_string());
        let mut k = j + header.chars().count();
        let (Some(name), Some('{')) = (name, c.get(k)) else {
            i += ATTRIBUTE.len();
            continue;
        };
        let mut depth = 0;
        while k < c.len() {
            if let Some(end) = skip_literal_or_comment(c, k) {
                k = end;
                continue;
            }
            match c[k] {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
            k += 1;
            if depth == 0 {
                break;
            }
        }
        if depth != 0 {
            break; // unbalanced: leave it for the compiler to report
        }
        let line = c[..i].iter().rposition(|&x| x == '\n').map_or(0, |p| p + 1);
        let start = if c[line..i].iter().all(|x| x.is_whitespace()) {
            line
        } else {
            i
        };
        let end = if c.get(k) == Some(&'\n') { k + 1 } else { k };
        found.push((name, start, end));
        i = end;
    }
    found
}

/// `code` without the `#[test]` functions named in `names`, their attributes included.
pub fn without_tests(code: &str, names: &[String]) -> String {
    let mut kept: Vec<char> = code.chars().collect();
    for name in names {
        let text: String = kept.iter().collect();
        let Some(at) = [format!("fn {name}("), format!("fn {name} (")]
            .iter()
            .find_map(|n| text.find(n.as_str()))
        else {
            continue;
        };
        // the attributes and comments on the lines right above belong to the function
        let mut start = text[..at].rfind('\n').map_or(0, |p| p + 1);
        while start > 0 {
            let line = text[..start - 1].rfind('\n').map_or(0, |p| p + 1);
            let above = text[line..start - 1].trim();
            if !(above.starts_with("#[") || above.starts_with("//")) {
                break;
            }
            start = line;
        }
        let from = text[..start].chars().count();
        let mut k = text[..at].chars().count();
        let (mut depth, mut opened) = (0i32, false);
        while k < kept.len() {
            if let Some(end) = skip_literal_or_comment(&kept, k) {
                k = end;
                continue;
            }
            match kept[k] {
                '{' => {
                    depth += 1;
                    opened = true;
                }
                '}' => depth -= 1,
                _ => {}
            }
            k += 1;
            if opened && depth == 0 {
                break;
            }
        }
        while kept.get(k) == Some(&'\n') {
            k += 1;
        }
        kept.drain(from..k.min(kept.len()));
    }
    format!("{}\n", kept.iter().collect::<String>().trim_end())
}

/// The end (exclusive) of a string, raw string, char literal or comment starting at `i`, if one starts there.
fn skip_literal_or_comment(c: &[char], i: usize) -> Option<usize> {
    let at = |k: usize| c.get(k).copied();
    match c[i] {
        '/' if at(i + 1) == Some('/') => {
            Some((i..c.len()).find(|&k| c[k] == '\n').unwrap_or(c.len()))
        }
        '"' => {
            let mut k = i + 1;
            while k < c.len() && c[k] != '"' {
                k += if c[k] == '\\' { 2 } else { 1 };
            }
            Some((k + 1).min(c.len()))
        }
        'r' if matches!(at(i + 1), Some('"' | '#')) => {
            let hashes = (i + 1..c.len()).take_while(|&k| c[k] == '#').count();
            if at(i + 1 + hashes) != Some('"') {
                return None;
            }
            let mut k = i + 2 + hashes;
            while k < c.len() {
                if c[k] == '"' && (k + 1..=k + hashes).all(|h| at(h) == Some('#')) {
                    return Some(k + 1 + hashes);
                }
                k += 1;
            }
            Some(c.len())
        }
        // a char literal, not a lifetime
        '\'' if at(i + 1) == Some('\\') => (i + 3..c.len()).find(|&k| c[k] == '\'').map(|k| k + 1),
        '\'' if at(i + 2) == Some('\'') => Some(i + 3),
        _ => None,
    }
}

/// The expectations an edit took away and the ones it put in their place. Adding new ones alone returns nothing taken.
pub fn changed_expectations(old: &str, new: &str) -> (Vec<String>, Vec<String>) {
    let minus = |a: &[String], b: &[String]| {
        let mut left = b.to_vec();
        a.iter()
            .filter(|x| match left.iter().position(|y| y == *x) {
                Some(i) => {
                    left.remove(i);
                    false
                }
                None => true,
            })
            .cloned()
            .collect::<Vec<_>>()
    };
    let (a, b) = (expectations(old), expectations(new));
    (minus(&a, &b), minus(&b, &a))
}

/// A coder that owns the tests may fix a wrong expectation, but not make a test easier to pass: fewer tests, fewer
/// assertions or an `#[ignore]` are refused. (Weaker assertions that keep the count, `assert!(true)` for example, are
/// caught later by the final check that every requirement is backed by a real assertion.)
pub fn check_test_edit(old: &str, new: &str) -> Vec<String> {
    let ((t0, a0), (t1, a1)) = (test_shape(old), test_shape(new));
    let mut problems = Vec::new();
    if t1 < t0 {
        problems.push(format!(
            "{} test(s) were deleted; fix a wrong test, do not remove it",
            t0 - t1
        ));
    }
    if a1 < a0 {
        problems.push(format!("{} assertion(s) were removed from the tests; correct an expectation instead of dropping it", a0 - a1));
    }
    if new.matches("#[ignore").count() > old.matches("#[ignore").count() {
        problems.push("a test was marked #[ignore]; make it pass instead".to_string());
    }
    if new
        .lines()
        .any(|l| l.trim() == "assert!(true);" || l.trim() == "assert!(true)")
        && !old.contains("assert!(true)")
    {
        problems.push("`assert!(true)` tests nothing".to_string());
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_split_into_their_items() {
        let code = "use a::{b, c};\n\n// doubles\n#[inline]\npub fn d(x: [u8; 2]) -> u8 {\n    let s = \"}\";\n    x[0]\n}\nconst N: u8 = 1;\nimpl S {\n    fn f() {}\n}\n// tail";
        let found = items(code);
        assert_eq!(found.len(), 5, "{found:#?}");
        assert_eq!(found[0], "use a::{b, c};");
        assert!(found[1].starts_with("// doubles") && found[1].ends_with("x[0]\n}"));
        assert_eq!(found[3], "impl S {\n    fn f() {}\n}");
        assert_eq!(
            without_layout("assert_eq!( f(1, ),\n \"a b\" )"),
            "assert_eq!(f(1),\"a b\")"
        );
    }

    #[test]
    fn named_tests_are_removed_with_their_attributes() {
        let code = "use demo::f;\n\n#[test]\nfn keeps() {\n    assert_eq!(f(), 1);\n}\n\n// wrong\n#[test]\n#[should_panic]\nfn drops() {\n    assert_eq!(\"}\", f());\n}\n\n#[test]\nfn also_keeps() {}\n";
        assert_eq!(
            without_tests(code, &["drops".to_string(), "absent".to_string()]),
            "use demo::f;\n\n#[test]\nfn keeps() {\n    assert_eq!(f(), 1);\n}\n\n#[test]\nfn also_keeps() {}\n"
        );
    }

    #[test]
    fn test_modules_a_coder_added_are_cut_out_and_older_ones_stay() {
        let old = "pub fn f() {}\n\n#[cfg(test)]\nmod old {\n    #[test]\n    fn kept() {}\n}\n";
        let new = "pub fn f() -> &'static str {\n    \"#[cfg(test)] mod no {\"\n}\n\n#[cfg(test)]\nmod old {\n    #[test]\n    fn kept() {}\n}\n\n#[cfg(test)]\n#[allow(unused)]\nmod tests {\n    use super::*;\n\n    #[test]\n    fn t() {\n        assert_eq!(f(), \"}\");\n        let _ = '}';\n    }\n}\n";
        assert_eq!(
            strip_added_test_modules(old, new).unwrap(),
            "pub fn f() -> &'static str {\n    \"#[cfg(test)] mod no {\"\n}\n\n#[cfg(test)]\nmod old {\n    #[test]\n    fn kept() {}\n}\n"
        );
        // nothing to cut: no module, a module file, a helper module without tests, an unclosed one
        for same in [
            "pub fn f() {}\n",
            "#[cfg(test)]\nmod tests;\n",
            "#[cfg(test)]\nmod helpers {\n    pub fn h() {}\n}\n",
            "#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {}\n",
        ] {
            assert_eq!(strip_added_test_modules("", same), None, "{same}");
        }
    }

    #[test]
    fn flags_placeholders_ignored_and_removed_tests() {
        let diff = "--- src/a.rs\n+fn a() { todo!() }\n+    // ... rest of the function unchanged\n+#[ignore]\n-#[test]\n-fn old() {}\n";
        let problems = check_diff(diff, false);
        assert!(problems.iter().any(|p| p.contains("todo!")));
        assert!(problems.iter().any(|p| p.contains("placeholder comment")));
        assert!(problems.iter().any(|p| p.contains("ignore")));
        assert!(problems.iter().any(|p| p.contains("removed")));
    }

    #[test]
    fn files_under_tests_are_not_the_workers_work() {
        let plain =
            "--- tests/s01_a.rs (new file)\n+#[test]\n+fn t() {}\n--- src/lib.rs\n+pub fn f() {}\n";
        assert!(check_diff(plain, true).is_empty());
        let git = "diff --git a/tests/s01_a.rs b/tests/s01_a.rs\nnew file mode 100644\n--- /dev/null\n+++ b/tests/s01_a.rs\n+#[test]\n+fn t() {}\ndiff --git a/src/lib.rs b/src/lib.rs\n--- a/src/lib.rs\n+++ b/src/lib.rs\n+#[test]\n+fn mine() {}\n";
        let problems = check_diff(git, true);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].starts_with("1 new #[test]"));
    }

    #[test]
    fn new_tests_are_refused_only_when_tests_are_provided() {
        let diff = "--- src/a.rs\n+#[test]\n+fn mine() {}\n";
        assert!(check_diff(diff, false).is_empty());
        assert!(
            check_diff(diff, true)
                .iter()
                .any(|p| p.contains("do not write tests"))
        );
    }

    #[test]
    fn rewriting_an_existing_test_is_not_adding_or_removing_one() {
        // a seed project's own unit test is renamed while the file is rewritten
        let diff = "--- src/lib.rs\n-#[test]\n-fn areas() {}\n+#[test]\n+fn areas_work() {}\n";
        assert!(check_diff(diff, true).is_empty());
        assert!(check_diff(diff, false).is_empty());
    }

    #[test]
    fn changed_expected_values_are_seen_whatever_their_layout() {
        let old = "fn a() {\n    let expected = \"a\\n)\";\n    assert_eq!(f(\"(\"), 9);\n    assert!(g(')'), \"no ) here\");\n}\n";
        // reformatting, comments and added assertions are not changes
        let same = "fn a() {\n    // assert_eq!(1, 2);\n    let expected = \"a\\n)\";\n    assert_eq!(\n        f(\"(\"),\n        9,\n    );\n    assert!(g(')'), \"no ) here\");\n    assert!(h());\n}\n";
        assert!(
            changed_expectations(old, same).0.is_empty(),
            "{:?}",
            changed_expectations(old, same)
        );
        let (gone, added) = changed_expectations(old, &old.replace("9);", "8);"));
        assert_eq!((gone.len(), added.len()), (1, 1), "{gone:?} {added:?}");
        assert!(gone[0].ends_with("9)") && added[0].ends_with("8)"));
        // the spaces inside an expected string are part of what is expected
        let padded = "fn a() { assert_eq!(out, \"1 2\\n\"); }";
        let (gone, added) = changed_expectations(padded, &padded.replace("1 2", "      1       2"));
        assert_eq!((gone.len(), added.len()), (1, 1), "{gone:?} {added:?}");
        assert!(added[0].contains("      1       2"), "{added:?}");
        // an expected value kept in a variable counts too
        assert_eq!(
            changed_expectations(old, &old.replace("a\\n)", "b"))
                .0
                .len(),
            1
        );
    }

    #[test]
    fn fixing_a_test_is_allowed_weakening_it_is_not() {
        let old = "#[test]\nfn a() {\n    assert_eq!(f(4), 9);\n    assert!(g());\n}\n#[test]\nfn b() {\n    assert_eq!(f(0), 0);\n}\n";
        // correcting an expected value keeps the shape
        assert!(check_test_edit(old, &old.replace("9)", "8)")).is_empty());
        // dropping an assertion, a whole test, ignoring, or asserting nothing is refused
        assert!(
            check_test_edit(old, &old.replace("    assert!(g());\n", ""))
                .iter()
                .any(|p| p.contains("assertion"))
        );
        assert!(
            check_test_edit(
                old,
                "#[test]\nfn a() {\n    assert_eq!(f(4), 8);\n    assert!(g());\n}\n"
            )
            .iter()
            .any(|p| p.contains("deleted"))
        );
        assert!(
            check_test_edit(old, &format!("#[ignore]\n{old}"))
                .iter()
                .any(|p| p.contains("ignore"))
        );
        assert!(
            check_test_edit(old, &old.replace("assert!(g());", "assert!(true);"))
                .iter()
                .any(|p| p.contains("tests nothing"))
        );
        // adding tests and assertions is fine
        assert!(
            check_test_edit(
                old,
                &format!("{old}#[test]\nfn c() {{\n    assert_eq!(f(1), 1);\n}}\n")
            )
            .is_empty()
        );
    }

    #[test]
    fn clean_diffs_pass_and_rewritten_tests_are_not_removals() {
        let diff =
            "--- src/a.rs\n-#[test]\n-fn old() {}\n+#[test]\n+fn new() {}\n+fn f() -> u32 { 1 }\n";
        assert!(check_diff(diff, false).is_empty());
        let git = "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-let a = 1;\n+let a = 2;\n";
        assert!(check_diff(git, true).is_empty());
    }
}
