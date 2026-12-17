use serde_json::ser::{PrettyFormatter, Serializer};
use serde::Serialize;

/// 轻量内置文档格式化入口：
/// - JSON：严格解析并按 tab_size / use_spaces 缩进美化
/// - Python：词法感知格式化（运算符、关键字参数、切片、括号、逗号/冒号、行内注释与缩进空白）
/// - C 系（Rust/JS/TS/Go/C/C++）：大括号/括号缩进规范化与安全运算符/标点空格格式化
/// - CSS / TOML：基础缩进与键值空格规范化
/// - 其他语言：规范缩进空白、行尾空白、连续空行与末尾换行
pub fn format_document_text(
    original: &str,
    language: &str,
    tab_size: usize,
    use_spaces: bool,
) -> String {
    let tab_size = tab_size.clamp(1, 8);
    match language {
        "json" => format_json(original, tab_size, use_spaces),
        "python" => format_python(original, tab_size, use_spaces),
        "rust" | "typescript" | "javascript" | "go" | "c" | "cpp" => {
            format_c_family(original, language, tab_size, use_spaces)
        }
        "css" => format_css(original, tab_size, use_spaces),
        "toml" => format_toml(original, tab_size, use_spaces),
        _ => format_whitespace_only(original, tab_size, use_spaces),
    }
}

fn make_indent_unit(tab_size: usize, use_spaces: bool) -> String {
    if use_spaces {
        " ".repeat(tab_size)
    } else {
        "\t".to_string()
    }
}

fn normalize_leading_whitespace(raw_ws: &str, tab_size: usize, use_spaces: bool) -> String {
    let mut cols = 0usize;
    for c in raw_ws.chars() {
        match c {
            ' ' => cols += 1,
            '\t' => cols += tab_size,
            _ => {}
        }
    }
    if use_spaces {
        " ".repeat(cols)
    } else {
        let tabs = cols / tab_size;
        let rem = cols % tab_size;
        format!("{}{}", "\t".repeat(tabs), " ".repeat(rem))
    }
}

fn finalize_lines(mut lines: Vec<String>, max_consecutive_blanks: usize) -> String {
    while lines.first().is_some_and(|l| l.is_empty()) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }

    let mut collapsed = Vec::with_capacity(lines.len());
    let mut blank_run = 0usize;
    for line in lines {
        if line.is_empty() {
            blank_run += 1;
            if blank_run <= max_consecutive_blanks {
                collapsed.push(line);
            }
        } else {
            blank_run = 0;
            collapsed.push(line);
        }
    }

    let mut joined = collapsed.join("\n");
    if !joined.is_empty() {
        joined.push('\n');
    }
    joined
}

fn format_whitespace_only(original: &str, tab_size: usize, use_spaces: bool) -> String {
    let lines: Vec<String> = original
        .lines()
        .map(|line| {
            let trimmed_end = line.trim_end_matches([' ', '\t']);
            if trimmed_end.is_empty() {
                return String::new();
            }
            let ws_bytes = trimmed_end
                .bytes()
                .take_while(|b| *b == b' ' || *b == b'\t')
                .count();
            let (lead, rest) = trimmed_end.split_at(ws_bytes);
            format!(
                "{}{}",
                normalize_leading_whitespace(lead, tab_size, use_spaces),
                rest
            )
        })
        .collect();
    finalize_lines(lines, 2)
}

fn format_json(original: &str, tab_size: usize, use_spaces: bool) -> String {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(original) else {
        return original.to_string();
    };
    let indent = make_indent_unit(tab_size, use_spaces);
    let formatter = PrettyFormatter::with_indent(indent.as_bytes());
    let mut buf = Vec::with_capacity(original.len());
    let mut ser = Serializer::with_formatter(&mut buf, formatter);
    if val.serialize(&mut ser).is_err() {
        return original.to_string();
    }
    let Ok(mut out) = String::from_utf8(buf) else {
        return original.to_string();
    };
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

// ============================================================================
// Python 词法与格式化引擎
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PyTripleStringState {
    quote: char,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PyBracketKind {
    Paren,
    Square,
    Brace,
}

#[derive(Debug, Clone, Copy)]
struct PyBracketCtx {
    kind: PyBracketKind,
    seen_colon_in_item: bool,
    seen_lambda_in_item: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PyTokKind {
    Ident,
    Keyword,
    Number,
    StringLit,
    Comment,
    OpenBracket(PyBracketKind),
    CloseBracket,
    Colon,
    Comma,
    Semicolon,
    Dot,
    Ellipsis,
    Operator,
    Other,
}

#[derive(Debug, Clone)]
struct PyTok {
    kind: PyTokKind,
    text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PrevRole {
    None,
    OpenBracket,
    CloseBracket,
    Value,
    Keyword,
    Dot,
    CommaOrSemi,
    Colon,
    SliceColon,
    BinaryOp,
    UnaryOp,
    NoSpaceEq,
}

fn format_python(original: &str, tab_size: usize, use_spaces: bool) -> String {
    let mut triple_state: Option<PyTripleStringState> = None;
    let mut bracket_stack: Vec<PyBracketCtx> = Vec::new();
    let mut out_lines: Vec<String> = Vec::new();

    for raw_line in original.lines() {
        if let Some(state) = triple_state {
            // 位于多行三引号字符串内部：保留原始内容，直到遇到闭合三引号
            let chars: Vec<char> = raw_line.chars().collect();
            if let Some(close_end) = find_triple_quote_end(&chars, 0, state.quote) {
                triple_state = None;
                let prefix_part: String = chars[..close_end].iter().collect();
                let rest: String = chars[close_end..].iter().collect();
                let trimmed_rest = rest.trim_end_matches([' ', '\t']);
                if trimmed_rest.is_empty() {
                    out_lines.push(prefix_part);
                } else {
                    let tokens = tokenize_python_slice(&chars[close_end..], &mut triple_state);
                    let formatted_rest = format_python_tokens(
                        &tokens,
                        &mut bracket_stack,
                        PrevRole::Value,
                    );
                    out_lines.push(format!("{prefix_part}{formatted_rest}"));
                }
            } else {
                out_lines.push(raw_line.to_string());
            }
            continue;
        }

        let trimmed_end = raw_line.trim_end_matches([' ', '\t']);
        if trimmed_end.is_empty() {
            out_lines.push(String::new());
            continue;
        }

        let chars: Vec<char> = trimmed_end.chars().collect();
        let mut indent_end = 0usize;
        while indent_end < chars.len() && (chars[indent_end] == ' ' || chars[indent_end] == '\t') {
            indent_end += 1;
        }
        let raw_indent: String = chars[..indent_end].iter().collect();
        let norm_indent = normalize_leading_whitespace(&raw_indent, tab_size, use_spaces);

        let tokens = tokenize_python_slice(&chars[indent_end..], &mut triple_state);
        let formatted_body = format_python_tokens(&tokens, &mut bracket_stack, PrevRole::None);
        out_lines.push(format!("{norm_indent}{formatted_body}"));
    }

    finalize_lines(out_lines, 2)
}

fn find_triple_quote_end(chars: &[char], mut i: usize, quote: char) -> Option<usize> {
    let len = chars.len();
    while i < len {
        if chars[i] == '\\' && i + 1 < len {
            i += 2;
            continue;
        }
        if i + 2 < len && chars[i] == quote && chars[i + 1] == quote && chars[i + 2] == quote {
            return Some(i + 3);
        }
        i += 1;
    }
    None
}

fn is_python_string_prefix(s: &str) -> bool {
    matches!(
        s.to_ascii_lowercase().as_str(),
        "r" | "u" | "b" | "f" | "fr" | "rf" | "br" | "rb"
    )
}

fn is_python_keyword(word: &str) -> bool {
    matches!(
        word,
        "False"
            | "None"
            | "True"
            | "and"
            | "as"
            | "assert"
            | "async"
            | "await"
            | "break"
            | "class"
            | "continue"
            | "def"
            | "del"
            | "elif"
            | "else"
            | "except"
            | "finally"
            | "for"
            | "from"
            | "global"
            | "if"
            | "import"
            | "in"
            | "is"
            | "lambda"
            | "match"
            | "case"
            | "nonlocal"
            | "not"
            | "or"
            | "pass"
            | "raise"
            | "return"
            | "try"
            | "while"
            | "with"
            | "yield"
    )
}

fn tokenize_python_slice(
    chars: &[char],
    triple_state: &mut Option<PyTripleStringState>,
) -> Vec<PyTok> {
    let len = chars.len();
    let mut tokens = Vec::new();
    let mut i = 0usize;

    while i < len {
        let c = chars[i];
        if c == ' ' || c == '\t' {
            i += 1;
            continue;
        }

        // 注释
        if c == '#' {
            let text: String = chars[i..].iter().collect();
            tokens.push(PyTok {
                kind: PyTokKind::Comment,
                text,
            });
            break;
        }

        // 带前缀字符串（r"...", f'...', fr"""...""" 等）
        if (c == '\'' || c == '"')
            || (i + 1 < len
                && (chars[i + 1] == '\'' || chars[i + 1] == '"')
                && is_python_string_prefix(&chars[i..i + 1].iter().collect::<String>()))
            || (i + 2 < len
                && (chars[i + 2] == '\'' || chars[i + 2] == '"')
                && is_python_string_prefix(&chars[i..i + 2].iter().collect::<String>()))
        {
            let start = i;
            while i < len && chars[i] != '\'' && chars[i] != '"' {
                i += 1;
            }
            let quote = chars[i];
            let is_triple = i + 2 < len && chars[i + 1] == quote && chars[i + 2] == quote;
            if is_triple {
                i += 3;
                if let Some(close_end) = find_triple_quote_end(chars, i, quote) {
                    i = close_end;
                } else {
                    *triple_state = Some(PyTripleStringState { quote });
                    i = len;
                }
            } else {
                i += 1;
                while i < len {
                    if chars[i] == '\\' && i + 1 < len {
                        i += 2;
                        continue;
                    }
                    if chars[i] == quote {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
            }
            tokens.push(PyTok {
                kind: PyTokKind::StringLit,
                text: chars[start..i].iter().collect(),
            });
            continue;
        }

        // 省略号 ...
        if c == '.' && i + 2 < len && chars[i + 1] == '.' && chars[i + 2] == '.' {
            tokens.push(PyTok {
                kind: PyTokKind::Ellipsis,
                text: "...".to_string(),
            });
            i += 3;
            continue;
        }

        // 数字字面量（含 0x/0b/0o、小数 .5、科学计数法 1e-5、复数 1j）
        if c.is_ascii_digit() || (c == '.' && i + 1 < len && chars[i + 1].is_ascii_digit()) {
            let start = i;
            let is_radix = c == '0'
                && i + 1 < len
                && matches!(chars[i + 1], 'x' | 'X' | 'b' | 'B' | 'o' | 'O');
            if is_radix {
                i += 2;
                while i < len && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
            } else {
                if c == '.' {
                    i += 1;
                    while i < len && (chars[i].is_ascii_digit() || chars[i] == '_') {
                        i += 1;
                    }
                } else {
                    while i < len && (chars[i].is_ascii_digit() || chars[i] == '_') {
                        i += 1;
                    }
                    if i < len && chars[i] == '.' {
                        let after_dot_is_ident = i + 1 < len
                            && (chars[i + 1].is_alphabetic() || chars[i + 1] == '_')
                            && !matches!(chars[i + 1], 'e' | 'E' | 'j' | 'J');
                        if !after_dot_is_ident {
                            i += 1;
                            while i < len && (chars[i].is_ascii_digit() || chars[i] == '_') {
                                i += 1;
                            }
                        }
                    }
                }
                if i < len && (chars[i] == 'e' || chars[i] == 'E') {
                    let exp_pos = i;
                    let mut look = i + 1;
                    if look < len && (chars[look] == '+' || chars[look] == '-') {
                        look += 1;
                    }
                    if look < len && chars[look].is_ascii_digit() {
                        i = look + 1;
                        while i < len && (chars[i].is_ascii_digit() || chars[i] == '_') {
                            i += 1;
                        }
                    } else {
                        i = exp_pos;
                    }
                }
            }
            if i < len
                && (chars[i] == 'j' || chars[i] == 'J')
                && (i + 1 == len || !(chars[i + 1].is_alphanumeric() || chars[i + 1] == '_'))
            {
                i += 1;
            }
            tokens.push(PyTok {
                kind: PyTokKind::Number,
                text: chars[start..i].iter().collect(),
            });
            continue;
        }

        // 标识符 / 关键字
        if c.is_alphabetic() || c == '_' {
            let start = i;
            i += 1;
            while i < len && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let kind = if is_python_keyword(&word) {
                PyTokKind::Keyword
            } else {
                PyTokKind::Ident
            };
            tokens.push(PyTok { kind, text: word });
            continue;
        }

        // 括号（兼容全角圆括号 （ ））
        match c {
            '(' | '（' => {
                tokens.push(PyTok {
                    kind: PyTokKind::OpenBracket(PyBracketKind::Paren),
                    text: c.to_string(),
                });
                i += 1;
                continue;
            }
            '[' => {
                tokens.push(PyTok {
                    kind: PyTokKind::OpenBracket(PyBracketKind::Square),
                    text: "[".to_string(),
                });
                i += 1;
                continue;
            }
            '{' => {
                tokens.push(PyTok {
                    kind: PyTokKind::OpenBracket(PyBracketKind::Brace),
                    text: "{".to_string(),
                });
                i += 1;
                continue;
            }
            ')' | ']' | '}' | '）' => {
                tokens.push(PyTok {
                    kind: PyTokKind::CloseBracket,
                    text: c.to_string(),
                });
                i += 1;
                continue;
            }
            ':' => {
                if i + 1 < len && chars[i + 1] == '=' {
                    tokens.push(PyTok {
                        kind: PyTokKind::Operator,
                        text: ":=".to_string(),
                    });
                    i += 2;
                } else {
                    tokens.push(PyTok {
                        kind: PyTokKind::Colon,
                        text: ":".to_string(),
                    });
                    i += 1;
                }
                continue;
            }
            ',' => {
                tokens.push(PyTok {
                    kind: PyTokKind::Comma,
                    text: ",".to_string(),
                });
                i += 1;
                continue;
            }
            ';' => {
                tokens.push(PyTok {
                    kind: PyTokKind::Semicolon,
                    text: ";".to_string(),
                });
                i += 1;
                continue;
            }
            '.' => {
                tokens.push(PyTok {
                    kind: PyTokKind::Dot,
                    text: ".".to_string(),
                });
                i += 1;
                continue;
            }
            _ => {}
        }

        // 3 字符运算符
        if i + 2 < len {
            let tri: String = chars[i..i + 3].iter().collect();
            if matches!(tri.as_str(), "//=" | "**=" | ">>=" | "<<=") {
                tokens.push(PyTok {
                    kind: PyTokKind::Operator,
                    text: tri,
                });
                i += 3;
                continue;
            }
        }

        // 2 字符运算符
        if i + 1 < len {
            let duo: String = chars[i..i + 2].iter().collect();
            if matches!(
                duo.as_str(),
                "==" | "!="
                    | "<="
                    | ">="
                    | "+="
                    | "-="
                    | "*="
                    | "/="
                    | "%="
                    | "@="
                    | "&="
                    | "|="
                    | "^="
                    | "**"
                    | "//"
                    | "<<"
                    | ">>"
                    | "->"
            ) {
                tokens.push(PyTok {
                    kind: PyTokKind::Operator,
                    text: duo,
                });
                i += 2;
                continue;
            }
        }

        // 单字符运算符
        if matches!(
            c,
            '=' | '+' | '-' | '*' | '/' | '%' | '<' | '>' | '&' | '|' | '^' | '~' | '@'
        ) {
            tokens.push(PyTok {
                kind: PyTokKind::Operator,
                text: c.to_string(),
            });
            i += 1;
            continue;
        }

        tokens.push(PyTok {
            kind: PyTokKind::Other,
            text: c.to_string(),
        });
        i += 1;
    }

    tokens
}

fn format_python_tokens(
    tokens: &[PyTok],
    bracket_stack: &mut Vec<PyBracketCtx>,
    initial_role: PrevRole,
) -> String {
    let mut out = String::new();
    let mut prev_role = initial_role;
    let mut prev_kw: Option<&str> = None;
    let mut in_lambda_params = false;

    for (idx, tok) in tokens.iter().enumerate() {
        let next_tok = tokens.get(idx + 1);

        match &tok.kind {
            PyTokKind::Comment => {
                if prev_role != PrevRole::None {
                    out.push_str("  ");
                }
                out.push_str(&tok.text);
                break;
            }
            PyTokKind::OpenBracket(bk) => {
                let need_space = match prev_role {
                    PrevRole::None
                    | PrevRole::OpenBracket
                    | PrevRole::UnaryOp
                    | PrevRole::Dot
                    | PrevRole::NoSpaceEq
                    | PrevRole::SliceColon => false,
                    PrevRole::Value | PrevRole::CloseBracket => false,
                    PrevRole::Keyword => {
                        !matches!(prev_kw, Some("True" | "False" | "None"))
                    }
                    PrevRole::CommaOrSemi | PrevRole::Colon | PrevRole::BinaryOp => true,
                };
                if need_space {
                    out.push(' ');
                }
                out.push_str(&tok.text);
                bracket_stack.push(PyBracketCtx {
                    kind: *bk,
                    seen_colon_in_item: false,
                    seen_lambda_in_item: false,
                });
                prev_role = PrevRole::OpenBracket;
                prev_kw = None;
            }
            PyTokKind::CloseBracket => {
                out.push_str(&tok.text);
                bracket_stack.pop();
                prev_role = PrevRole::CloseBracket;
                prev_kw = None;
            }
            PyTokKind::Comma | PyTokKind::Semicolon => {
                out.push_str(&tok.text);
                if let Some(top) = bracket_stack.last_mut() {
                    top.seen_colon_in_item = false;
                    top.seen_lambda_in_item = false;
                }
                in_lambda_params = false;
                prev_role = PrevRole::CommaOrSemi;
                prev_kw = None;
            }
            PyTokKind::Colon => {
                let in_slice = bracket_stack.last().is_some_and(|ctx| {
                    ctx.kind == PyBracketKind::Square && !ctx.seen_lambda_in_item
                });
                out.push(':');
                if let Some(top) = bracket_stack.last_mut() {
                    top.seen_colon_in_item = true;
                    top.seen_lambda_in_item = false;
                }
                in_lambda_params = false;
                prev_role = if in_slice {
                    PrevRole::SliceColon
                } else {
                    PrevRole::Colon
                };
                prev_kw = None;
            }
            PyTokKind::Dot => {
                let after_from_import = matches!(prev_kw, Some("from" | "import"));
                if after_from_import {
                    out.push(' ');
                }
                out.push('.');
                prev_role = PrevRole::Dot;
                prev_kw = None;
            }
            PyTokKind::Operator => {
                let op = tok.text.as_str();

                // 位置参数分隔符 `/`：如 `def f(a, /, b):`
                let is_pos_only_slash = op == "/"
                    && matches!(prev_role, PrevRole::OpenBracket | PrevRole::CommaOrSemi)
                    && next_tok.is_some_and(|nt| {
                        matches!(nt.kind, PyTokKind::Comma | PyTokKind::CloseBracket)
                    });
                if is_pos_only_slash {
                    if prev_role == PrevRole::CommaOrSemi {
                        out.push(' ');
                    }
                    out.push('/');
                    prev_role = PrevRole::Value;
                    prev_kw = None;
                    continue;
                }

                // 一元运算符 / 拆包 / 装饰器
                let can_be_unary = matches!(op, "+" | "-" | "~" | "*" | "**")
                    || (op == "@" && prev_role == PrevRole::None);
                let is_unary = can_be_unary
                    && (op == "~"
                        || (op == "@" && prev_role == PrevRole::None)
                        || matches!(
                            prev_role,
                            PrevRole::None
                                | PrevRole::OpenBracket
                                | PrevRole::CommaOrSemi
                                | PrevRole::Colon
                                | PrevRole::SliceColon
                                | PrevRole::BinaryOp
                                | PrevRole::UnaryOp
                                | PrevRole::NoSpaceEq
                        )
                        || (prev_role == PrevRole::Keyword
                            && !matches!(prev_kw, Some("True" | "False" | "None"))));

                if is_unary {
                    let space_before = matches!(
                        prev_role,
                        PrevRole::CommaOrSemi
                            | PrevRole::Colon
                            | PrevRole::BinaryOp
                            | PrevRole::Keyword
                    );
                    if space_before {
                        out.push(' ');
                    }
                    out.push_str(op);
                    prev_role = PrevRole::UnaryOp;
                    prev_kw = None;
                    continue;
                }

                // 关键字参数 / 默认参数 `=`（括号内无类型注解，或 lambda 参数列表）
                let is_no_space_eq = op == "="
                    && (in_lambda_params
                        || bracket_stack.last().is_some_and(|ctx| {
                            ctx.kind == PyBracketKind::Paren && !ctx.seen_colon_in_item
                        }));
                if is_no_space_eq {
                    out.push('=');
                    prev_role = PrevRole::NoSpaceEq;
                    prev_kw = None;
                    continue;
                }

                // 常规二元运算符与 `->`
                if prev_role != PrevRole::None {
                    out.push(' ');
                }
                out.push_str(op);
                prev_role = PrevRole::BinaryOp;
                prev_kw = None;
            }
            PyTokKind::Keyword => {
                let kw = tok.text.as_str();
                let need_space = match prev_role {
                    PrevRole::None
                    | PrevRole::OpenBracket
                    | PrevRole::UnaryOp
                    | PrevRole::NoSpaceEq
                    | PrevRole::SliceColon => false,
                    PrevRole::Dot => kw == "import",
                    _ => true,
                };
                if need_space {
                    out.push(' ');
                }
                out.push_str(kw);
                if kw == "lambda" {
                    in_lambda_params = true;
                    if let Some(top) = bracket_stack.last_mut() {
                        top.seen_lambda_in_item = true;
                    }
                }
                prev_role = PrevRole::Keyword;
                prev_kw = Some(kw);
            }
            PyTokKind::Ident | PyTokKind::Number | PyTokKind::StringLit | PyTokKind::Ellipsis | PyTokKind::Other => {
                let need_space = match prev_role {
                    PrevRole::None
                    | PrevRole::OpenBracket
                    | PrevRole::Dot
                    | PrevRole::UnaryOp
                    | PrevRole::NoSpaceEq
                    | PrevRole::SliceColon => false,
                    _ => true,
                };
                if need_space {
                    out.push(' ');
                }
                out.push_str(&tok.text);
                prev_role = PrevRole::Value;
                prev_kw = None;
            }
        }
    }

    out
}

// ============================================================================
// C 系语言（Rust / JS / TS / Go / C / C++）格式化引擎
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CMultiState {
    BlockComment,
    BacktickString,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum CTokKind {
    Ident,
    Keyword,
    Number,
    StringLit,
    Comment,
    OpenBrace,
    CloseBrace,
    OpenParenOrBracket,
    CloseParenOrBracket,
    Comma,
    Semicolon,
    Colon,
    Operator,
    Other,
}

#[derive(Debug, Clone)]
struct CTok {
    kind: CTokKind,
    text: String,
    had_space_before: bool,
}

fn format_c_family(
    original: &str,
    language: &str,
    tab_size: usize,
    use_spaces: bool,
) -> String {
    let indent_unit = make_indent_unit(tab_size, use_spaces);
    let mut multi_state: Option<CMultiState> = None;
    let mut brace_depth: usize = 0;
    let mut paren_depth: usize = 0;
    let mut out_lines: Vec<String> = Vec::new();

    for raw_line in original.lines() {
        if let Some(state) = multi_state {
            match state {
                CMultiState::BacktickString => {
                    // 多行模板/原始字符串内部保持原样
                    let chars: Vec<char> = raw_line.chars().collect();
                    let mut i = 0usize;
                    while i < chars.len() {
                        if language != "go" && chars[i] == '\\' && i + 1 < chars.len() {
                            i += 2;
                            continue;
                        }
                        if chars[i] == '`' {
                            multi_state = None;
                            break;
                        }
                        i += 1;
                    }
                    out_lines.push(raw_line.to_string());
                    continue;
                }
                CMultiState::BlockComment => {
                    let trimmed = raw_line.trim();
                    if let Some(end_pos) = trimmed.find("*/") {
                        multi_state = None;
                        let after = &trimmed[end_pos + 2..];
                        let cur_indent = indent_unit.repeat(brace_depth + usize::from(paren_depth > 0));
                        let prefix = if trimmed.starts_with('*') {
                            format!("{cur_indent} ")
                        } else {
                            cur_indent
                        };
                        let _ = after;
                        out_lines.push(format!("{prefix}{trimmed}"));
                    } else if trimmed.is_empty() {
                        out_lines.push(String::new());
                    } else {
                        let cur_indent = indent_unit.repeat(brace_depth + usize::from(paren_depth > 0));
                        if trimmed.starts_with('*') {
                            out_lines.push(format!("{cur_indent} {trimmed}"));
                        } else {
                            out_lines.push(format!("{cur_indent}{trimmed}"));
                        }
                    }
                    continue;
                }
            }
        }

        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            out_lines.push(String::new());
            continue;
        }

        // C/C++ 预处理指令（#include / #define 等）或 Rust 属性（#[...]）不做行内运算符重排
        let is_directive = (matches!(language, "c" | "cpp") && trimmed.starts_with('#'))
            || (language == "rust" && (trimmed.starts_with("#[") || trimmed.starts_with("#![")));
        if is_directive {
            let line_indent = if language == "rust" {
                indent_unit.repeat(brace_depth)
            } else {
                String::new()
            };
            out_lines.push(format!("{line_indent}{trimmed}"));
            continue;
        }

        let chars: Vec<char> = trimmed.chars().collect();
        let tokens = tokenize_c_slice(&chars, language, &mut multi_state);

        // 统计行首的闭合括号以决定本行缩进
        let mut leading_close_braces = 0usize;
        let mut leading_close_parens = 0usize;
        for tok in &tokens {
            match tok.kind {
                CTokKind::CloseBrace => leading_close_braces += 1,
                CTokKind::CloseParenOrBracket => leading_close_parens += 1,
                _ => break,
            }
        }

        let effective_brace = brace_depth.saturating_sub(leading_close_braces);
        let effective_paren = paren_depth.saturating_sub(leading_close_parens);
        let line_depth = effective_brace + usize::from(effective_paren > 0);
        let indent = indent_unit.repeat(line_depth);

        let formatted_body = format_c_tokens(&tokens, language);
        out_lines.push(format!("{indent}{formatted_body}"));

        for tok in &tokens {
            match tok.kind {
                CTokKind::OpenBrace => brace_depth += 1,
                CTokKind::CloseBrace => brace_depth = brace_depth.saturating_sub(1),
                CTokKind::OpenParenOrBracket => paren_depth += 1,
                CTokKind::CloseParenOrBracket => paren_depth = paren_depth.saturating_sub(1),
                _ => {}
            }
        }
    }

    finalize_lines(out_lines, 2)
}

fn is_c_control_keyword(word: &str, language: &str) -> bool {
    match language {
        "rust" => matches!(
            word,
            "if" | "else" | "for" | "while" | "loop" | "match" | "return" | "let" | "fn"
        ),
        "go" => matches!(
            word,
            "if" | "else" | "for" | "switch" | "select" | "case" | "return" | "func" | "var" | "const"
        ),
        "javascript" | "typescript" => matches!(
            word,
            "if" | "else" | "for" | "while" | "switch" | "catch" | "return" | "throw" | "await" | "yield" | "typeof" | "new" | "case" | "let" | "const" | "var" | "function"
        ),
        "c" | "cpp" => matches!(
            word,
            "if" | "else" | "for" | "while" | "switch" | "return" | "case"
        ),
        _ => false,
    }
}

fn tokenize_c_slice(
    chars: &[char],
    language: &str,
    multi_state: &mut Option<CMultiState>,
) -> Vec<CTok> {
    let len = chars.len();
    let mut tokens = Vec::new();
    let mut i = 0usize;
    let mut pending_space = false;
    let mut angle_depth = 0usize;

    let push = |tokens: &mut Vec<CTok>, kind: CTokKind, text: String, space: &mut bool| {
        tokens.push(CTok {
            kind,
            text,
            had_space_before: *space,
        });
        *space = false;
    };

    while i < len {
        let c = chars[i];
        if c == ' ' || c == '\t' {
            pending_space = true;
            i += 1;
            continue;
        }

        // 单行注释 //
        if c == '/' && i + 1 < len && chars[i + 1] == '/' {
            push(&mut tokens, CTokKind::Comment, chars[i..].iter().collect(), &mut pending_space);
            break;
        }

        // 块注释 /* ... */
        if c == '/' && i + 1 < len && chars[i + 1] == '*' {
            let start = i;
            i += 2;
            let mut closed = false;
            while i + 1 < len {
                if chars[i] == '*' && chars[i + 1] == '/' {
                    i += 2;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                *multi_state = Some(CMultiState::BlockComment);
                i = len;
            }
            push(&mut tokens, CTokKind::Comment, chars[start..i].iter().collect(), &mut pending_space);
            continue;
        }

        // 模板/原始反引号字符串（JS/TS/Go）
        if c == '`' && matches!(language, "javascript" | "typescript" | "go") {
            let start = i;
            i += 1;
            let mut closed = false;
            while i < len {
                if language != "go" && chars[i] == '\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if chars[i] == '`' {
                    i += 1;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                *multi_state = Some(CMultiState::BacktickString);
            }
            push(&mut tokens, CTokKind::StringLit, chars[start..i].iter().collect(), &mut pending_space);
            continue;
        }

        // Rust 生命周期 vs 字符字面量
        if c == '\'' && language == "rust" {
            if i + 1 < len && chars[i + 1] == '\\' {
                let start = i;
                i += 2;
                while i < len && chars[i] != '\'' {
                    if chars[i] == '\\' && i + 1 < len {
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                if i < len {
                    i += 1;
                }
                push(&mut tokens, CTokKind::StringLit, chars[start..i].iter().collect(), &mut pending_space);
                continue;
            } else if i + 2 < len && chars[i + 2] == '\'' && chars[i + 1] != '\'' {
                push(&mut tokens, CTokKind::StringLit, chars[i..i + 3].iter().collect(), &mut pending_space);
                i += 3;
                continue;
            } else {
                // 生命周期 'a / 'static
                let start = i;
                i += 1;
                while i < len && (chars[i].is_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                push(&mut tokens, CTokKind::Other, chars[start..i].iter().collect(), &mut pending_space);
                continue;
            }
        }

        // 双引号或单引号字符串
        if c == '"' || c == '\'' {
            let quote = c;
            let start = i;
            i += 1;
            while i < len {
                if chars[i] == '\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if chars[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            push(&mut tokens, CTokKind::StringLit, chars[start..i].iter().collect(), &mut pending_space);
            continue;
        }

        // 数字
        if c.is_ascii_digit() {
            let start = i;
            i += 1;
            while i < len
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '.')
            {
                if chars[i] == '.' && i + 1 < len && chars[i + 1] == '.' {
                    break; // Rust 1..10 范围运算符
                }
                i += 1;
            }
            push(&mut tokens, CTokKind::Number, chars[start..i].iter().collect(), &mut pending_space);
            continue;
        }

        // 标识符 / 关键字
        if c.is_alphabetic() || c == '_' || c == '$' {
            let start = i;
            i += 1;
            while i < len && (chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == '$') {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let kind = if is_c_control_keyword(&word, language) {
                CTokKind::Keyword
            } else {
                CTokKind::Ident
            };
            push(&mut tokens, kind, word, &mut pending_space);
            continue;
        }

        match c {
            '{' => {
                push(&mut tokens, CTokKind::OpenBrace, "{".to_string(), &mut pending_space);
                i += 1;
                continue;
            }
            '}' => {
                push(&mut tokens, CTokKind::CloseBrace, "}".to_string(), &mut pending_space);
                i += 1;
                continue;
            }
            '(' | '[' => {
                push(&mut tokens, CTokKind::OpenParenOrBracket, c.to_string(), &mut pending_space);
                i += 1;
                continue;
            }
            ')' | ']' => {
                push(&mut tokens, CTokKind::CloseParenOrBracket, c.to_string(), &mut pending_space);
                i += 1;
                continue;
            }
            ',' => {
                push(&mut tokens, CTokKind::Comma, ",".to_string(), &mut pending_space);
                i += 1;
                continue;
            }
            ';' => {
                push(&mut tokens, CTokKind::Semicolon, ";".to_string(), &mut pending_space);
                i += 1;
                continue;
            }
            ':' => {
                if i + 1 < len && chars[i + 1] == ':' {
                    push(&mut tokens, CTokKind::Other, "::".to_string(), &mut pending_space);
                    i += 2;
                } else if i + 1 < len && chars[i + 1] == '=' {
                    push(&mut tokens, CTokKind::Operator, ":=".to_string(), &mut pending_space);
                    i += 2;
                } else {
                    push(&mut tokens, CTokKind::Colon, ":".to_string(), &mut pending_space);
                    i += 1;
                }
                continue;
            }
            _ => {}
        }

        // 3 字符运算符
        if i + 2 < len {
            let tri: String = chars[i..i + 3].iter().collect();
            let is_generic_close_eq = tri == ">>=" && angle_depth > 0 && !pending_space;
            if !is_generic_close_eq
                && matches!(
                    tri.as_str(),
                    "===" | "!==" | "<<=" | ">>=" | "..=" | "..."
                )
            {
                let kind = if matches!(tri.as_str(), "..=" | "...") {
                    CTokKind::Other
                } else {
                    CTokKind::Operator
                };
                push(&mut tokens, kind, tri, &mut pending_space);
                i += 3;
                continue;
            }
        }

        // 2 字符运算符
        if i + 1 < len {
            let duo: String = chars[i..i + 2].iter().collect();
            let is_generic_close_eq = duo == ">=" && angle_depth > 0 && !pending_space;
            if !is_generic_close_eq
                && matches!(
                    duo.as_str(),
                    "==" | "!="
                        | "<="
                        | ">="
                        | "+="
                        | "-="
                        | "*="
                        | "/="
                        | "%="
                        | "&="
                        | "|="
                        | "^="
                        | "&&"
                        | "||"
                        | "=>"
                        | "->"
                        | "++"
                        | "--"
                        | ".."
                        | "?."
                )
            {
                let kind = if matches!(duo.as_str(), "++" | "--" | ".." | "?.") {
                    CTokKind::Other
                } else if duo == "->" && matches!(language, "c" | "cpp") {
                    CTokKind::Other
                } else {
                    CTokKind::Operator
                };
                push(&mut tokens, kind, duo, &mut pending_space);
                i += 2;
                continue;
            }
        }

        if matches!(c, '=' | '+' | '-' | '%' | '<' | '>' | '&' | '|' | '^' | '*' | '/' | '!') {
            if c == '<'
                && !pending_space
                && tokens
                    .last()
                    .is_some_and(|p| matches!(p.kind, CTokKind::Ident) || p.text == "::")
            {
                angle_depth += 1;
            } else if c == '>' && angle_depth > 0 {
                angle_depth -= 1;
            }
            push(&mut tokens, CTokKind::Operator, c.to_string(), &mut pending_space);
            i += 1;
            continue;
        }

        push(&mut tokens, CTokKind::Other, c.to_string(), &mut pending_space);
        i += 1;
    }

    tokens
}

fn is_safe_c_binary_op(op: &str, prev: Option<&CTok>, language: &str) -> bool {
    if matches!(
        op,
        "=" | "=="
            | "==="
            | "!="
            | "!=="
            | "<="
            | ">="
            | "+="
            | "-="
            | "*="
            | "/="
            | "%="
            | "&="
            | "|="
            | "^="
            | "<<="
            | ">>="
            | ":="
            | "=>"
            | "&&"
            | "||"
    ) {
        return true;
    }
    if op == "->" && !matches!(language, "c" | "cpp") {
        return true;
    }
    if matches!(op, "+" | "-" | "%") {
        // 仅当前面是值/右括号时视为二元 `+` `-` `%`
        return prev.is_some_and(|p| {
            matches!(
                p.kind,
                CTokKind::Ident
                    | CTokKind::Number
                    | CTokKind::StringLit
                    | CTokKind::CloseParenOrBracket
            )
        });
    }
    false
}

fn format_c_tokens(tokens: &[CTok], language: &str) -> String {
    let mut out = String::new();
    let mut prev: Option<&CTok> = None;
    let mut prev_was_spaced_op = false;

    for tok in tokens {
        match tok.kind {
            CTokKind::Comment => {
                if prev.is_some() {
                    out.push(' ');
                }
                out.push_str(&tok.text);
                break;
            }
            CTokKind::Comma | CTokKind::Semicolon => {
                out.push_str(&tok.text);
                prev = Some(tok);
                prev_was_spaced_op = false;
            }
            CTokKind::CloseParenOrBracket => {
                out.push_str(&tok.text);
                prev = Some(tok);
                prev_was_spaced_op = false;
            }
            CTokKind::CloseBrace => {
                if let Some(p) = prev
                    && !matches!(p.kind, CTokKind::OpenBrace)
                {
                    out.push(' ');
                }
                out.push('}');
                prev = Some(tok);
                prev_was_spaced_op = false;
            }
            CTokKind::OpenBrace => {
                if let Some(p) = prev
                    && !matches!(p.kind, CTokKind::OpenBrace | CTokKind::OpenParenOrBracket)
                    && p.text != "::"
                    && p.text != "$"
                    && p.text != "#"
                {
                    out.push(' ');
                }
                out.push('{');
                prev = Some(tok);
                prev_was_spaced_op = false;
            }
            CTokKind::OpenParenOrBracket => {
                if tok.text == "("
                    && let Some(p) = prev
                    && ((p.kind == CTokKind::Keyword
                        && matches!(
                            p.text.as_str(),
                            "if" | "else" | "for" | "while" | "switch" | "catch" | "match" | "return"
                        ))
                        || prev_was_spaced_op
                        || matches!(p.kind, CTokKind::Comma | CTokKind::Semicolon | CTokKind::Colon))
                {
                    out.push(' ');
                } else if tok.text == "["
                    && let Some(p) = prev
                    && (prev_was_spaced_op
                        || matches!(p.kind, CTokKind::Comma | CTokKind::Semicolon | CTokKind::Colon | CTokKind::Keyword))
                {
                    out.push(' ');
                }
                out.push_str(&tok.text);
                prev = Some(tok);
                prev_was_spaced_op = false;
            }
            CTokKind::Colon => {
                out.push(':');
                prev = Some(tok);
                prev_was_spaced_op = false;
            }
            CTokKind::Operator => {
                let op = tok.text.as_str();
                if is_safe_c_binary_op(op, prev, language) {
                    if prev.is_some() {
                        out.push(' ');
                    }
                    out.push_str(op);
                    prev = Some(tok);
                    prev_was_spaced_op = true;
                } else {
                    // 歧义运算符（< > * & / 等）保留原空格语义，避免破坏泛型/指针
                    let need_space = if let Some(p) = prev {
                        prev_was_spaced_op
                            || matches!(
                                p.kind,
                                CTokKind::Comma
                                    | CTokKind::Semicolon
                                    | CTokKind::Colon
                                    | CTokKind::Keyword
                                    | CTokKind::OpenBrace
                            )
                            || (tok.had_space_before
                                && !matches!(p.kind, CTokKind::OpenParenOrBracket))
                    } else {
                        false
                    };
                    if need_space {
                        out.push(' ');
                    }
                    out.push_str(op);
                    prev = Some(tok);
                    prev_was_spaced_op = false;
                }
            }
            CTokKind::Ident | CTokKind::Keyword | CTokKind::Number | CTokKind::StringLit | CTokKind::Other => {
                if let Some(p) = prev {
                    let no_space = matches!(p.kind, CTokKind::OpenParenOrBracket)
                        || matches!(p.text.as_str(), "." | "::" | ".." | "..=" | "?." | "!" | "~")
                        || matches!(tok.text.as_str(), "." | "::" | ".." | "..=" | "?.")
                        || (matches!(tok.text.as_str(), "++" | "--")
                            && matches!(p.kind, CTokKind::Ident | CTokKind::CloseParenOrBracket))
                        || (p.kind == CTokKind::Operator && !prev_was_spaced_op && !tok.had_space_before);
                    if !no_space {
                        out.push(' ');
                    }
                }
                out.push_str(&tok.text);
                prev = Some(tok);
                prev_was_spaced_op = false;
            }
        }
    }

    out
}

// ============================================================================
// CSS 与 TOML 轻量格式化
// ============================================================================

fn format_css(original: &str, tab_size: usize, use_spaces: bool) -> String {
    let indent_unit = make_indent_unit(tab_size, use_spaces);
    let mut depth: usize = 0;
    let mut in_comment = false;
    let mut out_lines: Vec<String> = Vec::new();

    for raw_line in original.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            out_lines.push(String::new());
            continue;
        }
        if in_comment {
            if trimmed.contains("*/") {
                in_comment = false;
            }
            out_lines.push(format!("{}{trimmed}", indent_unit.repeat(depth)));
            continue;
        }
        if trimmed.starts_with("/*") && !trimmed.contains("*/") {
            in_comment = true;
            out_lines.push(format!("{}{trimmed}", indent_unit.repeat(depth)));
            continue;
        }
        let leading_close = trimmed.chars().take_while(|c| *c == '}').count();
        let line_depth = depth.saturating_sub(leading_close);
        out_lines.push(format!("{}{trimmed}", indent_unit.repeat(line_depth)));

        let mut in_str: Option<char> = None;
        for c in trimmed.chars() {
            if let Some(q) = in_str {
                if c == q {
                    in_str = None;
                }
                continue;
            }
            match c {
                '"' | '\'' => in_str = Some(c),
                '{' => depth += 1,
                '}' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
    }

    finalize_lines(out_lines, 2)
}

fn format_toml(original: &str, tab_size: usize, use_spaces: bool) -> String {
    let mut out_lines: Vec<String> = Vec::new();
    for raw_line in original.lines() {
        let trimmed_end = raw_line.trim_end_matches([' ', '\t']);
        if trimmed_end.is_empty() {
            out_lines.push(String::new());
            continue;
        }
        let ws_len = trimmed_end
            .bytes()
            .take_while(|b| *b == b' ' || *b == b'\t')
            .count();
        let (lead, rest) = trimmed_end.split_at(ws_len);
        let norm_lead = normalize_leading_whitespace(lead, tab_size, use_spaces);

        if rest.starts_with('#') || rest.starts_with('[') {
            out_lines.push(format!("{norm_lead}{rest}"));
            continue;
        }

        // 规范 `key=value`（仅在引号与注释外处理首个 `=`）
        let chars: Vec<char> = rest.chars().collect();
        let mut eq_idx: Option<usize> = None;
        let mut in_quote: Option<char> = None;
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if let Some(q) = in_quote {
                if q == '"' && c == '\\' && i + 1 < chars.len() {
                    i += 2;
                    continue;
                }
                if c == q {
                    in_quote = None;
                }
            } else if c == '"' || c == '\'' {
                in_quote = Some(c);
            } else if c == '#' {
                break;
            } else if c == '=' {
                eq_idx = Some(i);
                break;
            }
            i += 1;
        }

        if let Some(idx) = eq_idx {
            let key: String = chars[..idx].iter().collect::<String>().trim_end().to_string();
            let val: String = chars[idx + 1..]
                .iter()
                .collect::<String>()
                .trim_start()
                .to_string();
            out_lines.push(format!("{norm_lead}{key} = {val}"));
        } else {
            out_lines.push(format!("{norm_lead}{rest}"));
        }
    }
    finalize_lines(out_lines, 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_python_basic_operator_spacing() {
        let input = "a=1\nb=2\nprint（a+b）";
        let out = format_document_text(input, "python", 4, true);
        assert_eq!(out, "a = 1\nb = 2\nprint（a + b）\n");

        let input_ascii = "a=1\nb=2\nprint(a+b)";
        let out_ascii = format_document_text(input_ascii, "python", 4, true);
        assert_eq!(out_ascii, "a = 1\nb = 2\nprint(a + b)\n");
    }

    #[test]
    fn test_python_kwargs_annotations_slices_unary() {
        let input = "def foo(a=1,b:int=2,*args,**kwargs)->int:\n\treturn a+b+-1\n\ns=arr[1:3]+items[:-1]\nd={\"k\":1+2,\"fn\":lambda x=1:x*2}";
        let expected = "def foo(a=1, b: int = 2, *args, **kwargs) -> int:\n    return a + b + -1\n\ns = arr[1:3] + items[:-1]\nd = {\"k\": 1 + 2, \"fn\": lambda x=1: x * 2}\n";
        assert_eq!(format_document_text(input, "python", 4, true), expected);
    }

    #[test]
    fn test_python_strings_comments_numbers_and_keywords() {
        let input = "x=1e-5+0x1a-2#inline\ns=\"a+b=c\"\nm=\"\"\"line1\na=1\n\"\"\"\nif(x>0)and not(y==1):\n\tfrom . import mod";
        let expected = "x = 1e-5 + 0x1a - 2  #inline\ns = \"a+b=c\"\nm = \"\"\"line1\na=1\n\"\"\"\nif (x > 0) and not (y == 1):\n    from . import mod\n";
        assert_eq!(format_document_text(input, "python", 4, true), expected);
    }

    #[test]
    fn test_python_positional_only_and_matrix_mul() {
        let input = "@dec\ndef f(a,/,b):\n    return a@b";
        let expected = "@dec\ndef f(a, /, b):\n    return a @ b\n";
        assert_eq!(format_document_text(input, "python", 4, true), expected);
    }

    #[test]
    fn test_c_family_formatting() {
        let js = "function add(a,b){\nreturn a+b;\n}";
        assert_eq!(
            format_document_text(js, "javascript", 2, true),
            "function add(a, b) {\n  return a + b;\n}\n"
        );

        let rust = "fn main(){\nlet x:Vec<Vec<i32>>=Vec::new();\nlet z:Vec<i32>=Vec::new();\nlet y=1+2;\nif(y > 0 && y>=1){\nreturn;\n}\n}";
        assert_eq!(
            format_document_text(rust, "rust", 4, true),
            "fn main() {\n    let x: Vec<Vec<i32>> = Vec::new();\n    let z: Vec<i32> = Vec::new();\n    let y = 1 + 2;\n    if (y > 0 && y >= 1) {\n        return;\n    }\n}\n"
        );
    }

    #[test]
    fn test_json_uses_tab_size() {
        let json = "{\"a\":1,\"b\":[2,3]}";
        assert_eq!(
            format_document_text(json, "json", 4, true),
            "{\n    \"a\": 1,\n    \"b\": [\n        2,\n        3\n    ]\n}\n"
        );
    }
}
