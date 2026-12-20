# Local profile checks for CMS, LMS and Academy

**16 December 2026 · Linux · Source revision `f06ef63` plus a local Compose fix**

The checks used existing debug binaries and synthetic inputs. The modified Rust modules were tested separately with `rustc` and existing libraries. No Docker services were started, no messages were sent and neither a database nor KVM 1 was accessed. These results establish neither a running installation nor a complete release build.

| Area | Local observations | Outstanding evidence |
| --- | --- | --- |
| CMS, internal installation | `luminovia-maintenance --verify-storage-routes` accepted the checked-in Caddyfile with `native-ingress-v1`. `--render-native-clusters` produced a byte-for-byte match for `cds.native.yaml` from `cds.yaml`. The Rust package planner passed all four `gateway` and `compose` tests, including the twelve function groups. | Check the active package version, resolved Compose and gateway rules and authenticated reads and writes. If a Rust service fails, verify that a second write path cannot recreate the same order. |
| LMS module | Three H5P tests passed for path decoding, host binding and content isolation. Library checks included learning course archives, quiz queries, file ordering, scan locks and xAPI permissions. | For each role with the module enabled and disabled, test course enrollment, learning progress, exam requirements, submissions, grading, H5P, SCORM and xAPI, including retries and revocation. |
| Academy, `customer-managed` | `--describe-academy-runtime` returned the expected project, network and API under `/backend`. `luminovia-academy --health-topology` recognized ten synthetic services. A mismatched database project produced `ownership_mismatch`. | Check operator installation, tenant isolation, support access and revocation, and an update with existing accounts and courses. |
| Academy, `customer-self-hosted` | The same checks passed with a distinct installation ID and separate project and network. Both Academy profiles explicitly reported `missing` when the `functions` service was absent. | Check customer installation, roles, license limits, invitations and customer mail transport. Both variants require a compatible topology and verified Rust routes before disabling Edge. |

The Academy planner rejected edition `internal` with `academy_runtime_identity`. The `--academy-ingress` check identified synthetic wildcard listeners on ports 80 and 443 as occupied. The separate Academy test process had no matching tests. Topology results came from direct CLI calls. The library run filtered by `academy edition lms entitlement h5p scorm xapi timed_exam learning course_import gateway ingress` passed 17 cases and excluded 470.

## Compose before and after the fix

1. `migration-history compose 4` received a JSON array containing the contents of `deploy/hostinger/selfhost/compose.yml` and `backend/src/bin/maintenance/native-relay.yml`. The relay check confirmed `native-relay-v1`. The stricter Schema 5 check rejected both this profile and the unmodified base as expected.
2. `migration-history compose 5` added `native-health.yml` as the third element. The output was 16,181 bytes with SHA-256 `38ef0d1107928446702d45d75d3457f0ec25a74eaf6066b8f0253db721c9b20b`. Both checksums reported by `--verify-native-compose` matched `native-gateway.yml` and `native-mail-admin.yml` in the Rust package planner. These files replace the compatibility overlays in the Schema 5 package.
3. The previous verifier missed extra services with inline definitions, quotes, underscores or uppercase letters. The [shared Rust verifier](../../../backend/src/bin/common/native_compose.rs) now checks the top two levels of the fixed template during packaging and activation. Unmodified Schema 5 output passed. All five variants with additional services were rejected. Four cases passed in the separate Rust test run, including the same structural test in both modules. This check excludes resolved environment values, runtime overrides and mount contents.

## Outstanding functional acceptance

Use the same anonymized data before and after the update for each affected edition. Exercise the full workflow from course import, duplicate resolution, draft, publication, assignment and rescheduling through billing and deletion. Compare price, instructor fee and platform share per course and currency. For retries after a connection loss, verify exactly one order and one notification per eligible recipient. Record differences between administrator and instructor views separately. The [closeout checklist](migration-closeout.md) remains open pending this evidence.

## Check Academy with a native profile

Both customer editions default to the existing check with `functions` unless explicitly configured otherwise. For an installation already migrated, operations can issue a short-lived attestation after checking the services. The [Rust template](../../../backend/src/bin/academy_registry/runtime_profile.rs) defines all required fields. It requires Schema 5, all four native ownership assignments, an inventory free of Edge ingress, legacy delivery processes and the Python relay, plus Rust API status and the file scanning method.

1. Use the installation ID, edition, release commit and SHA-256 of the trimmed license envelope from the verified installation. Set `observed_at` to the UTC observation time in Unix seconds. The licensing authority signs the verified object using `luminovia-ops --academy-runtime-handoff sign-profile` (`backend/src/bin/ops/academy_cli_b/licence.rs`). Keep the private key with the licensing authority.
2. Supply the signed output as a protected file with mode 0600. Set `PORTAL_ACADEMY_OPERATOR_BIN` to the current Academy executable on both sides. Pass `--native-profile /absolute/path/profile.json` to `luminovia-ops --academy-health`. Verification uses the independently configured public license key.
3. The Rust verifier rejects future observations, evidence older than 900 seconds, unrelated projects, mismatched license or release data and incomplete profiles. The native service inventory must exclude both `functions` and `notification-mail`. All other mandatory services remain required. An invalid attestation stops the check.

Three isolated Rust tests and a local signing run with a temporary Ed25519 key pair passed. The planner reported Schema 5 and both legacy services disabled. The attestation records the operator's observations. It collects no measurements itself and changes no services. Verification against running installations remains open for both editions.
