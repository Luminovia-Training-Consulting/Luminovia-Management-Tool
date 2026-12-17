# Native function route verification

The standalone Rust check passed locally against the working tree based on
`5fd0778`. All 18 tests passed from both the repository root and `backend/`.
Run these commands from the repository root to reproduce the check.

```sh
rustc +1.100.1 --edition 2024 --test backend/examples/native_routes.rs -o /tmp/luminovia-native-routes
/tmp/luminovia-native-routes --nocapture
```

The check reuses the release gateway parser and native package inventory rules.
It compares 21 Unix socket matchers with the Caddy template, Rust handler path
literals and the [generated route reference](native-api.md). It checks Compose
switch forwarding, the optional Deno profile, the empty native Envoy functions
cluster and denial of unmatched functions under `PORTAL_RUST_NO_EDGE=1`.
Changing any of the 21 socket targets to the generic upstream fails the check.
Regression cases also remove route denials, recovery handling and authorization
header stripping. The parser counted 790 distinct unversioned POST paths in the
template. That count measures gateway coverage only.

| Former function family | Rust target sockets under /srv | Matchers |
| --- | --- | ---: |
| accounts | .invite-lecturer.sock, .deletions.sock, .platform-finance.sock | 6 |
| calendar-feed | .platform-finance.sock | 1 |
| company-integration | .company-integration.sock | 1 |
| course-documents | .documents.sock | 1 |
| files | .platform-finance.sock, .documents.sock, .branding.sock | 5 |
| human-login | .human-login.sock | 1 |
| invite-lecturer | .invite-lecturer.sock | 1 |
| learning-lti | .learning-lti.sock | 2 |
| mail-admin | .platform-finance.sock | 1 |
| portal-api | .platform-finance.sock | 1 |
| website-enquiries | .website-enquiry.sock | 1 |

The source scan finds **13 Deno listeners across 11 families**. Each family
has an `index.ts`. Two also have a `legacy.ts` listener. Calendar loads its
legacy listener outside storage-only mode. Its storage-only Edge stub returns
503. Company integration loads its legacy listener when its native worker
switch is off. Both secondary listeners must appear in the historical
retirement list. Each of the 13 listener files independently fails admission
to a positive-control native package inventory. The recovery URL is a
separate 410 response in storage-only mode. It adds no listener.

## Calendar and integration compatibility

The standalone test binary includes the production Rust calendar renderer and
company integration decision functions. The tests cover their existing
characterization fixtures, the private event UID and calendar properties,
integration route aliases and error status mapping. They check the three
legacy operation names against the two adapters. The server-side worker's
unprefixed alias is validated at the decision boundary only. The public
HTTP listener uses the `/functions/v1/` prefix.

A separate local Rust fixture ran 18 additional handler tests. The 15
calendar route and wire tests used the actual HTTP adapter with synthetic
snapshots. They include lost assignment access, retained private events,
same-ID edits, generic failure bodies and the second authorization read.
Three integration tests exercise the actual request preparation and result
projection against the old digest and receipt fixtures. They cover encoded
duplicate fields, unexpected enrolment data, browser-origin denial, paging,
rate limiting and safe output fields. The isolated harness used unreachable
storage-dispatch stubs for integration. It did not issue database writes.
The corresponding tests live in `backend/src/bin/calendar/mod.rs` and
`backend/src/invoice_repository/integration_worker/http.rs`.

Both mixed-profile listeners remain required by their existing branches.
Retiring them requires the operational evidence below and an intentional
update to the source inventory checks. Preserve the Rust fixtures after
removing the legacy source comparisons.

## Package inputs

The packager calls `release-inputs PROFILE ROOT`. Rust validates both
Edge trees against the shared retirement inventory. Unknown modules
fail the build. The mixed package maps the local avatar export to the
standalone validator required in the container. The native profile
does not open either tree. Local checks against the checkout found
118 compatibility paths before retirement in each Edge profile and
zero in the native profile. The profile check covers file selection
only. Service ownership and installed routes require separate checks.

Rust also selects the Envoy files and maps four Supabase Auth templates
to deployment paths. Only compatibility profiles may include the two
optional upstream cluster and listener files. All profiles require the
local route templates and both local cluster definitions for route sync.
The source and destination pairs matched the previous checkout selection
for mixed (164), storage-edge (161), storage-edge-native-delivery (154)
and native (32). These counts cover runtime inputs only. Node still
drives archive assembly.

The Rust command `stage-rust ROOT NEW_DIRECTORY COMMIT TOOLCHAIN` stages
both Cargo packages. It reads a bounded Git tree, checks each source
against its blob ID through descriptor-relative opens on Linux, and
requires the matching toolchain and lockfiles. The packager discards the
private workspace on failure. Local staging rejected an existing output
directory and checkout drift. Archive assembly and legacy worker bundling
still have Node dependencies.

## Evidence still needed on the installed host

This check reads repository sources and mutates template copies in memory.
It neither evaluates live Caddy configuration nor sends requests. The source
scan recognizes literal `Deno.serve(` calls and cannot identify arbitrary
dynamic equivalents. Handler path literals establish a destination without
proving behavior. Before retiring compatibility sources, record the installed
build, effective switches, active services and sockets, rendered Compose
profile and Envoy endpoints. Verify that unmatched requests return 404 and
a stopped target cannot replay writes through Edge or PostgREST.

Use isolated accounts and test data for the remaining checks. Exercise
authentication and role denial, response bodies, retries and single-write
effects for each family. Include both account and lecturer invitation flows,
calendar capability expiry, integration enrolments, signed downloads,
LTI protocol callbacks and internal callers. Check mail and storage effects
against isolated providers. No production result or authorization to remove
the mixed profile follows from this offline check.
