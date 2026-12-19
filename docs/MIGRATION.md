# Migrations-Runbook: Umstellung auf das reine Rust-Backend (Schema 5)

Kompaktes Operator-Runbook für die kontrollierte Umstellung einer bestehenden Luminovia-Installation (`https://cms.luminovia.org`, Installationswurzel `/opt/luminovia-portal`) auf **Schema 5 (`native-compose-v1`, `PORTAL_RUST_STORAGE_ONLY=1`)**.

Vollständige Detailreferenz:
- [Ausführliches Hostinger-Migrationshandbuch](../deploy/hostinger/MIGRATION_RUST_ONLY.md)
- [Plattform-API-Referenz](API_REFERENCE.md)

## 1. Voraussetzungen

- Bestehende PostgreSQL-17.12-Datenbank auf der verifizierten Baseline **`d9d0bed6`** (784 Migrationen bis `20261213161000`). Keine historischen Anwendungs-SQL-Dateien erneut einspielen.
- `age` (Empfänger-Schlüssel `/opt/luminovia-portal/private/backups/recipient.txt`, Modus `0600`) auf dem Host; privater `recovery.agekey` **ausschließlich off-host** auf dem Operator-Rechner.
- `PORTAL_RUST_STORAGE_ONLY=1` und `PORTAL_RUST_NO_EDGE=1` konsistent in `/opt/luminovia-portal/private/selfhost.env` und `/opt/luminovia-portal/private/web.env` vorbereitet (inklusive gepinntem Root-Guard `/usr/local/libexec/luminovia-native-database`).
- Ausreichend Speicherplatz (`>= 5 GiB` für das Backup-Set plus Staging-Puffer für Release und Rollback-Checkpoint) sowie aktive UTC-Zeitsynchronisation.

## 2. Verschlüsseltes Vollbackup & Restore-Prüfung vor dem Cutover

Vor jeder Änderung ein frisches, verschlüsseltes Komplettbackup erzeugen und die Integrität prüfen (entschlüsselt auf dem Host nichts):

```bash
# Auf dem Host als root (hält Writer, Mailpit & Caddy kurz quieszierend an):
/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-maintenance --complete-backup --run

SET_ID="$(ls -1 /var/backups/luminovia-complete | tail -n 1)"
sha256sum "/var/backups/luminovia-complete/$SET_ID/manifest.json"

# Chiffretext-Integrität und Aktualität prüfen:
/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-maintenance --complete-backup \
  --verify-ciphertext "/var/backups/luminovia-complete/$SET_ID"
/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-maintenance --complete-backup \
  --check-fresh --max-age-hours 26
```

Auf dem Operator-Rechner (Off-Host-Kopie per `rsync` in `.local/hostinger/complete-backups/$SET_ID/`):

```bash
# Vollständiger isolierter Restore-Drill und PITR-Übung:
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db --bin luminovia-maintenance -- \
  --restore-ops complete \
  --backup ".local/hostinger/complete-backups/$SET_ID" \
  --identity .local/hostinger/complete-backup-key/recovery.agekey

cargo run --locked --manifest-path backend/Cargo.toml --features finance-db --bin luminovia-maintenance -- \
  --restore-ops pitr-rehearsal
```

Details zur `recovery-reader`-Verifikation ohne Schlüssel stehen in [Abschnitt 2.3 des Migrationshandbuchs](../deploy/hostinger/MIGRATION_RUST_ONLY.md#23-off-host-kopie--checksummen-restore-rehearsal-auf-dem-desktop--reader).

## 3. Release-Paketierung & Zero-SQL-Schema-5-Rollout

1. Das Release über den GitHub-Workflow **`Automatic CMS release`** (`.github/workflows/automatic-cms-release.yml`) aus dem geprüften `main`-Commit erzeugen. Das Release muss exakt **`cms-release.tar.gz`** und **`cms-release.json`** enthalten (automatisch generierte Quellarchive sind unzulässig).
2. Beide Dateien und deren SHA-256-Summen auf den Host übertragen und zunächst nur lesend gegen die Baseline planen:

```bash
/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-updater \
  --plan-migrations \
  --package /path/to/cms-release.tar.gz \
  --manifest /path/to/cms-release.json \
  --root /opt/luminovia-portal
```

3. Mit gesetztem `PORTAL_RUST_STORAGE_ONLY=1` den eigentlichen Schema-5-Rollout ohne historische Anwendungs-SQL über `luminovia-updater --once` ausführen (verwaltet Checkpoint, atomare Binary-Installation und `state.json`):

```bash
/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-updater --once \
  --package /path/to/cms-release.tar.gz \
  --manifest /path/to/cms-release.json \
  --root /opt/luminovia-portal
```

## 4. Rust-Reader-Views installieren & Dienste sauber neu starten

1. Die aktuellen Projektionen/Views über `luminovia-reader` in PostgreSQL einspielen und das PostgREST-Schema neu laden:

```bash
READER_BIN=/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-reader
# Einzelne Logins / Projektionen gemäß Abschnitt 5.3 des Migrationshandbuchs einspielen, z. B.:
"$READER_BIN" "$LUMINOVIA_INVOICE_DB_LOGIN" "$LUMINOVIA_COMMAND_DB_LOGIN" | psql -X -v ON_ERROR_STOP=1
psql -X -v ON_ERROR_STOP=1 -c "NOTIFY pgrst, 'reload schema';"
```

Für spätere automatische Releases mit `projectionPlan: native-projections-v1` übernimmt der Updater den atomar gerahmten Aufruf `luminovia-reader --refresh-plan`.

2. Relevante systemd-Dienste/Timer neu laden und starten, danach den Health-Check ausführen:

```bash
systemctl daemon-reload
systemctl restart luminovia-api luminovia-worker
systemctl restart luminovia-update.timer luminovia-maintenance.timer
/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-maintenance \
  --deployment-monitor --once --recover-stateless
```

## 5. Verifikations-Checkliste & Rollback

### Nach-Migrations-Checkliste

- [ ] Migration-Ledger unverändert auf Baseline `d9d0bed6` (784 Migrationen bis `20261213161000`).
- [ ] `luminovia-updater --installed --root /opt/luminovia-portal` meldet den Ziel-Commit ohne offene Fehler.
- [ ] Kein `functions`-Container und kein `deno-cache`-Volume aktiv; alle erwarteten Dienste (`api`, `worker`, `mail-relay`, `web`) gesund.
- [ ] Anmeldung, Dateidownload (SHA-256-Abgleich), Kursansicht, JSON-Planung/Export und API-Referenz (`/api/docs`, siehe [API_REFERENCE.md](API_REFERENCE.md)) stichprobenartig geprüft.
- [ ] Erstes frisches verschlüsseltes `--complete-backup --run` nach dem Cutover erfolgreich erstellt und off-host gesichert.

### Rollback-Prozedur

1. **Physischer Checkpoint-Rollback** (nur solange noch **keine** öffentlichen Schreibzugriffe nach dem Cutover erfolgt sind):

```bash
CHECKPOINT_DIR="/opt/luminovia-portal/private/update-backups/<UPDATE_BACKUP_DIR>/rollback-state"
/usr/local/libexec/luminovia-native-database --atomic-recovery \
  --restore-checkpoint \
  --checkpoint "$CHECKPOINT_DIR" \
  --root /opt/luminovia-portal
```

2. **Forward-Retry** (falls der Verkehr bereits entsperrt wurde und `manualRecoveryRequired == true` gesetzt ist):

```bash
/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-updater --once \
  --retry-failed \
  --package /path/to/cms-release.tar.gz \
  --manifest /path/to/cms-release.json \
  --root /opt/luminovia-portal
```

3. **Vollständige Wiederherstellung aus dem verschlüsselten Off-Host-Backup** auf einem isolierten Recovery-Host mit `--restore-ops complete` (siehe Abschnitt 2 sowie [Rollback-Details](../deploy/hostinger/MIGRATION_RUST_ONLY.md#9-rollback-prozedur)).
