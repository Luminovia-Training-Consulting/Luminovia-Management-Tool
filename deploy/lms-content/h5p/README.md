# Dedicated H5P playback origin

Course staff can publish a reviewed `.h5p` archive in **Course workspace → Materials → Interactive H5P activities**. Learners open the activity from the same section. The portal stores completion and the learner's best reported playback score for the exact published package. The course assessment gradebook has its own release workflow. In an Academy licence grace period, staff and learners can open existing activities and read progress.

The player ships four reviewed families from the pinned upstream catalogue.

| Activity | Major and minor version |
| --- | --- |
| True/False Question | 1.8 |
| Multiple Choice | 1.16 |
| Single Choice Set | 1.11 |
| Question Set | 1.20 |

Packages may contain local media in the supported image, audio, video and caption formats. Uploaded libraries stay in private storage after format validation. Executable code comes from the standalone player and the exact dependencies listed in [the playback catalogue](library-catalogue.json). The portal transfers the bounded package data directly to a dedicated browser frame. Each launch uses a random HTTPS hostname on a separate site. The content runtime does not receive portal cookies or session tokens. Retain package attribution and verify that you have the rights to share the archive and its media.

## Deploy

1. Allocate a dedicated suffix such as `launch.h5p-content.example.net` on a different site from the portal. Provision wildcard DNS and a wildcard HTTPS certificate for that suffix. The content site serves the runtime without portal cookies, account routes, storage credentials or application code.
2. From this directory run `npm ci --ignore-scripts` and `cargo run --locked --manifest-path ../../../backend/Cargo.toml --features h5p-runtime --bin luminovia-h5p -- --build` (or `npm run build`). Both produce static assets for the Rust server. The build retries temporary upstream failures up to three times. It checks the SHA-256 of each release archive before unpacking its libraries. To build from prepared archives, set `LUMINOVIA_H5P_BUILD_ARCHIVE_DIRECTORY` to a directory containing `H5P.TrueFalse.h5p`, `H5P.MultiChoice.h5p`, `H5P.SingleChoiceSet.h5p` and `H5P.QuestionSet.h5p` with the digests in [build.rs](../../../backend/src/bin/h5p/build.rs). Use `luminovia-h5p --download <dir>` to pre-fetch those verified archives.
3. Build the native runtime from `backend` with `cargo build --locked --release --features h5p-runtime --bin luminovia-h5p`. Run `luminovia-h5p` as an unprivileged service in the dedicated runtime environment. Set `LUMINOVIA_H5P_PORTAL_ORIGIN` to the approved HTTPS origin of this portal and `LUMINOVIA_H5P_CONTENT_HOST_SUFFIX` to the wildcard suffix. The backend listens only on loopback, on `LUMINOVIA_H5P_PORT` or the default port 6212. `LUMINOVIA_H5P_ROOT` defaults to the process current directory and should point to the built `dist` directory. Terminate public TLS at the wildcard ingress. The [Caddy example](Caddyfile) uses the supplied certificate and private key paths and strips any incoming Cookie header. A hardened [systemd unit](luminovia-h5p.service) is provided.
4. Set `VITE_H5P_CONTENT_HOST` to the suffix before building the portal frontend. On the Hostinger or Academy ingress set `PORTAL_H5P_RUNTIME_DOMAIN` to the same suffix. The browser-facing frame policy permits HTTPS only for this additional site. Existing native H5P-to-question-bank import remains independently available. Use the Rust `luminovia-h5p` runtime for deployment and testing.

The sample Linux unit uses the unprivileged account `luminovia-h5p`. Install the binary at `/opt/luminovia-portal/finance/luminovia-h5p` and the built files in `/opt/luminovia-h5p/dist`. Both locations must be readable by the service and writable only by the deployment owner. Create `/etc/luminovia/h5p/runtime.env` with the portal origin and launch suffix. Stop any previous listener on the selected port before starting this unit. Supply no backend or database credentials to this service.

Restart the service after replacing the static asset directory. The runtime verifies each file against the startup inventory. A new package must be uploaded through the authenticated gateway, which validates the file format and binds publication to the exact immutable digest. Withdrawal removes access through the course while preserving historical learner evidence.

## Local verification

- `cargo test --locked --manifest-path backend/Cargo.toml --features finance-db --test ops_runtime_1 migrations_and_h5p` verifies the isolated H5P runtime contract checks.
- `npx --no-install vitest run src/features/learning/h5p-runtime-package.test.ts` checks exact ZIP selection, digest calculation, available libraries and input limits.
- `PORTAL_DB_CONTAINER=<owned-local-test-db> cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --test db course_h5p_playback` covers the internal edition and both Academy editions against an isolated PostgreSQL fixture.
- Set `LUMINOVIA_H5P_BINARY` to the absolute path of the compiled Rust server for browser checks and run the runtime fixture through `luminovia-ops --runtime-test` against a disposable portal.
- The native course-workspace test uses a disposable portal, authenticated file gateway and dedicated loopback TLS runtime. Set `VITE_H5P_CONTENT_HOST` in the running portal and match it in `E2E_H5P_CONTENT_HOST`. Set `E2E_H5P_SAMPLE` to the True/False release archive. Launch the player with `PORTAL_TEST_MODE=1` and the loopback portal origin as `LUMINOVIA_H5P_PORTAL_ORIGIN`. Run Playwright with `--grep 'native workspace publishes, plays and withdraws'` against the disposable portal.
