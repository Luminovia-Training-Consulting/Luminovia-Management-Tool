# Dedicated Academy data export

The installation operator can prepare a customer-owned handover archive during an approved maintenance window. The export uses the retained installation identity and verified release receipt. It also works during licence grace and after licence expiry. It reads the source and creates an encrypted archive. Apply retention or decommissioning decisions through the separate agreed offboarding procedure.

## Create the archive

Install the release-matched `luminovia-academy` binary as
`/usr/local/libexec/luminovia/luminovia-academy` or configure an absolute
`PORTAL_ACADEMY_OPERATOR_BIN` in the operator environment. The executable
and every parent directory must be root-owned, free of symlinks and closed
to group and other writes. The exporter sends the database snapshot through
the Rust filter in memory. It rejects a missing installation identity,
incomplete stream or pending deletion. Finish outstanding deletion operations
before entering maintenance. For each retained version the filter checks
the lowercase SHA-256 format, a size of 1 byte to 100 MiB and a three-UUID
object path ending in the document ID and version ID. The Rust packer checks the
actual bytes against the recorded length and digest during encryption.
Use the same release for all three commands. The operator generates the
snapshot query with `--offboard-read`, checks evidence and redacts rows with
`--offboard-filter`, then creates the ZIP with `--offboard-pack`. The latter
uses a private bidirectional pipe. Its standard error stream carries Storage
requests containing private object identifiers. Do not log or redirect this
stream. The operator requests files only after all snapshot processes exit
successfully. It rejects duplicate version IDs, truncated objects and trailing
data. The host publishes the archive only after both packing and encryption
succeed and it rechecks the installation and container identities.
The operator receives no Docker socket or
database password as an argument. Never save raw snapshot output in a log.
The standalone SQL fixture is no longer an export entry point.

Use the reviewed deployment repository and the exact installation UUID, runtime path and staged release commit. Run on the Linux Docker host as the installation operator. The host needs Python 3.12 or later and Age on its system path. Have the authorised recipient generate and keep an independent classic X25519 Age identity and provide its public recipient. If `age-keygen --help` lists `-pq=false`, use `age-keygen -pq=false -o offboarding.agekey`. Older Age releases use classic X25519 by default. Keep the private identity on the recipient's trusted system.

Close ingress and let in-flight work finish. Use the installation's existing Compose wrapper and profiles to stop all services, then run only its database and Storage. Keep the existing deployment directory and configuration.

```sh
academy_compose --profile ingress --profile mail-capture --profile notification-mail stop --timeout 90
academy_compose up -d --no-deps db storage
sudo python3 deploy/academy/offboard.py \
  "$runtime_root" "$installation_id" "$release_commit" --recipient "$customer_age_recipient"
```

Wait until PostgreSQL and Storage are healthy before exporting. The command verifies the private network and runtime mounts, the staged browser release and the database identity. It reads the records in a repeatable read-only database transaction and verifies each included file against its recorded content hash and byte length. It publishes a private `offboarding-*.zip.age` only after all reads and encryption succeed.

Record the receipt's installation UUID, release and SHA-256. Send the encrypted archive and the recorded hash to the authorised recipient through the agreed handover channels. Review the operator's maintenance plan before restarting ingress or other services.

## Verify and read a handover

The recipient validates the recorded ciphertext SHA-256, then decrypts onto private storage. The following example creates the ZIP with owner-only permissions. Use a fresh output directory to protect and distinguish stored exports.

```sh
sha256sum -- "$encrypted_export"
umask 077
age -d -i "$private_age_identity" "$encrypted_export" > academy-export.zip
unzip -t academy-export.zip
```

The archive uses `luminovia-academy-export/1`. `metadata.json` identifies the installation, edition, release and snapshot time. UTF-8 JSON Lines files contain organisations, course templates, runs, classes, class assignments, sessions, learner identities, memberships, enrolments, direct instructor assignments, attendance, attendance evidence and completion records. Bundled templates referenced by a course carry a title and identifier. Academy-authored templates carry their authored course description, syllabus and prerequisites.

`file_links.jsonl` relates materials and exams to courses. `attendance_evidence.jsonl` distinguishes attached course resources from direct scanned evidence and identifies its exact file version. `course_submission_links.jsonl` links clean, current participant submissions to the owning course and learner. `files.jsonl` pairs each included clean version with its original name, MIME type, byte length, SHA-256 and safe archive path. The export keeps historical attachment records. A withdrawn or deleted attachment has no bytes unless an independent current share or approved evidence record still requires that exact version. Only entries listed in `files.jsonl` have bytes in the archive. The recipient must protect staff exam papers, attendance evidence and participant submissions and carry forward their original access rules.

The export operator checks direct attendance scans against the linked intake and digest. It requires the first and current clean personal PDF version, matching uploaders and owner, and a recognized scanner or format-validation receipt. Format validation alone does not establish malware safety. A separate active course or exam share can independently retain a file. A mismatched proof format aborts the export before publication.

The export excludes password hashes, tokens, runtime credentials, operational configuration, internal notes, stored meeting links, chats and private messages. Legacy HTTPS meeting links in online venue fields are blank. Onsite venue information is retained. The approved export excludes unattached personal files, withdrawn submissions and material held in quarantine. Use the separate encrypted recovery archive for exact restoration of deployment data and secrets. The portable archive is a documented handover format for reading and independent processing. A destination system requires its own importer and access controls.
