# Security Policy

Security policy for **Luminovia Portal** (`Luminovia-Training-Consulting/Luminovia-Management-Tool`).

## Supported Versions

Only the current `main` branch and the latest deployed Schema 5 (`native-compose-v1`) release are supported with security fixes.

| Version / Profile | Supported |
| --- | --- |
| `main` (current Schema 5 `native-compose-v1` release on `cms.luminovia.org`) | Supported |
| Older commits and previous immutable releases | Not supported (upgrade to latest `main`) |
| Legacy Edge / Deno / Python / Node.js backend profiles | Not supported |
| Local development previews and synthetic test fixtures | Not supported |

## Reporting a Vulnerability

Please report suspected security vulnerabilities **privately** using GitHub Private Vulnerability Reporting:

- **Private advisory:** [Open a private security advisory](https://github.com/Luminovia-Training-Consulting/Luminovia-Management-Tool/security/advisories/new)

Do **not** open public GitHub issues, pull requests, or discussions for security findings. Never include real customer data, `.local/` runtime files, database dumps, private keys, or live credentials in a report — use fictional data and minimal synthetic reproducers.

### What to include

- Affected route, RPC, binary, or UI workflow
- Minimal reproduction steps or proof of concept
- Impact assessment (for example tenant or role isolation bypass, authentication/session flaw, file quarantine bypass, or injection)
- Affected commit SHA or loaded frontend version (`vNN`)

### Response targets

- **Acknowledgement:** within 3 business days
- **Initial triage and severity classification:** within 7 business days
- **Fix and disclosure:** coordinated privately until a verified fix is published on `main` and deployed

## Security Architecture & Controls

- **Final platform stack:** Nuxt 4, Vue 3, Tailwind CSS v4, shadcn-vue (`reka-ui`), and Atomic Design (`frontend/`) paired with a **100% Rust `1.100.1`** backend (`backend/`) over Supabase (PostgreSQL, Auth, Storage, Realtime). No Edge Functions, Python, or Node.js run in the backend.
- **Database-enforced authorization:** PostgreSQL Row-Level Security (RLS) and scoped per-role database logins are authoritative. The browser receives only the public Supabase URL and publishable key (`NUXT_PUBLIC_SUPABASE_URL`, `NUXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY`). Private direct messages, personal calendars, and contracts have no blanket administrator read bypass.
- **Encrypted chat envelopes:** Message contents are stored as versioned RFC 4880/9580 AES-256 CFB + SEIPDv1 MDC envelopes with outer Encrypt-then-MAC HMAC-SHA256 verified in constant time before decryption (`#![forbid(unsafe_code)]`, direct `aes`/`cfb-mode` implementation without `pgp` or `rsa 0.9.x`; `rsa` is pinned to `0.10.0`).
- **Transport compression with BREACH mitigations:** Caddy (`encode zstd gzip`) and `luminovia-api` support `gzip`/`zstd` response compression with `Vary: Accept-Encoding` for compressible bodies between 1 KiB and 16 MiB. Auth and secret-bearing endpoints (`/functions/v1/human-login`, `/functions/v1/human-recovery`, `/functions/v1/accounts/v1/sessions`) are exempt from compression to prevent BREACH-style side channels.
- **Validated file handling:** Uploads undergo byte- and format-validation in quarantine before authorized exact-version access. Operators can additionally require local `clamd` malware scanning — see [Document scanning](docs/GUIDE.md#file-malware-scanning).
- **Immutable releases, platform backups & atomic checkpoints:** Releases publish exact verified `cms-release.tar.gz` and `cms-release.json` artifacts checked independently by `luminovia-updater` before activation. Recovery relies on VPS/platform-level backups combined with atomic update checkpoints (`update_backup` and `runtime-checkpoint-v2`), which capture verified pre-update state and roll back automatically before reopening if activation fails — see [daily verified maintenance](deploy/hostinger/README.md#daily-verified-maintenance-checkpoints-and-os-updates).
- **Automated gates:** Changes on `main` pass `Portal checks` (unit, integration, isolation, build, and browser acceptance), `Security analysis` (CodeQL `security-extended`), Dependabot updates, and `luminovia-ci` checks. See [CONTRIBUTING](docs/CONTRIBUTING.md) for development and verification rules.

## Out of Scope

- Local Mailpit mailboxes and fictional development seed accounts
- Social engineering or physical attacks
- Volumetric denial-of-service testing against `https://cms.luminovia.org`
- Findings that already require leaked host `root` credentials or off-host backup decryption keys
