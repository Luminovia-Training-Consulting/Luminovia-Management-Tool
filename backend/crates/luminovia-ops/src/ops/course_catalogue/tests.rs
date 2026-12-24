use super::*;
use std::collections::HashSet;

fn load_catalogue(root: &Path) -> CourseCatalogue {
    let raw = fs::read_to_string(root.join("backend/data/course-building-blocks.json")).unwrap();
    serde_json::from_str(&raw).unwrap()
}

fn fixture(code: &str, syllabus: &str, revision: &str) -> String {
    format!(
        "Formblatt\nKurzzeichen: {code} Fachgebiet NW\nBausteinbezeichnung: Linux course\nErstellt am: 09.12.2022\nAutor: Private source author\nBausteindauer 10 Tage, 80 Std.\nBausteininhalt: {syllabus}\nAls Dozent/-in freely designed\nTheorie/Praxis: 40:60\nAusstattung: Not curriculum\n\n{revision} 1\x0c"
    )
}

#[test]
fn course_building_block_catalogue_covers_24_sources_and_22_codes() {
    let root = repo_root();
    let catalogue = load_catalogue(&root);
    assert_eq!(catalogue.source_count, 24);
    assert_eq!(catalogue.blocks.len(), 22);
    assert_eq!(
        catalogue
            .blocks
            .iter()
            .map(|b| b.sources.len())
            .sum::<usize>(),
        24
    );
    let mut all_ids = Vec::new();
    for row in &catalogue.blocks {
        all_ids.push(row.id.as_str());
        all_ids.push(row.default_template_id.as_str());
        for s in &row.sources {
            all_ids.push(s.id.as_str());
            assert!(is_lower_hex(&s.sha256, 64));
            assert!(s.content_pages.iter().all(|&p| p > 0 && p <= s.page_count));
        }
        assert_eq!(row.sources.iter().filter(|s| s.is_primary).count(), 1);
        assert_eq!(row.duration_days, 10);
        assert_eq!(row.duration_hours, 80);
    }
    assert_eq!(
        all_ids.iter().copied().collect::<HashSet<_>>().len(),
        all_ids.len()
    );

    for code in ["LPC3", "LPC4"] {
        let row = catalogue.blocks.iter().find(|b| b.code == code).unwrap();
        assert_eq!(row.sources.len(), 2);
        let suffix = code.chars().last().unwrap();
        assert_eq!(
            row.sources.iter().find(|s| s.is_primary).unwrap().file_name,
            format!("Bausteinbeschreibung-LPIC{suffix}.pdf")
        );
        assert!(row.prerequisites.contains("101-500"));
        assert!(row.prerequisites.contains("102-500"));
    }
    assert!(!catalogue.blocks.iter().any(|b| b.code == "CIS1"));
}

#[test]
fn only_approved_curriculum_text_and_provenance_enter_migration() {
    let root = repo_root();
    let catalogue = load_catalogue(&root);
    let extracted = extract_building_block(
        &root,
        &fixture("LPC3", "- Shell-Umgebung\n- Skripte\n", "09.09.2026"),
        "source.pdf",
        &"a".repeat(64),
    )
    .unwrap();
    assert_eq!(extracted.syllabus, "- Shell-Umgebung\n- Skripte");
    assert_eq!(extracted.source.revision_on, "2026-09-09");
    let json = serde_json::to_string(&extracted.source).unwrap();
    assert!(!extracted.syllabus.contains("Private source author"));
    assert!(!extracted.syllabus.contains("Not curriculum"));
    assert!(!json.contains("Private source author"));
    assert!(
        !serde_json::to_string(&catalogue)
            .unwrap()
            .contains("/home/")
    );
}

#[test]
fn alias_dedupe_compares_syllabus_and_rejects_conflicts() {
    let root = repo_root();
    let inputs = vec![
        SourceFileInput {
            file_name: "old.pdf".to_owned(),
            text: fixture("LPC3", "- Shell-Umgebung\n- Skripte\n", "05.09.2025"),
            sha256: "a".repeat(64),
        },
        SourceFileInput {
            file_name: "new.pdf".to_owned(),
            text: fixture("LPC3", "- Shell-Umgebung\n- Skripte\n", "09.09.2026"),
            sha256: "b".repeat(64),
        },
    ];
    let merged = build_catalogue(&root, &inputs).unwrap();
    assert_eq!(merged.blocks.len(), 1);
    assert_eq!(merged.blocks[0].sources.len(), 2);
    assert_eq!(merged.blocks[0].sources[0].file_name, "new.pdf");

    let mut conflict = inputs;
    conflict.push(SourceFileInput {
        file_name: "conflict.pdf".to_owned(),
        text: fixture("LPC3", "- Different actual curriculum", "09.09.2026"),
        sha256: "c".repeat(64),
    });
    let err = build_catalogue(&root, &conflict).unwrap_err();
    assert!(err.contains("Conflicting sources"), "{err}");
}

#[test]
fn neutral_catalogue_preserves_historical_identities_and_source_refs() {
    let root = repo_root();
    let catalogue = load_catalogue(&root);
    let original = original_catalogue(&root).unwrap();
    let orig_blocks = original["blocks"].as_array().unwrap();
    let orig_provider = original["provider"].as_str().unwrap();
    assert_eq!(catalogue.blocks.len(), orig_blocks.len());
    for current in &catalogue.blocks {
        let prior = orig_blocks
            .iter()
            .find(|b| b["id"] == current.id)
            .expect("prior block");
        let mut curr_val = serde_json::to_value(current).unwrap();
        curr_val["provider"] = prior["provider"].clone();
        curr_val["description"] = prior["description"].clone();
        curr_val["notes"] = prior["notes"].clone();
        assert_eq!(curr_val, *prior);
        assert_eq!(current.provider, "course-catalogue");
        assert!(
            current
                .description
                .starts_with(&format!("Kursbaustein {}:", current.code))
        );
        assert!(
            !serde_json::to_string(current)
                .unwrap()
                .contains(orig_provider)
        );
    }
}

#[test]
fn reviewed_neutral_catalogue_and_additive_migration_stay_reproducible() {
    let root = repo_root();
    let catalogue = load_catalogue(&root);
    let migration = read_historical_migration(
        &root,
        "20261116032005_customer_neutral_course_catalogue.sql",
    )
    .unwrap();
    assert_eq!(
        migration,
        format!(
            "{}\n",
            render_neutral_catalogue_migration(&root, &catalogue).unwrap()
        )
    );
    let err = extract_building_block(
        &root,
        "Malformed scanned source",
        "bad.pdf",
        &"a".repeat(64),
    )
    .unwrap_err();
    assert!(err.contains("Unrecognised"));
}

#[test]
fn sql_generation_rejects_nested_dollar_delimiters() {
    let root = repo_root();
    let catalogue = load_catalogue(&root);
    for delimiter in ["$course_catalogue$", "$course_import$"] {
        let mut modified = catalogue.clone();
        modified.blocks[0].notes = delimiter.to_owned();
        let err = render_catalogue_sql(&root, &modified).unwrap_err();
        assert!(err.contains("SQL delimiter occurs in source"), "{err}");
    }
    for delimiter in ["$neutral_rows$", "$neutral_import$"] {
        let mut modified = catalogue.clone();
        modified.blocks[0].notes = delimiter.to_owned();
        let err = render_neutral_catalogue_migration(&root, &modified).unwrap_err();
        assert!(err.contains("SQL delimiter occurs in source"), "{err}");
    }
}
