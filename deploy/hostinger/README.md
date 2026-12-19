# Luminovia Hostinger production deployment

The only live production instance is **https://cms.luminovia.org**, fully self-hosted on the existing **KVM 1**. No paid upgrade is authorised. See [the instance guide](maintenance/README.md) for architecture, private credentials, limits and actual checks.

Treat this host and its backups as containing real customer data. Use isolated local fixtures for development and load testing. The existing `development` environment identifier and `cms-dev-*` tags are compatibility identifiers for this same host. Changing them requires a coordinated updater and monitoring transition. A second hosted instance is outside this deployment.

- `maintenance/`: daily stable dependency/image candidates, exact signed CI promotion, live-data PostgreSQL preflight and pre-unblock physical recovery.
- `backups/`: coordinated daily encrypted all-database/data/secret/configuration recovery sets and authenticated desktop restore drills.
- `selfhost/compose.yml`: private official Supabase services and development Mailpit; active PostgreSQL 17.12 is pinned by immutable digest.
- `selfhost/postgres-upgrade-provenance.json`: official patch sources, exact pins and successful candidate/live 17.12 acceptance.
- `compose.yml` / `Caddyfile`: static frontend and HTTPS/API allowlist.
- `supabase/`: reviewed Supabase subset, pinned image digests, licence and [source and local checksums](supabase/upstream-provenance.json).
- `instance.json`: nonsecret deployment identity and current capacity.
- [Reviewed updates](maintenance/README.md): exact-source incremental migrations with backup, health verification and recovery.
- [Rust-only backend migration guide (DE)](MIGRATION_RUST_ONLY.md): manual Hostinger KVM 1 cutover to the Schema 5 Rust + Supabase backend without Edge, Python or Node workers.

Generate secrets once with the selfhost generator into ignored private files. Keep server keys separate from the two public Vite build variables. Preserve existing secrets when changing URLs. Never place environment files, database dumps or account handoffs in a release artifact, the public `www/` directory or Git. Caddy mounts the stable VM directory `/opt/luminovia-portal/www` and serves its `current` release symlink; shared immutable assets remain available to older loaded clients.

The automatic publisher uses successful `Portal checks` and `Security analysis` push runs for the exact current `main` commit. It also checks the release hourly to recover from an interrupted publication. A direct authorised push is eligible under the same checks as a merged commit. The publisher resumes its own draft only if every uploaded file matches the expected digest. The VPS checks release immutability, commit identity, migration approval, backups and health independently.

Current storage allocations are 10 GiB total and 1 GiB per owner. The 100-MiB file ceiling is not a full-sized upload/load acceptance on KVM 1. Approximately 100 GB documents and 15–25 members are future production sizing requirements.

Actual post-patch CMS acceptance passed all eight HTTP suites, fifty online claims with one complete winner, saved-password/private-file persistence and real WSS delivery/revocation. Off-site database plus object recovery passed both the original-image baseline and reviewed 17.12 candidate. This is development acceptance with fictional accounts and private Mailpit, not external SMTP or future-capacity acceptance.

The reviewed backup command (`luminovia-maintenance --complete-backup --run`) briefly stops the reviewed application writers, Mailpit and Caddy while PostgreSQL stays available for logical dumps, and resumes only the services that were running before capture (see [backups/README.md](backups/README.md)). The final `manifest.json` is written only after all database and Storage streams, pre/post inventory comparison and database provenance checks succeed. Any failed stream leaves its private `.partial` directory with `INCOMPLETE.json` and no accepted manifest. Synthetic stream tests cover each artifact stage and verify expected hashes; they do not replace an actual backup and restore drill.

## Publishing a release manually

An authorised operator can publish the exact commit from a clean local `main` checkout with the pinned Node version, Rust toolchain `1.100.1`, working isolated Docker runtime and the two public CMS build variables. Set `GH_REPO` to this repository's full name, set `TARGET_SHA` to `git rev-parse HEAD`, and run `bash scripts/reconcile-cms-release.sh --local`. The command runs `./portal test` before building and uploading. This path uses local acceptance and checks the public `main` head again before every write. It keeps existing assets and resumes only a matching workflow-owned draft. Investigate a foreign draft, incomplete upload record or mismatched digest before changing any release. The final check verifies the immutable release, actual Git tag and both assets.

If publishing through the GitHub web interface, save the release as a draft. Attach `cms-release.tar.gz` and `cms-release.json` from the exact selected commit, then check both uploaded files and their SHA-256 digests before publishing the prerelease. The automatically generated source archives do not satisfy the updater. GitHub locks the tag and assets when an immutable release is published. If either asset is missing at publication, use the next reviewed `main` commit and its own release tag.

### Historical source compatibility

The 784 baseline migration sources through `20261213161000` are sealed in
`supabase/migration-history.gz`; this checkout does not carry loose SQL files
under `supabase/migrations/`.

Storage-only Schema 4 and 5 releases (`PORTAL_RUST_STORAGE_ONLY=1`) reject
loose SQL migrations and carry the pinned installed-prefix digest (`count: 784`,
`through: 20261213161000`). Once KVM 1 has the prefix-aware controller
installed and all 784 sources through `20261213161000` applied, the repository
variable `CMS_INSTALLED_BASELINE=d9d0bed6` selects forward-only releases (local
packager option `PORTAL_KVM_BASELINE=d9d0bed6`). Change this only between
releases. When later SQL sources are appended, a forward package carries only
those later files. The controller checks the entire installed prefix against a
pinned digest before planning any changes. A missing or altered entry stops the
update. A forward package cannot bootstrap a fresh installation. Leave the
variable unset until the controller version and installed history have been
verified. Existing KVM ledgers and operator review gates remain in force. Do
not copy the archive into a live migration directory.
