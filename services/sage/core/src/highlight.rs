//! Syntax highlighting of the code blocks of an answer.
//!
//! A small tokenizer, not a parser: it knows each language's keywords, comments and strings, and picks out numbers, function
//! calls and type names. It never fails: text it does not understand is plain, and every character of the code ends up in
//! exactly one token, in order, so the tokens joined are the code. Nothing here produces markup.

/// What a run of code is, for colouring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Plain,
    Keyword,
    String,
    Comment,
    Number,
    /// A name followed by `(`.
    Function,
    /// A name starting with a capital letter.
    Type,
}

impl Kind {
    /// The class the token is drawn with (none for plain text).
    #[must_use]
    pub const fn class(self) -> Option<&'static str> {
        match self {
            Self::Plain => None,
            Self::Keyword => Some("sg-tk-kw"),
            Self::String => Some("sg-tk-str"),
            Self::Comment => Some("sg-tk-com"),
            Self::Number => Some("sg-tk-num"),
            Self::Function => Some("sg-tk-fn"),
            Self::Type => Some("sg-tk-ty"),
        }
    }
}

/// A run of code of one kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: Kind,
    pub text: String,
}

/// What is known of a language.
struct Spec {
    keywords: &'static [&'static str],
    line_comments: &'static [&'static str],
    block_comment: Option<(&'static str, &'static str)>,
    /// The quotes that open a string ending at the same quote (or the end of the line).
    quotes: &'static [char],
    /// Quotes whose strings run over lines (a template literal).
    multiline: &'static [char],
    triple_quotes: bool,
    /// Keywords match whatever their case (SQL).
    fold_case: bool,
    /// Capitalized names are types.
    types: bool,
}

const C_LIKE: Spec = Spec {
    keywords: &[
        "if",
        "else",
        "for",
        "while",
        "do",
        "switch",
        "case",
        "default",
        "break",
        "continue",
        "return",
        "goto",
        "struct",
        "union",
        "enum",
        "typedef",
        "static",
        "const",
        "extern",
        "volatile",
        "sizeof",
        "void",
        "int",
        "long",
        "short",
        "char",
        "float",
        "double",
        "unsigned",
        "signed",
        "bool",
        "true",
        "false",
        "null",
        "nullptr",
        "class",
        "public",
        "private",
        "protected",
        "new",
        "delete",
        "this",
        "namespace",
        "using",
        "template",
        "typename",
        "virtual",
        "override",
        "final",
        "try",
        "catch",
        "throw",
        "import",
        "package",
        "interface",
        "extends",
        "implements",
        "abstract",
        "synchronized",
        "throws",
        "instanceof",
        "var",
        "val",
        "fun",
        "let",
        "func",
        "go",
        "defer",
        "chan",
        "range",
        "map",
        "select",
        "fallthrough",
        "type",
        "nil",
        "in",
        "is",
        "as",
        "when",
        "object",
        "data",
        "sealed",
        "inline",
        "operator",
        "lateinit",
        "suspend",
        "async",
        "await",
    ],
    line_comments: &["//"],
    block_comment: Some(("/*", "*/")),
    quotes: &['"', '\''],
    multiline: &[],
    triple_quotes: false,
    fold_case: false,
    types: true,
};

const RUST: Spec = Spec {
    keywords: &[
        "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum",
        "extern", "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move",
        "mut", "pub", "ref", "return", "self", "Self", "static", "struct", "super", "trait",
        "true", "type", "unsafe", "use", "where", "while",
    ],
    line_comments: &["//"],
    block_comment: Some(("/*", "*/")),
    quotes: &['"'],
    multiline: &[],
    triple_quotes: false,
    fold_case: false,
    types: true,
};

const PYTHON: Spec = Spec {
    keywords: &[
        "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del",
        "elif", "else", "except", "False", "finally", "for", "from", "global", "if", "import",
        "in", "is", "lambda", "None", "nonlocal", "not", "or", "pass", "raise", "return", "True",
        "try", "while", "with", "yield", "self", "match", "case",
    ],
    line_comments: &["#"],
    block_comment: None,
    quotes: &['"', '\''],
    multiline: &[],
    triple_quotes: true,
    fold_case: false,
    types: true,
};

const JAVASCRIPT: Spec = Spec {
    keywords: &[
        "async",
        "await",
        "break",
        "case",
        "catch",
        "class",
        "const",
        "continue",
        "debugger",
        "default",
        "delete",
        "do",
        "else",
        "export",
        "extends",
        "false",
        "finally",
        "for",
        "from",
        "function",
        "if",
        "import",
        "in",
        "instanceof",
        "let",
        "new",
        "null",
        "of",
        "return",
        "static",
        "super",
        "switch",
        "this",
        "throw",
        "true",
        "try",
        "typeof",
        "undefined",
        "var",
        "void",
        "while",
        "with",
        "yield",
        "interface",
        "type",
        "enum",
        "implements",
        "readonly",
        "public",
        "private",
        "protected",
        "abstract",
        "as",
        "declare",
        "namespace",
        "keyof",
    ],
    line_comments: &["//"],
    block_comment: Some(("/*", "*/")),
    quotes: &['"', '\''],
    multiline: &['`'],
    triple_quotes: false,
    fold_case: false,
    types: true,
};

const SHELL: Spec = Spec {
    keywords: &[
        "if", "then", "else", "elif", "fi", "for", "while", "until", "do", "done", "case", "esac",
        "in", "function", "return", "exit", "export", "local", "readonly", "set", "unset",
        "source", "alias", "end", "switch", "begin", "and", "or", "not", "echo", "cd", "sudo",
        "true", "false",
    ],
    line_comments: &["#"],
    block_comment: None,
    quotes: &['"', '\''],
    multiline: &[],
    triple_quotes: false,
    fold_case: false,
    types: false,
};

const SQL: Spec = Spec {
    keywords: &[
        "select",
        "from",
        "where",
        "insert",
        "into",
        "values",
        "update",
        "set",
        "delete",
        "create",
        "table",
        "drop",
        "alter",
        "add",
        "column",
        "index",
        "join",
        "left",
        "right",
        "inner",
        "outer",
        "full",
        "on",
        "as",
        "and",
        "or",
        "not",
        "null",
        "is",
        "in",
        "like",
        "ilike",
        "between",
        "group",
        "by",
        "order",
        "having",
        "limit",
        "offset",
        "union",
        "all",
        "distinct",
        "case",
        "when",
        "then",
        "else",
        "end",
        "primary",
        "key",
        "foreign",
        "references",
        "default",
        "unique",
        "with",
        "returning",
        "exists",
        "asc",
        "desc",
        "true",
        "false",
        "begin",
        "commit",
        "rollback",
        "view",
        "schema",
        "if",
    ],
    line_comments: &["--"],
    block_comment: Some(("/*", "*/")),
    quotes: &['\'', '"'],
    multiline: &[],
    triple_quotes: false,
    fold_case: true,
    types: false,
};

const CONFIG: Spec = Spec {
    keywords: &["true", "false", "null", "yes", "no"],
    line_comments: &["#"],
    block_comment: None,
    quotes: &['"', '\''],
    multiline: &[],
    triple_quotes: false,
    fold_case: false,
    types: false,
};

const JSON: Spec = Spec {
    keywords: &["true", "false", "null"],
    line_comments: &[],
    block_comment: None,
    quotes: &['"'],
    multiline: &[],
    triple_quotes: false,
    fold_case: false,
    types: false,
};

const CSS: Spec = Spec {
    keywords: &["important", "var", "calc"],
    line_comments: &[],
    block_comment: Some(("/*", "*/")),
    quotes: &['"', '\''],
    multiline: &[],
    triple_quotes: false,
    fold_case: false,
    types: false,
};

const MARKUP: Spec = Spec {
    keywords: &[],
    line_comments: &[],
    block_comment: Some(("<!--", "-->")),
    quotes: &['"', '\''],
    multiline: &[],
    triple_quotes: false,
    fold_case: false,
    types: false,
};

/// The spec of a fence's language name; `None` for a language that is not known (it stays plain).
fn spec_for(lang: &str) -> Option<&'static Spec> {
    Some(match lang.trim().to_lowercase().as_str() {
        "rust" | "rs" => &RUST,
        "python" | "py" | "python3" => &PYTHON,
        "javascript" | "js" | "jsx" | "typescript" | "ts" | "tsx" | "mjs" | "node" => &JAVASCRIPT,
        "c" | "h" | "cpp" | "c++" | "cc" | "hpp" | "java" | "go" | "golang" | "kotlin" | "kt"
        | "swift" | "csharp" | "cs" | "c#" | "dart" | "scala" | "php" => &C_LIKE,
        "bash" | "sh" | "shell" | "zsh" | "fish" | "console" | "shell-session" => &SHELL,
        "sql" | "postgres" | "postgresql" | "sqlite" | "mysql" => &SQL,
        "toml" | "yaml" | "yml" | "ini" | "conf" | "dockerfile" | "makefile" | "env" => &CONFIG,
        "json" | "jsonc" | "json5" => &JSON,
        "css" | "scss" | "less" => &CSS,
        "html" | "xml" | "svg" | "vue" | "xhtml" => &MARKUP,
        _ => return None,
    })
}

fn is_word_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Pushes `text` as a token, joined to the one before when they are of one kind.
fn push(out: &mut Vec<Token>, kind: Kind, text: &str) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = out.last_mut()
        && last.kind == kind
    {
        last.text.push_str(text);
        return;
    }
    out.push(Token {
        kind,
        text: text.to_string(),
    });
}

/// How many bytes of `rest` (which starts with the opening quote) the string takes.
fn string_len(rest: &str, spec: &Spec) -> usize {
    let quote = rest.chars().next().unwrap_or('"');
    if spec.triple_quotes && (quote == '"' || quote == '\'') {
        let triple: String = std::iter::repeat_n(quote, 3).collect();
        if rest.starts_with(&triple) {
            return rest[3..].find(&triple).map_or(rest.len(), |end| end + 6);
        }
    }
    let multiline = spec.multiline.contains(&quote);
    let mut escaped = false;
    for (at, c) in rest.char_indices().skip(1) {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == quote {
            return at + c.len_utf8();
        } else if c == '\n' && !multiline {
            return at;
        }
    }
    rest.len()
}

/// The code of a fence in language `lang`, as tokens. An unknown language is one plain token.
#[must_use]
pub fn highlight(lang: &str, code: &str) -> Vec<Token> {
    let Some(spec) = spec_for(lang) else {
        return if code.is_empty() {
            Vec::new()
        } else {
            vec![Token {
                kind: Kind::Plain,
                text: code.to_string(),
            }]
        };
    };
    let mut out: Vec<Token> = Vec::new();
    let mut at = 0;
    while at < code.len() {
        let rest = &code[at..];
        let c = rest.chars().next().unwrap_or(' ');

        if let Some(marker) = spec.line_comments.iter().find(|m| rest.starts_with(**m)) {
            let _ = marker;
            let end = rest.find('\n').unwrap_or(rest.len());
            push(&mut out, Kind::Comment, &rest[..end]);
            at += end;
            continue;
        }
        if let Some((open, close)) = spec.block_comment
            && rest.starts_with(open)
        {
            let end = rest[open.len()..]
                .find(close)
                .map_or(rest.len(), |e| e + open.len() + close.len());
            push(&mut out, Kind::Comment, &rest[..end]);
            at += end;
            continue;
        }
        if spec.quotes.contains(&c) || spec.multiline.contains(&c) {
            let len = string_len(rest, spec);
            push(&mut out, Kind::String, &rest[..len]);
            at += len;
            continue;
        }
        if c.is_ascii_digit() {
            let end = rest
                .char_indices()
                .find(|(_, ch)| !(ch.is_ascii_alphanumeric() || *ch == '.' || *ch == '_'))
                .map_or(rest.len(), |(i, _)| i);
            push(&mut out, Kind::Number, &rest[..end]);
            at += end;
            continue;
        }
        if is_word_start(c) {
            let end = rest
                .char_indices()
                .find(|(_, ch)| !is_word(*ch))
                .map_or(rest.len(), |(i, _)| i);
            let word = &rest[..end];
            let keyword = if spec.fold_case {
                let lower = word.to_lowercase();
                spec.keywords.contains(&lower.as_str())
            } else {
                spec.keywords.contains(&word)
            };
            let kind = if keyword {
                Kind::Keyword
            } else if rest[end..].starts_with('(') {
                Kind::Function
            } else if spec.types && word.chars().next().is_some_and(char::is_uppercase) {
                Kind::Type
            } else {
                Kind::Plain
            };
            push(&mut out, kind, word);
            at += end;
            continue;
        }
        push(&mut out, Kind::Plain, &rest[..c.len_utf8()]);
        at += c.len_utf8();
    }
    out
}
