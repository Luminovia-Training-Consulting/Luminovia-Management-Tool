# Runtime image planning

Storage-only activation asks the verified candidate binary to evaluate image
changes with `--plan-runtime-images` inside the existing transient systemd
sandbox. Its JSON input contains only the installed image pairs, candidate
image pairs rendered from the candidate Compose files, declared image pairs
from the verified release, and the reviewed-change and removal-account flags.
It receives no credentials, source paths or arbitrary host state.

The result reports whether any runtime image changes, whether the database
image changes, and the names of changed services. The host validates the
response against its own installed and candidate rendered Compose inventories
and release declaration before it authorizes a restart. Missing, malformed or
contradictory output blocks activation. Only after these checks may the updater
pull or restart services. PostgreSQL major-version migrations remain subject
to their separate reviewed process.

A successful storage-only update records added, replaced and removed services
in `lastChangedImageServices` in the local updater state. The list is empty
for a site-only update. No service is selected for execution from this list.
Ship the controller together with a maintenance binary supporting the command.

Mixed installations keep the existing host-side runtime image planning path.

## Native PDF assets

Schema 4 and 5 storage-only release packages omit the `supabase/functions`
source tree. Their Rust PDF renderer embeds the reviewed DejaVu Sans font;
the release retains the complete license and provenance at
`deploy/hostinger/licenses/DejaVu/LICENSE-DejaVu.txt` and
`deploy/hostinger/licenses/DejaVu/README.md`. This records the font's origin,
checksum and license alongside the native implementation. Mixed-profile
packaging remains unchanged and continues to ship the Edge functions tree,
including the compatibility PDF implementation and its assets.

The controller can retire the old three-file PDF asset set only if the
previous inventory records every path, all bytes match reviewed digests,
and the incoming native package provides the new notices. It leaves
modified or unrecorded sets in place. Earlier controllers may have already
lost that inventory, so an upgrade cannot guarantee removal on every host.

## Edge adapter retirement

For storage-only releases, the candidate Rust maintenance binary's
`--edge-retirement` action returns sorted module groups for approved native
handoffs. The standalone update controller pins each group's reviewed digest
and verifies the digest before it uses that group's exclusions. An unapproved
or mismatched group cannot authorize omission, so partial adapter sets remain
available for mixed or incomplete handoffs.

Removing an already installed module also requires its exact path and digest
in the updater's prior installed-file inventory, with the on-disk bytes still
matching that hash. The controller retains untracked and locally changed
files. For edited modules it saves the previous installation digest in
`deferredEdgeHashes`. A later update rechecks the approved paths and local
bytes before scheduling cleanup. Modules missing from the original inventory
cannot be identified retrospectively.

When changing a group in `backend/src/bin/common/edge_inputs.rs`, review
the corresponding controller pin. Hash the sorted ASCII paths joined by LF
without a final newline using SHA-256. Deploy controller and planner together.

## File integrity during activation

The updater uses the verified manifest to copy the site and verifies SHA-256 and length before switching the current release. It publishes public assets and Workbox scripts in the shared web directory for clients using earlier builds. The gateway also serves a missing shared file from the active release. Unknown chunks return HTTP 404. Keep old shared files while older clients may still request them.

If activation reports `missing_index_asset`, rebuild the package with every referenced file. For `release_file_mismatch` or `immutable_asset_collision`, preserve the active release and inspect the manifest, file contents, ownership and links. Never overwrite an immutable URL with different bytes.

Full updates require the existing `data/storage` directory. If `storage_directory_unavailable` occurs, verify the original mount and restore its availability before retrying. Do not initialize a replacement directory or copy private uploads into the public site. Run the retained-data comparison and the storage checksum check before accepting a migration.
