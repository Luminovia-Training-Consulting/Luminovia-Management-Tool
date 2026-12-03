# Luminovia Hostinger development deployment

The authorised instance is **https://cms.luminovia.org**, fully self-hosted on the existing **KVM 1**. No paid upgrade is authorised. See [the instance guide](maintenance/README.md) for architecture, private credentials, limits and actual checks.

- `maintenance/`: daily stable dependency/image candidates, exact signed CI promotion, live-data PostgreSQL preflight and pre-unblock physical recovery.
- `backups/`: coordinated daily encrypted all-database/data/secret/configuration recovery sets and authenticated desktop restore drills.
- `selfhost/compose.yml`: private official Supabase services and development Mailpit; active PostgreSQL 17.12 is pinned by immutable digest.
- `selfhost/postgres-upgrade-provenance.json`: official patch sources, exact pins and successful candidate/live 17.12 acceptance.
- `compose.yml` / `Caddyfile`: static frontend and HTTPS/API allowlist.
- `supabase/`: unchanged official production bundle, pinned image digests, licence and provenance.
- `instance.json`: nonsecret deployment identity and explicit development capacity.
- [Reviewed updates](maintenance/README.md): exact-source incremental migrations with backup, health verification and recovery.
- `backup.mjs --development-vps --quiescent`: streaming off-site database/object backup with restricted files.
- `restore-check.mjs --latest-development-vps`: isolated database/object recovery using the manifest's reviewed image, never restoration over the VPS. It validates the bounded manifest, exact artifact inventory, hashes and relative Storage paths before creating an extraction destination or database container.
- `restore-check.mjs --latest-development-vps-upgrade`: bounded 17.6-to-17.12 candidate restore, including exact migration SQL/roles/file hashes.

Generate secrets once with the selfhost generator into ignored private files. Keep server keys separate from the two public Vite build variables. Preserve existing secrets when changing URLs. Never place environment files, database dumps or account handoffs in a release artifact, the public `www/` directory or Git. Caddy mounts the stable VM directory `/opt/luminovia-portal/www` and serves its `current` release symlink; shared immutable assets remain available to older loaded clients.

The automatic publisher responds to successful completions of `Portal checks` and `Security analysis` from pushes to `main`. Both canonical push runs must pass for the same still-current commit, which must be the recorded merge commit of a PR into this repository's `main`. The manual exact-SHA publisher has the same prerequisites in addition to its own acceptance run. Neither can overwrite an existing draft; inspect it before any retry. If one suite is still running, the automatic publisher waits for its completion event, not by holding a runner open. These checks gate new development packages only; they do not authorise production rollout or substitute for the updater's migration, backup and health checks.

Current development allocations are 10 GiB total and 1 GiB per owner. The 100-MiB file ceiling is not a full-sized upload/load acceptance on KVM 1. Approximately 100 GB documents and 15–25 members are future production sizing requirements.

Actual post-patch CMS acceptance passed all eight HTTP suites, fifty online claims with one complete winner, saved-password/private-file persistence and real WSS delivery/revocation. Off-site database plus object recovery passed both the original-image baseline and reviewed 17.12 candidate. This is development acceptance with fictional accounts and private Mailpit, not external SMTP or future-capacity acceptance.

The caller must prevent development writes and explicitly pass `--quiescent`; the backup command does not pause writers itself. The final `manifest.json` is written only after all database and Storage streams, pre/post inventory comparison and database provenance checks succeed. Any failed stream leaves its private `.partial` directory with `INCOMPLETE.json` and no accepted manifest. Synthetic stream tests cover each artifact stage and verify expected hashes; they do not replace an actual backup and restore drill.

## Publishing a release manually

Save the release as a draft. Attach `cms-release.json` and `cms-release.tar.gz`, then check that the tag targets the exact current `main` commit and both files appear in the draft. GitHub locks the tag and assets on publication. A release published with missing assets requires a new `main` commit and a new tag, since GitHub prevents reuse of the original tag name.
