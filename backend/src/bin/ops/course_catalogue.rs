//! Course building-block catalogue parser, deterministic SQL renderer, and CLI.
//! Ported from `scripts/course-catalogue.mjs`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
#[cfg(test)]
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

#[cfg(test)]
use flate2::read::GzDecoder;
use luminovia_backend::hex::{is_lower_hex, sha256_hex};
use serde::{Deserialize, Serialize};
#[cfg(test)]
use serde_json::Value;

const IDENTITIES_HASH: &str = "38731a3bca468ea34593388ebc59428a06880cb84623ad8d175a9045b91652b2";
#[cfg(test)]
const NEUTRAL_MIGRATION_HASH: &str =
    "27f64eaa6b79778cf7c94add760fe6d98c9d0bbbcd34a3c98fadd37de4c026ef";
#[cfg(test)]
const ARCHIVE_PAYLOAD_HASH: &str =
    "d4d4ad2f3864f30503f37fcf3b2bb615d13424711d578f2344da18103c4fdea3";
const CONTINUATION_NOTES: &str = "LPC3/LPC4 sind die Bausteinnamen gemäß Kurzzeichen im Quelldokument. Die Dateinamen LPIC3/LPIC4 enthalten dieselben Bausteininhalte in einer neueren Layoutfassung. Die Einordnung folgt auf bereits absolvierte 101-500-Inhalte. Historische Titel und Inhalte bleiben als Quelle erkennbar.";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CatalogueSource {
    pub id: String,
    pub file_name: String,
    pub sha256: String,
    pub page_count: usize,
    pub content_pages: Vec<usize>,
    pub created_on: String,
    pub revision_on: String,
    pub is_primary: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CatalogueBlock {
    pub id: String,
    pub provider: String,
    pub code: String,
    pub title: String,
    pub syllabus: String,
    pub duration_days: i64,
    pub duration_hours: i64,
    pub theory_percent: Option<i64>,
    pub practice_percent: Option<i64>,
    pub description: String,
    pub prerequisites: String,
    pub notes: String,
    pub default_template_id: String,
    pub sources: Vec<CatalogueSource>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CourseCatalogue {
    pub schema_version: u64,
    pub provider: String,
    pub source_count: usize,
    pub blocks: Vec<CatalogueBlock>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct IdentityBlock {
    code: String,
    id: String,
    template_id: String,
    source_id: String,
    title_hash: String,
    description_hash: String,
    syllabus_hash: String,
    prerequisites_hash: String,
    notes_hash: String,
}

#[derive(Debug, Clone, Default)]
struct OrderedSourceIds(Vec<(String, String)>);

impl OrderedSourceIds {
    fn get(&self, key: &str) -> Option<&String> {
        self.0.iter().find_map(|(k, v)| (k == key).then_some(v))
    }
}

impl Serialize for OrderedSourceIds {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (k, v) in &self.0 {
            map.serialize_entry(k, v)?;
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for OrderedSourceIds {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = OrderedSourceIds;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a map of source id hashes")
            }
            fn visit_map<M: serde::de::MapAccess<'de>>(
                self,
                mut access: M,
            ) -> Result<Self::Value, M::Error> {
                let mut entries = Vec::with_capacity(access.size_hint().unwrap_or(0));
                while let Some((k, v)) = access.next_entry()? {
                    entries.push((k, v));
                }
                Ok(OrderedSourceIds(entries))
            }
        }
        deserializer.deserialize_map(Visitor)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CatalogueIdentities {
    schema_version: u64,
    provider_hash: String,
    blocks: Vec<IdentityBlock>,
    source_ids: OrderedSourceIds,
}

#[derive(Debug, Clone)]
pub struct ExtractedBlock {
    pub code: String,
    pub title: String,
    pub syllabus: String,
    pub duration_days: i64,
    pub duration_hours: i64,
    pub theory_percent: Option<i64>,
    pub practice_percent: Option<i64>,
    pub source: CatalogueSource,
}

#[derive(Debug, Clone)]
pub struct SourceFileInput {
    pub file_name: String,
    pub text: String,
    pub sha256: String,
}

#[cfg(test)]
#[derive(Debug, Serialize)]
struct NeutralRow<'a> {
    id: &'a str,
    template_id: &'a str,
    source_id: &'a str,
    provider_hash: &'a str,
    title_hash: &'a str,
    description_hash: &'a str,
    syllabus_hash: &'a str,
    prerequisites_hash: &'a str,
    notes_hash: &'a str,
    title: String,
    description: &'a str,
    notes: &'a str,
}

pub fn repo_root() -> PathBuf {
    if let Ok(cwd) = std::env::current_dir()
        && cwd
            .join("backend/data/course-building-blocks.json")
            .is_file()
    {
        return cwd;
    }
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if let Some(parent) = manifest_dir.parent()
        && parent
            .join("backend/data/course-building-blocks.json")
            .is_file()
    {
        return parent.to_path_buf();
    }
    std::env::current_dir().unwrap_or(manifest_dir)
}

fn load_identities(root: &Path) -> Result<CatalogueIdentities, String> {
    let raw = fs::read_to_string(root.join("backend/data/course-catalogue-identities.json"))
        .map_err(|e| format!("Failed to read course-catalogue-identities.json: {e}"))?;
    let parsed: CatalogueIdentities = serde_json::from_str(&raw)
        .map_err(|e| format!("Failed to parse course-catalogue-identities.json: {e}"))?;
    let compact = serde_json::to_string(&parsed)
        .map_err(|e| format!("Failed to serialize identities: {e}"))?;
    if sha256_hex(compact.as_bytes()) != IDENTITIES_HASH {
        return Err("Course catalogue identities differ from the reviewed provenance".to_owned());
    }
    Ok(parsed)
}

fn stable_catalogue_id(identities: &CatalogueIdentities, value: &str) -> String {
    for block in &identities.blocks {
        if value.strip_prefix("block:") == Some(block.code.as_str()) {
            return block.id.clone();
        }
        if value.strip_prefix("template:") == Some(block.code.as_str()) {
            return block.template_id.clone();
        }
    }
    if value.starts_with("source:") {
        let digest = sha256_hex(value.as_bytes());
        if let Some(source) = identities.source_ids.get(&digest) {
            return source.clone();
        }
    }
    let hex = sha256_hex(format!("luminovia-course-catalogue:{value}").as_bytes());
    format!(
        "{}-{}-4{}-a{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[13..16],
        &hex[17..20],
        &hex[20..32]
    )
}

fn tidy(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn extract_after_colon_alnum(text: &str, label: &str) -> Option<String> {
    let idx = text.find(label)?;
    let rest = text[idx + label.len()..].trim_start();
    let token: String = rest
        .chars()
        .take_while(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        .collect();
    if token.is_empty() { None } else { Some(token) }
}

fn parse_duration(text: &str) -> Option<(i64, i64)> {
    let mut search = text;
    while let Some(idx) = search.find("Bausteindauer") {
        let after = search[idx + "Bausteindauer".len()..].trim_start();
        let days_digits: String = after.chars().take_while(char::is_ascii_digit).collect();
        if !days_digits.is_empty() {
            let after_days = after[days_digits.len()..].trim_start();
            if let Some(after_tage) = after_days.strip_prefix("Tage,") {
                let before_std = after_tage.trim_start();
                let hrs_digits: String = before_std
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect();
                if !hrs_digits.is_empty()
                    && before_std[hrs_digits.len()..]
                        .trim_start()
                        .starts_with("Std.")
                    && let (Ok(d), Ok(h)) = (days_digits.parse::<i64>(), hrs_digits.parse::<i64>())
                {
                    return Some((d, h));
                }
            }
        }
        search = &search[idx + "Bausteindauer".len()..];
    }
    None
}

fn parse_ratio(text: &str) -> Option<(i64, i64)> {
    let idx = text.find("Theorie/Praxis:")?;
    let rest = text[idx + "Theorie/Praxis:".len()..].trim_start();
    let left: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if left.is_empty() {
        return None;
    }
    let after_left = rest[left.len()..].trim_start();
    let after_colon = after_left.strip_prefix(':')?.trim_start();
    let right: String = after_colon
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    if right.is_empty() {
        return None;
    }
    Some((left.parse().ok()?, right.parse().ok()?))
}

fn is_german_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[0].is_ascii_digit()
        && b[1].is_ascii_digit()
        && b[2] == b'.'
        && b[3].is_ascii_digit()
        && b[4].is_ascii_digit()
        && b[5] == b'.'
        && b[6..10].iter().all(u8::is_ascii_digit)
}

fn extract_dates_iso(text: &str) -> Vec<String> {
    let mut dates = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i + 10 <= bytes.len() {
        if let Some(slice) = text.get(i..i + 10)
            && is_german_date(slice)
        {
            dates.push(format!(
                "{}-{}-{}",
                &slice[6..10],
                &slice[3..5],
                &slice[0..2]
            ));
            i += 10;
            continue;
        }
        let step = text[i..].chars().next().map_or(1, char::len_utf8);
        i += step;
    }
    dates
}

fn is_footer_page_line(line: &str) -> bool {
    line.len() >= 12
        && is_german_date(&line[..10])
        && line.as_bytes()[10].is_ascii_whitespace()
        && line[10..].trim().bytes().all(|b| b.is_ascii_digit())
}

fn is_beratung_line(line: &str) -> bool {
    let Some(rest) = line.strip_prefix("Beratung") else {
        return false;
    };
    rest.trim_start()
        .chars()
        .next()
        .is_some_and(|c| c == '|' || c == '·')
}

#[cfg(test)]
pub fn extract_building_block(
    root: &Path,
    text: &str,
    file_name: &str,
    sha256: &str,
) -> Result<ExtractedBlock, String> {
    let identities = load_identities(root)?;
    extract_building_block_with(&identities, text, file_name, sha256)
}

fn extract_building_block_with(
    identities: &CatalogueIdentities,
    text: &str,
    file_name: &str,
    sha256: &str,
) -> Result<ExtractedBlock, String> {
    let code = extract_after_colon_alnum(text, "Kurzzeichen:")
        .ok_or_else(|| format!("Unrecognised building-block structure: {file_name}"))?;
    let title = text
        .split("Bausteinbezeichnung:")
        .nth(1)
        .and_then(|s| s.split("Erstellt am:").next())
        .map(tidy)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("Unrecognised building-block structure: {file_name}"))?;
    let (duration_days, duration_hours) = parse_duration(text)
        .ok_or_else(|| format!("Unrecognised building-block structure: {file_name}"))?;
    let content_marker = text
        .find("Bausteininhalt:")
        .ok_or_else(|| format!("Unrecognised building-block structure: {file_name}"))?;
    let content_start = content_marker + "Bausteininhalt:".len();
    let tail = &text[content_start..];
    let content_end_rel = [tail.find("Als Dozent"), tail.find("Theorie/Praxis:")]
        .into_iter()
        .flatten()
        .min()
        .filter(|&v| v > 0)
        .ok_or_else(|| format!("Unrecognised building-block structure: {file_name}"))?;
    if !is_lower_hex(sha256, 64) {
        return Err(format!(
            "Unrecognised building-block structure: {file_name}"
        ));
    }
    let content_end = content_start + content_end_rel;
    let raw = text[content_start..content_end].replace('\x0c', "\n");

    let mut paragraphs = Vec::new();
    let mut current_para: Vec<String> = Vec::new();
    for line in raw.split('\n') {
        if line.trim().is_empty() {
            if !current_para.is_empty() {
                paragraphs.push(std::mem::take(&mut current_para));
            }
        } else {
            current_para.push(line.to_owned());
        }
    }
    if !current_para.is_empty() {
        paragraphs.push(current_para);
    }

    let mut rendered_paragraphs = Vec::new();
    for para_lines in paragraphs {
        let mut result: Vec<String> = Vec::new();
        for raw_line in para_lines {
            let line = tidy(&raw_line);
            if line.is_empty() || is_footer_page_line(&line) || is_beratung_line(&line) {
                continue;
            }
            let bullet_dash = line.starts_with("--") || line.starts_with('-');
            let bullet_num = line.chars().take_while(char::is_ascii_digit).count();
            let is_numbered = bullet_num > 0 && line[bullet_num..].starts_with('.');
            let is_bullet = bullet_dash || is_numbered;
            let cleaned = if let Some(rest) = line.strip_prefix("--") {
                format!("- {}", rest.trim_start())
            } else if let Some(rest) = line.strip_prefix('-') {
                format!("- {}", rest.trim_start())
            } else {
                line
            };
            if result.last().is_some_and(|prev| prev == &cleaned) {
                continue;
            }
            if !is_bullet
                && let Some(prev) = result.last_mut()
                && prev.starts_with("- ")
            {
                prev.push(' ');
                prev.push_str(&cleaned);
            } else {
                result.push(cleaned);
            }
        }
        if !result.is_empty() {
            rendered_paragraphs.push(result.join("\n"));
        }
    }

    let syllabus = rendered_paragraphs.join("\n\n").trim().to_owned();
    let dates = extract_dates_iso(text);
    let created_on = dates.first().cloned().unwrap_or_default();
    let revision_on = dates.last().cloned().unwrap_or_default();
    let ratio = parse_ratio(text);
    let first_page = text[..content_start].split('\x0c').count();
    let last_page = text[..content_end].split('\x0c').count();
    let page_count = text.split('\x0c').count() - usize::from(text.ends_with('\x0c'));
    let content_pages = (first_page..=last_page).collect();

    Ok(ExtractedBlock {
        code,
        title,
        syllabus,
        duration_days,
        duration_hours,
        theory_percent: ratio.map(|(t, _)| t),
        practice_percent: ratio.map(|(_, p)| p),
        source: CatalogueSource {
            id: stable_catalogue_id(identities, &format!("source:{file_name}:{sha256}")),
            file_name: file_name.to_owned(),
            sha256: sha256.to_owned(),
            page_count,
            content_pages,
            created_on,
            revision_on,
            is_primary: false,
        },
    })
}

pub fn build_catalogue(root: &Path, files: &[SourceFileInput]) -> Result<CourseCatalogue, String> {
    let identities = load_identities(root)?;
    let mut sorted = files.to_vec();
    sorted.sort_by(|a, b| a.file_name.cmp(&b.file_name));

    let mut grouped: BTreeMap<String, CatalogueBlock> = BTreeMap::new();
    for input in &sorted {
        let row =
            extract_building_block_with(&identities, &input.text, &input.file_name, &input.sha256)?;
        if let Some(existing) = grouped.get_mut(&row.code) {
            if existing.title != row.title
                || existing.syllabus != row.syllabus
                || existing.duration_days != row.duration_days
                || existing.duration_hours != row.duration_hours
            {
                return Err(format!(
                    "Conflicting sources for {}; manual version review required",
                    row.code
                ));
            }
            existing.sources.push(row.source);
            continue;
        }
        let linux_cont = row.code == "LPC3" || row.code == "LPC4";
        let description = format!(
            "Kursbaustein {}: {}. Dauer laut Bausteinbeschreibung: {} Tage, {} Std.",
            row.code, row.title, row.duration_days, row.duration_hours
        );
        let prerequisites = if linux_cont {
            "Die Inhalte der LPIC-1-Prüfung 101-500 wurden bereits absolviert. LPC3 und LPC4 bereiten gemeinsam auf die Prüfung 102-500 vor; LPC4 schließt an LPC3 an.".to_owned()
        } else {
            String::new()
        };
        let notes = if linux_cont {
            CONTINUATION_NOTES.to_owned()
        } else {
            "Historischer Bausteininhalt gemäß referenziertem Quelldokument. Genannte Prüfungskennungen sind keine Bestätigung aktueller Zertifizierungsanforderungen.".to_owned()
        };
        grouped.insert(
            row.code.clone(),
            CatalogueBlock {
                id: stable_catalogue_id(&identities, &format!("block:{}", row.code)),
                provider: "course-catalogue".to_owned(),
                code: row.code.clone(),
                title: row.title,
                syllabus: row.syllabus,
                duration_days: row.duration_days,
                duration_hours: row.duration_hours,
                theory_percent: row.theory_percent,
                practice_percent: row.practice_percent,
                description,
                prerequisites,
                notes,
                default_template_id: stable_catalogue_id(
                    &identities,
                    &format!("template:{}", row.code),
                ),
                sources: vec![row.source],
            },
        );
    }

    let mut blocks: Vec<CatalogueBlock> = grouped.into_values().collect();
    blocks.sort_by(|a, b| a.code.cmp(&b.code));
    for block in &mut blocks {
        block.sources.sort_by(|a, b| {
            b.revision_on
                .cmp(&a.revision_on)
                .then_with(|| a.file_name.cmp(&b.file_name))
        });
        if let Some(first) = block.sources.first_mut() {
            first.is_primary = true;
        }
    }

    Ok(CourseCatalogue {
        schema_version: 1,
        provider: "course-catalogue".to_owned(),
        source_count: files.len(),
        blocks,
    })
}

fn sql_str_literal(value: &str) -> Result<String, String> {
    if value.contains('\0') {
        return Err("Invalid catalogue value".to_owned());
    }
    let escaped = value
        .replace('\\', "\\\\")
        .replace('\'', "''")
        .replace('\n', "\\n")
        .replace('\r', "\\r");
    Ok(format!("E'{escaped}'"))
}

fn sql_opt_int(value: Option<i64>) -> String {
    value.map_or_else(|| "null".to_owned(), |v| v.to_string())
}

fn sql_insert(table: &str, columns: &str, rows: &[String]) -> String {
    format!(
        "insert into public.{table}({columns}) values\n{}\non conflict(id) do nothing;",
        rows.join(",\n")
    )
}

pub fn render_catalogue_sql(root: &Path, catalogue: &CourseCatalogue) -> Result<String, String> {
    let json = serde_json::to_string(catalogue).map_err(|e| e.to_string())?;
    if json.contains("$course_catalogue$") || json.contains("$course_import$") {
        return Err("SQL delimiter occurs in source".to_owned());
    }
    if catalogue.schema_version != 1
        || catalogue.provider != "course-catalogue"
        || catalogue.blocks.is_empty()
    {
        return Err("Invalid course catalogue".to_owned());
    }
    let identities = load_identities(root)?;
    let mut ids = BTreeSet::new();
    let mut check_id = |value: &str, key: &str| -> Result<(), String> {
        if !ids.insert(value.to_owned()) || value != stable_catalogue_id(&identities, key) {
            return Err("Unrecognised or repeated catalogue identity".to_owned());
        }
        Ok(())
    };

    let mut blocks = Vec::new();
    let mut sources = Vec::new();
    let mut templates = Vec::new();
    let mut links = Vec::new();

    for b in &catalogue.blocks {
        check_id(&b.id, &format!("block:{}", b.code))?;
        check_id(&b.default_template_id, &format!("template:{}", b.code))?;
        let primaries: Vec<&CatalogueSource> = b.sources.iter().filter(|s| s.is_primary).collect();
        if primaries.len() != 1 || b.provider != catalogue.provider {
            return Err(
                "Each block requires one primary source and the catalogue namespace".to_owned(),
            );
        }
        blocks.push(format!(
            "({},{},{},{},{},{},{},{},{},{},{},{})",
            sql_str_literal(&b.id)?,
            sql_str_literal(&b.provider)?,
            sql_str_literal(&b.code)?,
            sql_str_literal(&b.title)?,
            sql_str_literal(&b.description)?,
            sql_str_literal(&b.syllabus)?,
            sql_str_literal(&b.prerequisites)?,
            b.duration_days,
            b.duration_hours,
            sql_opt_int(b.theory_percent),
            sql_opt_int(b.practice_percent),
            sql_str_literal(&b.notes)?
        ));
        for s in &b.sources {
            check_id(&s.id, &format!("source:{}:{}", s.file_name, s.sha256))?;
            if s.content_pages.is_empty()
                || !s.content_pages.iter().all(|&p| p > 0 && p <= s.page_count)
            {
                return Err("Invalid catalogue source".to_owned());
            }
            let pages = format!(
                "{{{}}}",
                s.content_pages
                    .iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join(",")
            );
            sources.push(format!(
                "({},{},{},{},{},{},{},{},{})",
                sql_str_literal(&s.id)?,
                sql_str_literal(&b.id)?,
                sql_str_literal(&s.file_name)?,
                sql_str_literal(&s.sha256)?,
                s.page_count,
                sql_str_literal(&pages)?,
                sql_str_literal(&s.created_on)?,
                sql_str_literal(&s.revision_on)?,
                s.is_primary
            ));
        }
        templates.push(format!(
            "({},{},{},{},{},{},{})",
            sql_str_literal(&b.default_template_id)?,
            sql_str_literal(&format!("{} · {}", b.code, b.title))?,
            sql_str_literal(&b.description)?,
            sql_str_literal(&b.syllabus)?,
            sql_str_literal(&b.prerequisites)?,
            sql_str_literal(&b.id)?,
            sql_str_literal(&primaries[0].id)?
        ));
        links.push(format!(
            "({},{})",
            sql_str_literal(&b.id)?,
            sql_str_literal(&b.default_template_id)?
        ));
    }

    if catalogue.source_count != sources.len() {
        return Err("Catalogue source count mismatch".to_owned());
    }

    Ok([
        "-- BEGIN GENERATED COURSE CATALOGUE".to_owned(),
        "begin;".to_owned(),
        "set local search_path=pg_catalog;".to_owned(),
        sql_insert(
            "building_blocks",
            "id,provider,code,title,description,syllabus,prerequisites,duration_days,duration_hours,theory_percent,practice_percent,notes",
            &blocks,
        ),
        sql_insert(
            "building_block_sources",
            "id,building_block_id,file_name,sha256,page_count,content_pages,created_on,revision_on,is_primary",
            &sources,
        ),
        sql_insert(
            "course_templates",
            "id,title,description,syllabus,prerequisites,building_block_id,building_block_source_id",
            &templates,
        ),
        "update public.building_blocks b set default_template_id=t.id from (values".to_owned(),
        links.join(",\n"),
        ") v(block_id,template_id) join public.course_templates t on t.id=v.template_id::uuid".to_owned(),
        "where b.id=v.block_id::uuid and t.building_block_id=b.id and b.default_template_id is null;".to_owned(),
        "commit;".to_owned(),
        "-- END GENERATED COURSE CATALOGUE".to_owned(),
    ]
    .join("\n"))
}

#[cfg(test)]
pub fn read_historical_migration(root: &Path, prefix: &str) -> Result<String, String> {
    let missing = || {
        "Original catalogue provenance is unavailable. Reading historical labels requires the reviewed migration history.".to_owned()
    };
    let archive_path = root.join("supabase/migration-history.gz");
    if archive_path.is_file() {
        let compressed = fs::read(&archive_path).map_err(|_| missing())?;
        let mut decoder = GzDecoder::new(compressed.as_slice());
        let mut raw = Vec::new();
        decoder.read_to_end(&mut raw).map_err(|_| missing())?;
        if sha256_hex(&raw) != ARCHIVE_PAYLOAD_HASH {
            return Err(missing());
        }
        let sep = raw
            .windows(2)
            .position(|w| w == b"\n\n")
            .ok_or_else(missing)?;
        let header = std::str::from_utf8(&raw[..=sep])
            .map_err(|_| missing())?
            .strip_prefix("luminovia-migrations-v1\nversion\tfilename\tsize\tsha256\n")
            .ok_or_else(missing)?;
        let mut payload = &raw[sep + 2..];
        for row in header.split_terminator('\n') {
            let mut parts = row.split('\t');
            let _ver = parts.next().ok_or_else(missing)?;
            let name = parts.next().ok_or_else(missing)?;
            let size: usize = parts
                .next()
                .and_then(|s| s.parse().ok())
                .ok_or_else(missing)?;
            if size > payload.len() {
                return Err(missing());
            }
            let (sql_bytes, rest) = payload.split_at(size);
            payload = rest;
            if name.starts_with(prefix) {
                return String::from_utf8(sql_bytes.to_vec()).map_err(|_| missing());
            }
        }
    }
    let dir = root.join("supabase/migrations");
    if dir.is_dir() {
        let mut entries: Vec<PathBuf> = fs::read_dir(&dir)
            .map_err(|_| missing())?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .collect();
        entries.sort();
        for p in entries {
            if p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(prefix))
            {
                return fs::read_to_string(p).map_err(|_| missing());
            }
        }
    }
    Err(missing())
}

#[cfg(test)]
pub fn original_catalogue(root: &Path) -> Result<Value, String> {
    let source = read_historical_migration(root, "20261115155208_")?;
    let marker = "declare catalogue jsonb := $";
    let start = source
        .find(marker)
        .ok_or_else(|| "Original catalogue payload is missing".to_owned())?;
    let after_dollar = &source[start + marker.len() - 1..];
    let second_dollar = after_dollar[1..]
        .find('$')
        .ok_or_else(|| "Original catalogue payload is missing".to_owned())?;
    let tag = &after_dollar[..second_dollar + 2];
    let body_start = &after_dollar[tag.len()..];
    let end_marker = format!("{tag}::jsonb");
    let end = body_start
        .find(&end_marker)
        .ok_or_else(|| "Original catalogue payload is missing".to_owned())?;
    serde_json::from_str(&body_start[..end]).map_err(|e| e.to_string())
}

#[cfg(test)]
pub fn render_neutral_catalogue_migration(
    root: &Path,
    catalogue: &CourseCatalogue,
) -> Result<String, String> {
    let identities = load_identities(root)?;
    let by_id: BTreeMap<&str, &IdentityBlock> = identities
        .blocks
        .iter()
        .map(|b| (b.id.as_str(), b))
        .collect();
    let mut rows = Vec::with_capacity(catalogue.blocks.len());
    for block in &catalogue.blocks {
        let prior = by_id
            .get(block.id.as_str())
            .ok_or_else(|| "Neutralisation requires a reviewed original block".to_owned())?;
        rows.push(NeutralRow {
            id: &block.id,
            template_id: &block.default_template_id,
            source_id: &prior.source_id,
            provider_hash: &identities.provider_hash,
            title_hash: &prior.title_hash,
            description_hash: &prior.description_hash,
            syllabus_hash: &prior.syllabus_hash,
            prerequisites_hash: &prior.prerequisites_hash,
            notes_hash: &prior.notes_hash,
            title: format!("{} · {}", block.code, block.title),
            description: &block.description,
            notes: &block.notes,
        });
    }
    let json = serde_json::to_string(&rows).map_err(|e| e.to_string())?;
    if json.contains("$neutral_rows$") || json.contains("$neutral_import$") {
        return Err(
            "SQL delimiter occurs in source; choose a reviewed alternative delimiter".to_owned(),
        );
    }
    let cat_json = serde_json::to_string(catalogue).map_err(|e| e.to_string())?;
    let archived = read_historical_migration(root, "20261116032005_")?;
    if sha256_hex(archived.as_bytes()) != NEUTRAL_MIGRATION_HASH
        || !archived.contains(&format!("$neutral_rows${json}$neutral_rows$"))
        || !archived.contains(&format!("$course_catalogue${cat_json}$course_catalogue$"))
    {
        return Err("Catalogue differs from the sealed neutralisation release".to_owned());
    }
    Ok(archived.trim_end().to_owned())
}

pub async fn run_course_catalogue(args: &[String]) -> ExitCode {
    match run_impl(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

fn run_impl(args: &[String]) -> Result<(), String> {
    let root = repo_root();
    let cat_path = root.join("backend/data/course-building-blocks.json");
    if let Some(pos) = args.iter().position(|a| a == "--source-dir") {
        let folder = args
            .get(pos + 1)
            .ok_or_else(|| "--source-dir requires a local directory".to_owned())?;
        let mut names: Vec<PathBuf> = fs::read_dir(folder)
            .map_err(|e| format!("Failed to read {folder}: {e}"))?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
            })
            .collect();
        names.sort();
        let mut inputs = Vec::with_capacity(names.len());
        for path in &names {
            let file_name = path
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or_else(|| "Invalid PDF filename".to_owned())?
                .to_owned();
            let bytes = fs::read(path).map_err(|e| format!("Failed to read {file_name}: {e}"))?;
            let out = Command::new("pdftotext")
                .arg("-layout")
                .arg(path)
                .arg("-")
                .output()
                .map_err(|e| format!("Failed to run pdftotext: {e}"))?;
            if !out.status.success() {
                return Err(format!("pdftotext failed for {file_name}"));
            }
            let text = String::from_utf8(out.stdout)
                .map_err(|e| format!("Non-UTF-8 pdftotext output for {file_name}: {e}"))?;
            inputs.push(SourceFileInput {
                file_name,
                text,
                sha256: sha256_hex(&bytes),
            });
        }
        let catalogue = build_catalogue(&root, &inputs)?;
        if args.iter().any(|a| a == "--write") {
            let formatted = serde_json::to_string_pretty(&catalogue).map_err(|e| e.to_string())?;
            fs::write(&cat_path, format!("{formatted}\n"))
                .map_err(|e| format!("Failed to write catalogue: {e}"))?;
        } else {
            let existing: CourseCatalogue =
                serde_json::from_str(&fs::read_to_string(&cat_path).map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?;
            if existing != catalogue {
                return Err("Source catalogue differs; inspect before --write".to_owned());
            }
        }
        println!(
            "Verified {} PDF source versions / {} distinct course building blocks.",
            catalogue.source_count,
            catalogue.blocks.len()
        );
    } else {
        let catalogue: CourseCatalogue =
            serde_json::from_str(&fs::read_to_string(&cat_path).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        if args.iter().any(|a| a == "--migration-sql") {
            return Err(
                "The catalogue migration is sealed. Use --sql for disposable seed data.".to_owned(),
            );
        } else if args.iter().any(|a| a == "--sql") {
            println!("{}", render_catalogue_sql(&root, &catalogue)?);
        } else {
            println!(
                "{} source versions / {} course building blocks. Use --source-dir <local-folder> to verify the originals; --write explicitly updates the reviewed catalogue.",
                catalogue.source_count,
                catalogue.blocks.len()
            );
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "course_catalogue_tests.rs"]
mod tests;
