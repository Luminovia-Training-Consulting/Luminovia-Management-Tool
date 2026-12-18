//! Explicit acceptance phases for independent, disposable CI runners.
//!
//! Ported from `scripts/runtime-test-phase.mjs`.

use std::fmt;

const STAGES: [(&str, &str); 17] = [
    ("quality", "system"),
    ("runtime", "system"),
    ("coverage", "system"),
    ("audit", "system"),
    ("edge", "system"),
    ("operational", "system"),
    ("startup", "shared"),
    ("retention", "shared"),
    ("seed", "shared"),
    ("sql", "system"),
    ("api", "system"),
    ("invitation", "system"),
    ("chromium", "browser"),
    ("browser", "browser"),
    ("build", "browser"),
    ("pwa-start", "browser"),
    ("pwa", "browser"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimePhase {
    All,
    System,
    Browser,
}

impl RuntimePhase {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::System => "system",
            Self::Browser => "browser",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhasePlan {
    pub phase: RuntimePhase,
    pub system: bool,
    pub browser: bool,
    pub external_gates: Vec<String>,
    pub stages: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhasePlanError(&'static str);

impl fmt::Display for PhasePlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for PhasePlanError {}

const USAGE_ERROR: &str = "Use no arguments, --phase all|system|browser, or --phase all|system --external-gates quality,coverage.";

/// Validates the complete argument list before allocating locks or services.
pub fn runtime_test_phase_plan(args: &[String]) -> Result<PhasePlan, PhasePlanError> {
    let (phase, external_gates) = match args {
        [] => (RuntimePhase::All, Vec::new()),
        [flag, val] if flag == "--phase" => {
            let parsed = match val.as_str() {
                "all" => RuntimePhase::All,
                "system" => RuntimePhase::System,
                "browser" => RuntimePhase::Browser,
                _ => return Err(PhasePlanError(USAGE_ERROR)),
            };
            (parsed, Vec::new())
        }
        [f1, v1, f2, v2]
            if f1 == "--phase"
                && matches!(v1.as_str(), "all" | "system")
                && f2 == "--external-gates"
                && v2 == "quality,coverage" =>
        {
            let parsed = if v1 == "all" {
                RuntimePhase::All
            } else {
                RuntimePhase::System
            };
            (parsed, vec!["quality".to_owned(), "coverage".to_owned()])
        }
        _ => return Err(PhasePlanError(USAGE_ERROR)),
    };

    let stages = STAGES
        .iter()
        .filter(|&&(_, group)| {
            phase == RuntimePhase::All || group == "shared" || group == phase.as_str()
        })
        .filter(|&&(name, _)| !external_gates.iter().any(|g| g == name))
        .map(|&(name, _)| name.to_owned())
        .collect();

    Ok(PhasePlan {
        phase,
        system: phase != RuntimePhase::Browser,
        browser: phase != RuntimePhase::System,
        external_gates,
        stages,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn phase_plan_partitions_stages_and_rejects_invalid_args() {
        let expected = [
            "quality",
            "runtime",
            "coverage",
            "audit",
            "edge",
            "operational",
            "startup",
            "retention",
            "seed",
            "sql",
            "api",
            "invitation",
            "chromium",
            "browser",
            "build",
            "pwa-start",
            "pwa",
        ];
        assert_eq!(runtime_test_phase_plan(&[]).unwrap().stages, expected);
        assert_eq!(
            runtime_test_phase_plan(&["--phase".into(), "all".into()])
                .unwrap()
                .stages,
            expected
        );

        let system = runtime_test_phase_plan(&["--phase".into(), "system".into()]).unwrap();
        let delegated = runtime_test_phase_plan(&[
            "--phase".into(),
            "system".into(),
            "--external-gates".into(),
            "quality,coverage".into(),
        ])
        .unwrap();
        let complete_delegated = runtime_test_phase_plan(&[
            "--phase".into(),
            "all".into(),
            "--external-gates".into(),
            "quality,coverage".into(),
        ])
        .unwrap();
        let browser = runtime_test_phase_plan(&["--phase".into(), "browser".into()]).unwrap();

        assert!(system.system && !system.browser);
        assert!(system.external_gates.is_empty());
        assert_eq!(delegated.external_gates, ["quality", "coverage"]);
        assert!(!delegated.stages.contains(&"quality".to_owned()));
        assert!(!delegated.stages.contains(&"coverage".to_owned()));
        assert!(delegated.stages.contains(&"runtime".to_owned()));
        assert!(complete_delegated.stages.contains(&"browser".to_owned()));
        assert!(complete_delegated.stages.contains(&"pwa".to_owned()));
        assert!(!complete_delegated.stages.contains(&"quality".to_owned()));
        assert!(!browser.system && browser.browser);

        let shared: Vec<_> = system
            .stages
            .iter()
            .filter(|s| browser.stages.contains(s))
            .cloned()
            .collect();
        assert_eq!(shared, ["startup", "retention", "seed"]);

        let union: BTreeSet<_> = system
            .stages
            .iter()
            .chain(browser.stages.iter())
            .map(String::as_str)
            .collect();
        let expected_set: BTreeSet<_> = expected.into_iter().collect();
        assert_eq!(union, expected_set);

        for bad in [
            vec!["--phase".into()],
            vec!["--phase".into(), "unknown".into()],
            vec!["--phase=browser".into()],
            vec!["browser".into()],
            vec!["--phase".into(), "browser".into(), "extra".into()],
            vec![
                "--phase".into(),
                "system".into(),
                "--phase".into(),
                "browser".into(),
            ],
            vec![
                "--phase".into(),
                "browser".into(),
                "--external-gates".into(),
                "quality,coverage".into(),
            ],
            vec![
                "--phase".into(),
                "system".into(),
                "--external-gates".into(),
                "coverage".into(),
            ],
        ] {
            let err = runtime_test_phase_plan(&bad).unwrap_err();
            assert!(err.to_string().contains("Use no arguments"), "{bad:?}");
        }
    }
}
