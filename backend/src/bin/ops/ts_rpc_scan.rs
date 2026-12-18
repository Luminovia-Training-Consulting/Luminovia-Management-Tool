//! Lightweight TypeScript/JavaScript lexer and call-site scanner shared by
//! `api_catalogue` (`scripts/native-rpc-catalogue.mjs`) and `source_inventory`
//! (`scripts/revamp/source-inventory.mjs`).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokKind {
    Ident(String),
    Str(String),
    Num,
    Spread,
    Punct(char),
}

#[derive(Debug, Clone)]
pub struct Token {
    pub kind: TokKind,
    pub line: usize,
}

#[derive(Debug, Clone)]
pub struct RpcReference {
    pub name: String,
    pub file: String,
    pub line: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct SourceCandidate {
    pub path: String,
    pub line: usize,
    pub kind: &'static str,
    pub name: Option<String>,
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

pub fn tokenize_ts(src: &str) -> Vec<Token> {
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
                let ch = src[i..].chars().next().unwrap_or('\0');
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
                let ch = src[i..].chars().next().unwrap_or('\0');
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
        if b == b'}'
            && let Some(top) = brace_stack.last_mut()
        {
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
                    i += src[i..].chars().next().map_or(1, char::len_utf8);
                }
                continue;
            }
        }
        if b == b'{'
            && !brace_stack.is_empty()
            && let Some(top) = brace_stack.last_mut()
        {
            *top += 1;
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
    let (mut paren, mut brace, mut bracket) = (0_usize, 0_usize, 0_usize);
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
        let (mut paren, mut brace, mut bracket) = (0_usize, 0_usize, 0_usize);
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
    let (mut paren, mut brace, mut bracket) = (0_usize, 0_usize, 0_usize);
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
        (paren, brace, bracket) = (0, 0, 0);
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
                        let mut out = extract_strings_from_expr(&expr[qp + 1..idx]);
                        out.extend(extract_strings_from_expr(&expr[idx + 1..]));
                        return out;
                    }
                    q_depth -= 1;
                }
                _ => {}
            }
        }
    }
    if expr.last().is_some_and(|t| t.kind == TokKind::Punct(']')) {
        let mut br = 0_usize;
        let mut open_br = None;
        for (idx, tok) in expr.iter().enumerate().rev() {
            match tok.kind {
                TokKind::Punct(']') => br += 1,
                TokKind::Punct('[') => {
                    br -= 1;
                    if br == 0 {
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

fn collect_source_files(dir: &Path, src_root: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            collect_source_files(&path, src_root, out)?;
        } else {
            let rel = path
                .strip_prefix(src_root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let ext_ok = matches!(
                path.extension().and_then(|e| e.to_str()),
                Some("ts" | "tsx" | "js" | "jsx" | "mjs")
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

#[derive(Clone)]
struct FnDecl {
    name: Option<String>,
    params: Vec<Vec<String>>,
    body_start: usize,
    body_end: usize,
}

fn collect_fn_decls(tokens: &[Token]) -> Vec<FnDecl> {
    let mut out = Vec::new();
    let len = tokens.len();
    for (i, tok) in tokens.iter().enumerate() {
        if let TokKind::Ident(ref kw) = tok.kind
            && kw == "function"
            && let Some(Token {
                kind: TokKind::Ident(fn_name),
                ..
            }) = tokens.get(i + 1)
            && let Some(open_p) = (i + 2..len).find(|&idx| tokens[idx].kind == TokKind::Punct('('))
            && let Some(close_p) = find_matching(tokens, open_p, '(', ')')
            && let Some(open_b) = (close_p + 1..len).find(|&idx| {
                tokens[idx].kind == TokKind::Punct('{') || tokens[idx].kind == TokKind::Punct(';')
            })
            && tokens[open_b].kind == TokKind::Punct('{')
            && let Some(close_b) = find_matching(tokens, open_b, '{', '}')
        {
            let params = split_top_level_commas(&tokens[open_p + 1..close_p])
                .into_iter()
                .map(|(s, e)| {
                    tokens[open_p + 1 + s..open_p + 1 + e]
                        .iter()
                        .filter_map(|t| match &t.kind {
                            TokKind::Ident(id) => Some(id.clone()),
                            _ => None,
                        })
                        .collect()
                })
                .collect();
            out.push(FnDecl {
                name: Some(fn_name.clone()),
                params,
                body_start: open_b,
                body_end: close_b + 1,
            });
        }
    }
    out
}

pub fn scan_frontend_rpc_references(root: &Path) -> Result<Vec<RpcReference>, String> {
    let src_root = root.join("src");
    let mut files = Vec::new();
    collect_source_files(&src_root, &src_root, &mut files)?;
    files.sort();

    type CallSite = (String, bool, usize, usize, Vec<(usize, usize)>);

    struct Parsed {
        rel: String,
        tokens: Vec<Token>,
        fns: Vec<FnDecl>,
        calls: Vec<CallSite>,
    }

    let mut parsed = Vec::new();
    for file in files {
        let content = fs::read_to_string(&file).map_err(|e| e.to_string())?;
        let tokens = tokenize_ts(&content);
        let fns = collect_fn_decls(&tokens);
        let mut calls = Vec::new();
        for i in 1..tokens.len() {
            if tokens[i].kind != TokKind::Punct('(') {
                continue;
            }
            if let Some(close_p) = find_matching(&tokens, i, '(', ')')
                && let TokKind::Ident(ref callee) = tokens[i - 1].kind
            {
                let direct_rpc =
                    callee == "rpc" && i >= 2 && tokens[i - 2].kind == TokKind::Punct('.');
                if direct_rpc || i == 1 || tokens[i - 2].kind != TokKind::Punct('.') {
                    let args = split_top_level_commas(&tokens[i + 1..close_p])
                        .into_iter()
                        .map(|(s, e)| (i + 1 + s, i + 1 + e))
                        .collect();
                    calls.push((callee.clone(), direct_rpc, i - 1, tokens[i - 1].line, args));
                }
            }
        }
        let rel = file
            .strip_prefix(root)
            .unwrap_or(&file)
            .to_string_lossy()
            .replace('\\', "/");
        parsed.push(Parsed {
            rel,
            tokens,
            fns,
            calls,
        });
    }

    let mut wrappers: BTreeMap<String, usize> = BTreeMap::new();
    let mut changed = true;
    while changed {
        changed = false;
        for pf in &parsed {
            for (callee, direct, start_idx, _, args) in &pf.calls {
                let name_idx = if *direct {
                    0
                } else if let Some(&idx) = wrappers.get(callee) {
                    idx
                } else {
                    continue;
                };
                let Some((ns, ne)) = args.get(name_idx).copied() else {
                    continue;
                };
                let Some(param_name) = slice_single_ident(&pf.tokens[ns..ne]) else {
                    continue;
                };
                for decl in &pf.fns {
                    if *start_idx >= decl.body_start
                        && *start_idx < decl.body_end
                        && let Some(ref fn_name) = decl.name
                        && let Some(p_idx) = decl
                            .params
                            .iter()
                            .position(|names| names.first().is_some_and(|n| n == param_name))
                        && !wrappers.contains_key(fn_name)
                    {
                        wrappers.insert(fn_name.clone(), p_idx);
                        changed = true;
                    }
                }
            }
        }
    }

    let mut refs = Vec::new();
    for pf in &parsed {
        for (callee, direct, start_idx, line, args) in &pf.calls {
            let name_idx = if *direct {
                0
            } else if let Some(&idx) = wrappers.get(callee) {
                idx
            } else {
                continue;
            };
            let Some((ns, ne)) = args.get(name_idx).copied() else {
                continue;
            };
            let name_slice = &pf.tokens[ns..ne];
            if let Some(param) = slice_single_ident(name_slice)
                && pf.fns.iter().any(|d| {
                    *start_idx >= d.body_start
                        && *start_idx < d.body_end
                        && d.name.as_ref().is_some_and(|n| wrappers.contains_key(n))
                        && d.params.iter().any(|ps| ps.iter().any(|p| p == param))
                })
            {
                continue;
            }
            for name in extract_strings_from_expr(name_slice) {
                refs.push(RpcReference {
                    name,
                    file: pf.rel.clone(),
                    line: *line,
                });
            }
        }
    }
    Ok(refs)
}

fn member_name_before_call(
    tokens: &[Token],
    call_open_idx: usize,
) -> Option<(String, usize, usize)> {
    if call_open_idx < 2 {
        return None;
    }
    if tokens[call_open_idx - 1].kind == TokKind::Punct(']') {
        let mut depth = 1usize;
        let mut i = call_open_idx - 1;
        while i > 0 {
            i -= 1;
            match tokens[i].kind {
                TokKind::Punct(']') => depth += 1,
                TokKind::Punct('[') => {
                    depth -= 1;
                    if depth == 0 {
                        if let Some(TokKind::Str(prop)) = tokens.get(i + 1).map(|t| &t.kind)
                            && i + 2 == call_open_idx - 1
                        {
                            return Some((prop.clone(), i + 1, i));
                        }
                        return None;
                    }
                }
                _ => {}
            }
        }
        return None;
    }
    if tokens[call_open_idx - 2].kind == TokKind::Punct('.')
        && let TokKind::Ident(ref prop) = tokens[call_open_idx - 1].kind
    {
        return Some((prop.clone(), call_open_idx - 1, call_open_idx - 2));
    }
    None
}

pub fn scan_ts_source_inventory(
    file: &str,
    source: &str,
    candidates: &mut Vec<SourceCandidate>,
    edge_entrypoints: &mut Vec<SourceCandidate>,
) {
    let tokens = tokenize_ts(source);
    let edge = file.starts_with("supabase/functions/");
    for (i, tok) in tokens.iter().enumerate() {
        if tok.kind != TokKind::Punct('(') {
            continue;
        }
        let Some(close_p) = find_matching(&tokens, i, '(', ')') else {
            continue;
        };
        let Some((prop, site_tok_idx, recv_end)) = member_name_before_call(&tokens, i) else {
            continue;
        };
        let args = split_top_level_commas(&tokens[i + 1..close_p]);
        let arg_literal = |idx: usize| -> Option<String> {
            let (s, e) = args.get(idx).copied()?;
            let slice = &tokens[i + 1 + s..i + 1 + e];
            if slice.len() == 1
                && let TokKind::Str(ref val) = slice[0].kind
            {
                return Some(val.clone());
            }
            None
        };
        let site_line = tokens[site_tok_idx].line;
        if prop == "rpc" {
            let rpc_idx = if recv_end > 0
                && let TokKind::Ident(ref recv) = tokens[recv_end - 1].kind
                && ((file == "supabase/functions/accounts/handler.ts" && recv == "deps")
                    || (file == "supabase/functions/course-documents/handler.ts"
                        && recv == "dependencies"))
            {
                1
            } else {
                0
            };
            candidates.push(SourceCandidate {
                path: file.to_owned(),
                line: site_line,
                kind: if edge { "edge-rpc" } else { "browser-rpc" },
                name: arg_literal(rpc_idx),
            });
        } else if prop == "invoke"
            && let Some((recv_prop, _, _)) = member_name_before_call(&tokens, recv_end)
            && recv_prop == "functions"
        {
            candidates.push(SourceCandidate {
                path: file.to_owned(),
                line: site_line,
                kind: "edge-invoke",
                name: arg_literal(0),
            });
        } else if prop == "channel" {
            candidates.push(SourceCandidate {
                path: file.to_owned(),
                line: site_line,
                kind: "realtime-channel",
                name: arg_literal(0),
            });
        } else if edge
            && prop == "serve"
            && recv_end > 0
            && matches!(&tokens[recv_end - 1].kind, TokKind::Ident(r) if r == "Deno")
        {
            edge_entrypoints.push(SourceCandidate {
                path: file.to_owned(),
                line: site_line,
                kind: "deno-serve",
                name: None,
            });
        }
    }
}
