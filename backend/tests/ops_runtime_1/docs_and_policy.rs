//! Ported from `scripts/runtime-documentation.test.mjs`.

use super::helpers::repo_root;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

fn without_fences(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut fence: Option<&str> = None;
    for line in markdown.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if let Some(marker) = fence {
            if trimmed.starts_with(marker) {
                fence = None;
            }
            continue;
        }
        if trimmed.starts_with("```") {
            fence = Some("```");
            continue;
        }
        if trimmed.starts_with("~~~") {
            fence = Some("~~~");
            continue;
        }
        out.push_str(line);
    }
    out
}

fn strip_markdown_links(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'['
            && let Some(close_bracket) = text[i + 1..].find(']')
        {
            let label_end = i + 1 + close_bracket;
            if text[label_end + 1..].starts_with('(')
                && let Some(close_paren) = text[label_end + 2..].find(')')
            {
                out.push_str(&text[i + 1..label_end]);
                i = label_end + 2 + close_paren + 1;
                continue;
            }
        }
        let ch = text[i..].chars().next().expect("valid utf8");
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn heading_anchors(markdown: &str) -> HashSet<String> {
    let prose = without_fences(markdown);
    let mut anchors = HashSet::new();
    for line in prose.lines() {
        let trimmed = line.trim_end();
        let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
        if (1..=6).contains(&hashes) && trimmed[hashes..].starts_with(char::is_whitespace) {
            let title = trimmed[hashes..].trim().trim_end_matches('#').trim();
            let plain = strip_markdown_links(title).to_lowercase();
            let mut base = String::new();
            for ch in plain.chars() {
                if ch.is_alphanumeric() || ch == '_' || ch == '-' {
                    base.push(ch);
                } else if ch == ' ' {
                    base.push('-');
                }
            }
            let mut anchor = base.clone();
            let mut suffix = 0usize;
            while !anchors.insert(anchor.clone()) {
                suffix += 1;
                anchor = format!("{base}-{suffix}");
            }
        }
    }
    for attr in ["id=\"", "id='", "name=\"", "name='"] {
        let quote = attr.as_bytes()[attr.len() - 1] as char;
        let mut rest = prose.as_str();
        while let Some(pos) = rest.find(attr) {
            let after = &rest[pos + attr.len()..];
            if let Some(end) = after.find(quote) {
                anchors.insert(after[..end].to_owned());
                rest = &after[end + 1..];
            } else {
                break;
            }
        }
    }
    anchors
}

fn walk_files(dir: &Path, skip_upstream: bool, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str == "node_modules" {
            continue;
        }
        if skip_upstream {
            let norm = path.to_string_lossy().replace('\\', "/");
            if norm.ends_with("deploy/hostinger/supabase/upstream") {
                continue;
            }
        }
        if path.is_dir() {
            walk_files(&path, skip_upstream, out);
        } else {
            out.push(path);
        }
    }
}

fn normalize_path(path: &Path) -> PathBuf {
    let mut stack = Vec::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                stack.pop();
            }
            other => stack.push(other),
        }
    }
    stack.into_iter().collect()
}

fn decode_percent(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(byte) = u8::from_str_radix(&input[i + 1..i + 3], 16)
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[test]
fn documentation_heading_anchors_handle_duplicates_unicode_and_fences() {
    let anchors = heading_anchors(
        "# Labels for pull requests\n\
         ## Labels for pull requests\n\
         ## Prüfung — `main`\n\
         ```md\n\
         ## Not a heading\n\
         ```\n\
         <a id=\"stable-link\"></a>",
    );
    assert!(anchors.contains("labels-for-pull-requests"));
    assert!(anchors.contains("labels-for-pull-requests-1"));
    assert!(anchors.contains("prüfung--main"));
    assert!(anchors.contains("stable-link"));
    assert!(!anchors.contains("not-a-heading"));
}

#[test]
fn repository_documentation_links_and_heading_fragments_resolve() {
    let root = repo_root();
    let mut all_files = Vec::new();
    for rel in [
        ".github",
        "docs",
        "deploy",
        "scripts/examples",
        "backend/src/assets",
    ] {
        walk_files(&root.join(rel), true, &mut all_files);
    }
    let md_files: Vec<PathBuf> = all_files
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "md"))
        .collect();
    assert!(md_files.len() >= 24, "expected maintained markdown docs");

    let mut cache: HashMap<PathBuf, String> = HashMap::new();
    let mut headings: HashMap<PathBuf, HashSet<String>> = HashMap::new();
    let mut broken = Vec::new();
    let mut links = 0usize;

    for file in &md_files {
        let content = cache
            .entry(file.clone())
            .or_insert_with(|| fs::read_to_string(file).expect("read markdown"))
            .clone();
        let prose = without_fences(&content);
        let mut rest = prose.as_str();
        while let Some(pos) = rest.find("](") {
            let after = &rest[pos + 2..];
            let Some(end) = after.find(')') else { break };
            let raw = after[..end].trim();
            rest = &after[end + 1..];

            let mut target = if raw.starts_with('<') && raw.ends_with('>') {
                raw[1..raw.len() - 1].to_owned()
            } else {
                raw.split(|c: char| c.is_whitespace())
                    .next()
                    .unwrap_or("")
                    .to_owned()
            };
            if target.is_empty() || target.contains("://") || target.starts_with("mailto:") {
                continue;
            }
            if let Some(colon) = target.find(':')
                && !target[..colon].contains('/')
                && target[..colon]
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
            {
                continue;
            }

            let (path_part, fragment) = match target.split_once('#') {
                Some((p, f)) => (p, Some(f)),
                None => (target.as_str(), None),
            };
            let resolved = if path_part.is_empty() {
                file.clone()
            } else {
                let decoded = decode_percent(path_part);
                normalize_path(&file.parent().unwrap_or(&root).join(decoded))
            };
            links += 1;
            if resolved.extension().is_some_and(|e| e == "md") {
                let Ok(doc_text) = fs::read_to_string(&resolved) else {
                    broken.push(format!("{} -> {}", file.display(), resolved.display()));
                    continue;
                };
                if let Some(frag) = fragment {
                    let set = headings
                        .entry(resolved.clone())
                        .or_insert_with(|| heading_anchors(&doc_text));
                    let decoded_frag = decode_percent(frag);
                    if !set.contains(&decoded_frag) {
                        broken.push(format!(
                            "{} -> {}#{decoded_frag} (missing heading)",
                            file.display(),
                            resolved.display()
                        ));
                    }
                }
            } else if !resolved.exists() {
                broken.push(format!("{} -> {}", file.display(), resolved.display()));
            }
            target.clear();
        }
    }
    assert!(links > 40, "expected >40 documentation links, saw {links}");
    assert!(broken.is_empty(), "broken doc links: {broken:?}");
}

#[test]
fn documentation_inventory_and_api_reference_match_contracts_and_frontend() {
    let root = repo_root();
    let docs_entries: BTreeSet<String> = fs::read_dir(root.join("docs"))
        .expect("read docs/")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    let expected_docs: BTreeSet<String> = [
        "README.md",
        "AGENTS.md",
        "CONTRIBUTING.md",
        "API_REFERENCE.md",
        "PRODUCT.md",
        "GUIDE.md",
        "MIGRATION.md",
        "FEATURES.md",
        "FILE-MALWARE-SCANNING.md",
        "LMS-PACKAGES.md",
        "PRODUCTION-READINESS.md",
        "architecture",
        "customer-handoff",
        "sales",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    assert_eq!(docs_entries, expected_docs);

    let handoff: BTreeSet<String> = fs::read_dir(root.join("docs/customer-handoff"))
        .expect("read customer-handoff")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        handoff,
        [
            "ACCEPTANCE-AND-HANDOVER.en.md",
            "CUSTOMER-LICENCE.en.md",
            "OPERATIONS-AND-SUPPORT.en.md",
            "README.md",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect()
    );

    let sales: BTreeSet<String> = fs::read_dir(root.join("docs/sales"))
        .expect("read docs/sales")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        sales,
        [
            "luminovia-flyer-de.pdf",
            "luminovia-flyer-en.pdf",
            "luminovia-sales-deck-de.pptx",
            "luminovia-sales-deck-en.pptx",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect()
    );

    // Account HTTP facade table vs backend/src/contracts/accounts.json.
    let accounts_json: Value = serde_json::from_slice(
        &fs::read(root.join("backend/src/contracts/accounts.json")).expect("accounts.json"),
    )
    .expect("parse accounts.json");
    let mut expected_routes = Vec::new();
    for (path, methods) in accounts_json["paths"].as_object().expect("paths object") {
        let stripped = path.strip_prefix("/v1").unwrap_or(path);
        for method in methods.as_object().expect("methods object").keys() {
            expected_routes.push(format!("{} {stripped}", method.to_ascii_uppercase()));
        }
    }

    let api_ref =
        fs::read_to_string(root.join("docs/API_REFERENCE.md")).expect("read API_REFERENCE.md");
    let account_table = api_ref
        .split("## Account HTTP facade")
        .nth(1)
        .and_then(|s| s.split("## Permanent deletion").next())
        .expect("account facade section");
    let actual_routes: Vec<String> = account_table
        .lines()
        .filter_map(|line| {
            let cols: Vec<&str> = line.split('|').map(str::trim).collect();
            let method = *cols.get(1)?;
            let path = *cols.get(2)?;
            if matches!(method, "GET" | "POST" | "PATCH" | "PUT" | "DELETE")
                && path.starts_with('/')
            {
                Some(format!("{method} {path}"))
            } else {
                None
            }
        })
        .collect();
    let expected_set: BTreeSet<String> = expected_routes.iter().cloned().collect();
    let actual_set: BTreeSet<String> = actual_routes.iter().cloned().collect();
    assert_eq!(actual_routes.len(), expected_routes.len());
    assert_eq!(actual_set, expected_set);

    // Upload scan wording.
    let files_section = api_ref
        .split("## Files and printable documents")
        .nth(1)
        .and_then(|s| s.split("## ").next())
        .expect("files section")
        .to_lowercase();
    assert!(files_section.contains("actual byte and format validation"));
    assert!(files_section.contains("format validation is the default"));
    assert!(files_section.contains("releases only new uploads with a clean verdict"));
    assert!(files_section.contains("scanner_unavailable"));

    // Feature guide RPCs exist in public function inventory.
    let matrix = api_ref
        .split("## Implemented feature and configuration entry points")
        .nth(1)
        .and_then(|s| s.split("### Recent settings and action contracts").next())
        .expect("feature matrix");
    let pub_inventory = api_ref
        .split("## Replayed public function inventory")
        .nth(1)
        .and_then(|s| s.split("## Files and printable documents").next())
        .expect("public inventory");
    let available_rpcs: HashSet<&str> = pub_inventory
        .lines()
        .filter_map(|line| {
            let first = line.strip_prefix("| ")?.split('|').next()?.trim();
            (!first.is_empty() && first.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'))
                .then_some(first)
        })
        .collect();
    let mut named_rpcs = Vec::new();
    let mut rest = matrix;
    while let Some(pos) = rest.find('`') {
        let after = &rest[pos + 1..];
        let Some(end) = after.find('`') else { break };
        let token = &after[..end];
        rest = &after[end + 1..];
        if token.len() > 1
            && token.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
            && token.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
        {
            named_rpcs.push(token);
        }
    }
    assert!(named_rpcs.len() > 45);
    let missing_rpcs: Vec<_> = named_rpcs
        .into_iter()
        .filter(|name| !available_rpcs.contains(name))
        .collect();
    assert!(
        missing_rpcs.is_empty(),
        "undocumented RPCs: {missing_rpcs:?}"
    );

    // Nuxt frontend uses zero direct `.from("...")` / `.from('...')` table queries,
    // and every literal `.rpc(...)` / `scopedRpc(..., ...)` name exists in the public
    // SQL inventory (API_REFERENCE.md) or the native Rust registry (native-api.md).
    let native_api = fs::read_to_string(root.join("docs/architecture/revamp/native-api.md"))
        .expect("read native-api.md");
    let mut allowed_rpcs: HashSet<&str> = available_rpcs.clone();
    for line in native_api.lines() {
        if let Some(after) = line.strip_prefix("| `/rest/v1/rpc/")
            && let Some((name, _)) = after.split_once('`')
            && !name.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        {
            allowed_rpcs.insert(name);
        }
    }

    let rest_inventory = api_ref
        .split("## Replayed authenticated REST relations")
        .nth(1)
        .and_then(|s| s.split("## Replayed public function inventory").next())
        .expect("rest inventory");
    let mut frontend_files = Vec::new();
    walk_files(&root.join("frontend/app"), false, &mut frontend_files);
    let mut direct_from = Vec::new();
    let mut used_rpcs = BTreeSet::new();
    for path in frontend_files {
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if !(name.ends_with(".ts") || name.ends_with(".vue"))
            || name.ends_with(".test.ts")
            || name.ends_with(".spec.ts")
            || path
                .components()
                .any(|c| matches!(c.as_os_str().to_str(), Some("test" | "tests")))
        {
            continue;
        }
        let text = fs::read_to_string(&path).expect("read frontend/app file");
        for needle in [".from(", ".rpc(", "scopedRpc("] {
            let mut s = text.as_str();
            while let Some(pos) = s.find(needle) {
                let mut after = &s[pos + needle.len()..];
                if needle == "scopedRpc(" {
                    let Some((_, rest)) = after.split_once(',') else {
                        break;
                    };
                    after = rest;
                }
                let trimmed = after.trim_start();
                let quote = match trimmed.as_bytes().first() {
                    Some(b'"') => '"',
                    Some(b'\'') => '\'',
                    _ => {
                        s = after;
                        continue;
                    }
                };
                let inner = &trimmed[1..];
                let Some(end) = inner.find(quote) else {
                    break;
                };
                let lit = &inner[..end];
                if needle == ".from(" {
                    direct_from.push(format!("{}: {lit}", path.display()));
                } else if !lit.is_empty()
                    && lit
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
                {
                    used_rpcs.insert(lit.to_owned());
                }
                s = &inner[end + 1..];
            }
        }
    }
    assert!(
        direct_from.is_empty(),
        "unexpected direct .from() table queries in frontend/app: {direct_from:?}"
    );
    assert!(
        used_rpcs.len() >= 25,
        "expected >=25 literal RPC calls in frontend/app, saw {}",
        used_rpcs.len()
    );
    let missing_rpcs: Vec<_> = used_rpcs
        .into_iter()
        .filter(|rpc| !allowed_rpcs.contains(rpc.as_str()))
        .collect();
    assert!(
        missing_rpcs.is_empty(),
        "frontend RPCs missing from API_REFERENCE.md and native-api.md: {missing_rpcs:?}"
    );
    assert!(rest_inventory.contains("| personal_events"));
    assert!(rest_inventory.contains("| lecturer_topics"));
}
