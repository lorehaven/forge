//! Just enough DDL to read the migration catalog.
//!
//! Which tables and columns it declares, and which statements only add something. Anything else is kept as
//! [`Op::Other`]: not understood, never guessed at.

/// `schema.table`, lower case as Postgres folds it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Table {
    pub schema: String,
    pub name: String,
}

impl std::fmt::Display for Table {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}", self.schema, self.name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    CreateTable {
        table: Table,
        columns: Vec<String>,
    },
    AddColumn {
        table: Table,
        column: String,
        /// Rows that exist can do without a value: no `NOT NULL` and no `PRIMARY KEY`.
        nullable: bool,
    },
    DropColumn {
        table: Table,
        column: String,
    },
    RenameColumn {
        table: Table,
        from: String,
        to: String,
    },
    DropTable {
        table: Table,
    },
    RenameTable {
        table: Table,
        to: String,
    },
    CreateIndex {
        table: Table,
        name: String,
    },
    Other(String),
}

/// The statements of a script, without comments. Semicolons in strings and dollar-quoted bodies do not split.
#[must_use]
pub fn statements(sql: &str) -> Vec<String> {
    let chars: Vec<char> = sql.chars().collect();
    let mut out = Vec::new();
    let mut current = String::new();
    let mut i = 0;
    let at = |i: usize| chars.get(i).copied();
    while let Some(c) = at(i) {
        match c {
            '-' if at(i + 1) == Some('-') => {
                while at(i).is_some_and(|c| c != '\n') {
                    i += 1;
                }
                continue;
            }
            '/' if at(i + 1) == Some('*') => {
                i += 2;
                while at(i).is_some() && !(at(i) == Some('*') && at(i + 1) == Some('/')) {
                    i += 1;
                }
                i += 2;
                current.push(' ');
                continue;
            }
            '\'' | '"' => {
                current.push(c);
                i += 1;
                while let Some(next) = at(i) {
                    current.push(next);
                    i += 1;
                    if next == c {
                        break;
                    }
                }
                continue;
            }
            '$' => {
                // `$$` or `$tag$`; `$1` is a parameter.
                let mut end = i + 1;
                while at(end).is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
                    end += 1;
                }
                if at(end) == Some('$') && !at(i + 1).is_some_and(|c| c.is_ascii_digit()) {
                    let tag: Vec<char> = chars[i..=end].to_vec();
                    let close = (end + 1..chars.len())
                        .find(|&j| chars[j..].starts_with(&tag))
                        .map_or(chars.len(), |j| j + tag.len());
                    current.extend(&chars[i..close]);
                    i = close;
                    continue;
                }
                current.push(c);
            }
            ';' => {
                out.push(std::mem::take(&mut current));
            }
            _ => current.push(c),
        }
        i += 1;
    }
    out.push(current);
    out.into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Words (identifiers may carry a `.`), and `(`, `)`, `,` on their own; a string is one word.
fn words(statement: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut quote = None;
    for c in statement.chars() {
        if let Some(open) = quote {
            word.push(c);
            if c == open {
                quote = None;
            }
            continue;
        }
        match c {
            '\'' | '"' => {
                quote = Some(c);
                word.push(c);
            }
            '(' | ')' | ',' => {
                if !word.is_empty() {
                    out.push(std::mem::take(&mut word));
                }
                out.push(c.to_string());
            }
            c if c.is_whitespace() => {
                if !word.is_empty() {
                    out.push(std::mem::take(&mut word));
                }
            }
            c => word.push(c),
        }
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

/// An unquoted name that can go back into SQL as it is.
fn ident(word: &str) -> Option<String> {
    let ok = word
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    ok.then(|| word.to_ascii_lowercase())
}

fn table(word: &str) -> Option<Table> {
    let (schema, name) = word.split_once('.').unwrap_or(("public", word));
    Some(Table {
        schema: ident(schema)?,
        name: ident(name)?,
    })
}

/// A cursor over one statement's words; keywords match whatever their case.
struct Words<'a> {
    words: &'a [String],
    at: usize,
}

impl<'a> Words<'a> {
    fn eat(&mut self, keywords: &[&str]) -> bool {
        let found = keywords.iter().enumerate().all(|(i, k)| {
            self.words
                .get(self.at + i)
                .is_some_and(|w| w.eq_ignore_ascii_case(k))
        });
        if found {
            self.at += keywords.len();
        }
        found
    }

    fn next(&mut self) -> Option<&'a str> {
        let word = self.words.get(self.at)?;
        self.at += 1;
        Some(word)
    }

    /// Up to the next comma outside parentheses, which is consumed too.
    fn clause(&mut self) -> &'a [String] {
        let start = self.at;
        let mut depth = 0_u32;
        while let Some(word) = self.words.get(self.at) {
            match word.as_str() {
                "(" => depth += 1,
                ")" if depth == 0 => break,
                ")" => depth -= 1,
                "," if depth == 0 => {
                    let clause = &self.words[start..self.at];
                    self.at += 1;
                    return clause;
                }
                _ => {}
            }
            self.at += 1;
        }
        &self.words[start..self.at]
    }
}

fn nullable(definition: &[String]) -> bool {
    let has = |a: &str, b: &str| {
        definition
            .windows(2)
            .any(|w| w[0].eq_ignore_ascii_case(a) && w[1].eq_ignore_ascii_case(b))
    };
    !has("not", "null") && !has("primary", "key")
}

const TABLE_CONSTRAINTS: [&str; 6] = [
    "constraint",
    "primary",
    "unique",
    "foreign",
    "check",
    "exclude",
];

fn create_table(words: &mut Words<'_>) -> Option<Vec<Op>> {
    words.eat(&["if", "not", "exists"]);
    let table = table(words.next()?)?;
    if !words.eat(&["("]) {
        return None;
    }
    let mut columns = Vec::new();
    loop {
        let element = words.clause();
        let first = element.first()?;
        if first.eq_ignore_ascii_case("like") {
            return None;
        }
        if !TABLE_CONSTRAINTS
            .iter()
            .any(|k| first.eq_ignore_ascii_case(k))
        {
            columns.push(ident(first)?);
        }
        if words.eat(&[")"]) {
            break;
        }
    }
    // `INHERITS`, `PARTITION BY` and the like change what the table is.
    (words.at == words.words.len()).then(|| vec![Op::CreateTable { table, columns }])
}

fn alter_table(words: &mut Words<'_>) -> Option<Vec<Op>> {
    words.eat(&["if", "exists"]);
    words.eat(&["only"]);
    let table = table(words.next()?)?;
    let mut ops = Vec::new();
    while words.at < words.words.len() {
        let clause = words.clause();
        let mut action = Words {
            words: clause,
            at: 0,
        };
        let table = table.clone();
        if action.eat(&["add"]) {
            let explicit = action.eat(&["column"]);
            action.eat(&["if", "not", "exists"]);
            let first = action.next()?;
            if !explicit
                && TABLE_CONSTRAINTS
                    .iter()
                    .any(|k| first.eq_ignore_ascii_case(k))
            {
                return None;
            }
            ops.push(Op::AddColumn {
                table,
                column: ident(first)?,
                nullable: nullable(&clause[action.at..]),
            });
        } else if action.eat(&["drop"]) {
            if action.eat(&["constraint"]) {
                return None;
            }
            action.eat(&["column"]);
            action.eat(&["if", "exists"]);
            ops.push(Op::DropColumn {
                table,
                column: ident(action.next()?)?,
            });
        } else if action.eat(&["rename", "to"]) {
            ops.push(Op::RenameTable {
                table,
                to: ident(action.next()?)?,
            });
        } else if action.eat(&["rename"]) {
            action.eat(&["column"]);
            let from = ident(action.next()?)?;
            if !action.eat(&["to"]) {
                return None;
            }
            ops.push(Op::RenameColumn {
                table,
                from,
                to: ident(action.next()?)?,
            });
        } else {
            return None;
        }
    }
    Some(ops)
}

fn create_index(words: &mut Words<'_>) -> Option<Vec<Op>> {
    words.eat(&["concurrently"]);
    words.eat(&["if", "not", "exists"]);
    let name = ident(words.next()?)?;
    if !words.eat(&["on"]) {
        return None;
    }
    words.eat(&["only"]);
    Some(vec![Op::CreateIndex {
        table: table(words.next()?)?,
        name,
    }])
}

/// What one statement does.
#[must_use]
pub fn parse(statement: &str) -> Vec<Op> {
    let all = words(statement);
    let mut words = Words { words: &all, at: 0 };
    let ops = if words.eat(&["create", "table"]) || words.eat(&["create", "unlogged", "table"]) {
        create_table(&mut words)
    } else if words.eat(&["alter", "table"]) {
        alter_table(&mut words)
    } else if words.eat(&["create", "index"]) || words.eat(&["create", "unique", "index"]) {
        create_index(&mut words)
    } else if words.eat(&["drop", "table"]) {
        words.eat(&["if", "exists"]);
        let mut ops = Vec::new();
        while let Some(table) = words.clause().first().and_then(|w| table(w)) {
            ops.push(Op::DropTable { table });
        }
        (!ops.is_empty()).then_some(ops)
    } else {
        None
    };
    ops.unwrap_or_else(|| vec![Op::Other(statement.to_string())])
}

/// What a migration's scripts do, in order.
#[must_use]
pub fn ops(scripts: &[String]) -> Vec<Op> {
    scripts
        .iter()
        .flat_map(|script| statements(script))
        .flat_map(|statement| parse(&statement))
        .collect()
}
