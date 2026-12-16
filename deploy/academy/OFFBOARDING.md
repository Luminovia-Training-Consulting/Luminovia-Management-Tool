# Dedicated Academy data export

The installation operator can prepare a customer-owned handover archive during an approved maintenance window. The export uses the retained installation identity and verified release receipt. It also works during licence grace and after licence expiry. It reads the source and creates an encrypted archive. Apply retention or decommissioning decisions through the separate agreed offboarding procedure.

## Create the archive

Run the handover as root on the Linux host of the dedicated installation. The host needs the local Docker CLI with Compose and the `age` executable on its system path. Install the release-matched Rust operator at `/usr/local/libexec/luminovia/luminovia-academy` with mode 0755. The executable and every parent directory must be root-owned, free of symlinks and closed to group and other writes.

Use the reviewed deployment checkout, the absolute runtime directory, the exact installation UUID and the 40-character staged release commit. Finish outstanding deletion operations before entering maintenance. Use `--offboard` for the whole export. The operator handles snapshot generation, evidence checks, redaction, ZIP creation and encryption. The internal `--offboard-read` and `--offboard-filter` stages are reserved for the snapshot pipeline. Never log the raw snapshot, private object identifiers or file bytes. The command needs no database password or Storage key as an argument.

Have the authorised recipient generate and keep an independent classic X25519 Age identity and provide its public recipient. If `age-keygen --help` lists `-pq=false`, use `age-keygen -pq=false -o offboarding.agekey`. Older Age releases use classic X25519 by default. Keep the private identity on the recipient's trusted system.

### Prepare the Storage helper

Build the static Rust helper on a trusted Linux build host matching the Storage container's CPU architecture. Use the same reviewed release commit as the installation, the Academy operator and the Compose overlay. From the repository root, set `build_dir` to an existing absolute directory you control. The output path must be unused. The build host needs Rust and Cargo 1.100.1 and `readelf`.

```sh
scripts/build-academy-storage-export.sh "$build_dir/luminovia-storage-export"
sha256sum -- "$build_dir/luminovia-storage-export"
```

Transfer the binary through the trusted release channel. On the Docker host, set `artifact` to the absolute path of the transferred binary. Verify the SHA-256 against the independently recorded build digest before installing. Check that the destination and its parents are root-owned, contain no symlinks and are closed to group and other writes.

```sh
sha256sum -- "$artifact"
sudo install -d -o root -g root -m 0755 /usr/local/libexec/luminovia
sudo install -o root -g root -m 0755 -- "$artifact" /usr/local/libexec/luminovia/luminovia-storage-export
```

The temporary overlay mounts only this executable read-only into Storage at the same path. A missing host file fails the mount. The helper uses Storage's existing service credential inside the container to read approved objects over loopback. Keep that key inside Storage. The bytes pass unchanged to the Rust packer, including compressed content. The helper does not decode HTTP content encodings.

### Export during maintenance

From the reviewed checkout use the [Academy Compose wrapper](README.md#prepare-the-private-backend) with the existing `runtime_root`, project identity and installation configuration. Close ingress, wait for in-flight work to finish and stop all services, including any optional profiles in use. Validate the temporary overlay before stopping the installation. Run only the existing database and private Storage during export. Recreate Storage to attach the export mount. Wait for each command to succeed before continuing.

```sh
academy_compose -f deploy/academy/compose.export.yml config --quiet
academy_compose --profile ingress --profile mail-capture --profile notification-mail stop --timeout 90
academy_compose up -d --no-deps --wait db
academy_compose -f deploy/academy/compose.export.yml up -d --no-deps --force-recreate --wait storage
sudo /usr/local/libexec/luminovia/luminovia-academy --offboard \
  "$runtime_root" "$installation_id" "$release_commit" --recipient "$customer_age_recipient"
```

The command verifies the private network, runtime mounts, staged browser release and database identity. It reads a repeatable, read-only snapshot and rejects a missing identity, incomplete stream or pending deletion. Storage reads begin only after the snapshot succeeds.

For each retained version, the operator requires a lowercase SHA-256 digest, a size of 1 byte to 100 MiB and a three-UUID object path ending in the document ID and version ID. It rejects duplicate version IDs, truncated objects and trailing data. It verifies the byte length and digest while streaming the ZIP into `age`. It publishes a private `offboarding-*.zip.age` only after successful packing, encryption and a final check of the installation and container identities.

### Remove the temporary mount

After the exporter exits, including on failure, stop and remove only the temporary Storage container. The installation's persistent Storage bind mount and PostgreSQL data remain in place. Never remove the data directory or volumes.

```sh
academy_compose -f deploy/academy/compose.export.yml stop --timeout 90 storage
academy_compose -f deploy/academy/compose.export.yml rm -f storage
```

If service is to resume, use the normal installation configuration **without** `compose.export.yml`. Start the private backend first. Reapply only the previously active optional profiles and reopen ingress after the maintenance checks pass.

```sh
academy_compose up -d --wait
```

For a successful handover, record the receipt's installation UUID, release and SHA-256. Send the encrypted archive and the recorded hash to the authorised recipient through the agreed handover channels.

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

The export excludes password hashes, tokens, runtime credentials, operational configuration, internal notes, stored meeting links, chats and private messages. HTTP and HTTPS meeting links in online venue fields are blank. Onsite venue information is retained. The approved export excludes unattached personal files, withdrawn submissions and material held in quarantine. Use the separate encrypted recovery archive for exact restoration of deployment data and secrets. The portable archive is a documented handover format for reading and independent processing. A destination system requires its own importer and access controls.
