# Datenbank und ältere Supabase-Schnittstellen

Stand der Quellenprüfung ist `f06ef63d1867644e9b604d98ca9149ae5b05c62a`. Die ursprüngliche Quellenprüfung war offline. Die nachfolgenden Datenbanktests liefen lokal. Die Stilllegung installierter Routinen und externer Aufrufer bleibt offen.

## Reproduzierbare Prüfung

Im Git-Checkout vom Projektstamm aus ausführen.

```sh
cargo test --locked --manifest-path scripts/revamp/migration-history/Cargo.toml --test database_closeout
scripts/revamp/migration-history/target/debug/migration-history check-sources
scripts/revamp/migration-history/target/debug/migration-history checkout .
```

Der [Rust-Test](../../../scripts/revamp/migration-history/tests/database_closeout.rs) lief lokal mit `rustc --test` und den zuvor gebauten Bibliotheken. Alle drei Prüfungen bestanden. Die beiden Befehle des vorhandenen Werkzeugs liefen separat. `check-sources` prüft den Commit, `checkout` zusätzlich den lokalen Archivinhalt. Vor einer Freigabe auf dem endgültigen Commit wiederholen.

| Gruppe | Dateien | Zweck und verbleibende Abhängigkeit |
| --- | ---: | --- |
| `deploy/hostinger/supabase/upstream/` | 7 | Supabase-Initialisierung. Darunter sind Rollen, Realtime, Pooler, JWT und Webhooks. Änderungen mit der eingesetzten Upstream-Version abgleichen. |

Der Betriebsbericht entsteht mit `migration-history database-summary` aus typisierten SeaQuery-Abfragen in `scripts/revamp/migration-history/src/summary/`. Der Paketbau liefert mit `migration-history capture-plan` die Zusammenfassung, sechs benannte Leseoperationen, fünf Prüfungen für den Datenbankwechsel und die Updater-Abfragen als `database-queries.json` aus. Paketbau und Verbraucher prüfen den freigegebenen SHA-256-Wert des Abfragepakets. Die Versionsprüfung, die Liste der erreichbaren Datenbanken und beide Kollationsprüfungen sind auf einem isolierten PostgreSQL-17-Cluster geprüft. Für den Vergleich der Daten und Rechte erstellt SeaQuery die Projektionen. PostgreSQL schützt vertrauliche Spalten, indem es nur sortierte SHA-256-Zeilenprüfsummen ausgibt. Die dynamische Tabellenabfrage verwendet zwei getrennte `%I`-Bezeichner und `psql` mit `\gexec` in einer schreibgeschützten Transaktion. `luminovia-maintenance --fingerprint-preflight` prüft die Abschnitte und bildet den Gesamtwert. Beim Imagewechsel vergleicht der separat freigegebene Rust-Helfer die Werte direkt im Prozess. Auch ältere Profile benötigen dafür diesen Helfer. Der Python-Updater übergibt die Compose-Einstellungen und speichert das Ergebnis. Die technische Tabellenzählung verwendet weiterhin PostgreSQL-Katalogfunktionen und `query_to_xml` mit maskierten Bezeichnern aus dem Katalog. Die Ausführung in PostgreSQL entfällt erst mit dem Ersatz dieser Verbraucher.

Lokal lieferten die frühere und die generierte Abfrage auf PostgreSQL 17 identische JSON-Daten in einer leeren und einer befüllten Datenbank mit Partitionen, Sonderzeichen, Richtlinien, überladenen Routinen und rollenspezifischen Einstellungen. Der Abgleich auf KVM 1 ist offen.

Der Test vergleicht alle 7 in Git erfassten SQL-Pfade und ihre Inhalte. Die Prüfsumme basiert auf sortierten Pfaden mit Tabulator, SHA-256 des auf LF normalisierten Inhalts und Zeilenende. Neue oder veränderte Dateien vor Anpassung der Prüfsumme einzeln einordnen. In Rust eingebettete SQL-Texte und installierte Datenbankobjekte erfasst diese Dateiprüfung nicht.

## Archiv und Versionsgrenze

* `supabase/migration-history.gz` enthält ausführbare historische SQL-Quellen. Der Abgleich von Pfaden, Git-Blob-IDs und SHA-256 ergab 784 Versionen in acht Manifesten bis `20261213161000` für den Stand `d9d0bed6`. Der pfadabhängige SHA-256-Wert lautet `0fb36a6501960888456504782d5cae634b06ce7127e0a1099ab7e91bbe2c3f3b`.
* Die zusätzlichen Manifeste [e3d94c5a](main-e3d94c5a-migration-additions.tsv) und [0ce87acd](main-0ce87acd-migration-additions.tsv) dokumentieren `20261213170000` und `20261213180000` des historischen Vergleichs mit 786 Versionen. Der Test prüft hier die dokumentierten Versionen und Prüfsummen. Beide SQL-Quellen fehlen im 784er Archiv. Den produktiven Stand aus dem jeweiligen installierten Ledger feststellen.
* Vor Entfernung des Archivs müssen alle Verbraucher einschließlich Releasepaketierung und Installationsprüfung auf eine separat geprüfte Datenstruktur umgestellt sein. Die Übernahme vorhandener Daten und die Installation in einer isolierten leeren Instanz getrennt belegen. Ein Entfernen des Archivs löscht keine installierte Funktion.

## Wann dürfen alte Aufrufer und RPCs entfallen?

1. Im untersuchten Commit sind 11 Edge-Einstiege und 26 TypeScript-Dateien mit `legacy` im Namen vorhanden. Direkte Verweise auf `rpc-client-legacy` bestehen in `_shared/service-rpc.ts` und den Einstiegen für Accounts, Kursdokumente, Dateien, Dozenteneinladungen, LTI und Mailverwaltung. Der Test sperrt zusätzliche direkte Verweise in TypeScript-Quelldateien unter `supabase/functions`. Umbenannte Adapter, dynamische Aufrufe und externe Clients erfordern eine eigene Prüfung.
2. Für jede Signatur dieselbe Installation, Releaseversion und Rollenverteilung verwenden. Katalog, effektive Rechte und Abhängigkeiten gemeinsam erfassen. Mit `reconcile_inventory`, `routine_access` und `routine_classification` gegen die geprüften Quellen abgleichen. Aktive Trigger, Policies, Zeitaufträge, externe Integrationen, alte Browserclients und direkte PostgREST-Verbindungen gesondert nachweisen. Fehlende statische Treffer reichen für eine Freigabe nicht aus.
3. Pro Route Authentifizierung, Rechte, Antwortformat und Nebenwirkungen mit dem Rust-Handler vergleichen. Bei Ausfall des Rust-Dienstes einen zweiten Schreibversuch über Edge oder PostgREST ausschließen. Alte Schreibsignaturen bis zum belegten Wechsel aller beteiligten Worker und Clients erhalten. Für Änderungen an den signierten Auth- und Veröffentlichungsansichten die Ausgabe von `--refresh-auth-events-views` und `--refresh-publication-views` vor dem Wechsel prüfen. Letzterer setzt einen pausierten Scheduler voraus.
4. Die [öffentliche Fassade](rpc-retirement.md) und danach die [private Implementierung](private-rpc-retirement.md) getrennt freigeben. Die 236 Einträge in `backend/src/bin/reader/retirement_private.pins` belegen bekannte Identitäten. Die lokale Ausgabe der lesenden Katalogabfrage für `account_me` öffentlich und `academy_administration` privat gelang. Der private Modus lehnte `account_me` ab. Keine Ausgabe wurde an PostgreSQL übergeben. Für jede ungeklärte Abhängigkeit bleibt die Entfernung gesperrt. Nach genehmigten Änderungen den Katalog und die Aufrufer erneut prüfen.

Weitere Nachweise stehen in der [Verbraucherprüfung](rpc-consumer-evidence.md) und im [Migrationsabschluss](migration-closeout.md).


## Routinenrechte lokal prüfen

Der Rust-Exporter liest Rollen, Schemas und Routinen mit drei SeaQuery-Abfragen in einer schreibgeschützten Transaktion. PostgreSQL ermittelt die effektiven Rechte mit den eingebauten Katalogfunktionen. Rust bildet die Rollenmatrix, sortiert Überladungen und schreibt den Bericht im bisherigen Format. Der Aufruf benötigt ein lokales Socket-Verzeichnis und den Namen der isolierten Testdatenbank.

```sh
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db --example catalogue_access -- "$PGHOST" "$PGDATABASE" > catalogue-routine-access.json
```

Der lokale Vergleich mit dem früheren Export aus `5fd0778` auf PostgreSQL 17 war in drei Fällen bytegleich. Geprüft wurden ein leeres Inventar, zwei Überladungen und eine Prozedur bei zwei fehlenden Rollen sowie alle drei Rollen mit vererbten Rechten. Für KVM 1 fehlen weiterhin die Prüfung des installierten Katalogs und die Zuordnung externer Aufrufer.

## Direkte Abhängigkeiten in Rust

[`catalogue_dependencies.rs`](../../../backend/examples/catalogue_dependencies.rs) ersetzt die bisherige SQL-Datei. Für den Vergleich mit den historischen SQL-Prüfsummen dieselbe lokale Testdatenbank verwenden.

```sh
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db --example catalogue_dependencies -- "$PGHOST" "$PGDATABASE" > catalogue-dependencies.json
```

## Objektkatalog, Rechte und Vergleich

Der [Rust-Exporter](../../../backend/examples/catalogue_inventory.rs) nutzt dieselbe lokale Verbindungskonfiguration und dieselben Formatregeln wie die beiden anderen Exporte. Alle Abfragen eines Exports laufen in einer schreibgeschützten Transaktion. Für den Vergleich aller Berichte dieselbe unveränderte Testdatenbank verwenden.

```sh
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db --example catalogue_inventory -- "$PGHOST" "$PGDATABASE" > catalogue.json
```

Auf PostgreSQL 17 stimmten die vollständigen JSON-Dateien für Objektinventar und Abhängigkeiten jeweils bytegenau mit den beiden SQL-Exportern aus `538c6ae` überein.

| Lokaler Prüfbestand | Objekte | Rechte-Datensätze | Direkte Abhängigkeiten |
| --- | ---: | ---: | ---: |
| Leere Anwendungsdatenbank | 2 | 1 | 0 |
| Mit zwei Erweiterungen, Aggregat, überladenen Routinen, Partitionen und Richtlinien | 139 | 100 | 371 |
| Mit 2.700 Views | 2.706 | 2.703 | 13.504 |

Die Vergleichsfälle enthalten globale und schemabezogene Standardrechte, Spaltenrechte, eine explizit leere Zugriffsliste und Verweise auf Auth und Storage. Der Abhängigkeitsbericht löst identische Objektadressen einmalig in Gruppen von bis zu 1.024 auf. PostgreSQL liefert die systemeigenen Objektbeschreibungen. Auswahl, Zuordnung und Sortierung erfolgen in Rust. Der Bericht erfasst nur katalogisierte Abhängigkeiten. Dynamische Aufrufe und externe Prozesse sind gesondert zu prüfen.

Der Vergleich mit `routine_access` über alle drei Exportpaare bestätigte bei drei vorhandenen API-Rollen 79 unveränderte Routinen und keine Änderungen der direkten Routinenabhängigkeiten. Die Gegenprobe mit fehlender Rolle `anon` wurde wie vorgesehen abgewiesen. Das Werkzeug benennt die fehlende Rolle vor der Prüfung ihrer dann leeren Login-Attribute.


## Academy-Export

Der [Datenbanktest](../../../backend/tests/db/academy_offboard.rs) ruft den Rust-Operator mit `--offboard-read` und `--offboard-filter` auf. Die Abfragen aller 17 Abschnitte werden durch SeaQuery erzeugt. Die feste psql-Steuerung bleibt für die bestehende Verbindung zum Datenbankcontainer erforderlich. Sie startet eine schreibgeschützte Transaktion und setzt Zeit- und Sitzungsoptionen. Der Operator interpoliert keine Benutzereingaben.

Auf einer isolierten PostgreSQL-17-Testdatenbank mit simulierten Legacy-Hilfsfunktionen stimmten die geparsten JSON-Abschnitte nach Herausnahme des Erfassungszeitpunkts mit der alten Testdatei und dem bisherigen Rust-Export überein. Vier von zehn Dateiversionen waren freigegeben. Eine offene Löschung verhinderte den Abschluss. Der Test mit der vollständigen Supabase-Migrationshistorie im Container und die Prüfung auf KVM 1 bleiben offen.

## Kursdatenschutz

Der [Rust-Testhelfer](../../../backend/examples/course_registry_fixture/main.rs) ersetzt die optionale Testregistrierung aus Commit `a9bf9f0`. Der frühere Herkunftsnachweis ist zusammen mit dem entfernten SQL-Auszug in diesem Commit nachvollziehbar. Der Helfer gehört ausschließlich zu den isolierten Testdatenbanken. Die historischen Kursaktionen und die Berechtigungsprüfung kommen aus dem archivierten Migrationsstand.

Auf PostgreSQL 17 bestanden zunächst die 18 bisherigen und anschließend alle 22 erweiterten Prüfgruppen. Die Tests installierten die privaten Register vor und nach den Kursressourcen. Sie prüften aktive und entfernte Freigaben, beide Reihenfolgen konkurrierender Schreibzugriffe, fremde Uploads, unzulässige Beschriftungen, veraltete Versionen und doppelte Anfragen. Zwei parallele identische Anfragen ergaben genau einen Anhang, eine Anfrage, einen Ereignis- und einen Auditeintrag. Der lokale Lauf leitete den Containeraufruf an einen eigenen PostgreSQL-17-Cluster auf einem Unix-Socket weiter. Docker und die Produktionsdatenbank waren nicht Teil dieses Tests.

Der reguläre Aufruf lautet `node scripts/course-document-privacy-db-tests.mjs` im isolierten Testprofil. SeaQuery erzeugt die Tabellen und die parametrisierten Abfragen. Der Transport benötigt psql ab Version 16 für `\bind`. Die statische Rechteentziehung in `schema.rs` bleibt isoliert, weil der Schema-Builder keine Berechtigungsanweisungen unterstützt. Die Transaktionssteuerung enthält keine Eingabewerte.

## Umfang der Supabase-Auslieferung

Die [Herkunftsdatei](../../../deploy/hostinger/supabase/upstream-provenance.json) enthält die ursprünglichen Prüfsummen aller 66 Pfade aus Supabase `self-hosted/v0.8.4`. Der Rust-Test `upstream_inventory` prüft die 60 in Git enthaltenen Dateien. Zwei leere Platzhalter fehlten schon zuvor. Das Demo-Profil, sein Reset-Skript und seine zwei SQL-Dateien gehören zu keinem Luminovia-Profil und wurden entfernt. Die sieben aktiven Initialisierer sind bytegleich mit den ursprünglichen Quellen.

Bei 15 bereits abweichenden Dateien wurden die Originale vom ausgewiesenen Commit geladen und gegen die ursprünglichen SHA-256-Werte geprüft. Die acht YAML-Dateien hatten identische geparste Strukturen, die drei TypeScript-Beispiele identischen vom Compiler ausgegebenen Code ohne Kommentare. In vier Markdown-Dateien stimmte der Text nach Normalisierung der Leerzeichen und Tabellenstriche überein. Die lokalen Prüfsummen sind separat festgehalten. Für Datenbankskripte sind keine abweichenden Prüfsummen zulässig.

Die Paketprüfung prüft die Dateiliste und die tatsächlichen Einbindungen in den erzeugten Compose-Profilen 4 und 5. Mit synthetischen Zugangsdaten ergab `docker compose config` für Profil 4 sieben Initialisierer und für Profil 5 nur `_supabase.sql`, `jwt.sql`, `realtime.sql` und `roles.sql`. Profil 5 benötigt weder die Webhook-Initialisierung noch die Schemas für Logflare und Supavisor. Der Updater entfernt ausgelassene Skripte nur bei dokumentierter Paketzugehörigkeit und passender Prüfsumme. Installierte Daten und Schemas bleiben erhalten. Ein Erststart mit dem Datenbankimage steht noch aus. Eine noch vorhandene, leere Entwicklungsdatei wird beim Paketbau ausgelassen. Unerwartete Initialisierer oder ein nicht leerer Entwicklungsstand verhindern den Paketbau. Der lokale Test startet keine Produktivdienste.


### Technische Befehle des Updatecontrollers

`backend/src/bin/maintenance/probe_queries.rs` erzeugt die Abfragen des nativen Dienstes und des Releasepakets. Der Kompatibilitätspfad prüft die gelesenen Kollationsversionen im Controller. Das native Profil verlangt weiterhin den verifizierten Rust-Prüfer. PostgreSQL-spezifische Transaktionsgrenzen und lokale Zeitlimits bleiben Teil der Ausführung historischer Skripte. `REINDEX DATABASE` und `ALTER DATABASE … REFRESH COLLATION VERSION` benötigen eine ausdrücklich freigegebene Datenbankliste und einen erneuten Katalogabgleich. Das Neuladen des PostgREST-Schemas verwendet weiterhin `NOTIFY`. Diese Betriebsbefehle und die historische Wiedereinspielung sind noch keine vollständig SQL-freie Installation.

### Zurücksetzen im gemischten Profil

`reset_dao.rs` erzeugt die sechs Operationen für Rollen- und Sitzungsprüfung, Journal, Kontingent, Schemaaktualisierung, Administratorzuweisung und Abschlussprüfung. Der Aufrufer setzt nur kanonische UUID-Werte in die dafür vorgesehenen Felder ein. Die Sitzungsprüfung nutzt den Zeitpunkt der Datenbankabfrage. Das Prüfprogramm wertet Beginn und Ablauf aus und verlangt für die neue Anmeldung ein Alter unter fünf Minuten. Eine begrenzte Abfrage prüft Konten, Rollen, Storage-Einträge und Unternehmen mit einem gemeinsamen Datenstand.

Auf PostgreSQL 17 wurden diese Operationen gegen isolierte Testtabellen ausgeführt. Die 14 Controller-Tests verwenden temporäre Verzeichnisse und simulierte Systemdienste. Es wurde kein Reset einer Installation durchgeführt. Die Freigabe für einen nativen Reset ohne historische Migration steht aus.
