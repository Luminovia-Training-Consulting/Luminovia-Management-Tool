# Source and supply-chain scans

Runtime and source security scans runs weekly and on demand for the exact default-branch revision. It reports separately from the existing push and pull request Security analysis workflow. A finding or a scan that cannot complete fails the corresponding audit job.

- Gitleaks scans the exact tracked source. Pass an ancestor SHA to inspect the subsequent commits for credentials removed before the tip. Output identifies the file, line, rule and commit. Credential bytes and raw scanner reports are not published. Keep user credentials out of Git and workflow variables.
- The full npm lockfile is checked with `npm audit` at low or higher severity, including development packages. Deployed production binaries are Rust (zero Node.js and zero Deno in production); Cargo dependencies and advisories are tracked through `backend/Cargo.lock`, Dependabot, and `cargo audit`/CI gates.
- Trivy scans the exact immutable Linux amd64 digest for every image in the maintained Hostinger and Academy Compose files. It fails on high or critical OS and application package findings, including findings without a fix. The vendored upstream sample Compose configurations are reference material.
- Release packaging retains the independent artifact credential check. Dependabot, pull-request dependency review and CodeQL remain active.

Both standalone scanner downloads are validated against the published SHA-256 for the pinned Linux x86-64 release asset. From a clean checkout with the Node version in `.node-version`, run the same checks as GitHub Actions:

```bash
bash scripts/security-scan.sh
```

Pass `source`, `dependencies` or `images` to run a single check. `source` accepts an optional second argument with the full ancestor SHA. The image log distinguishes an incomplete scan from advisory findings on each image. Record the source commit, scanner version, time and result when using a scan as acceptance evidence. Verify relevant advisories against maintained vendor records before deciding on image replacements.

`secret-fixtures.json` records specifically reviewed fictional test credentials, example values and provenance checksums. An entry binds the scanner rule and file path to the SHA-256 of the entire lines that produced its finding. A changed value or an additional finding must be reviewed again. Do not add a real credential as an exception. Rotate any confirmed exposure using the appropriate provider and record the affected commit without reproducing the value.

## Runtime image review (updated for native Rust and Caddy stack)

The 7 December 2026 baseline image scan completed all ten image scans on `d28855ea` (source and dependency jobs passed; PostgREST reported zero HIGH or CRITICAL findings). [Image scan log](https://github.com/Luminovia-Training-Consulting/Luminovia-Management-Tool/actions/runs/47864634083/job/146787531013)

The runtime image footprint has since been updated as follows:

- **Rust distroless worker images (`mail-relay` and `removal-auth`):** The former Python 3.13.18 Alpine 3.25 mail-relay image has been retired in favor of the minimal GNU distroless pin `gcr.io/distroless/cc-debian13:nonroot@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd` (`backend/crates/luminovia-ops/src/maintenance/native-relay.yml` and `deploy/hostinger/finance/native-removal-auth.yml`), executing compiled Rust binaries (`luminovia-worker --mail-relay` and `luminovia-removal-auth`) with no Python runtime inside the container.
- **Hostinger internal gateway (`api-gw`):** `deploy/hostinger/selfhost/compose.yml` now runs Caddy (`caddy:2-alpine@sha256:003a97808e781aa9f7e75cc2f43d34d461099031faf5e20faefb9f61126836f0`, `selfhost/caddy/Caddyfile`, `mem_limit: 64m`) instead of Envoy.
- **Dedicated Academy ingress (`api-ingress`):** `deploy/academy/compose.override.yml` retains Envoy separately (`envoyproxy/envoy:v1.40.2@sha256:8de97e654644827d62afdbf7e1d3dc9fee01a8690d410dd1c63a30dc6b6cecbb`) for rate limiting and maintenance responses.
- **Mailpit (`mailpit`):** Pinned in `deploy/hostinger/selfhost/compose.yml` to `axllent/mailpit:v1.33.1@sha256:aef2aacc11f075ec0fb6874275ee4a421e688e11a96ebb296134d1735c7761ce` (loopback-only UI/SMTP; note that the historical 7 December review referenced `v1.34.1` retaining seven HIGH matches).
- **Supabase core services:** `supabase/postgres:17.12.0.000`, `supabase/gotrue:v2.197.0`, `postgrest/postgrest:v16.5`, `supabase/realtime:v2.161.0`, and `supabase/storage-api:v1.95.0` remain digest-pinned in `deploy/hostinger/selfhost/compose.yml`.

Further image changes require verified upstream artifacts, a fresh Trivy scan against the current default branch, and retained-data acceptance. [Maintenance procedure](../../deploy/hostinger/README.md#daily-verified-maintenance-checkpoints-and-os-updates)
