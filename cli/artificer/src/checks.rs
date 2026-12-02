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

/// Problems with a diff (unified or the plain-directory format): placeholders, ignored or removed tests.
///
/// With
/// `tests_are_provided`, new tests are a problem too: the acceptance tests already specify the behaviour, and tests the
/// worker writes for itself tend to encode its own mistakes.
#[must_use]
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
#[must_use]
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

/// Every assertion of a source, each whole and on one line: from the start of the line that names an `assert...` to
/// the end of the line on which its brackets close, or to the next one on that line.
///
/// Comments go and string literals stay as written, a line break in
/// one shown as `\n`.
#[must_use]
pub fn assertions(source: &str) -> Vec<String> {
    let c: Vec<char> = source.chars().collect();
    let word = |ch: char| ch.is_alphanumeric() || ch == '_';
    let mut found = Vec::new();
    let (mut i, mut line_start) = (0, 0);
    while i < c.len() {
        if let Some(end) = skip_literal_or_comment(&c, i) {
            if let Some(last) = (i..end).rev().find(|&k| c[k] == '\n') {
                line_start = last + 1;
            }
            i = end;
            continue;
        }
        if c[i] == '\n' {
            line_start = i + 1;
        }
        if !word(c[i]) {
            i += 1;
            continue;
        }
        let mut after = i;
        while after < c.len() && word(c[after]) {
            after += 1;
        }
        if !c[i..after].iter().collect::<String>().contains("assert") {
            i = after;
            continue;
        }
        // the brackets of the call, if one follows the name
        let mut j = after;
        while j < c.len() && (c[j] == '!' || c[j].is_whitespace()) {
            j += 1;
        }
        let mut depth = 0i32;
        if j < c.len() && matches!(c[j], '(' | '[' | '{') {
            while j < c.len() {
                if let Some(end) = skip_literal_or_comment(&c, j) {
                    j = end;
                    continue;
                }
                match c[j] {
                    '(' | '[' | '{' => depth += 1,
                    ')' | ']' | '}' => depth -= 1,
                    _ => {}
                }
                j += 1;
                if depth == 0 {
                    break;
                }
            }
        } else {
            j = after;
        }
        // and the rest of the line they close on, up to another assertion, which is read for itself
        while j < c.len() && c[j] != '\n' {
            if let Some(end) = skip_literal_or_comment(&c, j) {
                j = end;
                continue;
            }
            if !word(c[j]) {
                j += 1;
                continue;
            }
            let mut next = j;
            while next < c.len() && word(c[next]) {
                next += 1;
            }
            if c[j..next].iter().collect::<String>().contains("assert") {
                break;
            }
            j = next;
        }
        found.push(on_one_line(&c[line_start..j]));
        (i, line_start) = (j, j);
    }
    found
}

/// A piece of code on one line: comments left out, whitespace outside literals run together (and dropped inside round
/// and square brackets, with the comma a formatter leaves before a closing one).
fn on_one_line(c: &[char]) -> String {
    let mut out = String::new();
    let (mut i, mut gap) = (0, false);
    while i < c.len() {
        let literal = skip_literal_or_comment(c, i);
        if literal.is_some() && c[i] == '/' || c[i].is_whitespace() {
            gap = true;
            i = literal.unwrap_or(i + 1);
            continue;
        }
        if gap {
            if matches!(c[i], ')' | ']') {
                if out.ends_with(',') {
                    out.pop();
                }
            } else if !out.is_empty() && !out.ends_with(['(', '[']) && c[i] != '.' {
                out.push(' ');
            }
            gap = false;
        }
        if let Some(end) = literal {
            for &ch in &c[i..end] {
                match ch {
                    '\n' => out.push_str("\\n"),
                    '\r' => out.push_str("\\r"),
                    _ => out.push(ch),
                }
            }
            i = end;
        } else {
            out.push(c[i]);
            i += 1;
        }
    }
    out
}

/// Code without its layout: whitespace and comments go, string and char literals stay exactly as written (the spaces in
/// an expected output are the point of it).
fn squeeze(c: &[char]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        if let Some(end) = skip_literal_or_comment(c, i) {
            if c[i] != '/' {
                out.extend(&c[i..end]);
            }
            i = end;
        } else {
            if !c[i].is_whitespace() {
                out.push(c[i]);
            }
            i += 1;
        }
    }
    out
}

/// The top-level items of a Rust source (a `use`, a function, an `impl` block ...), each with the comments and
/// attributes above it.
#[must_use]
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

/// The public declarations of a Rust source, one line each.
///
/// Signatures with their `where` clauses, types with their derives, fields and variants, and `impl` and `trait` blocks
/// with the signatures of their functions. No bodies.
#[must_use]
pub fn declarations(source: &str) -> Vec<String> {
    let mut found = Vec::new();
    for item in items(source) {
        declare(&item, false, &mut found);
    }
    found
}

/// Add what `item` declares to `found`. A function of a trait is public without saying so.
fn declare(item: &str, in_trait: bool, found: &mut Vec<String>) {
    let mut code = without_comments(item);
    let mut derives = String::new();
    loop {
        code = code.trim_start().to_string();
        if !code.starts_with("#[") && !code.starts_with("#![") {
            break;
        }
        let Some(end) = attribute_end(&code) else {
            return;
        };
        let attribute = one_line(&code[..end]);
        if attribute == "#[cfg(test)]" {
            return;
        }
        if attribute.starts_with("#[derive(") {
            derives.push_str(&attribute);
            derives.push(' ');
        }
        code = code[end..].to_string();
    }
    let brace = body_start(&code);
    let head = one_line(&code[..brace.unwrap_or(code.len())]);
    let head = head.trim_end_matches(';').trim_end();
    let body = brace.map(|at| {
        let inside = &code[at + 1..];
        &inside[..inside.rfind('}').unwrap_or(inside.len())]
    });
    let public = head.strip_prefix("pub ");
    // what it is, without the words that may stand before a function's `fn`
    let mut kind = public.unwrap_or(head);
    for word in ["const ", "async ", "unsafe "] {
        if let Some(rest) = kind.strip_prefix(word)
            && ["fn ", "async ", "unsafe ", "impl"]
                .iter()
                .any(|next| rest.starts_with(next))
        {
            kind = rest;
        }
    }
    let is = |word: &str| kind.starts_with(word);
    let inner = |in_trait: bool, found: &mut Vec<String>| {
        for item in body.map(items).unwrap_or_default() {
            declare(&item, in_trait, found);
        }
    };
    if is("impl") {
        found.push(head.to_string());
        inner(false, found);
    } else if is("fn ") {
        if public.is_some() || in_trait || kind.starts_with("fn main") {
            found.push(head.to_string());
        }
    } else if is("mod ") {
        found.push(head.to_string());
        inner(false, found);
    } else if public.is_none() {
    } else if is("struct ") || is("enum ") || is("union ") {
        let whole = one_line(&code);
        found.push(format!("{derives}{}", whole.trim_end_matches(';')));
    } else if is("trait ") {
        found.push(head.to_string());
        inner(true, found);
    } else if ["type ", "const ", "static ", "use "].iter().any(|w| is(w)) {
        let whole = one_line(&code);
        let whole = whole.trim_end_matches(';');
        // a long table of values is not part of what a caller needs
        let shown = match whole.split_once(" = ") {
            Some((name, _)) if whole.len() > 120 => name,
            _ => whole,
        };
        found.push(shown.to_string());
    }
}

/// The byte position after the `]` that closes the attribute `code` starts with.
fn attribute_end(code: &str) -> Option<usize> {
    let c: Vec<char> = code.chars().collect();
    let (mut i, mut depth, mut bytes) = (0, 0i32, 0);
    while i < c.len() {
        let next = skip_literal_or_comment(&c, i).unwrap_or(i + 1);
        bytes += c[i..next].iter().map(|c| c.len_utf8()).sum::<usize>();
        match c[i] {
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(bytes);
                }
            }
            _ => {}
        }
        i = next;
    }
    None
}

/// The byte position of the `{` that opens the item's body: the first one outside parentheses and brackets.
fn body_start(code: &str) -> Option<usize> {
    let c: Vec<char> = code.chars().collect();
    let (mut i, mut depth, mut bytes) = (0, 0i32, 0);
    while i < c.len() {
        if depth == 0 && c[i] == '{' {
            return Some(bytes);
        }
        let next = skip_literal_or_comment(&c, i).unwrap_or(i + 1);
        match c[i] {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            _ => {}
        }
        bytes += c[i..next].iter().map(|c| c.len_utf8()).sum::<usize>();
        i = next;
    }
    None
}

fn one_line(code: &str) -> String {
    code.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The byte ranges of the two compared arguments of every `assert_eq!` call, trimmed.
#[must_use]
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
#[must_use]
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
#[must_use]
pub fn without_strings(source: &str) -> String {
    let chars: Vec<char> = source.chars().collect();
    let (mut out, mut i) = (String::new(), 0);
    while i < chars.len() {
        if let Some(end) = skip_literal_or_comment(&chars, i) {
            out.push(' ');
            i = end;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// Code with its `//` comments left out; lines that held nothing else go.
#[must_use]
pub fn without_comments(source: &str) -> String {
    let chars: Vec<char> = source.chars().collect();
    let (mut out, mut i) = (String::new(), 0);
    while i < chars.len() {
        if let Some(end) = skip_literal_or_comment(&chars, i) {
            if chars[i] == '/' {
                while out.ends_with([' ', '\t']) {
                    out.pop();
                }
                // a line that was only a comment goes with its line break
                let alone = out.is_empty() || out.ends_with('\n');
                if alone && chars.get(end) == Some(&'\n') {
                    i = end + 1;
                    continue;
                }
            } else {
                out.extend(&chars[i..end]);
            }
            i = end;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// Code without its layout, as [`expectations`] reports assertions: for finding an assertion in a piece of source.
#[must_use]
pub fn without_layout(source: &str) -> String {
    squeeze(&source.chars().collect::<Vec<_>>()).replace(",)", ")")
}

/// `new` without the test modules that `old` did not have.
///
/// These are the `#[cfg(test)] mod name { ... }` blocks. Coders add unit tests however firmly they are told not to;
/// cutting them out costs nothing, another attempt costs a whole reply.
#[must_use]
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
#[must_use]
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

/// An expectation (without its layout) with the borrows taken out. A `&` after a name, a literal or a closing bracket is
/// an operator and stays, and so does everything inside literals. `&mut` is left alone.
fn without_borrows(expectation: &str) -> String {
    let c: Vec<char> = expectation.chars().collect();
    let mut out = String::new();
    // whether what was last kept ends a value, so that a `&` after it combines two
    let mut after_value = false;
    let mut i = 0;
    while i < c.len() {
        if let Some(end) = skip_literal_or_comment(&c, i) {
            out.extend(&c[i..end]);
            after_value = true;
            i = end;
            continue;
        }
        if after_value && c[i..].starts_with(&['&', '&']) {
            out.push_str("&&");
            after_value = false;
            i += 2;
            continue;
        }
        let exclusive = c[i + 1..].starts_with(&['m', 'u', 't']);
        if c[i] != '&' || after_value || exclusive {
            out.push(c[i]);
            after_value = c[i].is_alphanumeric() || matches!(c[i], '_' | ')' | ']' | '}' | '?');
        }
        i += 1;
    }
    out
}

/// The expectations an edit took away and the ones it put in their place.
///
/// Adding new ones alone returns nothing taken,
/// and neither does adding or dropping borrows to make a test compile: `get("a")` and `get(&"a")` expect the same.
#[must_use]
pub fn changed_expectations(old: &str, new: &str) -> (Vec<String>, Vec<String>) {
    let minus = |a: &[String], b: &[String]| {
        let mut left: Vec<String> = b.iter().map(|y| without_borrows(y)).collect();
        a.iter()
            .filter(|x| {
                left.iter()
                    .position(|y| *y == without_borrows(x))
                    .is_none_or(|i| {
                        left.remove(i);
                        false
                    })
            })
            .cloned()
            .collect::<Vec<_>>()
    };
    let (a, b) = (expectations(old), expectations(new));
    (minus(&a, &b), minus(&b, &a))
}

/// A coder that owns the tests may fix a wrong expectation, but not make a test easier to pass: fewer tests, fewer
/// assertions or an `#[ignore]` are refused.
///
/// (Weaker assertions that keep the count, `assert!(true)` for example, are
/// caught later by the final check that every requirement is backed by a real assertion.)
#[must_use]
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
