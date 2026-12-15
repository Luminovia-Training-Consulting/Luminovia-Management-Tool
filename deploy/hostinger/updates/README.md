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
