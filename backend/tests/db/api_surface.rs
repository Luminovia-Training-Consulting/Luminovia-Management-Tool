//! Ported from `scripts/api-surface-db-tests.mjs` (plus `scripts/code-integrity.mjs`
//! and `scripts/native-rpc-catalogue.mjs`).
//! Binds compiler-discovered frontend RPCs to a freshly migrated test database.
//! Checks execution grants, RLS and separation of the public API from private implementations.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::qa::QaError;
use crate::qa::contracts::ContractValidator;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::require_portal_test_mode;
use crate::qa::util::{random_uuid, repo_root};

const PORTAL_CONTRACT_JSON: &str = include_str!("../../src/contracts/portal.json");

const LEGACY_HANDOVER_OPERATIONS: &[&str] = &[
    "job_waitlist",
    "my_job_waitlist",
    "set_job_waitlist",
    "replacement_marketplace",
    "replacement_assignments",
    "request_replacement",
    "claim_replacement",
    "cancel_replacement",
    "job_substitutions",
    "substitution_candidates",
    "propose_job_substitution",
    "respond_job_substitution",
];

// ---------------------------------------------------------------------------
// Frontend TypeScript RPC scanner (mirrors `scanFrontendRpcReferences`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
struct ArgumentShape {
    required: Vec<String>,
    possible: Vec<String>,
}

#[derive(Debug, Clone)]
struct RpcReference {
    name: String,
    file: String,
    line: usize,
    argument_shapes: Vec<Option<ArgumentShape>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum TokKind {
    Ident(String),
    Str(String),
    Num,
    Spread,
    Punct(char),
}

#[derive(Debug, Clone)]
struct Token {
    kind: TokKind,
    line: usize,
}

fn is_regex_prev(prev: Option<&TokKind>) -> bool {
    match prev {
        None => true,
        Some(TokKind::Num | TokKind::Str(_)) => false,
        Some(TokKind::Punct(c)) => !matches!(c, ')' | ']' | '}'),
        Some(TokKind::Spread) => true,
        Some(TokKind::Ident(kw)) => matches!(
            kw.as_str(),
            "return"
                | "throw"
                | "typeof"
                | "void"
                | "delete"
                | "await"
                | "yield"
                | "case"
                | "in"
                | "instanceof"
                | "of"
                | "else"
                | "default"
                | "new"
                | "export"
        ),
    }
}

fn tokenize_ts(src: &str) -> Vec<Token> {
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut line = 1_usize;
    let mut tokens = Vec::new();
    let mut brace_stack: Vec<usize> = Vec::new();

    while i < len {
        let b = bytes[i];
        if b == b'\n' {
            line += 1;
            i += 1;
            continue;
        }
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                if bytes[i] == b'\n' {
                    line += 1;
                }
                i += 1;
            }
            i = (i + 2).min(len);
            continue;
        }
        if b == b'/' && is_regex_prev(tokens.last().map(|t: &Token| &t.kind)) {
            i += 1;
            let mut in_class = false;
            while i < len {
                let c = bytes[i];
                if c == b'\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if c == b'[' {
                    in_class = true;
                } else if c == b']' {
                    in_class = false;
                } else if c == b'/' && !in_class {
                    i += 1;
                    break;
                } else if c == b'\n' {
                    line += 1;
                    break;
                }
                i += 1;
            }
            while i < len && bytes[i].is_ascii_alphabetic() {
                i += 1;
            }
            tokens.push(Token {
                kind: TokKind::Num,
                line,
            });
            continue;
        }
        if b == b'\'' || b == b'"' {
            let quote = b;
            let start_line = line;
            i += 1;
            let mut val = String::new();
            while i < len {
                let c = bytes[i];
                if c == b'\\' && i + 1 < len {
                    let esc = bytes[i + 1];
                    match esc {
                        b'n' => val.push('\n'),
                        b'r' => val.push('\r'),
                        b't' => val.push('\t'),
                        _ => val.push(esc as char),
                    }
                    if esc == b'\n' {
                        line += 1;
                    }
                    i += 2;
                    continue;
                }
                if c == quote {
                    i += 1;
                    break;
                }
                if c == b'\n' {
                    line += 1;
                }
                let ch = src[i..].chars().next().expect("valid utf8 char");
                val.push(ch);
                i += ch.len_utf8();
            }
            tokens.push(Token {
                kind: TokKind::Str(val),
                line: start_line,
            });
            continue;
        }
        if b == b'`' {
            let start_line = line;
            i += 1;
            let mut val = String::new();
            let mut has_expr = false;
            while i < len {
                let c = bytes[i];
                if c == b'\\' && i + 1 < len {
                    let esc = bytes[i + 1];
                    val.push(esc as char);
                    if esc == b'\n' {
                        line += 1;
                    }
                    i += 2;
                    continue;
                }
                if c == b'$' && i + 1 < len && bytes[i + 1] == b'{' {
                    has_expr = true;
                    i += 2;
                    brace_stack.push(1);
                    break;
                }
                if c == b'`' {
                    i += 1;
                    break;
                }
                if c == b'\n' {
                    line += 1;
                }
                let ch = src[i..].chars().next().expect("valid utf8 char");
                val.push(ch);
                i += ch.len_utf8();
            }
            if !has_expr {
                tokens.push(Token {
                    kind: TokKind::Str(val),
                    line: start_line,
                });
            }
            continue;
        }
        if b == b'}' && !brace_stack.is_empty() {
            let top = brace_stack.last_mut().expect("non-empty");
            *top -= 1;
            if *top == 0 {
                brace_stack.pop();
                i += 1;
                while i < len {
                    let c = bytes[i];
                    if c == b'\\' && i + 1 < len {
                        if bytes[i + 1] == b'\n' {
                            line += 1;
                        }
                        i += 2;
                        continue;
                    }
                    if c == b'$' && i + 1 < len && bytes[i + 1] == b'{' {
                        i += 2;
                        brace_stack.push(1);
                        break;
                    }
                    if c == b'`' {
                        i += 1;
                        break;
                    }
                    if c == b'\n' {
                        line += 1;
                    }
                    let ch = src[i..].chars().next().expect("valid utf8 char");
                    i += ch.len_utf8();
                }
                continue;
            }
        }
        if b == b'{' && !brace_stack.is_empty() {
            *brace_stack.last_mut().expect("non-empty") += 1;
        }
        if b == b'.' && i + 2 < len && bytes[i + 1] == b'.' && bytes[i + 2] == b'.' {
            tokens.push(Token {
                kind: TokKind::Spread,
                line,
            });
            i += 3;
            continue;
        }
        if b.is_ascii_digit() {
            let start_line = line;
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'.')
            {
                i += 1;
            }
            tokens.push(Token {
                kind: TokKind::Num,
                line: start_line,
            });
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' || b == b'$' {
            let start = i;
            let start_line = line;
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'$')
            {
                i += 1;
            }
            tokens.push(Token {
                kind: TokKind::Ident(src[start..i].to_owned()),
                line: start_line,
            });
            continue;
        }
        tokens.push(Token {
            kind: TokKind::Punct(b as char),
            line,
        });
        i += 1;
    }
    tokens
}

fn find_matching(tokens: &[Token], open_idx: usize, open: char, close: char) -> Option<usize> {
    let mut depth = 0_usize;
    for (idx, tok) in tokens.iter().enumerate().skip(open_idx) {
        match tok.kind {
            TokKind::Punct(c) if c == open => depth += 1,
            TokKind::Punct(c) if c == close => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(idx);
                }
            }
            _ => {}
        }
    }
    None
}

fn split_top_level_commas(tokens: &[Token]) -> Vec<(usize, usize)> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut paren = 0_usize;
    let mut brace = 0_usize;
    let mut bracket = 0_usize;
    for (idx, tok) in tokens.iter().enumerate() {
        match tok.kind {
            TokKind::Punct('(') => paren += 1,
            TokKind::Punct(')') => paren = paren.saturating_sub(1),
            TokKind::Punct('{') => brace += 1,
            TokKind::Punct('}') => brace = brace.saturating_sub(1),
            TokKind::Punct('[') => bracket += 1,
            TokKind::Punct(']') => bracket = bracket.saturating_sub(1),
            TokKind::Punct(',') if paren == 0 && brace == 0 && bracket == 0 => {
                parts.push((start, idx));
                start = idx + 1;
            }
            _ => {}
        }
    }
    if start < tokens.len() {
        parts.push((start, tokens.len()));
    }
    parts
}

fn split_param_commas(tokens: &[Token]) -> Vec<(usize, usize)> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut paren = 0_usize;
    let mut brace = 0_usize;
    let mut bracket = 0_usize;
    let mut angle = 0_usize;
    for (idx, tok) in tokens.iter().enumerate() {
        match tok.kind {
            TokKind::Punct('(') => paren += 1,
            TokKind::Punct(')') => paren = paren.saturating_sub(1),
            TokKind::Punct('{') => brace += 1,
            TokKind::Punct('}') => brace = brace.saturating_sub(1),
            TokKind::Punct('[') => bracket += 1,
            TokKind::Punct(']') => bracket = bracket.saturating_sub(1),
            TokKind::Punct('<') => angle += 1,
            TokKind::Punct('>')
                if !idx
                    .checked_sub(1)
                    .is_some_and(|p| tokens[p].kind == TokKind::Punct('=')) =>
            {
                angle = angle.saturating_sub(1);
            }
            TokKind::Punct(',') if paren == 0 && brace == 0 && bracket == 0 && angle == 0 => {
                parts.push((start, idx));
                start = idx + 1;
            }
            _ => {}
        }
    }
    if start < tokens.len() {
        parts.push((start, tokens.len()));
    }
    parts
}

#[derive(Debug, Clone)]
struct ParamSpec {
    names: Vec<String>,
    type_tokens: Vec<Token>,
}

#[derive(Debug, Clone)]
struct FunctionDecl {
    name: Option<String>,
    exported: bool,
    params: Vec<ParamSpec>,
    body_start: usize,
    body_end: usize,
}

fn fn_kw_is_exported(tokens: &[Token], fn_idx: usize) -> bool {
    if fn_idx >= 1 && matches!(&tokens[fn_idx - 1].kind, TokKind::Ident(k) if k == "export") {
        return true;
    }
    fn_idx >= 2
        && matches!(&tokens[fn_idx - 1].kind, TokKind::Ident(k) if k == "async")
        && matches!(&tokens[fn_idx - 2].kind, TokKind::Ident(k) if k == "export")
}

fn var_decl_is_exported(tokens: &[Token], name_idx: usize) -> bool {
    name_idx >= 2
        && matches!(&tokens[name_idx - 1].kind, TokKind::Ident(k) if k == "const" || k == "let")
        && matches!(&tokens[name_idx - 2].kind, TokKind::Ident(k) if k == "export")
}

fn parse_param_spec(slice: &[Token]) -> ParamSpec {
    let mut names = Vec::new();
    let mut i = 0;
    while i < slice.len() {
        if matches!(slice[i].kind, TokKind::Punct('{')) {
            if let Some(close) = find_matching(slice, i, '{', '}') {
                for part in split_top_level_commas(&slice[i + 1..close]) {
                    let sub = &slice[i + 1 + part.0..i + 1 + part.1];
                    if let Some(Token {
                        kind: TokKind::Ident(id),
                        ..
                    }) = sub.first()
                    {
                        if let Some(colon_pos) =
                            sub.iter().position(|t| t.kind == TokKind::Punct(':'))
                        {
                            if let Some(Token {
                                kind: TokKind::Ident(alias),
                                ..
                            }) = sub.get(colon_pos + 1)
                            {
                                names.push(alias.clone());
                            } else {
                                names.push(id.clone());
                            }
                        } else {
                            names.push(id.clone());
                        }
                    }
                }
                i = close + 1;
                break;
            }
        } else if let TokKind::Ident(ref id) = slice[i].kind {
            names.push(id.clone());
            i += 1;
            break;
        }
        i += 1;
    }
    let mut type_tokens = Vec::new();
    if i < slice.len() && slice[i].kind == TokKind::Punct(':') {
        let mut angle = 0_usize;
        let mut paren = 0_usize;
        let mut brace = 0_usize;
        let mut bracket = 0_usize;
        let mut j = i + 1;
        while j < slice.len() {
            match slice[j].kind {
                TokKind::Punct('<') => angle += 1,
                TokKind::Punct('>') => angle = angle.saturating_sub(1),
                TokKind::Punct('(') => paren += 1,
                TokKind::Punct(')') => paren = paren.saturating_sub(1),
                TokKind::Punct('{') => brace += 1,
                TokKind::Punct('}') => brace = brace.saturating_sub(1),
                TokKind::Punct('[') => bracket += 1,
                TokKind::Punct(']') => bracket = bracket.saturating_sub(1),
                TokKind::Punct('=') if angle == 0 && paren == 0 && brace == 0 && bracket == 0 => {
                    break;
                }
                _ => {}
            }
            type_tokens.push(slice[j].clone());
            j += 1;
        }
    }
    ParamSpec { names, type_tokens }
}

fn is_asi_boundary(prev: &Token, cur: &Token) -> bool {
    if cur.line <= prev.line {
        return false;
    }
    let prev_continues = match &prev.kind {
        TokKind::Punct(c) => matches!(
            c,
            '.' | '?' | ':' | '|' | '&' | '+' | '-' | '*' | '/' | '%' | '=' | '!' | '<' | '>' | ','
        ),
        TokKind::Ident(id) => matches!(
            id.as_str(),
            "return"
                | "await"
                | "typeof"
                | "void"
                | "new"
                | "yield"
                | "throw"
                | "as"
                | "in"
                | "instanceof"
                | "satisfies"
                | "else"
                | "case"
        ),
        _ => false,
    };
    if prev_continues {
        return false;
    }
    let cur_continues = match &cur.kind {
        TokKind::Punct(c) => matches!(
            c,
            '.' | '?'
                | ':'
                | '|'
                | '&'
                | '+'
                | '-'
                | '*'
                | '/'
                | '%'
                | '='
                | '!'
                | '<'
                | '>'
                | '['
                | '('
        ),
        TokKind::Ident(id) => {
            matches!(
                id.as_str(),
                "as" | "in" | "instanceof" | "satisfies" | "else"
            )
        }
        _ => false,
    };
    !cur_continues
}

fn collect_functions(tokens: &[Token]) -> Vec<FunctionDecl> {
    let mut out = Vec::new();
    let len = tokens.len();
    let mut i = 0;
    while i < len {
        // `function [name](params) { body }`
        if let TokKind::Ident(ref kw) = tokens[i].kind
            && kw == "function"
        {
            let exported = fn_kw_is_exported(tokens, i);
            let mut j = i + 1;
            let name = if let Some(Token {
                kind: TokKind::Ident(fn_name),
                ..
            }) = tokens.get(j)
            {
                j += 1;
                Some(fn_name.clone())
            } else {
                None
            };
            if j < len && tokens[j].kind == TokKind::Punct('<') {
                let mut angle = 1_usize;
                j += 1;
                while j < len && angle > 0 {
                    if tokens[j].kind == TokKind::Punct('<') {
                        angle += 1;
                    } else if tokens[j].kind == TokKind::Punct('>') {
                        angle -= 1;
                    }
                    j += 1;
                }
            }
            if j < len
                && tokens[j].kind == TokKind::Punct('(')
                && let Some(close_p) = find_matching(tokens, j, '(', ')')
            {
                let params = split_param_commas(&tokens[j + 1..close_p])
                    .into_iter()
                    .map(|(s, e)| parse_param_spec(&tokens[j + 1 + s..j + 1 + e]))
                    .collect();
                let mut k = close_p + 1;
                while k < len && tokens[k].kind != TokKind::Punct('{') {
                    if tokens[k].kind == TokKind::Punct(';') {
                        break;
                    }
                    k += 1;
                }
                if k < len
                    && tokens[k].kind == TokKind::Punct('{')
                    && let Some(close_b) = find_matching(tokens, k, '{', '}')
                {
                    out.push(FunctionDecl {
                        name,
                        exported,
                        params,
                        body_start: k,
                        body_end: close_b + 1,
                    });
                }
            }
        }
        // `(params) => ...` (optionally preceded by `const name = [async]`)
        if tokens[i].kind == TokKind::Punct('(')
            && let Some(close_p) = find_matching(tokens, i, '(', ')')
        {
            let mut k = close_p + 1;
            if k < len && tokens[k].kind == TokKind::Punct(':') {
                let mut paren = 0_usize;
                let mut brace = 0_usize;
                let mut bracket = 0_usize;
                while k < len {
                    match tokens[k].kind {
                        TokKind::Punct('(') => paren += 1,
                        TokKind::Punct(')') => paren = paren.saturating_sub(1),
                        TokKind::Punct('{') => brace += 1,
                        TokKind::Punct('}') => brace = brace.saturating_sub(1),
                        TokKind::Punct('[') => bracket += 1,
                        TokKind::Punct(']') => bracket = bracket.saturating_sub(1),
                        TokKind::Punct('=')
                            if paren == 0
                                && brace == 0
                                && bracket == 0
                                && tokens
                                    .get(k + 1)
                                    .is_some_and(|t| t.kind == TokKind::Punct('>')) =>
                        {
                            break;
                        }
                        TokKind::Punct(';') if paren == 0 && brace == 0 && bracket == 0 => break,
                        _ => {}
                    }
                    k += 1;
                }
            }
            if k + 1 < len
                && tokens[k].kind == TokKind::Punct('=')
                && tokens[k + 1].kind == TokKind::Punct('>')
            {
                let mut name = None;
                let mut exported = false;
                if i >= 2
                    && tokens[i - 1].kind == TokKind::Punct('=')
                    && let TokKind::Ident(ref vname) = tokens[i - 2].kind
                {
                    name = Some(vname.clone());
                    exported = var_decl_is_exported(tokens, i - 2);
                } else if i >= 3
                    && matches!(&tokens[i - 1].kind, TokKind::Ident(a) if a == "async")
                    && tokens[i - 2].kind == TokKind::Punct('=')
                    && let TokKind::Ident(ref vname) = tokens[i - 3].kind
                {
                    name = Some(vname.clone());
                    exported = var_decl_is_exported(tokens, i - 3);
                }
                let params = split_param_commas(&tokens[i + 1..close_p])
                    .into_iter()
                    .map(|(s, e)| parse_param_spec(&tokens[i + 1 + s..i + 1 + e]))
                    .collect();
                let body_start = k + 2;
                let body_end = if body_start < len && tokens[body_start].kind == TokKind::Punct('{')
                {
                    find_matching(tokens, body_start, '{', '}')
                        .map(|c| c + 1)
                        .unwrap_or(body_start)
                } else {
                    let mut end = body_start;
                    let mut paren = 0_usize;
                    let mut brace = 0_usize;
                    let mut bracket = 0_usize;
                    while end < len {
                        if paren == 0
                            && brace == 0
                            && bracket == 0
                            && end > body_start
                            && is_asi_boundary(&tokens[end - 1], &tokens[end])
                        {
                            break;
                        }
                        match tokens[end].kind {
                            TokKind::Punct('(') => paren += 1,
                            TokKind::Punct(')') => {
                                if paren == 0 {
                                    break;
                                }
                                paren -= 1;
                            }
                            TokKind::Punct('{') => brace += 1,
                            TokKind::Punct('}') => {
                                if brace == 0 {
                                    break;
                                }
                                brace -= 1;
                            }
                            TokKind::Punct('[') => bracket += 1,
                            TokKind::Punct(']') => {
                                if bracket == 0 {
                                    break;
                                }
                                bracket -= 1;
                            }
                            TokKind::Punct(';' | ',')
                                if paren == 0 && brace == 0 && bracket == 0 =>
                            {
                                break;
                            }
                            _ => {}
                        }
                        end += 1;
                    }
                    end
                };
                if body_end > body_start {
                    out.push(FunctionDecl {
                        name,
                        exported,
                        params,
                        body_start,
                        body_end,
                    });
                }
            }
        }
        i += 1;
    }
    out
}

fn collect_type_defs(tokens: &[Token]) -> BTreeMap<String, Vec<Token>> {
    let mut map = BTreeMap::new();
    let len = tokens.len();
    let mut i = 0;
    while i + 3 < len {
        if let TokKind::Ident(ref kw) = tokens[i].kind
            && (kw == "type" || kw == "interface")
            && let TokKind::Ident(ref name) = tokens[i + 1].kind
        {
            if kw == "type" {
                let mut eq = i + 2;
                while eq < len && tokens[eq].kind != TokKind::Punct('=') {
                    if tokens[eq].kind == TokKind::Punct(';') {
                        break;
                    }
                    eq += 1;
                }
                if eq < len && tokens[eq].kind == TokKind::Punct('=') {
                    let mut end = eq + 1;
                    let mut brace = 0_usize;
                    let mut paren = 0_usize;
                    let mut bracket = 0_usize;
                    while end < len {
                        match tokens[end].kind {
                            TokKind::Punct('{') => brace += 1,
                            TokKind::Punct('}') => brace = brace.saturating_sub(1),
                            TokKind::Punct('(') => paren += 1,
                            TokKind::Punct(')') => paren = paren.saturating_sub(1),
                            TokKind::Punct('[') => bracket += 1,
                            TokKind::Punct(']') => bracket = bracket.saturating_sub(1),
                            TokKind::Punct(';') if brace == 0 && paren == 0 && bracket == 0 => {
                                break;
                            }
                            _ => {}
                        }
                        end += 1;
                    }
                    map.insert(name.clone(), tokens[eq + 1..end].to_vec());
                }
            } else if tokens[i + 2].kind == TokKind::Punct('{')
                && let Some(close) = find_matching(tokens, i + 2, '{', '}')
            {
                map.insert(name.clone(), tokens[i + 2..=close].to_vec());
            }
        }
        i += 1;
    }
    map
}

#[derive(Debug, Clone)]
struct CallSite {
    callee_name: String,
    is_direct_rpc: bool,
    start_idx: usize,
    line: usize,
    args: Vec<(usize, usize)>,
}

fn collect_calls(tokens: &[Token]) -> Vec<CallSite> {
    let mut calls = Vec::new();
    let len = tokens.len();
    for i in 0..len {
        if tokens[i].kind != TokKind::Punct('(') || i == 0 {
            continue;
        }
        // Skip function/method declarations (`function foo(...)` or `foo(...) {` or `(...) =>`).
        if let Some(close_p) = find_matching(tokens, i, '(', ')') {
            if close_p + 1 < len
                && ((tokens[close_p + 1].kind == TokKind::Punct('=')
                    && tokens
                        .get(close_p + 2)
                        .is_some_and(|t| t.kind == TokKind::Punct('>')))
                    || tokens[close_p + 1].kind == TokKind::Punct('{'))
            {
                continue;
            }
            if i >= 2 && matches!(&tokens[i - 2].kind, TokKind::Ident(kw) if kw == "function") {
                continue;
            }
            // Also skip generic call `fn<T>(...)` where `<...>` sits before `(`.
            let mut name_idx = i - 1;
            if tokens[name_idx].kind == TokKind::Punct('>') {
                let mut depth = 1_usize;
                while name_idx > 0 && depth > 0 {
                    name_idx -= 1;
                    if tokens[name_idx].kind == TokKind::Punct('>') {
                        depth += 1;
                    } else if tokens[name_idx].kind == TokKind::Punct('<') {
                        depth -= 1;
                    }
                }
                if name_idx == 0 {
                    continue;
                }
                name_idx -= 1;
            }
            let TokKind::Ident(ref callee_name) = tokens[name_idx].kind else {
                continue;
            };
            let is_direct_rpc = callee_name == "rpc"
                && name_idx >= 1
                && tokens[name_idx - 1].kind == TokKind::Punct('.');
            if is_direct_rpc || (name_idx == 0 || tokens[name_idx - 1].kind != TokKind::Punct('.'))
            {
                let args = split_top_level_commas(&tokens[i + 1..close_p])
                    .into_iter()
                    .map(|(s, e)| (i + 1 + s, i + 1 + e))
                    .collect();
                // For `foo().rpc(...)`, start_idx is `name_idx - 1` or `i` (line matches call).
                calls.push(CallSite {
                    callee_name: callee_name.clone(),
                    is_direct_rpc,
                    start_idx: name_idx,
                    line: tokens[name_idx].line,
                    args,
                });
            }
        }
    }
    calls
}

#[derive(Debug, Clone, Copy)]
struct WrapperSpec {
    name_idx: usize,
    body_param_idx: Option<usize>,
}

fn slice_single_ident(slice: &[Token]) -> Option<&str> {
    if slice.len() == 1
        && let TokKind::Ident(ref id) = slice[0].kind
    {
        return Some(id.as_str());
    }
    None
}

fn strip_parens_and_as(mut slice: &[Token]) -> &[Token] {
    loop {
        if slice.len() >= 2
            && slice.first().is_some_and(|t| t.kind == TokKind::Punct('('))
            && find_matching(slice, 0, '(', ')') == Some(slice.len() - 1)
        {
            slice = &slice[1..slice.len() - 1];
            continue;
        }
        // Strip trailing `as ...` at top level.
        let mut paren = 0_usize;
        let mut brace = 0_usize;
        let mut bracket = 0_usize;
        let mut as_pos = None;
        for (idx, tok) in slice.iter().enumerate() {
            match tok.kind {
                TokKind::Punct('(') => paren += 1,
                TokKind::Punct(')') => paren = paren.saturating_sub(1),
                TokKind::Punct('{') => brace += 1,
                TokKind::Punct('}') => brace = brace.saturating_sub(1),
                TokKind::Punct('[') => bracket += 1,
                TokKind::Punct(']') => bracket = bracket.saturating_sub(1),
                TokKind::Ident(ref id)
                    if id == "as" && paren == 0 && brace == 0 && bracket == 0 =>
                {
                    as_pos = Some(idx);
                    break;
                }
                _ => {}
            }
        }
        if let Some(pos) = as_pos {
            slice = &slice[..pos];
            continue;
        }
        break;
    }
    slice
}

fn extract_strings_from_expr(expr: &[Token]) -> Vec<String> {
    let expr = strip_parens_and_as(expr);
    if expr.len() == 1
        && let TokKind::Str(ref s) = expr[0].kind
    {
        return vec![s.clone()];
    }
    // Check for ternary `... ? branch1 : branch2` at top level.
    let mut paren = 0_usize;
    let mut brace = 0_usize;
    let mut bracket = 0_usize;
    let mut q_pos = None;
    for (idx, tok) in expr.iter().enumerate() {
        match tok.kind {
            TokKind::Punct('(') => paren += 1,
            TokKind::Punct(')') => paren = paren.saturating_sub(1),
            TokKind::Punct('{') => brace += 1,
            TokKind::Punct('}') => brace = brace.saturating_sub(1),
            TokKind::Punct('[') => bracket += 1,
            TokKind::Punct(']') => bracket = bracket.saturating_sub(1),
            TokKind::Punct('?') if paren == 0 && brace == 0 && bracket == 0 => {
                q_pos = Some(idx);
                break;
            }
            _ => {}
        }
    }
    if let Some(qp) = q_pos {
        let mut q_depth = 0_usize;
        paren = 0;
        brace = 0;
        bracket = 0;
        let mut colon_pos = None;
        for (idx, tok) in expr.iter().enumerate().skip(qp + 1) {
            match tok.kind {
                TokKind::Punct('(') => paren += 1,
                TokKind::Punct(')') => paren = paren.saturating_sub(1),
                TokKind::Punct('{') => brace += 1,
                TokKind::Punct('}') => brace = brace.saturating_sub(1),
                TokKind::Punct('[') => bracket += 1,
                TokKind::Punct(']') => bracket = bracket.saturating_sub(1),
                TokKind::Punct('?') if paren == 0 && brace == 0 && bracket == 0 => q_depth += 1,
                TokKind::Punct(':') if paren == 0 && brace == 0 && bracket == 0 => {
                    if q_depth == 0 {
                        colon_pos = Some(idx);
                        break;
                    }
                    q_depth -= 1;
                }
                _ => {}
            }
        }
        if let Some(cp) = colon_pos {
            let mut out = extract_strings_from_expr(&expr[qp + 1..cp]);
            out.extend(extract_strings_from_expr(&expr[cp + 1..]));
            return out;
        }
    }
    // Check for indexed map lookup `({ key: ["rpc_name", ...], ... } as const)[idx]`
    if expr.last().is_some_and(|t| t.kind == TokKind::Punct(']')) {
        let mut bracket = 0_usize;
        let mut open_br = None;
        for (idx, tok) in expr.iter().enumerate().rev() {
            match tok.kind {
                TokKind::Punct(']') => bracket += 1,
                TokKind::Punct('[') => {
                    bracket -= 1;
                    if bracket == 0 {
                        open_br = Some(idx);
                        break;
                    }
                }
                _ => {}
            }
        }
        if let Some(ob) = open_br {
            let map_slice = strip_parens_and_as(&expr[..ob]);
            if map_slice
                .first()
                .is_some_and(|t| t.kind == TokKind::Punct('{'))
                && find_matching(map_slice, 0, '{', '}') == Some(map_slice.len() - 1)
            {
                let mut out = Vec::new();
                for (s, e) in split_top_level_commas(&map_slice[1..map_slice.len() - 1]) {
                    let item = &map_slice[1 + s..1 + e];
                    if let Some(colon) = item.iter().position(|t| t.kind == TokKind::Punct(':')) {
                        let val = strip_parens_and_as(&item[colon + 1..]);
                        if val.first().is_some_and(|t| t.kind == TokKind::Punct('['))
                            && let Some(Token {
                                kind: TokKind::Str(s),
                                ..
                            }) = val.get(1)
                        {
                            out.push(s.clone());
                        }
                    }
                }
                if !out.is_empty() {
                    return out;
                }
            }
        }
    }
    Vec::new()
}

fn extract_strings_from_type(
    type_tokens: &[Token],
    field: Option<&str>,
    type_defs: &BTreeMap<String, Vec<Token>>,
    depth: usize,
) -> Vec<String> {
    if depth > 8 {
        return Vec::new();
    }
    let slice = strip_parens_and_as(type_tokens);
    if let Some(field_name) = field {
        if slice.first().is_some_and(|t| t.kind == TokKind::Punct('{'))
            && let Some(close) = find_matching(slice, 0, '{', '}')
        {
            let inner = &slice[1..close];
            let mut i = 0;
            while i < inner.len() {
                if let TokKind::Ident(ref k) = inner[i].kind
                    && k == field_name
                    && inner
                        .get(i + 1)
                        .is_some_and(|t| t.kind == TokKind::Punct(':'))
                {
                    let start = i + 2;
                    let mut end = start;
                    let mut brace = 0_usize;
                    let mut paren = 0_usize;
                    while end < inner.len() {
                        match inner[end].kind {
                            TokKind::Punct('{') => brace += 1,
                            TokKind::Punct('}') => brace = brace.saturating_sub(1),
                            TokKind::Punct('(') => paren += 1,
                            TokKind::Punct(')') => paren = paren.saturating_sub(1),
                            TokKind::Punct(';' | ',') if brace == 0 && paren == 0 => break,
                            _ => {}
                        }
                        end += 1;
                    }
                    return extract_strings_from_type(
                        &inner[start..end],
                        None,
                        type_defs,
                        depth + 1,
                    );
                }
                i += 1;
            }
        }
        if let Some(id) = slice_single_ident(slice)
            && let Some(def) = type_defs.get(id)
        {
            return extract_strings_from_type(def, Some(field_name), type_defs, depth + 1);
        }
        return Vec::new();
    }
    if let Some(id) = slice_single_ident(slice)
        && let Some(def) = type_defs.get(id)
    {
        return extract_strings_from_type(def, None, type_defs, depth + 1);
    }
    // Union of string literals `"a" | "b"`.
    let mut out = Vec::new();
    for tok in slice {
        if let TokKind::Str(ref s) = tok.kind {
            out.push(s.clone());
        }
    }
    out
}

fn resolve_name_arg(
    tokens: &[Token],
    arg_slice: &[Token],
    fn_decls: &[FunctionDecl],
    call_start: usize,
    type_defs: &BTreeMap<String, Vec<Token>>,
) -> Vec<String> {
    let direct = extract_strings_from_expr(arg_slice);
    if !direct.is_empty() {
        return direct;
    }
    let Some(ident) = slice_single_ident(strip_parens_and_as(arg_slice)) else {
        return Vec::new();
    };
    // Search enclosing function parameters for type annotations (`{ operation }: AssignmentAttempt`).
    for decl in fn_decls.iter().rev() {
        if call_start >= decl.body_start && call_start < decl.body_end {
            for param in &decl.params {
                if param.names.iter().any(|n| n == ident) && !param.type_tokens.is_empty() {
                    let is_destructured = param.names.len() > 1
                        || tokens[decl.body_start.saturating_sub(20)..decl.body_start]
                            .iter()
                            .any(|t| t.kind == TokKind::Punct('{'));
                    let by_field = if is_destructured {
                        extract_strings_from_type(&param.type_tokens, Some(ident), type_defs, 0)
                    } else {
                        Vec::new()
                    };
                    if !by_field.is_empty() {
                        return by_field;
                    }
                    let direct_type =
                        extract_strings_from_type(&param.type_tokens, None, type_defs, 0);
                    if !direct_type.is_empty() {
                        return direct_type;
                    }
                }
            }
        }
    }
    // Search backwards for `const ident = ...` or `const [ident, ...] = ...` in file.
    let mut i = call_start;
    while i > 0 {
        i -= 1;
        if let TokKind::Ident(ref kw) = tokens[i].kind
            && (kw == "const" || kw == "let")
        {
            if let Some(Token {
                kind: TokKind::Ident(vname),
                ..
            }) = tokens.get(i + 1)
                && vname == ident
                && tokens
                    .get(i + 2)
                    .is_some_and(|t| t.kind == TokKind::Punct('='))
            {
                let mut end = i + 3;
                let mut brace = 0_usize;
                let mut paren = 0_usize;
                let mut bracket = 0_usize;
                while end < call_start {
                    match tokens[end].kind {
                        TokKind::Punct('{') => brace += 1,
                        TokKind::Punct('}') => brace = brace.saturating_sub(1),
                        TokKind::Punct('(') => paren += 1,
                        TokKind::Punct(')') => paren = paren.saturating_sub(1),
                        TokKind::Punct('[') => bracket += 1,
                        TokKind::Punct(']') => bracket = bracket.saturating_sub(1),
                        TokKind::Punct(';') if brace == 0 && paren == 0 && bracket == 0 => break,
                        _ => {}
                    }
                    end += 1;
                }
                let found = extract_strings_from_expr(&tokens[i + 3..end]);
                if !found.is_empty() {
                    return found;
                }
            }
            if tokens
                .get(i + 1)
                .is_some_and(|t| t.kind == TokKind::Punct('['))
                && let Some(close_br) = find_matching(tokens, i + 1, '[', ']')
                && tokens[i + 2..close_br]
                    .iter()
                    .any(|t| matches!(&t.kind, TokKind::Ident(id) if id == ident))
                && tokens
                    .get(close_br + 1)
                    .is_some_and(|t| t.kind == TokKind::Punct('='))
            {
                let mut end = close_br + 2;
                let mut brace = 0_usize;
                let mut paren = 0_usize;
                let mut bracket = 0_usize;
                while end < call_start {
                    match tokens[end].kind {
                        TokKind::Punct('{') => brace += 1,
                        TokKind::Punct('}') => brace = brace.saturating_sub(1),
                        TokKind::Punct('(') => paren += 1,
                        TokKind::Punct(')') => paren = paren.saturating_sub(1),
                        TokKind::Punct('[') => bracket += 1,
                        TokKind::Punct(']') => bracket = bracket.saturating_sub(1),
                        TokKind::Punct(';') if brace == 0 && paren == 0 && bracket == 0 => break,
                        _ => {}
                    }
                    end += 1;
                }
                let found = extract_strings_from_expr(&tokens[close_br + 2..end]);
                if !found.is_empty() {
                    return found;
                }
            }
        }
    }
    Vec::new()
}

fn extract_object_keys(slice: &[Token]) -> Option<Vec<String>> {
    let slice = strip_parens_and_as(slice);
    if slice.is_empty()
        || (slice.len() == 1
            && matches!(&slice[0].kind, TokKind::Ident(id) if id == "null" || id == "undefined"))
    {
        return Some(Vec::new());
    }
    if !slice.first().is_some_and(|t| t.kind == TokKind::Punct('{'))
        || find_matching(slice, 0, '{', '}') != Some(slice.len() - 1)
    {
        return None;
    }
    let inner = &slice[1..slice.len() - 1];
    let mut keys = Vec::new();
    for (s, e) in split_top_level_commas(inner) {
        let prop = &inner[s..e];
        if prop.is_empty() {
            continue;
        }
        if prop.iter().any(|t| t.kind == TokKind::Spread) {
            return None;
        }
        match &prop[0].kind {
            TokKind::Ident(k) | TokKind::Str(k) => keys.push(k.clone()),
            _ => return None,
        }
    }
    keys.sort();
    keys.dedup();
    Some(keys)
}

fn resolve_body_shape(
    tokens: &[Token],
    body_slice: Option<&[Token]>,
    call_start: usize,
    scope_start: usize,
) -> Option<ArgumentShape> {
    let Some(slice) = body_slice else {
        return Some(ArgumentShape {
            required: Vec::new(),
            possible: Vec::new(),
        });
    };
    if let Some(keys) = extract_object_keys(slice) {
        return Some(ArgumentShape {
            required: keys.clone(),
            possible: keys,
        });
    }
    if let Some(ident) = slice_single_ident(strip_parens_and_as(slice)) {
        let mut i = call_start;
        while i > scope_start {
            i -= 1;
            if let TokKind::Ident(ref kw) = tokens[i].kind
                && (kw == "const" || kw == "let")
                && tokens
                    .get(i + 1)
                    .is_some_and(|t| matches!(&t.kind, TokKind::Ident(v) if v == ident))
            {
                if tokens
                    .get(i + 2)
                    .is_some_and(|t| t.kind == TokKind::Punct('='))
                {
                    if tokens
                        .get(i + 3)
                        .is_some_and(|t| t.kind == TokKind::Punct('{'))
                        && let Some(close) = find_matching(tokens, i + 3, '{', '}')
                        && let Some(keys) = extract_object_keys(&tokens[i + 3..=close])
                    {
                        return Some(ArgumentShape {
                            required: keys.clone(),
                            possible: keys,
                        });
                    }
                    break;
                } else if tokens
                    .get(i + 2)
                    .is_some_and(|t| t.kind == TokKind::Punct(':'))
                {
                    break;
                }
            }
        }
    }
    None
}

fn collect_source_files(
    dir: &Path,
    src_root: &Path,
    out: &mut Vec<PathBuf>,
) -> Result<(), QaError> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            collect_source_files(&path, src_root, out)?;
        } else {
            let rel = path
                .strip_prefix(src_root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let ext_ok = matches!(
                path.extension().and_then(|e| e.to_str()),
                Some("ts" | "tsx" | "js" | "jsx" | "mjs" | "vue")
            );
            let excluded = rel.starts_with("test/")
                || rel.contains("/test/")
                || rel.ends_with(".d.ts")
                || rel.contains(".test.")
                || rel.contains(".spec.");
            if ext_ok && !excluded {
                out.push(path);
            }
        }
    }
    Ok(())
}

/// Mask characters outside `<script ...>...</script>` blocks with spaces while
/// preserving newlines so TypeScript tokenization keeps exact `.vue` line numbers.
fn extract_vue_scripts(src: &str) -> String {
    let lower = src.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut in_script = false;
    let mut i = 0;
    let len = src.len();

    while i < len {
        if !in_script {
            if bytes[i] == b'<'
                && lower[i..].starts_with("<script")
                && lower
                    .as_bytes()
                    .get(i + 7)
                    .is_some_and(|b| b.is_ascii_whitespace() || *b == b'>')
                && let Some(gt_rel) = lower[i..].find('>')
            {
                let end_tag = i + gt_rel + 1;
                for ch in src[i..end_tag].chars() {
                    out.push(if ch == '\n' { '\n' } else { ' ' });
                }
                i = end_tag;
                if !lower[..end_tag].trim_end().ends_with("/>") {
                    in_script = true;
                }
                continue;
            }
            let ch = src[i..].chars().next().unwrap_or(' ');
            out.push(if ch == '\n' { '\n' } else { ' ' });
            i += ch.len_utf8();
        } else if bytes[i] == b'<'
            && lower[i..].starts_with("</script")
            && lower
                .as_bytes()
                .get(i + 8)
                .is_some_and(|b| b.is_ascii_whitespace() || *b == b'>')
            && let Some(gt_rel) = lower[i..].find('>')
        {
            let end_tag = i + gt_rel + 1;
            for ch in src[i..end_tag].chars() {
                out.push(if ch == '\n' { '\n' } else { ' ' });
            }
            i = end_tag;
            in_script = false;
        } else {
            let ch = src[i..].chars().next().unwrap_or(' ');
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

const RPC_CALLBACK_TYPES: &[&str] = &[
    "ScopedRpc",
    "ChatRpc",
    "NoticeRequest",
    "ForumRequest",
    "FinanceRequest",
];

fn collect_import_aliases(tokens: &[Token]) -> BTreeMap<String, String> {
    let mut aliases = BTreeMap::new();
    let len = tokens.len();
    let mut i = 0;
    while i < len {
        if matches!(&tokens[i].kind, TokKind::Ident(k) if k == "import") {
            let mut j = i + 1;
            if matches!(tokens.get(j).map(|t| &t.kind), Some(TokKind::Ident(k)) if k == "type") {
                i += 1;
                continue;
            }
            if j < len
                && tokens[j].kind == TokKind::Punct('{')
                && let Some(close) = find_matching(tokens, j, '{', '}')
            {
                for (s, e) in split_top_level_commas(&tokens[j + 1..close]) {
                    let item = &tokens[j + 1 + s..j + 1 + e];
                    if item.is_empty() {
                        continue;
                    }
                    if item.len() >= 2
                        && matches!(&item[0].kind, TokKind::Ident(k) if k == "type")
                        && matches!(&item[1].kind, TokKind::Ident(_))
                    {
                        continue;
                    }
                    match item {
                        [
                            Token {
                                kind: TokKind::Ident(orig),
                                ..
                            },
                        ] => {
                            aliases.insert(orig.clone(), orig.clone());
                        }
                        [
                            Token {
                                kind: TokKind::Ident(orig),
                                ..
                            },
                            Token {
                                kind: TokKind::Ident(as_kw),
                                ..
                            },
                            Token {
                                kind: TokKind::Ident(alias),
                                ..
                            },
                        ] if as_kw == "as" => {
                            aliases.insert(alias.clone(), orig.clone());
                        }
                        _ => {}
                    }
                }
                j = close;
            }
            i = j;
        }
        i += 1;
    }
    aliases
}

fn is_rpc_callback_type(type_tokens: &[Token]) -> bool {
    slice_single_ident(strip_parens_and_as(type_tokens))
        .is_some_and(|name| RPC_CALLBACK_TYPES.contains(&name))
}

struct ParsedFile {
    rel_path: String,
    tokens: Vec<Token>,
    functions: Vec<FunctionDecl>,
    local_fn_names: BTreeSet<String>,
    import_aliases: BTreeMap<String, String>,
    type_defs: BTreeMap<String, Vec<Token>>,
    calls: Vec<CallSite>,
}

fn resolve_wrapper(
    file_idx: usize,
    pf: &ParsedFile,
    callee: &str,
    start_idx: usize,
    local_wrappers: &BTreeMap<(usize, String), WrapperSpec>,
    exported_wrappers: &BTreeMap<String, WrapperSpec>,
) -> Option<WrapperSpec> {
    for decl in pf.functions.iter().rev() {
        if start_idx >= decl.body_start && start_idx < decl.body_end {
            for param in &decl.params {
                if param.names.iter().any(|n| n == callee) {
                    return is_rpc_callback_type(&param.type_tokens).then_some(WrapperSpec {
                        name_idx: 0,
                        body_param_idx: Some(1),
                    });
                }
            }
        }
    }
    if let Some(w) = local_wrappers.get(&(file_idx, callee.to_owned())) {
        return Some(*w);
    }
    if pf.local_fn_names.contains(callee) {
        return None;
    }
    if let Some(exported_name) = pf.import_aliases.get(callee) {
        return exported_wrappers.get(exported_name).copied();
    }
    None
}

fn scan_frontend_rpc_references(root: &Path) -> Result<Vec<RpcReference>, QaError> {
    let src_root = root.join("frontend/app");
    let mut files = Vec::new();
    collect_source_files(&src_root, &src_root, &mut files)?;
    files.sort();

    let mut parsed_files = Vec::with_capacity(files.len());
    for file in files {
        let raw = fs::read_to_string(&file)?;
        let content = if file.extension().and_then(|e| e.to_str()) == Some("vue") {
            extract_vue_scripts(&raw)
        } else {
            raw
        };
        let tokens = tokenize_ts(&content);
        let functions = collect_functions(&tokens);
        let local_fn_names = functions.iter().filter_map(|d| d.name.clone()).collect();
        let import_aliases = collect_import_aliases(&tokens);
        let type_defs = collect_type_defs(&tokens);
        let calls = collect_calls(&tokens);
        let rel_path = file
            .strip_prefix(root)
            .unwrap_or(&file)
            .to_string_lossy()
            .replace('\\', "/");
        parsed_files.push(ParsedFile {
            rel_path,
            tokens,
            functions,
            local_fn_names,
            import_aliases,
            type_defs,
            calls,
        });
    }

    // Fixed-point discovery of forwarding wrappers scoped to declaring files and explicit imports.
    let mut local_wrappers: BTreeMap<(usize, String), WrapperSpec> = BTreeMap::new();
    let mut exported_wrappers: BTreeMap<String, WrapperSpec> = BTreeMap::new();
    let mut changed = true;
    while changed {
        changed = false;
        for (file_idx, pf) in parsed_files.iter().enumerate() {
            for call in &pf.calls {
                let (name_slice, body_slice) = if call.is_direct_rpc {
                    let Some((ns, ne)) = call.args.first().copied() else {
                        continue;
                    };
                    (
                        &pf.tokens[ns..ne],
                        call.args.get(1).map(|(bs, be)| &pf.tokens[*bs..*be]),
                    )
                } else if let Some(w) = resolve_wrapper(
                    file_idx,
                    pf,
                    &call.callee_name,
                    call.start_idx,
                    &local_wrappers,
                    &exported_wrappers,
                ) {
                    let Some((ns, ne)) = call.args.get(w.name_idx).copied() else {
                        continue;
                    };
                    let body = w
                        .body_param_idx
                        .and_then(|idx| call.args.get(idx))
                        .map(|(bs, be)| &pf.tokens[*bs..*be]);
                    (&pf.tokens[ns..ne], body)
                } else {
                    continue;
                };
                let Some(name_param) = slice_single_ident(name_slice) else {
                    continue;
                };
                for decl in &pf.functions {
                    if call.start_idx >= decl.body_start
                        && call.start_idx < decl.body_end
                        && let Some(ref fn_name) = decl.name
                        && let Some(name_idx) = decl
                            .params
                            .iter()
                            .position(|p| p.names.iter().any(|n| n == name_param))
                    {
                        let body_param_idx =
                            body_slice.and_then(slice_single_ident).and_then(|bp| {
                                decl.params
                                    .iter()
                                    .position(|p| p.names.iter().any(|n| n == bp))
                            });
                        let spec = WrapperSpec {
                            name_idx,
                            body_param_idx,
                        };
                        let local_key = (file_idx, fn_name.clone());
                        if let std::collections::btree_map::Entry::Vacant(e) =
                            local_wrappers.entry(local_key)
                        {
                            e.insert(spec);
                            changed = true;
                        }
                        if decl.exported && !exported_wrappers.contains_key(fn_name) {
                            exported_wrappers.insert(fn_name.clone(), spec);
                            changed = true;
                        }
                    }
                }
            }
        }
    }

    let mut references = Vec::new();
    for (file_idx, pf) in parsed_files.iter().enumerate() {
        for call in &pf.calls {
            let (name_slice, body_slice, has_dynamic_body) = if call.is_direct_rpc {
                let Some((ns, ne)) = call.args.first().copied() else {
                    continue;
                };
                (
                    &pf.tokens[ns..ne],
                    call.args.get(1).map(|(bs, be)| &pf.tokens[*bs..*be]),
                    false,
                )
            } else if let Some(w) = resolve_wrapper(
                file_idx,
                pf,
                &call.callee_name,
                call.start_idx,
                &local_wrappers,
                &exported_wrappers,
            ) {
                let Some((ns, ne)) = call.args.get(w.name_idx).copied() else {
                    continue;
                };
                let body = w
                    .body_param_idx
                    .and_then(|idx| call.args.get(idx))
                    .map(|(bs, be)| &pf.tokens[*bs..*be]);
                (&pf.tokens[ns..ne], body, w.body_param_idx.is_none())
            } else {
                continue;
            };

            // Skip calls inside a forwarding wrapper where `name_slice` is that wrapper's forwarded parameter.
            if let Some(name_param) = slice_single_ident(name_slice)
                && pf.functions.iter().any(|decl| {
                    call.start_idx >= decl.body_start
                        && call.start_idx < decl.body_end
                        && decl.name.as_ref().is_some_and(|fn_name| {
                            local_wrappers
                                .get(&(file_idx, fn_name.clone()))
                                .is_some_and(|w| {
                                    decl.params
                                        .get(w.name_idx)
                                        .is_some_and(|p| p.names.iter().any(|n| n == name_param))
                                })
                        })
                })
            {
                continue;
            }

            let names = resolve_name_arg(
                &pf.tokens,
                name_slice,
                &pf.functions,
                call.start_idx,
                &pf.type_defs,
            );
            let shapes = if names.len() == 1 && !has_dynamic_body {
                let scope_start = pf
                    .functions
                    .iter()
                    .filter(|decl| {
                        call.start_idx >= decl.body_start && call.start_idx < decl.body_end
                    })
                    .map(|decl| decl.body_start)
                    .max()
                    .unwrap_or(0);
                vec![resolve_body_shape(
                    &pf.tokens,
                    body_slice,
                    call.start_idx,
                    scope_start,
                )]
            } else {
                Vec::new()
            };
            for name in names {
                references.push(RpcReference {
                    name,
                    file: pf.rel_path.clone(),
                    line: call.line,
                    argument_shapes: shapes.clone(),
                });
            }
        }
    }
    Ok(references)
}

// ---------------------------------------------------------------------------
// Native RPC Catalogue Builder & Validator (`scripts/native-rpc-catalogue.mjs`)
// ---------------------------------------------------------------------------

fn de_u64_from_str_or_num<'de, D>(deserializer: D) -> Result<u64, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let val = Value::deserialize(deserializer)?;
    match val {
        Value::Number(n) => n
            .as_u64()
            .ok_or_else(|| serde::de::Error::custom("expected unsigned integer OID")),
        Value::String(s) => s
            .parse::<u64>()
            .map_err(|e| serde::de::Error::custom(format!("invalid OID string {s}: {e}"))),
        other => Err(serde::de::Error::custom(format!(
            "expected OID number or string, got {other}"
        ))),
    }
}

fn de_opt_u64_from_str_or_num<'de, D>(deserializer: D) -> Result<Option<u64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let val = Option::<Value>::deserialize(deserializer)?;
    match val {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_u64()
            .map(Some)
            .ok_or_else(|| serde::de::Error::custom("expected unsigned integer OID")),
        Some(Value::String(s)) => s
            .parse::<u64>()
            .map(Some)
            .map_err(|e| serde::de::Error::custom(format!("invalid OID string {s}: {e}"))),
        Some(other) => Err(serde::de::Error::custom(format!(
            "expected OID number, string, or null, got {other}"
        ))),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PgFunction {
    name: String,
    default_count: usize,
    #[serde(deserialize_with = "de_u64_from_str_or_num")]
    result_type: u64,
    set: bool,
    args: Vec<PgArg>,
}

#[derive(Debug, Deserialize)]
struct PgArg {
    name: Option<String>,
    mode: String,
    #[serde(rename = "type", deserialize_with = "de_u64_from_str_or_num")]
    ty: u64,
}

#[derive(Debug, Deserialize)]
struct PgType {
    name: String,
    kind: String,
    #[serde(default, deserialize_with = "de_opt_u64_from_str_or_num")]
    element: Option<u64>,
    #[serde(default, deserialize_with = "de_opt_u64_from_str_or_num")]
    base: Option<u64>,
    labels: Option<Vec<String>>,
    fields: Option<Vec<PgField>>,
}

#[derive(Debug, Deserialize)]
struct PgField {
    name: String,
    #[serde(rename = "type", deserialize_with = "de_u64_from_str_or_num")]
    ty: u64,
    nullable: Option<bool>,
}

/// Ordered JSON representation preserving JS property insertion order for byte-exact
/// comparison against `backend/data/native-rpc.generated.json`.
#[derive(Debug, Clone)]
enum OrderedJson {
    Null,
    Bool(bool),
    Int(i64),
    Str(String),
    Arr(Vec<OrderedJson>),
    Obj(Vec<(String, OrderedJson)>),
}

impl OrderedJson {
    fn to_json_string(&self) -> String {
        let mut out = String::new();
        self.write_to(&mut out);
        out
    }

    fn write_to(&self, out: &mut String) {
        match self {
            Self::Null => out.push_str("null"),
            Self::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Self::Int(n) => out.push_str(&n.to_string()),
            Self::Str(s) => out.push_str(&serde_json::to_string(s).expect("serialize string")),
            Self::Arr(arr) => {
                out.push('[');
                for (i, item) in arr.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    item.write_to(out);
                }
                out.push(']');
            }
            Self::Obj(entries) => {
                out.push('{');
                for (i, (k, v)) in entries.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    out.push_str(&serde_json::to_string(k).expect("serialize key"));
                    out.push(':');
                    v.write_to(out);
                }
                out.push('}');
            }
        }
    }

    fn to_value(&self) -> Value {
        match self {
            Self::Null => Value::Null,
            Self::Bool(b) => Value::Bool(*b),
            Self::Int(n) => Value::Number((*n).into()),
            Self::Str(s) => Value::String(s.clone()),
            Self::Arr(arr) => Value::Array(arr.iter().map(Self::to_value).collect()),
            Self::Obj(entries) => {
                let mut map = Map::new();
                for (k, v) in entries {
                    map.insert(k.clone(), v.to_value());
                }
                Value::Object(map)
            }
        }
    }
}

fn nullable_schema(schema: OrderedJson) -> OrderedJson {
    let OrderedJson::Obj(entries) = schema else {
        return schema;
    };
    let is_null_type = entries
        .iter()
        .any(|(k, v)| k == "type" && matches!(v, OrderedJson::Str(s) if s == "null"));
    if is_null_type {
        return OrderedJson::Obj(entries);
    }
    let has_type = entries.iter().any(|(k, _)| k == "type");
    let has_enum = entries.iter().any(|(k, _)| k == "enum");
    if has_type && !has_enum {
        let mut out = Vec::with_capacity(entries.len());
        for (k, v) in entries {
            if k == "type" {
                out.push((
                    k,
                    OrderedJson::Arr(vec![v, OrderedJson::Str("null".to_owned())]),
                ));
            } else {
                out.push((k, v));
            }
        }
        return OrderedJson::Obj(out);
    }
    if has_enum {
        let mut out = Vec::with_capacity(entries.len());
        for (k, v) in entries {
            if k == "type" {
                out.push((
                    k,
                    OrderedJson::Arr(vec![v, OrderedJson::Str("null".to_owned())]),
                ));
            } else if k == "enum" {
                let OrderedJson::Arr(mut items) = v else {
                    out.push((k, v));
                    continue;
                };
                items.push(OrderedJson::Null);
                out.push((k, OrderedJson::Arr(items)));
            } else {
                out.push((k, v));
            }
        }
        return OrderedJson::Obj(out);
    }
    OrderedJson::Obj(entries)
}

fn pg_type_schema(
    type_id: u64,
    types: &BTreeMap<String, PgType>,
    seen: &BTreeSet<u64>,
) -> OrderedJson {
    let key = type_id.to_string();
    let ty = types
        .get(&key)
        .unwrap_or_else(|| panic!("No PostgreSQL type metadata for {type_id}"));
    if seen.contains(&type_id) {
        return OrderedJson::Obj(vec![
            ("type".to_owned(), OrderedJson::Str("object".to_owned())),
            (
                "x-postgresql-type".to_owned(),
                OrderedJson::Str(ty.name.clone()),
            ),
        ]);
    }
    let mut next_seen = seen.clone();
    next_seen.insert(type_id);
    if let Some(base) = ty.base {
        return pg_type_schema(base, types, &next_seen);
    }
    if let Some(elem) = ty.element {
        return OrderedJson::Obj(vec![
            ("type".to_owned(), OrderedJson::Str("array".to_owned())),
            (
                "items".to_owned(),
                nullable_schema(pg_type_schema(elem, types, &next_seen)),
            ),
        ]);
    }
    if let Some(ref labels) = ty.labels {
        return OrderedJson::Obj(vec![
            ("type".to_owned(), OrderedJson::Str("string".to_owned())),
            (
                "enum".to_owned(),
                OrderedJson::Arr(labels.iter().cloned().map(OrderedJson::Str).collect()),
            ),
        ]);
    }
    if let Some(ref fields) = ty.fields {
        return pg_row_schema(fields, types, &next_seen);
    }
    match ty.name.as_str() {
        "bool" => OrderedJson::Obj(vec![(
            "type".to_owned(),
            OrderedJson::Str("boolean".to_owned()),
        )]),
        "int2" => OrderedJson::Obj(vec![
            ("type".to_owned(), OrderedJson::Str("integer".to_owned())),
            ("minimum".to_owned(), OrderedJson::Int(-32768)),
            ("maximum".to_owned(), OrderedJson::Int(32767)),
        ]),
        "int4" => OrderedJson::Obj(vec![
            ("type".to_owned(), OrderedJson::Str("integer".to_owned())),
            ("format".to_owned(), OrderedJson::Str("int32".to_owned())),
        ]),
        "int8" => OrderedJson::Obj(vec![
            ("type".to_owned(), OrderedJson::Str("integer".to_owned())),
            ("format".to_owned(), OrderedJson::Str("int64".to_owned())),
        ]),
        "numeric" | "float4" | "float8" => OrderedJson::Obj(vec![(
            "type".to_owned(),
            OrderedJson::Str("number".to_owned()),
        )]),
        "uuid" => OrderedJson::Obj(vec![
            ("type".to_owned(), OrderedJson::Str("string".to_owned())),
            ("format".to_owned(), OrderedJson::Str("uuid".to_owned())),
        ]),
        "date" => OrderedJson::Obj(vec![
            ("type".to_owned(), OrderedJson::Str("string".to_owned())),
            ("format".to_owned(), OrderedJson::Str("date".to_owned())),
        ]),
        "timestamptz" => OrderedJson::Obj(vec![
            ("type".to_owned(), OrderedJson::Str("string".to_owned())),
            (
                "format".to_owned(),
                OrderedJson::Str("date-time".to_owned()),
            ),
        ]),
        "timestamp" | "interval" | "text" | "varchar" | "bpchar" | "bytea" => OrderedJson::Obj(
            vec![("type".to_owned(), OrderedJson::Str("string".to_owned()))],
        ),
        "void" => OrderedJson::Obj(vec![(
            "type".to_owned(),
            OrderedJson::Str("null".to_owned()),
        )]),
        "record" => OrderedJson::Obj(vec![
            ("type".to_owned(), OrderedJson::Str("object".to_owned())),
            (
                "x-postgresql-type".to_owned(),
                OrderedJson::Str("record".to_owned()),
            ),
        ]),
        other => OrderedJson::Obj(vec![(
            "x-postgresql-type".to_owned(),
            OrderedJson::Str(other.to_owned()),
        )]),
    }
}

fn pg_row_schema(
    fields: &[PgField],
    types: &BTreeMap<String, PgType>,
    seen: &BTreeSet<u64>,
) -> OrderedJson {
    let mut props = Vec::with_capacity(fields.len());
    let mut required = Vec::with_capacity(fields.len());
    for field in fields {
        let value = pg_type_schema(field.ty, types, seen);
        let prop = if field.nullable != Some(false) {
            nullable_schema(value)
        } else {
            value
        };
        props.push((field.name.clone(), prop));
        required.push(OrderedJson::Str(field.name.clone()));
    }
    OrderedJson::Obj(vec![
        ("type".to_owned(), OrderedJson::Str("object".to_owned())),
        ("properties".to_owned(), OrderedJson::Obj(props)),
        ("required".to_owned(), OrderedJson::Arr(required)),
        ("additionalProperties".to_owned(), OrderedJson::Bool(false)),
    ])
}

fn feature_for(file: &str) -> &str {
    if let Some(rest) = file.strip_prefix("frontend/app/lib/") {
        let name = rest.split('/').next().unwrap_or(rest);
        return name.strip_suffix(".ts").unwrap_or(name);
    }
    "portal"
}

async fn probe_rest_gates(
    db: &TestDatabase,
    names: &[String],
) -> Result<BTreeMap<String, BTreeSet<String>>, QaError> {
    let sources = names.iter().map(|n| q(n)).collect::<Vec<_>>().join(",");
    let roles = ["participant", "guest"];
    let fixtures: Vec<(&str, String)> = roles.iter().map(|r| (*r, random_uuid())).collect();
    let statements = fixtures
        .iter()
        .map(|(role, id)| {
            let claims = json!({ "sub": id, "role": "authenticated" }).to_string();
            format!(
                "
        set local request.jwt.claims={};
        select jsonb_build_object('role', {}, 'allowed', coalesce(jsonb_agg(name), '[]'::jsonb))
          from unnest(array[{sources}]::text[]) as rpc(name)
          where private.native_rpc_catalogue_probe('/rpc/' || name);
    ",
                q(&claims),
                q(role)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let user_rows = fixtures
        .iter()
        .map(|(_, id)| {
            let email = format!("{id}@rpc-probe.example.invalid");
            format!("({},{},now())", q(id), q(&email))
        })
        .collect::<Vec<_>>()
        .join(",");
    let id_list = fixtures
        .iter()
        .map(|(_, id)| q(id))
        .collect::<Vec<_>>()
        .join(",");
    let role_rows = fixtures
        .iter()
        .map(|(role, id)| format!("({},{})", q(id), q(role)))
        .collect::<Vec<_>>()
        .join(",");
    let result = db
        .sql(&format!(
            "
        begin;
        insert into auth.users(id,email,email_confirmed_at) values {user_rows};
        delete from public.user_roles where user_id in ({id_list});
        insert into public.user_roles(user_id,role) values {role_rows};
        create function private.native_rpc_catalogue_probe(path text) returns boolean
        language plpgsql security invoker set search_path='' as $probe$
        begin
            perform set_config('request.path',path,true);
            perform set_config('request.method','POST',true);
            perform public.require_portal_access();
            return true;
        exception when insufficient_privilege then return false;
        end;
        $probe$;
        grant execute on function private.native_rpc_catalogue_probe(text) to authenticated;
        set local role authenticated;
        {statements}
        rollback;
    "
        ))
        .await?;
    let mut gates: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for line in result.lines().filter(|l| !l.trim().is_empty()) {
        let parsed: Value = serde_json::from_str(line)?;
        let role = parsed["role"]
            .as_str()
            .ok_or_else(|| QaError::new("gate probe missing role"))?
            .to_owned();
        let allowed: BTreeSet<String> = parsed["allowed"]
            .as_array()
            .ok_or_else(|| QaError::new("gate probe missing allowed array"))?
            .iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
        gates.insert(role, allowed);
    }
    for role in roles {
        assert!(
            gates
                .get(role)
                .is_some_and(|set| set.contains("portal_access")),
            "REST gate probe could not authenticate a {role} fixture"
        );
    }
    Ok(gates)
}

fn collect_rust_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), QaError> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            collect_rust_files(&path, out)?;
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
            out.push(path);
        }
    }
    Ok(())
}

fn is_rpc_ident(name: &str) -> bool {
    name.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn extract_api_route_names(src: &str, out: &mut BTreeSet<String>) {
    let mut rest = src;
    while let Some(pos) = rest.find("api_routes!") {
        let after_macro = &rest[pos + "api_routes!".len()..];
        let trimmed = after_macro.trim_start();
        if let Some(body_start) = trimmed.strip_prefix('{') {
            let mut depth = 1_usize;
            let mut end = None;
            for (idx, ch) in body_start.char_indices() {
                match ch {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            end = Some(idx);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            if let Some(end_idx) = end {
                let body = &body_start[..end_idx];
                if let Some((_, entries)) = body.split_once(';') {
                    let mut cursor = entries;
                    while let Some(quote) = cursor.find('"') {
                        let after_quote = &cursor[quote + 1..];
                        let Some(close_quote) = after_quote.find('"') else {
                            break;
                        };
                        let name = &after_quote[..close_quote];
                        let tail = after_quote[close_quote + 1..].trim_start();
                        if let Some(after_comma) = tail.strip_prefix(',') {
                            let flag = after_comma.trim_start();
                            let is_bool = flag
                                .strip_prefix("true")
                                .or_else(|| flag.strip_prefix("false"))
                                .is_some_and(|rem| {
                                    rem.starts_with(|c: char| {
                                        c.is_whitespace() || c == ',' || c == ';'
                                    }) || rem.is_empty()
                                });
                            if is_bool && is_rpc_ident(name) {
                                out.insert(name.to_owned());
                            }
                        }
                        cursor = &after_quote[close_quote + 1..];
                    }
                }
                rest = &body_start[end_idx + 1..];
                continue;
            }
        }
        rest = after_macro;
    }
}

fn scan_invoice_repository_routes(root: &Path) -> Result<BTreeSet<String>, QaError> {
    let repo_dir = root.join("backend/crates/luminovia-db/src/invoice_repository");
    let mut files = Vec::new();
    collect_rust_files(&repo_dir, &mut files)?;
    files.sort();
    let mut routes = BTreeSet::new();
    for file in files {
        if file.file_name().and_then(|n| n.to_str()) == Some("staff_api.rs") {
            continue;
        }
        let src = fs::read_to_string(&file)?;
        extract_api_route_names(&src, &mut routes);
    }
    let routes_rs = fs::read_to_string(repo_dir.join("routes.rs"))?;
    let prefix = "\"/rest/v1/rpc/";
    let mut cursor = routes_rs.as_str();
    while let Some(pos) = cursor.find(prefix) {
        let after_prefix = &cursor[pos + prefix.len()..];
        let Some(end_quote) = after_prefix.find('"') else {
            break;
        };
        let name = &after_prefix[..end_quote];
        if is_rpc_ident(name) {
            routes.insert(name.to_owned());
        }
        cursor = &after_prefix[end_quote + 1..];
    }
    Ok(routes)
}

fn reader_supports_dashboard_projection(root: &Path) -> Result<bool, QaError> {
    let src = fs::read_to_string(root.join("backend/crates/luminovia-api/src/finance/mod.rs"))?;
    Ok(src.contains("p_projection: Projection") && src.contains("Projection::Inputs"))
}

fn reader_supports_resource_comments_summary(root: &Path) -> Result<bool, QaError> {
    let src = fs::read_to_string(
        root.join("backend/crates/luminovia-db/src/invoice_repository/comments/discussion.rs"),
    )?;
    Ok(src.contains("p_summary: bool"))
}

fn reader_supports_contract_candidate_version(root: &Path) -> Result<bool, QaError> {
    let framework = fs::read_to_string(
        root.join("backend/crates/luminovia-db/src/invoice_repository/framework.rs"),
    )?;
    let lecturer = fs::read_to_string(
        root.join("backend/crates/luminovia-db/src/invoice_repository/framework/lecturer.rs"),
    )?;
    Ok(
        framework.contains("\"/rest/v1/rpc/contract_registration_candidates\"")
            && framework.contains("Command::Candidates(")
            && lecturer.contains("struct Candidate")
            && lecturer.contains("p_user_id: String")
            && lecturer.contains("p_version_id: Option<String>"),
    )
}

fn reader_supports_job_matching_admin_override(root: &Path) -> Result<bool, QaError> {
    let src = fs::read_to_string(
        root.join("backend/crates/luminovia-db/src/invoice_repository/jobs/matching.rs"),
    )?;
    Ok(src.contains("struct Edit")
        && src.contains("p_job_id: String")
        && src.contains("p_expected_version: i32")
        && src.contains("p_payload: Requirements")
        && src.contains("p_admin_override: bool"))
}

fn reader_supports_acknowledge_instructions_lecturer(root: &Path) -> Result<bool, QaError> {
    let src = fs::read_to_string(
        root.join("backend/crates/luminovia-db/src/invoice_repository/readiness/tasks.rs"),
    )?;
    Ok(src.contains("struct Instructions")
        && src.contains("p_course_run_id: String")
        && src.contains("p_instruction_version: i32")
        && src.contains("p_request_id: String")
        && src.contains("p_confirmed: bool")
        && src.contains("p_lecturer_id: Option<String>"))
}

fn reader_supports_support_ticket_admin_override(root: &Path) -> Result<bool, QaError> {
    let src = fs::read_to_string(
        root.join("backend/crates/luminovia-db/src/invoice_repository/assistance/changes.rs"),
    )?;
    Ok(src.contains("struct Update")
        && src.contains("p_request_id: String")
        && src.contains("p_payload: Value")
        && src.contains("p_action: String")
        && src.contains("p_ticket_id: String")
        && src.contains("p_expected_version: i32")
        && src.contains("p_admin_override: bool"))
}

fn reader_supports_archive_course_runs_admin_override(root: &Path) -> Result<bool, QaError> {
    let src = fs::read_to_string(
        root.join("backend/crates/luminovia-db/src/invoice_repository/catalogue/archive.rs"),
    )?;
    Ok(src.contains("struct Batch")
        && src.contains("p_items: Vec<Value>")
        && src.contains("p_archive: bool")
        && src.contains("p_admin_override: bool"))
}

fn reader_supports_board_page_include_lecturers(root: &Path) -> Result<bool, QaError> {
    let src = fs::read_to_string(
        root.join("backend/crates/luminovia-db/src/invoice_repository/jobs/discovery.rs"),
    )?;
    Ok(src.contains("struct BoardPage") && src.contains("pub p_include_lecturers: Option<bool>"))
}

fn reader_supports_calendar_course_runs_include_events(root: &Path) -> Result<bool, QaError> {
    let src = fs::read_to_string(root.join(
        "backend/crates/luminovia-db/src/invoice_repository/preferences/planner/schedule.rs",
    ))?;
    Ok(src.contains("struct Window") && src.contains("p_include_events: bool"))
}

async fn build_native_rpc_catalogue(
    db: &TestDatabase,
    references: &[RpcReference],
    reader_routes: &BTreeSet<String>,
) -> Result<BTreeMap<String, OrderedJson>, QaError> {
    let functions_val = db
        .sql_json(
            "
      select coalesce(jsonb_agg(jsonb_build_object(
        'name', p.proname,
        'defaultCount', p.pronargdefaults,
        'resultType', p.prorettype,
        'set', p.proretset,
        'args', coalesce((select jsonb_agg(jsonb_build_object(
            'name', p.proargnames[arg.n],
            'mode', coalesce(p.proargmodes[arg.n], 'i'),
            'type', arg.type
          ) order by arg.n)
          from unnest(coalesce(p.proallargtypes, p.proargtypes::oid[]))
            with ordinality as arg(type, n)), '[]'::jsonb)
      ) order by p.proname collate \"C\", pg_get_function_identity_arguments(p.oid) collate \"C\"), '[]')
      from pg_proc p join pg_namespace n on n.oid = p.pronamespace
      where n.nspname = 'public' and p.prokind = 'f' and not p.prosecdef
        and has_function_privilege('authenticated', p.oid, 'EXECUTE')
        and not exists (
          select 1 from pg_depend d where d.classid = 'pg_proc'::regclass
            and d.objid = p.oid and d.deptype = 'e'
        )
    ",
        )
        .await?;
    let functions: Vec<PgFunction> = serde_json::from_value(functions_val)?;

    let types_val = db
        .sql_json(
            "
      select jsonb_object_agg(t.oid, jsonb_build_object(
        'name', t.typname, 'kind', t.typtype,
        'element', case when t.typcategory = 'A' then t.typelem end,
        'base', case when t.typtype = 'd' then t.typbasetype end,
        'labels', (select jsonb_agg(e.enumlabel order by e.enumsortorder)
          from pg_enum e where e.enumtypid = t.oid),
        'fields', (select jsonb_agg(jsonb_build_object(
            'name', a.attname, 'type', a.atttypid, 'nullable', not a.attnotnull
          ) order by a.attnum)
          from pg_attribute a where a.attrelid = t.typrelid
            and a.attnum > 0 and not a.attisdropped)
      ))
      from pg_type t join pg_namespace n on n.oid = t.typnamespace
      where n.nspname in ('pg_catalog', 'public', 'extensions')
    ",
        )
        .await?;
    let types: BTreeMap<String, PgType> = serde_json::from_value(types_val)?;

    let mut all_by_name: BTreeMap<String, Vec<&PgFunction>> = BTreeMap::new();
    for func in &functions {
        all_by_name.entry(func.name.clone()).or_default().push(func);
    }

    let mut browser_calls: BTreeMap<String, String> = BTreeMap::new();
    for reference in references {
        let has_sql = all_by_name.contains_key(&reference.name);
        let has_reader = reader_routes.contains(&reference.name);
        assert!(
            has_sql || has_reader,
            "{}:{} calls {} without an authenticated invoker signature or registered luminovia-reader route",
            reference.file,
            reference.line,
            reference.name
        );
        if !has_sql {
            continue;
        }
        let feature = feature_for(&reference.file);
        match browser_calls.get(&reference.name) {
            Some(former) if former.as_str() <= feature => {}
            _ => {
                browser_calls.insert(reference.name.clone(), feature.to_owned());
            }
        }
    }

    let preserved: &[(&str, &[&str])] = &[
        (
            "admin",
            &[
                "create_capacity_job",
                "create_course_run_job",
                "create_training_offer_from_preset",
            ],
        ),
        ("jobs", LEGACY_HANDOVER_OPERATIONS),
        (
            "accounts",
            &["set_account_roles", "set_account_roles_with_organisation"],
        ),
        (
            "accounting",
            &[
                "company_invoice_intake_candidates",
                "company_invoice_intake_candidates_page",
                "submit_company_invoice_intake",
            ],
        ),
        (
            "changes",
            &[
                "assignment_changes_for_view",
                "decide_company_assignment_change",
                "submit_company_assignment_change",
            ],
        ),
        (
            "commercial",
            &[
                "cancel_client_request",
                "client_request_brief",
                "client_request_history",
                "client_requests",
                "client_spend_summary",
                "commission_report",
                "company_jobs_for_deletion",
                "company_lecturer_decisions",
                "company_monthly_accepted_spending",
                "company_rejected_lecturers",
                "create_client_request_with_brief",
                "decide_company_lecturer",
                "finance_earnings",
                "publish_client_request",
                "release_company_rejection",
                "save_client_request_brief",
            ],
        ),
        (
            "operations",
            &["course_json_marketplace_lecturer_candidates"],
        ),
        (
            "knowledge",
            &[
                "manage_wiki_attachment",
                "manage_wiki_course_template",
                "save_wiki_page",
                "wiki_attachments",
                "wiki_course_template_choices",
                "wiki_course_templates",
                "wiki_page",
                "wiki_page_history",
                "wiki_pages_list",
            ],
        ),
        (
            "onboarding",
            &["get_welcome_progress", "save_welcome_progress"],
        ),
        ("people", &["moderate_course_review"]),
        ("readiness", &["confirm_course_sessions"]),
        ("support", &["support_tickets"]),
    ];
    for (feature, names) in preserved {
        for name in *names {
            if all_by_name.contains_key(*name) && !browser_calls.contains_key(*name) {
                browser_calls.insert((*name).to_owned(), (*feature).to_owned());
            }
        }
    }

    let names: Vec<String> = browser_calls.keys().cloned().collect();
    let access = probe_rest_gates(db, &names).await?;

    let mut entries = BTreeMap::new();
    for (name, feature) in browser_calls {
        assert!(
            name.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
                && name
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
            "invalid RPC name: {name}"
        );
        let signatures = all_by_name.get(&name).expect("signature exists");
        let mut overloads = Vec::with_capacity(signatures.len());
        for signature in signatures {
            let args: Vec<&PgArg> = signature
                .args
                .iter()
                .filter(|a| matches!(a.mode.as_str(), "i" | "b" | "v"))
                .collect();
            assert!(
                args.iter().all(|a| a.name.is_some()),
                "Unnamed arguments need a reviewed HTTP contract: {name}"
            );
            let req_count = args.len().saturating_sub(signature.default_count);
            let required: Vec<OrderedJson> = args[..req_count]
                .iter()
                .map(|a| OrderedJson::Str(a.name.clone().expect("arg name")))
                .collect();
            let output: Vec<PgField> = signature
                .args
                .iter()
                .filter(|a| matches!(a.mode.as_str(), "o" | "b" | "t"))
                .map(|a| PgField {
                    name: a.name.clone().unwrap_or_default(),
                    ty: a.ty,
                    nullable: None,
                })
                .collect();
            let res_ty = types.get(&signature.result_type.to_string());
            let row =
                res_ty.is_some_and(|t| t.kind == "c" || t.name == "record") || output.len() > 1;
            let result = if row && !output.is_empty() {
                pg_row_schema(&output, &types, &BTreeSet::new())
            } else {
                pg_type_schema(signature.result_type, &types, &BTreeSet::new())
            };
            let props = args
                .iter()
                .map(|a| {
                    (
                        a.name.clone().expect("arg name"),
                        nullable_schema(pg_type_schema(a.ty, &types, &BTreeSet::new())),
                    )
                })
                .collect();
            let request = OrderedJson::Obj(vec![
                ("type".to_owned(), OrderedJson::Str("object".to_owned())),
                ("properties".to_owned(), OrderedJson::Obj(props)),
                ("required".to_owned(), OrderedJson::Arr(required)),
                ("additionalProperties".to_owned(), OrderedJson::Bool(false)),
            ]);
            let response = if signature.set || row {
                OrderedJson::Obj(vec![
                    ("type".to_owned(), OrderedJson::Str("array".to_owned())),
                    ("items".to_owned(), result),
                ])
            } else {
                nullable_schema(result)
            };
            let mut overload_fields = vec![
                ("request".to_owned(), request),
                ("response".to_owned(), response),
            ];
            if res_ty.is_some_and(|t| t.name == "void") {
                overload_fields.push(("void".to_owned(), OrderedJson::Bool(true)));
            }
            overloads.push(OrderedJson::Obj(overload_fields));
        }
        let participant = access
            .get("participant")
            .is_some_and(|set| set.contains(&name));
        let guest = access.get("guest").is_some_and(|set| set.contains(&name));
        entries.insert(
            name,
            OrderedJson::Obj(vec![
                ("feature".to_owned(), OrderedJson::Str(feature)),
                ("participant".to_owned(), OrderedJson::Bool(participant)),
                ("guest".to_owned(), OrderedJson::Bool(guest)),
                ("overloads".to_owned(), OrderedJson::Arr(overloads)),
            ]),
        );
    }
    Ok(entries)
}

fn serialize_catalogue(entries: &BTreeMap<String, OrderedJson>) -> String {
    let lines: Vec<String> = entries
        .iter()
        .map(|(name, entry)| {
            format!(
                "  {}: {}",
                serde_json::to_string(name).expect("serialize name"),
                entry.to_json_string()
            )
        })
        .collect();
    format!("{{\n{}\n}}\n", lines.join(",\n"))
}

async fn assert_native_rpc_catalogue(
    db: &TestDatabase,
    root: &Path,
    references: &[RpcReference],
    reader_routes: &BTreeSet<String>,
) -> Result<BTreeMap<String, Value>, QaError> {
    let entries = build_native_rpc_catalogue(db, references, reader_routes).await?;
    let serialized = serialize_catalogue(&entries);
    let catalogue_path = root.join("backend/data/native-rpc.generated.json");
    let published = fs::read_to_string(&catalogue_path)?.replace("\r\n", "\n");
    if published != serialized {
        let regenerate = "Regenerate with luminovia-ops --native-rpc-catalogue.";
        let previous: Value = serde_json::from_str(&published).map_err(|_| {
            QaError::new(format!(
                "Native Swagger catalogue contains invalid JSON. {regenerate}"
            ))
        })?;
        let prev_obj = previous.as_object().ok_or_else(|| {
            QaError::new(format!(
                "Native Swagger catalogue must contain an object. {regenerate}"
            ))
        })?;
        let mut routines = BTreeSet::new();
        for k in prev_obj.keys() {
            routines.insert(k.clone());
        }
        for k in entries.keys() {
            routines.insert(k.clone());
        }
        let changed: Vec<String> = routines
            .into_iter()
            .filter(|name| {
                let prev_v = prev_obj.get(name);
                let curr_v = entries.get(name).map(OrderedJson::to_value);
                prev_v != curr_v.as_ref()
            })
            .collect();
        let detail = if !changed.is_empty() {
            let preview: Vec<&str> = changed.iter().take(20).map(String::as_str).collect();
            format!(
                "Differing routines ({}): {}{}.",
                changed.len(),
                preview.join(", "),
                if changed.len() > 20 { ", …" } else { "" }
            )
        } else {
            "Routine contents match. Generated ordering or formatting differs.".to_owned()
        };
        panic!("Native Swagger catalogue is stale. {detail} {regenerate}");
    }
    Ok(entries
        .into_iter()
        .map(|(k, v)| (k, v.to_value()))
        .collect())
}

fn assert_rpc_argument_shapes(
    entries: &BTreeMap<String, Value>,
    references: &[RpcReference],
    reader_routes: &BTreeSet<String>,
    root: &Path,
) -> Result<(), QaError> {
    let dashboard_projection_supported = reader_routes.contains("dashboard_financial_summary")
        && reader_supports_dashboard_projection(root)?;
    let comments_summary_supported = reader_routes.contains("resource_comments")
        && reader_supports_resource_comments_summary(root)?;
    let contract_candidate_version_supported = reader_supports_contract_candidate_version(root)?;
    let job_matching_override_supported = reader_routes.contains("save_job_matching_requirements")
        && reader_supports_job_matching_admin_override(root)?;
    let ack_instructions_lecturer_supported = reader_routes
        .contains("acknowledge_course_instructions")
        && reader_supports_acknowledge_instructions_lecturer(root)?;
    let support_ticket_override_supported = reader_routes.contains("update_support_ticket")
        && reader_supports_support_ticket_admin_override(root)?;
    let archive_course_runs_override_supported = reader_routes.contains("archive_course_runs")
        && reader_supports_archive_course_runs_admin_override(root)?;
    let board_page_include_lecturers_supported = reader_routes.contains("job_board_page")
        && reader_supports_board_page_include_lecturers(root)?;
    let calendar_course_runs_include_events_supported = reader_routes
        .contains("calendar_course_runs")
        && reader_supports_calendar_course_runs_include_events(root)?;
    for reference in references {
        let Some(entry) = entries.get(&reference.name) else {
            assert!(
                reader_routes.contains(&reference.name),
                "{}:{} calls {} without a migrated catalogue entry or registered luminovia-reader route",
                reference.file,
                reference.line,
                reference.name
            );
            continue;
        };
        for shape in &reference.argument_shapes {
            let Some(shape) = shape else {
                continue;
            };
            let overloads = entry["overloads"].as_array().expect("overloads array");
            let matches_sql = overloads.iter().any(|overload| {
                let req = &overload["request"];
                let required_ok = req["required"]
                    .as_array()
                    .expect("required array")
                    .iter()
                    .all(|k| {
                        let key = k.as_str().expect("required key");
                        shape.required.iter().any(|s| s == key)
                    });
                let props = req["properties"].as_object().expect("properties object");
                let possible_ok = shape.possible.iter().all(|k| props.contains_key(k));
                required_ok && possible_ok
            });
            let matches_reader_projection = (dashboard_projection_supported
                && reference.name == "dashboard_financial_summary"
                && !shape.possible.is_empty()
                && shape.possible.iter().all(|k| k == "p_projection")
                && shape.required.iter().all(|k| k == "p_projection"))
                || (comments_summary_supported
                    && reference.name == "resource_comments"
                    && shape.possible.len() == 3
                    && shape
                        .possible
                        .iter()
                        .all(|k| matches!(k.as_str(), "p_id" | "p_kind" | "p_summary")))
                || (contract_candidate_version_supported
                    && reference.name == "contract_registration_candidates"
                    && shape.possible.len() == 2
                    && shape.required.len() == 2
                    && shape
                        .possible
                        .iter()
                        .all(|k| matches!(k.as_str(), "p_user_id" | "p_version_id"))
                    && shape
                        .required
                        .iter()
                        .all(|k| matches!(k.as_str(), "p_user_id" | "p_version_id")))
                || (job_matching_override_supported
                    && reference.name == "save_job_matching_requirements"
                    && shape.possible.iter().all(|k| {
                        matches!(
                            k.as_str(),
                            "p_job_id" | "p_expected_version" | "p_payload" | "p_admin_override"
                        )
                    })
                    && ["p_job_id", "p_expected_version", "p_payload"]
                        .iter()
                        .all(|req| shape.required.iter().any(|s| s == req)))
                || (ack_instructions_lecturer_supported
                    && reference.name == "acknowledge_course_instructions"
                    && shape.possible.iter().all(|k| {
                        matches!(
                            k.as_str(),
                            "p_course_run_id"
                                | "p_instruction_version"
                                | "p_request_id"
                                | "p_confirmed"
                                | "p_lecturer_id"
                        )
                    })
                    && ["p_course_run_id", "p_instruction_version", "p_request_id"]
                        .iter()
                        .all(|req| shape.required.iter().any(|s| s == req)))
                || (support_ticket_override_supported
                    && reference.name == "update_support_ticket"
                    && shape.possible.iter().all(|k| {
                        matches!(
                            k.as_str(),
                            "p_request_id"
                                | "p_payload"
                                | "p_action"
                                | "p_ticket_id"
                                | "p_expected_version"
                                | "p_admin_override"
                        )
                    })
                    && [
                        "p_request_id",
                        "p_payload",
                        "p_action",
                        "p_ticket_id",
                        "p_expected_version",
                    ]
                    .iter()
                    .all(|req| shape.required.iter().any(|s| s == req)))
                || (archive_course_runs_override_supported
                    && reference.name == "archive_course_runs"
                    && shape.possible.iter().all(|k| {
                        matches!(k.as_str(), "p_items" | "p_archive" | "p_admin_override")
                    })
                    && ["p_items", "p_archive"]
                        .iter()
                        .all(|req| shape.required.iter().any(|s| s == req)))
                || (board_page_include_lecturers_supported
                    && reference.name == "job_board_page"
                    && shape.possible.iter().all(|k| {
                        matches!(
                            k.as_str(),
                            "p_limit"
                                | "p_before_at"
                                | "p_before_id"
                                | "p_status"
                                | "p_search"
                                | "p_lecturer_id"
                                | "p_confirmed_only"
                                | "p_include_lecturers"
                        )
                    }))
                || (calendar_course_runs_include_events_supported
                    && reference.name == "calendar_course_runs"
                    && shape.possible.iter().all(|k| {
                        matches!(
                            k.as_str(),
                            "p_from" | "p_to" | "p_after_id" | "p_include_events"
                        )
                    })
                    && ["p_from", "p_to"]
                        .iter()
                        .all(|req| shape.required.iter().any(|s| s == req)));
            assert!(
                matches_sql || matches_reader_projection,
                "{}:{} cannot call {} with these RPC arguments: {}",
                reference.file,
                reference.line,
                reference.name,
                if shape.possible.is_empty() {
                    "(none)".to_owned()
                } else {
                    shape.possible.join(", ")
                }
            );
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Portal Contract & API Surface Checks
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PortalHttpAction {
    argument: String,
    values: Vec<Value>,
    target: Option<String>,
    version: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PortalContract {
    portal_http_actions: BTreeMap<String, BTreeMap<String, PortalHttpAction>>,
    portal_http_methods: BTreeMap<String, String>,
    portal_http_put_targets: BTreeMap<String, String>,
    portal_http_put_versions: BTreeMap<String, String>,
}

#[tokio::test]
async fn db_api_surface() {
    if !require_portal_test_mode("db_api_surface") {
        return;
    }

    with_default_test_database("api_surface", |db: std::sync::Arc<TestDatabase>| async move {
        let root = repo_root();
        let references = scan_frontend_rpc_references(&root)?;
        assert!(
            references.len() > 25,
            "Reference scan must cover the delivered application, not an empty subset"
        );
        let reader_routes = scan_invoice_repository_routes(&root)?;
        // Catalogue generation requires an authenticated invoker signature (or a
        // verified luminovia-reader route) for each reference before comparing
        // the generated contracts or checking payloads.
        let catalogue =
            assert_native_rpc_catalogue(&db, &root, &references, &reader_routes).await?;
        println!(
            "PASS All {} finite delivered frontend RPC references resolve to executable migrated APIs",
            references.len()
        );
        println!(
            "PASS Native OpenAPI requests, responses and REST role gates match the migration replay"
        );

        let portal_contract: PortalContract = serde_json::from_str(PORTAL_CONTRACT_JSON)?;
        let mut method_row_tuples: Vec<String> = Vec::new();
        let sql_opt = |opt: Option<&str>| match opt {
            Some(v) if !v.is_empty() => q(v),
            _ => "null".to_owned(),
        };
        for (name, method) in &portal_contract.portal_http_methods {
            let target = portal_contract
                .portal_http_put_targets
                .get(name)
                .map(String::as_str);
            let version = portal_contract
                .portal_http_put_versions
                .get(name)
                .map(String::as_str);
            method_row_tuples.push(format!(
                "({},{},{},{},null,null)",
                q(name),
                q(method),
                sql_opt(target),
                sql_opt(version)
            ));
        }
        for (name, methods) in &portal_contract.portal_http_actions {
            for (method, action) in methods {
                let action_type = if action.values.first().is_some_and(Value::is_boolean) {
                    "boolean"
                } else {
                    "text"
                };
                method_row_tuples.push(format!(
                    "({},{},{},{},{},{})",
                    q(name),
                    q(method),
                    sql_opt(action.target.as_deref()),
                    sql_opt(action.version.as_deref()),
                    q(&action.argument),
                    q(action_type)
                ));
            }
        }
        let method_rows = method_row_tuples.join(",");
        assert_eq!(
            db.sql(&format!(
                "
        with aliases(name,method,target,version,action,action_type) as (values {method_rows}),
        reviewed as (
          select alias.*, p.oid, p.provolatile, p.prosecdef, p.proargnames, p.proargtypes
          from aliases alias left join pg_proc p on p.pronamespace='public'::regnamespace
            and p.proname=alias.name and p.prokind='f'
            and has_function_privilege('authenticated',p.oid,'execute')
        )
        select coalesce(string_agg(distinct name, ', ' order by name),'') from reviewed
        where oid is not null and (prosecdef or
          (method='GET' and provolatile not in ('i','s')) or
          (method<>'GET' and provolatile<>'v') or
          (target is not null and not coalesce(proargtypes[array_position(proargnames,target)-1]='uuid'::regtype,false)) or
          (version is not null and not coalesce(proargtypes[array_position(proargnames,version)-1]='integer'::regtype,false)) or
          (action is not null and not coalesce(proargtypes[array_position(proargnames,action)-1]=action_type::regtype,false)))
    "
            ))
            .await?,
            "",
            "HTTP aliases must keep their authenticated invoker, read/write and version boundaries"
        );
        let native_only_aliases = db
            .sql(&format!(
                "
        with aliases(name,method,target,version,action,action_type) as (values {method_rows}),
        reviewed as (
          select alias.*, p.oid
          from aliases alias left join pg_proc p on p.pronamespace='public'::regnamespace
            and p.proname=alias.name and p.prokind='f'
            and has_function_privilege('authenticated',p.oid,'execute')
        )
        select coalesce(string_agg(distinct name, ',' order by name),'') from reviewed
        where oid is null
    "
            ))
            .await?;
        for name in native_only_aliases.split(',').filter(|s| !s.is_empty()) {
            assert!(
                reader_routes.contains(name),
                "HTTP alias {name} missing from both pg_proc and luminovia-reader routes"
            );
            let method = portal_contract
                .portal_http_methods
                .get(name)
                .unwrap_or_else(|| {
                    panic!("pure-Rust HTTP alias {name} must use portal_http_methods")
                });
            assert!(
                !portal_contract.portal_http_put_targets.contains_key(name)
                    && !portal_contract.portal_http_put_versions.contains_key(name),
                "pure-Rust HTTP alias {name} must not bypass SQL target/version verification"
            );
            let writes = luminovia_backend::invoice_repository::PortalRequest::requires_write(
                &format!("/rest/v1/rpc/{name}"),
            )
            .unwrap_or_else(|| {
                panic!("pure-Rust HTTP alias {name} missing from PortalRequest")
            });
            assert_eq!(
                writes,
                method != "GET",
                "pure-Rust HTTP alias {name} ({method}) must match PortalRequest write boundary ({writes})"
            );
        }
        assert!(
            !portal_contract
                .portal_http_methods
                .contains_key("deletion_confirm"),
            "Permanent delete uses its protected account facade"
        );
        println!(
            "PASS Reviewed HTTP aliases match {} migrated RPC names and their argument types",
            portal_contract.portal_http_methods.len()
                + portal_contract.portal_http_actions.len()
        );

        let stable_val = db
            .sql_json(
                "
        select json_agg(distinct p.proname)
        from pg_proc p where p.pronamespace='public'::regnamespace
          and p.prokind='f' and not p.prosecdef and p.provolatile in ('i','s')
          and has_function_privilege('authenticated',p.oid,'execute')
    ",
            )
            .await?;
        let stable: Vec<String> = serde_json::from_value(stable_val)?;
        let rpc_prefix = "/rest/v1/rpc/";
        let alias_prefix = "/functions/v1/portal-api/v1/";
        for edition in ["internal", "customer-self-hosted", "customer-managed"] {
            let paths = if edition == "internal" {
                ContractValidator::portal().paths()?
            } else {
                ContractValidator::academy().paths()?
            };
            // Private course schedules and lecturer finance filters belong in
            // JSON request bodies to keep them out of URL histories and access logs.
            let mut body_only: Vec<String> = stable
                .iter()
                .filter(|name| {
                    paths
                        .get(&format!("{rpc_prefix}{name}"))
                        .and_then(|p| p.get("post"))
                        .and_then(|post| post.get("x-portal-request-body-only"))
                        .is_some_and(|v| !v.is_null() && v != &Value::Bool(false))
                })
                .cloned()
                .collect();
            body_only.sort();
            let expected_body_only: Vec<&str> = if edition == "internal" {
                vec![
                    "assignment_change_cases_page",
                    "assignment_withdrawal_cases",
                    "commission_report_snapshot",
                    "company_invoice_intake_candidates_page",
                    "company_monthly_spending_window",
                    "course_json_batch_existing",
                    "course_json_lecturer_candidates",
                    "course_json_marketplace_lecturer_candidates",
                    "finance_earnings_snapshot",
                    "internal_course_price",
                    "staff_lecturer_finance_accounts",
                    "staff_lecturer_finance_assignments",
                    "staff_lecturer_finance_report",
                ]
            } else {
                vec![]
            };
            assert_eq!(body_only, expected_body_only);
            for name in &body_only {
                let has_rpc_get = paths
                    .get(&format!("{rpc_prefix}{name}"))
                    .and_then(|p| p.get("get"))
                    .is_some();
                let has_alias_get = paths
                    .get(&format!("{alias_prefix}{name}"))
                    .and_then(|p| p.get("get"))
                    .is_some();
                assert!(
                    !has_rpc_get && !has_alias_get,
                    "{edition} POST-only {name} must keep its private filters out of the query string"
                );
            }
            let mut missing: Vec<String> = stable
                .iter()
                .filter(|name| {
                    let Some(path) = paths.get(&format!("{rpc_prefix}{name}")) else {
                        return false;
                    };
                    let Some(post) = path.get("post") else {
                        return false;
                    };
                    post.get("requestBody").is_some()
                        && !post
                            .get("x-portal-document-only")
                            .is_some_and(|v| v == &Value::Bool(true))
                        && !post
                            .get("deprecated")
                            .is_some_and(|v| v == &Value::Bool(true))
                        && !body_only.contains(name)
                        && path.get("get").is_none()
                        && paths
                            .get(&format!("{alias_prefix}{name}"))
                            .and_then(|p| p.get("get"))
                            .is_none()
                })
                .cloned()
                .collect();
            missing.sort();
            assert_eq!(
                missing,
                Vec::<String>::new(),
                "{edition} documented stable RPCs need a GET route"
            );
        }
        println!(
            "PASS Active read-only RPCs have GET or an explicitly reviewed POST request body"
        );

        assert_rpc_argument_shapes(&catalogue, &references, &reader_routes, &root)?;
        let verified_payloads = references
            .iter()
            .filter(|r| r.argument_shapes.iter().any(Option::is_some))
            .count();
        assert!(
            verified_payloads > 25,
            "Payload checks must exercise the delivered frontend"
        );
        println!(
            "PASS Named arguments in {verified_payloads} frontend RPC references fit migrated signatures"
        );

        assert_eq!(
            db.sql(
                "select coalesce(string_agg(p.oid::regprocedure::text, ', ' order by p.proname), '')
             from pg_proc p join pg_namespace n on n.oid = p.pronamespace
             where n.nspname = 'public' and p.prosecdef"
            )
            .await?,
            "",
            "Privileged implementations must remain in the unexposed schema"
        );
        println!(
            "PASS Exposed application functions retain invoker security; no public definer bypass"
        );

        assert_eq!(
            db.sql(
                "select count(*) from pg_class c join pg_namespace n on n.oid=c.relnamespace where n.nspname='public' and c.relkind in ('r','p') and not c.relrowsecurity"
            )
            .await?,
            "0"
        );
        println!("PASS Every current exposed application table enforces RLS");

        assert_eq!(
            db.sql(
                "select count(*) from pg_class c join pg_namespace n on n.oid=c.relnamespace where n.nspname='private' and c.relkind in ('r','p') and not c.relrowsecurity"
            )
            .await?,
            "0",
            "Private application ledgers also require RLS as defense in depth"
        );
        println!("PASS Every private application table retains RLS defense in depth");

        assert_eq!(
            db.sql(
                "select coalesce(string_agg(c.relname, ', ' order by c.relname), '')
             from pg_class c
             join pg_namespace n on n.oid = c.relnamespace
             where n.nspname = 'public'
               and c.relkind in ('r', 'p')
               and (
                 has_table_privilege('authenticated', c.oid, 'SELECT,INSERT,UPDATE,DELETE,TRUNCATE,REFERENCES,TRIGGER')
                 or has_any_column_privilege('authenticated', c.oid, 'SELECT,INSERT,UPDATE,REFERENCES')
                 or has_table_privilege('anon', c.oid, 'SELECT,INSERT,UPDATE,DELETE,TRUNCATE,REFERENCES,TRIGGER')
                 or has_any_column_privilege('anon', c.oid, 'SELECT,INSERT,UPDATE,REFERENCES')
               )
               and not exists (
                 select 1 from pg_policies p
                 where p.schemaname = 'public' and p.tablename = c.relname
               )"
            )
            .await?,
            "",
            "Every public table accessible to authenticated or anon must define explicit RLS policies"
        );
        println!("PASS Every accessible public table defines explicit RLS policies");

        assert_eq!(
            db.sql(
                "select coalesce(string_agg(p.schemaname || '.' || p.tablename || ':' || p.policyname, ', ' order by p.schemaname, p.tablename, p.policyname), '')
             from pg_policies p
             where p.schemaname in ('public', 'private')
               and (
                 (
                   p.cmd in ('INSERT', 'UPDATE', 'DELETE', 'ALL')
                   and (
                     lower(btrim(coalesce(p.qual, ''))) = 'true'
                     or lower(btrim(coalesce(p.with_check, ''))) = 'true'
                   )
                 )
                 or (
                   (p.roles && array['anon'::name, 'public'::name])
                   and (
                     lower(btrim(coalesce(p.qual, ''))) = 'true'
                     or lower(btrim(coalesce(p.with_check, ''))) = 'true'
                   )
                 )
               )"
            )
            .await?,
            "",
            "No policy in public/private may allow unrestricted true write or anon/public access"
        );
        println!("PASS No policy in public/private grants unrestricted true writes or anon/public access");

        // A view otherwise evaluates underlying relations with its owner's access.
        assert_eq!(
            db.sql(
                "select coalesce(string_agg(c.relname, ', ' order by c.relname), '')
             from pg_class c join pg_namespace n on n.oid=c.relnamespace
             where n.nspname='public' and c.relkind='v'
               and not coalesce(c.reloptions @> array['security_invoker=true'], false)"
            )
            .await?,
            "",
            "Public views must preserve the caller's privileges"
        );
        println!("PASS Public application views use invoker rights");

        // Effective privileges capture both direct grants and inherited column grants.
        // The reviewed bootstrap view is the sole anonymous relation read.
        assert_eq!(
            db.sql(
                "select coalesce(string_agg(n.nspname || '.' || c.relname, ', ' order by n.nspname, c.relname), '')
             from pg_class c join pg_namespace n on n.oid=c.relnamespace
             where n.nspname in ('public','private') and c.relkind in ('r','p','v','m','f')
               and (has_table_privilege('anon', c.oid, 'INSERT,UPDATE,DELETE,TRUNCATE,REFERENCES,TRIGGER')
                 or has_any_column_privilege('anon', c.oid, 'INSERT,UPDATE,REFERENCES')
                 or ((n.nspname, c.relname) <> ('public', 'installation_capability_state')
                   and has_any_column_privilege('anon', c.oid, 'SELECT')))"
            )
            .await?,
            "",
            "Anonymous relation privileges are limited to reading installation capabilities"
        );
        println!("PASS Anonymous relation privileges allow only the reviewed bootstrap read");

        assert_eq!(
            db.sql(
                "select coalesce(string_agg(p.oid::regprocedure::text, ', ' order by n.nspname, p.proname), '')
             from pg_proc p join pg_namespace n on n.oid = p.pronamespace
             where n.nspname in ('public','private') and has_function_privilege('anon', p.oid, 'EXECUTE')
               and not exists (select 1 from unnest(array[
                 'public.require_portal_access()', 'private.require_portal_access()',
                 'public.installation_capabilities()', 'private.installation_capability_projection()',
                 'public.academy_public_branding()', 'private.academy_public_branding()',
                 'public.academy_public_brand_links()', 'private.academy_public_brand_links()',
                 'public.academy_public_logo()', 'private.academy_public_logo()',
                 'public.academy_pwa_icon()', 'private.academy_pwa_icon()'
               ]) allowed(signature) where p.oid = to_regprocedure(allowed.signature))"
            )
            .await?,
            "",
            "Anonymous actors can only read the public installation bootstrap and Academy branding and run the Data API pre-request hook"
        );
        println!(
            "PASS Anonymous execution is limited to the installation bootstrap, public branding and pre-request hook"
        );

        assert_eq!(
            db.sql(
                "select count(*)
             from pg_proc p
                      join pg_namespace n on n.oid = p.pronamespace
             where n.nspname in ('public', 'private')
               and p.prosecdef
               and not exists(select 1 from unnest(p.proconfig) setting where setting = 'search_path=\"\"')"
            )
            .await?,
            "0",
            "Every privileged implementation must fix its search path explicitly"
        );
        println!(
            "PASS Every privileged application implementation has an explicitly empty search path"
        );

        // The migration retires historical implementations while current entry
        // points and their live fallback routines remain registered.
        assert_eq!(
            db.sql_json(
                "
          select jsonb_build_object(
            'retained_obsolete', array(
              select signature from unnest(array[
                'private.course_workspace_action_obsolete(uuid,text,jsonb,integer)',
                'private.notification_target_before_extensions(text,uuid)',
                'private.course_document_access_obsolete(text,uuid)',
                'private.manage_course_enrolment_before_origins(uuid,uuid,text)',
                'private.job_lifecycle_before_withdrawals(uuid)',
                'private.lock_verified_job_topics(uuid,uuid)',
                'private.commission_report_before_financial_amendments(uuid)',
                'private.customer_order_receipt_title(uuid,text,uuid)',
                'private.academy_save_username(text,integer)'
              ]) routine(signature) where to_regprocedure(signature) is not null
            ),
            'missing_active', array(
              select signature from unnest(array[
                'public.course_workspace_action(uuid,text,jsonb,integer)',
                'private.course_workspace_action_before_premium(uuid,text,jsonb,integer)',
                'private.notification_target(text,uuid)',
                'private.notification_target_integrated_fallback(text,uuid)',
                'public.course_document_access(text,uuid)',
                'private.course_document_access(text,uuid)',
                'public.manage_course_enrolment(uuid,uuid,text)',
                'private.manage_course_enrolment(uuid,uuid,text)',
                'public.job_lifecycle(uuid)',
                'private.job_lifecycle(uuid)',
                'private.job_subject_matches(uuid,uuid)',
                'private.commission_report(uuid)',
                'private.customer_order_receipt_target(uuid,text,uuid)',
                'public.academy_save_display_name(text)'
              ]) routine(signature) where to_regprocedure(signature) is null
            )
          )"
            )
            .await?,
            json!({
                "retained_obsolete": [],
                "missing_active": [],
            })
        );
        println!(
            "PASS Obsolete private routines are absent and their active entry points remain registered"
        );
        println!(
            "\n13 API-surface PostgreSQL checks passed (source binding, OpenAPI catalogue, payload keys, invoker boundaries, public/private RLS, pg_policies coverage & predicate hygiene, anonymous grants, definer search paths and routine cleanup)."
        );
        Ok(())
    })
    .await
    .expect("db_api_surface failed");
}
