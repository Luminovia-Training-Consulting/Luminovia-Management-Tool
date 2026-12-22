# Luminovia Portal repository instructions

Read and follow the [agent guide](../docs/AGENTS.md) before changing this repository. It is the canonical agent handbook; read any applicable nested instructions as well.

Start with [README](../docs/README.md), the [project guides](../docs/README.md#documentation) and the [product specification](../docs/PRODUCT.md). Preserve unrelated work and use a separate worktree when other work is in progress.

Keep the documented Nuxt 4 / Vue 3 / TypeScript (`6.0.3`, strict `noUnusedLocals`/`noUnusedParameters`/`noImplicitReturns`) / Tailwind CSS v4 / shadcn-vue (Reka UI) / Atomic Design / Rust `1.100.1` / `ts-rs` `12.0.1` / Supabase architecture. Database permissions, active-account status and current actor membership are authoritative; the current source disables MFA factors and AAL gates. Never put server keys or private data in browser code, Git, logs or screenshots. Use fictional, isolated test data.

Explain source and tests with meaningful English comments about purpose, contracts, permission boundaries and important failure/cleanup behavior. Preserve DE/EN UI and authored content. Keep released migration history immutable. Do not change pinned vendor snapshots, generated data or lockfiles merely to add comments; explain them in their companion documentation. Legitimate dependency, upstream and generated-data maintenance follows AGENTS.md and the documented update/generation paths.

Follow the [Mandatory Quality Gate](../docs/AGENTS.md#mandatory-quality-gate-before-finishing-any-task) and [Latest Stable Versions Policy](../docs/AGENTS.md#latest-stable-versions-policy) in `docs/AGENTS.md` before finishing any task. Never bypass checks with `#[allow(dead_code)]`, `#[allow(unused)]`, or `// eslint-disable`—remove unused code instead. Run the checks appropriate to the actual change and record what passed, failed or was not run. Follow the authorization boundaries and delivery rules in AGENTS.md; a source change does not authorize production, billing, DNS or messages to real people.
