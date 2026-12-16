# Neuinstallation und Update mit Bestandsdaten

**MIG-CLOSEOUT · Teilnachweis · offen**

Am 16.12.2026 auf Quellstand `f06ef63d1867644e9b604d98ca9149ae5b05c62a` geprüft. Alle Proben liefen lokal mit Testdaten. Die privaten Arbeitsverzeichnisse in tmpfs und der temporäre PostgreSQL-Cluster wurden nach der Prüfung entfernt. KVM 1 und echte Kundendaten waren nicht beteiligt.

## Ergebnisse

| Prüfung | Beobachtung |
| --- | --- |
| Erstkonfiguration | Das vorhandene Rust-Programm `luminovia-maintenance --generate-env` legte Server-, Browser- und Benachrichtigungskonfiguration mit jeweils `0600` an. Die Browserdatei enthielt ausschließlich `VITE_SUPABASE_URL` und `VITE_SUPABASE_PUBLISHABLE_KEY`. Der zweite Aufruf schlug wie erwartet fehl. Alle drei Dateien blieben bytegleich. |
| Aktualisierungsprogramm | In `deploy/hostinger/updates/` liefen mit `python3 -B -m unittest -q test_updater test_reviewed_migrations` alle 91 Tests mit gesperrtem Node-Aufruf erfolgreich. Das Rust-Beispiel `archived_test_sources` lieferte für alle 784 Archivquellen identische Dateinamen und Inhalte wie der bisherige Node-Helfer. Die Tests setzen Rust und die lokal verfügbaren Cargo-Abhängigkeiten für `scripts/revamp/migration-history` voraus (`cargo fetch --locked` vor dem Offline-Lauf). Die Tests verwenden echte temporäre Archive, Sperren, Dateien und Releaseverknüpfungen. Der Testadapter simuliert externe Änderungen. Er prüft unter anderem die erstmalige Freigabe, unveränderte private Konfiguration und die Ablehnung veränderter Migrationsquellen. |
| Archiv und Versionsnachweis | Der entpackte Inhalt von `supabase/migration-history.gz` entsprach dem hinterlegten Hash. Länge und SHA-256 aller 784 Quelltexte stimmten mit dem Manifest überein. `luminovia-release-check --migration-ledger` bestätigte 784 Einträge bis `20261213161000` und den Hash aus `backend/src/bin/common/storage_pin.rs`. `luminovia-maintenance --verify-storage-history` bestätigte die vollständige Reihenfolge mit `storage-d9d0bed6-v1`. Ein fehlender, ein doppelter, zwei vertauschte und ein um ein Leerzeichen veränderter Eintrag führten in vier getrennten Versuchen jeweils zu Exitcode 1. |
| Datenbank und Datenübernahme | PostgreSQL 17.12 lief nur über einen privaten Unix-Socket. Die archivierte Migration `20261115180559_finite_schedule_intervals.sql` wurde über `updater.migration_sql` mit sechs minimalen Testtabellen ausgeführt. Die zwölf Datensätze waren nach beiden Installationsreihenfolgen identisch. Alle sechs Integritätsbedingungen waren aktiv. Die protokollierte Migrationsquelle war bytegleich. |
| Fehlerfall | Eine historische Endzeit `infinity` in `global_events` stoppte das Update. Keine der sechs neuen Bedingungen und kein Historieneintrag blieben zurück. Der fehlerhafte Datensatz blieb unverändert. Nach Entfernung ausschließlich dieses synthetischen Testfalls gelang die Wiederholung. Auch nach erfolgreicher Installation wurde eine unendliche Auftragsfrist abgelehnt. |

## Prüfdaten und Wiederholung

Die einmalige Datenbankprobe verwendete einen leeren Cluster mit UTF-8, UTC, Locale C und einer leeren Tabelle `supabase_migrations.schema_migrations`. Je zwei Datensätze mit ganzzahligen Schlüsseln 1 und 2 standen in `course_sessions`, `job_sessions`, `assignment_sessions`, `personal_events` und `global_events`. Die Spaltenfolge war `id, starts_at, ends_at`. Die Zeiträume waren am 03.01.2027 von 08 bis 13 Uhr mit UTC+1 und am 12.07.2028 von 08 bis 13 Uhr mit UTC+2. Die Tabelle `jobs` enthielt dieselben Schlüssel und die Fristen NULL sowie `2028-05-01T10:00:00Z`.

Im ersten Durchlauf folgten die Daten auf die Migration. Im zweiten Durchlauf standen sie bereits vor dem Update in den neu angelegten Testtabellen. In der genannten Tabellenfolge wurden je Tabelle die JSON-Zeilen von PostgreSQL nach ID sortiert und mit je einem abschließenden Zeilenumbruch verglichen. Vor und nach dem Update sowie nach der Erstbefüllung war der SHA-256-Wert identisch.

| Prüfobjekt | SHA-256 |
| --- | --- |
| Zwölf JSON-Zeilen | `ee7df5b6dd6ed996629bdd0dcd5b67d7ad9b08bb26993f246acca00a43dde7b2` |
| Kanonische Versionsliste | `c2024add8f4ad4d00782487dba8aa62aadd6a9ec53df74dedc50f05004b71110` |
| Vorhandene lokale Debug-Binärdatei `luminovia-maintenance` | `076494cee759ebf70e913551e490a5e2615a6a3e325452a9457baffce0276d52` |
| Vorhandene lokale Debug-Binärdatei `luminovia-release-check` | `13c09e77d56be67fdc45dc23a4f0ccde69e46445baba6c7b8aec77b7eee2b615` |

Für diese Prüfung wurden die beiden Programme aus `backend/target/debug/` ohne Neubau verwendet. Die Hashes identifizieren die ausgeführten Dateien. Ihre Übereinstimmung mit einem signierten Release bleibt zu belegen.

## MIG-04 · Aktualisierung der Historienprüfung

Die bisherige Abfrage las nur das erste Element aus dem Feld `statements`. Ein weiteres Element blieb unsichtbar, selbst wenn alle 784 Prüfsummen stimmten. Der aktualisierte Host-Updater übermittelt das vollständige Feld an `backend/src/bin/maintenance/baseline.rs`. Rust verlangt für jede Version genau einen Quelltext. Auch der ältere Migrationsplaner prüft die vollständige Liste und lehnt doppelte Versionen vor dem Zusammenführen ab.

Für den Wechsel muss der Rust-Prüfer des Kandidaten die vollständigen Zeilen verstehen. Der aktualisierte Prüfer versteht noch das frühere Eingabeformat `source`, damit ein vorhandener Controller den Umstieg durchführen kann. Ein alter Controller kann zusätzliche Elemente nicht melden. Für die Abnahme den aktualisierten Controller und den aktuellen Kandidaten zusammen prüfen und den Übergangsparser nach dem Wechsel entfernen.

Nach der Änderung bestanden 90 Updater-Tests und zwei separat mit Rust kompilierte Modultests. Das aktualisierte Rust-Modul bestätigte die 784 Archivquellen in beiden Formaten und lehnte ein zusätzliches Element in der letzten Version ab. Auf dem isolierten PostgreSQL-Cluster lieferte die neue Abfrage die vollständige Liste. Der Planer erkannte das nachträglich hinzugefügte zweite Element und verweigerte die Übernahme. Diese Nachprüfung verwendete das neue Modul separat vom oben genannten Debug-Build.

## Datenbankprüfung mit allen 784 Migrationen

Im Anschluss an `887544e` liefen zwei unabhängige Datenbankproben auf PostgreSQL 17.12. Beide verwendeten ausschließlich synthetische Daten, die Auth-Testtabellen aus `scripts/testing/database.mjs`, Supabase Vault 0.3.1 mit einem einmaligen Testschlüssel sowie pg_net 0.20.3. Die Testprozesse sprachen über einen lokalen Adapter direkt mit `psql` am privaten Unix-Socket. Die Docker- und systemd-Steuerung wurde dabei nicht ausgeführt.

| Aufruf aus dem Repository | Ergebnis |
| --- | --- |
| `node scripts/reviewed-upgrade-retention-db-tests.mjs --fresh` | Alle 784 Archivquellen wurden in eine leere Testdatenbank mit Auth-Testtabellen eingespielt. Der erneute Abgleich prüfte die gespeicherten Quelltexte und fand keine ausstehenden Einträge. |
| `node scripts/reviewed-upgrade-retention-db-tests.mjs` | Der Stand von `bb322746` mit 18 Migrationen erhielt Bestandsdaten. Die übrigen 766 Migrationen bewahrten Konten, Kurse, Verträge, Rechnung und Zahlung, Chatverlauf mit Revision und Lesestatus, Dateimetadaten und ausgewählte Speichergrenzen. Die Prüfung kontrollierte verschlüsselte Nachrichtentexte, Zugriffsrechte und einen erneuten Durchlauf ohne Änderungen. |
| `node scripts/reviewed-updater-db-tests.mjs` | Fünf Prüfgruppen bestanden, darunter UTF-8 und CRLF im Journal, gleichzeitige Einträge, Transaktionsgrenzen und Fehler während des Schreibens. |

Die Befehle verwenden regulär den dafür vorgesehenen lokalen Supabase-Testcontainer. Die aktualisierten Python-Tests für den Controller und die geprüften Migrationen bestanden in 104 Fällen. Das Rust-Werkzeug erzeugt die Abfragen für Größe, Datenbankliste, Historie, Sperre und Journaleintrag. Der installierte Controller prüft seinen eigenen Teil von `deploy/hostinger/backups/database-queries.json` vor der Verwendung. Das Paket muss zusammen mit dem passenden Controller installiert sein. Die drei variablen Felder des Journals sind auf 14 Ziffern, einen geprüften Migrationsnamen und hexadezimale UTF-8-Bytes beschränkt. Der historische SQL-Inhalt wird weiterhin als freigegebene Migration ausgeführt.

## Offene Abnahme

Der [frühere native Installationsnachweis](installer-acceptance.md) umfasst 772 Migrationen. Die neuen Datenbankproben decken den historischen Pfad mit 784 Migrationen ab. Eine komplette Supabase-Neuinstallation, ein Update einer repräsentativen Bestandskopie mit dem aktuellen Release und der Vergleich aller Anwendungsdaten stehen aus. Das containergebundene `scripts/revamp/check-staged-upgrade.mjs` wurde in dieser isolierten Prüfung nicht ausgeführt.

Für den Abschluss beide Installationswege unter derselben freigegebenen Laufzeit wiederholen. Dabei Auth, Storage, Realtime, API, Berechtigungen, Worker und Zustellung einschließen. Den [vollständigen Datenabgleich und die Produktionsprüfung](migration-closeout.md) getrennt dokumentieren. Eine vollständige Ablösung des Archivs setzt zusätzlich voraus, dass beide Wege ohne historischen SQL-Wiedereinspielpfad funktionieren.
