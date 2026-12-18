//! Workflow evidence and non-PR/Git failure tests split from `change_scope_tests.rs`.

use super::change_scope::{ScopeInputs, ScopeProfile, detect_change_scope_with};
use super::change_scope_tests::{
    MergeGitFixture, PanicGit, base_sha, contrib_sha, draft_inputs, draft_payload, head_sha,
};
use std::path::Path;

#[tokio::test(flavor = "current_thread")]
async fn non_pr_events_and_git_failures_require_full() {
    for event_name in [
        Some("push"),
        Some("workflow_dispatch"),
        Some("schedule"),
        Some("pull_request_target"),
        Some(""),
        None,
    ] {
        let inputs = ScopeInputs {
            event_name: event_name.map(str::to_owned),
            expected_sha: Some(head_sha()),
            ..Default::default()
        };
        let decision = detect_change_scope_with(
            &inputs,
            |_| panic!("non-PR events do not read event files"),
            &PanicGit("non-PR events do not need Git"),
        )
        .await;
        assert_eq!(decision.profile, ScopeProfile::Full);
    }

    let head = head_sha();
    let base = base_sha();
    let contrib = contrib_sha();
    let payload_str = draft_payload(true, "synchronize").to_string();
    let scenarios = vec![
        MergeGitFixture {
            checkout: contrib.clone(),
            ..MergeGitFixture::new()
        },
        MergeGitFixture {
            parents: format!("{head} {base}\n"),
            ..MergeGitFixture::new()
        },
        MergeGitFixture {
            parents: format!("{head}\n"),
            ..MergeGitFixture::new()
        },
        MergeGitFixture {
            parents: format!("{head} {base} {contrib} {base}\n"),
            ..MergeGitFixture::new()
        },
        MergeGitFixture {
            parents: format!("{contrib} {base} {head}\n"),
            ..MergeGitFixture::new()
        },
        MergeGitFixture {
            parents: format!("{head} invalid {contrib}\n"),
            ..MergeGitFixture::new()
        },
        MergeGitFixture {
            diff: String::new(),
            ..MergeGitFixture::new()
        },
        MergeGitFixture {
            diff: "README.md".to_owned(),
            ..MergeGitFixture::new()
        },
        MergeGitFixture {
            fail_at: Some(1),
            ..MergeGitFixture::new()
        },
        MergeGitFixture {
            fail_at: Some(2),
            ..MergeGitFixture::new()
        },
        MergeGitFixture {
            fail_at: Some(3),
            ..MergeGitFixture::new()
        },
    ];
    for fixture in scenarios {
        let decision =
            detect_change_scope_with(&draft_inputs(), |_| Ok(payload_str.clone()), &fixture).await;
        assert_eq!(decision.profile, ScopeProfile::Full);
    }
}

#[test]
fn independent_acceptance_phases_upload_distinct_safe_evidence_in_ci_workflow() {
    let ci_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.github/workflows/ci.yml");
    let workflow = std::fs::read_to_string(&ci_path).unwrap();
    let mut names = Vec::new();
    for (job_name, step_id, suffix) in [
        ("verify", "application", "verify"),
        (
            "verify-browser",
            "browser",
            "browser-${{ matrix.browser-project }}",
        ),
    ] {
        let marker = format!("\n  {job_name}:\n");
        let start = workflow.find(&marker).unwrap();
        let after = &workflow[start + marker.len()..];
        let end = after
            .lines()
            .scan(0usize, |offset, line| {
                let start_off = *offset;
                *offset += line.len() + 1;
                Some((start_off, line))
            })
            .find(|(_, line)| {
                line.starts_with("  ") && !line.starts_with("   ") && !line.trim_start().is_empty()
            })
            .map_or(after.len(), |(off, _)| off);
        let job = &after[..end];

        let upload_marker = "      - name: Preserve actual functional and integration acceptance\n";
        assert_eq!(
            job.matches(upload_marker).count(),
            1,
            "{job_name} needs one unique evidence upload"
        );
        assert_eq!(
            job.matches(&format!("        id: {step_id}\n")).count(),
            1,
            "evidence gate must refer to unique step id"
        );
        let u_start = job.find(upload_marker).unwrap();
        let upload_tail = &job[u_start + upload_marker.len()..];
        let u_end = upload_tail
            .find("\n      - name:")
            .unwrap_or(upload_tail.len());
        let upload = &upload_tail[..u_end];
        let cond_line = upload
            .lines()
            .find(|line| line.starts_with("        if: "))
            .unwrap();
        assert!(cond_line.contains("always()"));
        assert!(cond_line.contains(&format!("steps.{step_id}.outcome == 'success'")));
        assert!(cond_line.contains(&format!("steps.{step_id}.outcome == 'failure'")));
        assert!(cond_line.contains(&format!("steps.{step_id}.outcome == 'cancelled'")));
        let name_line = upload
            .lines()
            .find(|line| line.starts_with("          name: "))
            .unwrap()
            .trim_start_matches("          name: ");
        assert_eq!(
            name_line,
            format!(
                "portal-functional-acceptance-{suffix}-${{{{ github.run_id }}}}-${{{{ github.run_attempt }}}}"
            )
        );
        names.push(name_line.to_owned());
        assert!(upload.contains("          if-no-files-found: error\n"));
        assert!(upload.contains("          path: .local/tests/*/acceptance.json\n"));
        assert!(upload.contains("          include-hidden-files: true\n"));
    }
    assert_eq!(
        names
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        2
    );
}
