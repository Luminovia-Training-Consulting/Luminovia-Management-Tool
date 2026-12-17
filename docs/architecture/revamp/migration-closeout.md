# Migrationsabschluss für das Rust-Backend

**Backlog MIG-CLOSEOUT · offen**
Verantwortlich sind Backend, Datenbetrieb, Qualitätssicherung und Releasebetrieb gemeinsam. Der Quellstand für diese Bestandsaufnahme ist `9154851`. Im [Phasenplan](tasks.json) stehen alle 20 Pakete auf `planned`, G0 und G1 auf `open`, G2 auf `waiting_for_G1`. Diese Aufgabe bündelt die Abschlussprüfung über alle Pakete hinweg. Für KVM 1 fehlen hier aktuelle Betriebs- und Datenbelege.

## Aktive Arbeitspakete

Die zehn Aufgaben stehen im [Aufgabenregister](control/tasks.json). Der lokale Prüflauf und die Abnahme auf KVM 1 werden getrennt geführt. Ein Eintrag bleibt offen, bis die zugehörigen Belege für das laufende System vorliegen.

| Arbeitspaket | Zuständig | Noch nachzuweisen |
| --- | --- | --- |
| [MIG-01 · Anwendungsrouten](closeout-routes.md) | Worker 1 | Alle 11 Familien und 13 Einstiege mit echten Rollen, Erfolgsfällen und Ablehnungen ohne Deno prüfen. |
| [MIG-02 · Zustellung](closeout-delivery.md) | Worker 2 | Pro Profil genau ein aktiver Dienst je Queue und Zeitplan, einschließlich Relay, Veröffentlichung, Hinweise, Auth-Ereignisse und Wartung. Offene Zustellungen ohne Verlust oder Doppelversand übernehmen. |
| [MIG-03 · CMS, LMS und Academy](closeout-editions.md) | Worker 3 | Gateway, Compose und vollständige Nutzerabläufe je Edition ohne Edge abnehmen. |
| [MIG-04 · Installation und Update](closeout-install.md) | Worker 4 | Neuinstallation sowie Update eines unterstützten Releases mit Testdaten. Konten, Rechte, Dateien, Finanzen, Journale und ausstehende Jobs abgleichen. Schema 5 mit geprüftem Bootstrap belegen. |
| [MIG-05 · Datenbank](closeout-database.md) | Worker 5 | Installierten Katalog, effektive Rechte und externe oder dynamische Aufrufer prüfen. Alte Routinen und Adapter erst nach Ersatz und Nutzungsnachweis entfernen. |
| [MIG-06 · Betriebswerkzeuge](closeout-ops.md) | Worker 6 | Updater, Paketbau, Monitoring, Reset, Backup, Recovery und Academy-Offboarding auf native Werkzeuge umstellen. Den H5P-Player und Browsercode im Frontend erhalten. |
| MIG-07 · 7 SQL-Dateien | Worker 5 | Die verbleibenden 7 der ursprünglich 15 SQL-Dateien ersetzen und aus allen Verbrauchern entfernen. Neuinstallation und Update erneut prüfen. |
| MIG-08 · Ältere Supabase-Komponenten | Worker 1 und 3 | Edge-Dienste, alte Auth-, Storage- und RPC-Adapter in allen Paketen und Installationsprofilen ablösen. |
| MIG-09 · Übergangspfade | Worker 2 und 6 | Alle Ausweichpfade für alte Aufrufer, Paketformate und Worker inventarisieren. Umschaltung und kontrollierte Ablehnung veralteter Aufrufe prüfen, dann Kompatibilitätscode entfernen. |
| [MIG-10 · KVM 1](retained-data.md) | Integration und Datenbetrieb | Datenübernahme einschließlich Storage und fachlicher Zuordnung vollständig abgleichen. Installiertes Release, effektive Rechte und laufende Dienste auf der einzigen Produktionsinstanz bestätigen. |

## Arbeitsplan für die Reader-Umstellung

Für MIG-05 erfasst der folgende Befehl aus dem Repository-Stamm die Stellen
der beiden alten Aufrufmuster. Eine Befehlsgruppe kann mehrere Schreibziele
enthalten. Leere Registrierungen und Testdaten zählen ebenfalls mit.

```sh
git grep -cE '\bProjection::new\(|\bc\.install\(' -- 'backend/src/bin/reader/*.rs'
```

Der frühere Schätzwert von 428 lässt sich ohne dieselbe Abfrage und Revision
nicht direkt vergleichen. Die obige Zählung ergab 385 Treffer bei 8b86fb5,
328 bei 8e15731, 284 bei 0415d94 und 216 bei caec6bf. Nach der Umstellung
bei 1bded7c waren es 109, bei 3d50ee2 acht. Jetzt gibt es für diese
beiden Aufrufmuster **keine Treffer mehr**. Die drei Löschansichten und
der Ereignisbefehl verwenden typisierte Builder. Der Reader installiert
die Zugangsprüfung vor allen Ansichten. Drei Testeinträge verwenden nun
ebenfalls typisierte Abfragen.

Der [lokale Vergleich](data-access.md#typed-deletion-index-and-activity)
deckt beide Reader-Profile ab. Die Prüfung weiterer SQL-Quellen, der
installierten Rechte und der Produktionsdaten bleibt separat erforderlich.

## Technische Prüfkriterien

Für jedes Arbeitspaket gelten die [Kriterien zur Framework- und DAO-Auswahl](data-access.md#review-criteria-for-changes). Die Prüfung umfasst die Wartung der Abhängigkeiten, typisierte Datenzugriffe, die Anzahl der Datenbankaufrufe und das Verhalten bei leeren, unvollständigen oder veralteten Daten. Bei geänderten Zugriffsrechten müssen auch Ablehnungen geprüft werden.

### Löschvorschau und Bestätigung

- Rust erstellt typisierte Abfragen für UUID-Vergleiche, gespeicherte ID-Mengen und die gemeinsame Prüfung von Auftrag und Honoraranspruch. Die Schreibweise für die Prüfsumme bleibt erhalten. Zusammengefasste Alternativen auf derselben Spalte verwenden einen gebundenen Parameter.
- Alle 26 Kursverknüpfungen sind als direkte Schlüssel oder Terminbezug klassifiziert. Tabellen, Reihenfolge und Spalten entsprechen dem bisherigen Stand. Bei mehreren Aufträgen bleibt jeder Honoraranspruch an seinen Auftrag gebunden. Der Test `endpoint_arrays_keep_both_ownership_checks_and_branch_pairing` prüft auch über Kreuz verknüpfte Ansprüche, fehlende Schlüssel und inaktive Einträge.
- Die Auswahl für Kursmaterial, Materialrevisionen, Bewertungsrevisionen und terminbezogene Durchführungsdaten verwendet SeaQuery. Alle vier Regeln vergleicht `course_owned_selectors_keep_run_category_and_resource_edges` in isolierten Tabellen. Der Abgleich mit den produktiven Verknüpfungen bleibt offen.
- Chat-Verweise und Antwortanfragen werden über die Nachrichten des Raums ausgewählt. Bei Antworten genügt ein passender Verweis auf einer Seite. `chat_message_selectors_preserve_room_ownership` prüft die Gruppierung mit zusätzlichen Bedingungen und fehlenden Schlüsseln. `document_links_resolve_only_owned_versions` prüft Profilbilder, Einreichungen und Dateiverweise über mehrere Versionen eines Dokuments.
- Die Referenzprüfung führt den Filter der übergeordneten Tabelle in einer eigenen Unterabfrage aus. Dadurch bleiben Werte wie `x.notes` in zusammengesetzten Schlüsseln erhalten. `reference_checks_preserve_quoted_keys_and_both_join_columns` prüft alle drei Prüfmodi und eine abweichende Revision. UUID- und Verbundschlüssel der Vorschau werden als Arrays gebunden.
- Die Auswahl von Auftrags- und Vertretungsanfragen prüft Ergebnis und JSON-Felder getrennt. Bei zusammengefassten Aufträgen dürfen vertauschte IDs keine Treffer erzeugen. Bei Einsprüchen gegen die Entfernung einer Zuweisung folgt die Prüfung dem Auftrag über die Zuweisung bis zur passenden Benachrichtigung und ihren E-Mail- und Push-Einträgen.
- Neun Formen von Auftragsbenachrichtigungen und vier Verknüpfungen von Empfangsbelegen verwenden typisierte Unterabfragen. Ein passender Beleg allein erweitert die Auswahl um die Benachrichtigung und den E-Mail-Eintrag. Push-Einträge brauchen eine eigene Zuordnung. Enthält eine Gruppe weitere unbekannte Bedingungen, bleibt der bisherige Pfad für die gesamte Gruppe aktiv.
- Die Auswahl von Aufgaben, Versuchen, Bewertungen und Feedback prüft Kurs- und Dateiverknüpfungen getrennt. Für Entwürfe, Prüfungseinstellungen und Kursbezüge muss der übergeordnete Datensatz sichtbar sein. `academic_scope_preserves_independent_course_and_file_ownership` und `course_and_job_projections_preserve_source_membership` vergleichen die Treffer mit dem bisherigen Pfad und mit vorgegebenen IDs.
- Die Löschvorschau ermittelt Bestätigungen und Absagen direkt über die Zuweisung und Erinnerungen über deren Termine. Widersprüche und ihre E-Mail- und Push-Einträge werden je Zuweisung oder Auftrag gefiltert. Die bisherigen Fingerprints bleiben lesbar. `merged_claim_receipts_keep_typed_notification_and_outbox_paths` prüft die kombinierte Auswahl einschließlich Belegen.
- Chatarchive und Nachrichtenentwürfe nutzen typisierte Unterabfragen. `archives_keep_room_and_message_ownership_independent` prüft die Auswahl über einen Raum, eine Nachricht und beide Wege zusammen. Die Vorschau für einzelne Nachrichten berücksichtigt beide Seiten einer Antwort. Eingereichte Dateiversionen werden für mehrere Dokumente als ein gebundener UUID-Parameter übergeben.
- Die historischen Tests liefen mit simulierten Auth-Rollen über einen lokalen PostgreSQL-17.12-Socket und Supabase Vault 0.3.2. Acht Gruppen aus `company-job-deletion-db-tests.mjs`, die Prüfung aus `deletion-review-db-tests.mjs` und alle 44 Gruppen aus `permanent-deletion-db-tests.mjs` bestanden. Diese Tests prüfen die bisherigen Datenbankregeln. Der Rust-Test `deletion_key_filters_match_compatibility_and_preserve_scope` vergleicht die ausgewählten Schlüssel separat.
- Offen bleiben der vollständige Vergleich von Vorschau und physischer Löschung über die native API sowie komplexe Regeln für Organisationen, Kursdaten, Benachrichtigungen und Finanzbelege. Schlüssel müssen vor dem ersten Löschvorgang feststehen. Gespeicherte Plandaten dürfen keine ausführbaren Anweisungen liefern.

## Was bis zur Abnahme fehlt

- [ ] **Datenbetrieb · Bestand vollständig abgleichen.** Vor und nach der Umstellung denselben konsistenten Datenstand vergleichen. Bei laufenden Schreibzugriffen die Differenz bis zum Umschaltzeitpunkt nachführen. Pro Tabelle und Mandant Anzahl, fehlende und zusätzliche Schlüssel, normalisierte Zeilenprüfsummen, Fremdschlüssel und Sequenzen abgleichen. Auth-IDs, Rollen, Verträge, Kurszuweisungen, Termine, Belege und offene Versandaufträge einbeziehen. Storage-Metadaten gegen die tatsächlichen Objektschlüssel, Größen und Inhaltsprüfsummen prüfen. Übernommene Daten im selben Cluster ebenfalls prüfen. Jede gewollte Transformation mit Quell- und Zielregel dokumentieren. Keine ungeklärten Abweichungen, Dubletten oder verwaisten Objekte zulassen.
- [ ] **Fachprüfung · Geschäftsergebnisse vergleichen.** In einer isolierten Datenkopie Import, erneuten Import, Zuweisung, Umbuchung, Abrechnung und Löschung durchspielen. Pro Auftrag und Währung Kundenbetrag, Honorar und Plattformanteil auf Cent-Ebene sowie Summen je Zeitraum vergleichen. Berechtigungen und Sichtbarkeit je Rolle prüfen. Ein erneuter Versuch nach Verbindungsabbruch darf keine zusätzlichen Buchungen oder Nachrichten erzeugen.
- [ ] **Backend · Datenbanklogik vollständig ablösen.** Den installierten Katalog einschließlich Funktionen, Triggern, Views, Policies, generierten Spalten, Zeitaufträgen und direkten Aufrufern gegen die [SQL-Bestandsaufnahme](sql-inventory.md) abgleichen. Jede fachliche Regel einer Rust-Funktion und einem Regressionstest zuordnen. In `backend/src/bin/reader/academy_capacity.rs`, `consent_effects.rs` und `worker_transitions.rs` bestehen Installations- und Triggerpfade. Alte und neue Schreibsignaturen werden teilweise parallel erkannt. Erst nach Nachweis aller aktiven Schreiber die alten Signaturen und den zugehörigen SQL-Code entfernen. Öffentliche und private RPCs nach [Verbraucherprüfung](rpc-consumer-evidence.md) und [Freigabeplan](rpc-retirement.md) stilllegen. Anschließend den tatsächlich installierten Katalog erneut prüfen. Kein ausführbares Alt-SQL für Anwendungslogik, auch nicht in dynamischen Abfragen oder Archiven.
- [ ] **Backend · DAO-Grenzen prüfen.** Für jeden HTTP-Endpunkt, Worker und Wartungsbefehl Datenzugriff, Transaktion, Rechte und Parameterbindung nachweisen. Auch generierte SQL-Ausgaben und eingebettete Zeichenketten untersuchen. Unter `backend/src/invoice_repository/` die drei `AssertSqlSafe`-Stellen in `builder.rs`, `deletion_review/graph_dao.rs` und `mail_worker/recipient/snapshot_dao.rs` separat belegen. Technische Ausnahmen auf Builder-Ausgabe, geprüfte Sperrziele und serverseitige Snapshot-IDs begrenzen. Zugriffsschutz, Konsistenz und Mandantentrennung müssen beim Umbau erhalten bleiben.
- [ ] **Betrieb · Alte Laufzeiten und Ausweichpfade entfernen.** Für alle 11 [Edge-Einstiege](runtime-inventory.md) und internen Aufrufer den Rust-Zielhandler, Authentifizierung, Fehlermeldungen und Nebenwirkungen prüfen. In `supabase/functions/accounts/index.ts` und `invite-lecturer/index.ts` existieren noch Aufrufe über `_shared/rpc-client-legacy.ts`. Die kompatiblen Profile von `deploy/hostinger/updates/package.mjs`, `updater.py` und dem Caddy-Gateway prüfen. Bei nicht erreichbarem Rust-Dienst müssen Anfragen kontrolliert scheitern, ohne über Edge oder PostgREST erneut zu schreiben. Erst danach Deno-Dienst, Legacy-Module, alte Routen und Profilzweige entfernen. Supabase Auth, Datenhaltung und Storage weiter betreiben.
- [ ] **Betrieb · Versand und Tooling umstellen.** Die Node-Push- und Python-Mail-Timer gegen die nativen Worker abgleichen, offene Leases und Zustellbelege übernehmen und Doppelversand ausschließen. Für jeden weiteren Python-Dienst zwischen Anwendung und Hostbetrieb unterscheiden. Die automatische Veröffentlichung benötigt weiterhin Node und npm. Das Paketieren und die Backendprüfungen in Rust ersetzen. Verbleibende reine Frontend- und Betriebsabhängigkeiten einzeln begründen.
- [ ] **Qualitätssicherung · Altprüfungen ablösen.** Die 34 Edge-Testdateien sowie die im [Laufzeitinventar](runtime-inventory.md) gezählten DB-, API- und Skripttests nach Testfall zuordnen. Für jede fachliche Zusicherung den Rust-Test oder eine begründete Zusammenlegung benennen. Alle drei [Cargo-Profile](STATUS.md#native-regression-coverage) und die [Datenbanktests mit isolierten Fixtures](data-access.md#disposable-local-checks) am selben Commit ausführen. Übersprungene, ignorierte und durch fehlende Umgebung deaktivierte Fälle gesondert ausweisen. Erst nach belegter Abdeckung alte Tests, Implementierungen, Imports, Buildlisten und Dienste entfernen. Aus einem sauberen Checkout erneut bauen und prüfen.
- [ ] **Releasebetrieb · KVM 1 nachweisen.** Remote-`main`, Paketmanifest, installierten Commit, laufende Binärdateien und sichtbaren CMS-Build abgleichen. Auf KVM 1 beide [Profilprüfungen](native-only-preflight.md#read-the-installed-profile) mit `--installed-profile` und `--installed-residuals` ausführen. Effektive Compose-Dienste, Container, systemd-Timer, Prozessargumente, Gateway-Routen und den Zugriff auf Supabase prüfen. Die Paketbasis `d9d0bed6` bezeichnet einen zugelassenen Ausgangsstand. Den Livebetrieb separat mit Rollen-, Lese-, Schreib- und Zustellproben in einem freigegebenen Testkontext bestätigen.

Der Rust-Paketbau liefert die SeaQuery-Abfragen als geprüftes Abfragepaket aus. Bei einem Wechsel wird die alte SQL-Datei nur bei nachgewiesener Installation und unverändertem Inhalt entfernt. Der [lokale Datenbanktest](closeout-install.md) prüfte die Erstbefüllung mit 784 Migrationen und das Update von 18 auf 784 mit Testdaten. Die vollständige Installation einschließlich Dienste, das Update einer repräsentativen Bestandskopie und der KVM-1-Abgleich bleiben offen.

## Sieben eigenständige SQL-Dateien verbleiben

Der Paketbau und die Aktivierung verwenden dieselbe Liste der drei optionalen Initialisierer. Der [lokale Konfigurationstest](../../../backend/examples/selfhost_check/standalone.rs) prüft anhand des Paketmanifests, dass nach dem Anwenden der Overlays nur die vier vorgesehenen Quellen an ihren bisherigen Zielen eingebunden sind. Die sieben Dateien gehören zum geprüften Supabase-Quellstand. Ob auf KVM 1 Dienste oder externe Aufrufer die optionalen Datenbankobjekte nutzen, bleibt zu prüfen.

Gezählt mit `git ls-files` und Endung `.sql`. Die ersten sieben Pfade sind relativ zu `deploy/hostinger/supabase/upstream/`. Die Zuständigkeiten beschreiben die fachliche Abnahme. Die Tageshonorar-Prüfung wurde nach dem Vergleich aller 5.768 Fälle durch einen Rust-Test ersetzt.

| Datei | Zuständigkeit | Ersatz und Nachweis vor Entfernung |
| --- | --- | --- |
| `volumes/db/_supabase.sql` | Supabase-Betrieb | Die Sicherungsprüfung und das PostgreSQL-Upgrade benötigen die Systemdatenbank. Bereitstellung und Eigentümer im unterstützten Bootstrap nachweisen. |
| `volumes/db/jwt.sql` | Auth-Betrieb | JWT-Laufzeit über unterstützte Konfiguration setzen und Tokenablauf prüfen. |
| `volumes/db/logs.sql` | Supabase-Betrieb | Profil 5 läuft laut Compose ohne Logflare und dieses Skript. Vor Entfernung die Nutzung von `_analytics` in anderen Profilen prüfen. |
| `volumes/db/pooler.sql` | Supabase-Betrieb | Profil 5 enthält weder Supavisor noch dieses Skript. Externe Pooler und die Nutzung von `_supavisor` in anderen Profilen prüfen. |
| `volumes/db/realtime.sql` | Supabase-Betrieb | Schema `_realtime` und Zustellung an berechtigte Abonnenten nachweisen. |
| `volumes/db/roles.sql` | Sicherheitsbetrieb | Rollen und Geheimnisse über unterstützte Provisionierung setzen, effektive Rechte und Anmeldung prüfen. |
| `volumes/db/webhooks.sql` | Backend und Betrieb | Profil 5 lässt den Initialisierer aus. Vor Entfernung alle installierten `pg_net`-Aufrufer und Zustellpfade mit dem Rust-Webhook-Worker abgleichen. |
| `backend/examples/catalogue_inventory.rs` | Datenbetrieb | SQL-Datei nach bytegleichem Vergleich auf drei Testdatenbanken entfernt. |
| [`catalogue_dependencies.rs`](../../../backend/examples/catalogue_dependencies.rs) | Datenbetrieb | Der Rust-Export ersetzt die SQL-Datei. Alle Kanten mit dem historischen Export auf derselben Testdatenbank vergleichen. |
| `backend/examples/catalogue_access.rs` | Sicherheitsbetrieb | SQL-Exporter entfernt. Drei lokale Vergleiche der Berechtigungsmatrix waren bytegleich. |
| [Kursdatenschutz](../../../backend/examples/course_registry_fixture/main.rs) | Qualitätssicherung | Rust ersetzt die SQL-Testdatei. Beide Installationsreihenfolgen und beide Sperrreihenfolgen sind [lokal geprüft](closeout-database.md#kursdatenschutz). |
| Academy-Export (SQL-Testdatei entfernt) | Qualitätssicherung | Der Datenbanktest nutzt den Rust-Operator und dessen Filter. Die Abfragen stehen in `backend/src/bin/academy_export/*_dao.rs`. |
| Tageshonorar-Test (entfernt) | Finanzen | Ersetzt durch `backend/tests/platform_daily.rs`. Alle 5.768 Fälle stimmen mit der PostgreSQL-17-Referenz überein. |

Sieben Datenbankdateien sind direkt in `deploy/hostinger/supabase/upstream/docker-compose.yml` eingebunden. Für technische Supabase-Initialisierung vor einer Entfernung sowohl Neuinstallation als auch Aktualisierung mit Bestandsdaten nachweisen. Zusätzlich enthält `supabase/migration-history.gz` **784 SQL-Manifesteinträge**. `scripts/migration-history.mjs`, `scripts/revamp/migration-history/src/sources.rs` und `scripts/academy-installation.mjs` verwenden das Archiv. Zuerst einen geprüften aktuellen Ausgangsstand für Installation, Aktualisierung und Testaufbau schaffen. Dann Archiv, alte Wiederholungswege und Referenzen gemeinsam ablösen.

Der Paketbau übernimmt die geprüften Startdateien aus Rust. Im Verzeichnis `scripts/revamp/migration-history` führt `cargo test --locked --test optional_services -- --ignored` diese Inhalte in einem lokalen Testcluster aus. Für den vollständigen Webhook-Test mit installiertem `pg_net` vor dem Aufruf `LUMINOVIA_TEST_PG_NET=1` setzen. Dann prüft der Test auch den Ereignistrigger `issue_pg_net_access`. Ohne Erweiterung prüft er nur Schema und Funktionsdefinition des Webhook-Skripts. Beide Varianten liefen lokal mit PostgreSQL 17. Der Abgleich der installierten Profile auf KVM 1 steht aus.

### Katalogprüfung der vier nativen Startskripte

Das Rust-Werkzeug aus `scripts/revamp/migration-history` prüft mit
`migration-history bootstrap-inventory OWNER JWT_SECONDS` den Katalog der
Datenbank `postgres`. Als Argumente dienen der erwartete einfache Rollenname
aus `POSTGRES_USER` und die positive Laufzeit in Sekunden aus `JWT_EXPIRY`.
Ziel und Zugang wie im folgenden Abschnitt für `psql` konfigurieren.

Der Bericht prüft den Eigentümer von `_supabase` und `_realtime`, die
gespeicherte und die für die Prüfverbindung wirksame JWT-Laufzeit sowie
`LOGIN` für die fünf Rollen aus `roles.sql`. Ein abweichender Wert führt
zu einem Fehlerstatus. Der Bericht enthält nur Wahrheitswerte und die
Formatversion. Ein erfolgreiches Ergebnis belegt weder die Gültigkeit
der Kennwörter noch die Tokenprüfung, Realtime-Zustellung oder externen
Zugriffe. Der Befehl genehmigt keine Entfernung der Startskripte.

Lokal mit PostgreSQL 17 geprüft. Im Werkzeugverzeichnis führt
`cargo test --locked --test optional_services -- --ignored` den Test mit
einem isolierten Cluster und den eingebundenen Skripten aus. Dazu müssen
die PostgreSQL-Werkzeuge im Suchpfad liegen und unter einem unprivilegierten
Benutzer laufen.

### Katalogprüfung der optionalen Supabase-Dienste

Im Verzeichnis `scripts/revamp/migration-history` prüft
`cargo run --locked -- optional-service-inventory` die Datenbanken `postgres`
und `_supabase` mit dem lokalen PostgreSQL-Client `psql`. Vor dem Aufruf
`PGHOST`, `PGPORT` und `PGUSER` für die zu prüfende Instanz setzen und den
Zugang über die geschützte Passwortdatei konfigurieren. Der Befehl fordert
kein Passwort an. Er verwendet pro Datenbank eine eigene schreibgeschützte
Transaktion mit wiederholbarer Lesesicht. Bei fehlender Verbindung oder
unvollständigem Ergebnis schlägt der gesamte Aufruf fehl.

Der JSON-Bericht enthält pro Datenbank sieben Wahrheitswerte. Sie zeigen
die Schemas von Logflare und Supavisor, die Erweiterung `pg_net`, die
Webhook-Schemas, Trigger einschließlich Ereignistriggern, mögliche Verweise
in Routinen sowie Katalogabhängigkeiten von Schemas, Routinen und Relationen.
Die Textsuche kann Kommentare erfassen und dynamisch zusammengesetzte Namen
übersehen. Auch dienstinterne Abhängigkeiten können Treffer erzeugen.
Bei einem Treffer die zugehörigen Objekte und Aufrufer separat abgleichen.
Externe Aufrufer, effektive Rechte und tatsächliche Zustellungen brauchen
eigene Nachweise. Der Bericht erteilt keine Freigabe zur Entfernung.

Der lokale Integrationstest läuft als unprivilegierter Benutzer mit
`cargo test --locked --test optional_services -- --ignored` und PostgreSQL 17
im Suchpfad. Er startet einen temporären Cluster ohne TCP, prüft den Abbruch
bei fehlender Datenbank, die Originalskripte für `_supabase`, Realtime,
Logflare und Supavisor sowie die Schema- und Funktionsdefinition aus
`webhooks.sql`. Die Erweiterung und den Versand prüft dieser Test nicht.
Ein Bericht für KVM 1 steht aus.


## Abgleich älterer Kurszuweisungen

- [ ] Bestätigte Zuweisungen ohne eigene Terminzeilen getrennt je Auftrag und Währung prüfen. Die Finanzansicht berücksichtigt bei veröffentlichten und besetzten Aufträgen den hinterlegten Kursplan, sofern es keinerlei Zuweisungstermine, Freigaben, Ersetzungen oder Notfalltage gibt. Dieser Lesepfad überträgt keine Daten. Vor seiner Entfernung den verbindlichen Terminbestand abgleichen und fehlende historische Zeilen nur bei eindeutiger Zuordnung übernehmen. Für jede Abweichung den Betrag vor und nach der Umstellung prüfen.
- [ ] Interne Aufträge mit hinterlegtem Preis und explizitem Nullhonorar von fehlenden Preisen unterscheiden. Bei mehreren Dozierenden den internen Preis über alle Zeiträume genau einmal zuordnen. In der Prognose unbesetzte Stellen und eingereichte Anfragen getrennt von bestätigten Beträgen prüfen.

## Abschlussbeleg

Für jeden Punkt einen datierten Beleg mit Commit, Umgebung, Prüfbefehl, Ergebnis, Abweichungen und zuständiger Freigabe hinterlegen. Ausschließlich bereinigte Summen, Prüfsummen und Fehlerklassen veröffentlichen. Fehlende Livebelege und fachlich ungeklärte Unterschiede halten die Aufgabe offen.

### Lokale Teilprüfung am 16.12.2026

- Finanzänderungen aus `8d83c4d`. Die Tests für die Rust-Bibliothek mit `--features calendar-api --lib -- --include-ignored` bestanden nach Korrektur des Testdatums im Datenbankformat. Die übrigen Targets aus dem lokalen Gesamtlauf und die separate Kalenderprüfung bestanden ebenfalls. Für die Standalone-PR-Paketierung liefen drei Rust-Tests und die Integration mit dem lokalen Launcher.
- Neun Frontend-Testsuiten für Analysen, Finanzen, Prognose und Umsatz mit 193 erfolgreichen Tests. TypeScript, ESLint der geänderten Finanzmodule und der lokale Vite-Build mit fiktiver CI-Konfiguration bestanden. Das Swagger-Modul überschreitet die Warnschwelle von 1.000 kB.
- Nach Integration von `c0b0cbe` in `79f4e15` wurden die elf DAO-Prüfungen erneut ausgeführt. Die Gesamtzahl der SQL-Dateien betrug damals 15. Die damaligen 747 Treffer im repositoryweiten Textscan schließen auch Beispiele und Dokumentation im Code ein.
- Die lokalen Prüfungen belegen weder einen Datenabgleich mit KVM 1 noch die dort aktive Version. Vor dem Einsatz des neuen Prognosepfads die zugehörigen Reader-Definitionen aktualisieren.
- Nach dem Rust-Ersatz der Routinenrechte verblieben 14 SQL-Dateien. Der damalige Textscan erfasste 743 Dateien. Die elf DAO-Prüfungen und 28 Tests des Migrationswerkzeugs bestanden. Der lokale Nachweis für Routinenrechte steht im [Datenbankprotokoll](closeout-database.md).
- Die Exporte für Objekte, Rechte und Abhängigkeiten laufen jetzt über Rust. Die beiden bisherigen SQL-Dateien wurden nach [lokalen Vergleichen](closeout-database.md) entfernt. Damit verblieben 12 SQL-Dateien und 741 Dateien mit Treffern im Textscan.
- Nach dem Vergleich der 17 Academy-Abschnitte verblieben 11 SQL-Dateien und 739 Dateien mit Texttreffern. Zu diesem Zeitpunkt schützte die Kurs-Testdatei beide historischen Installationsreihenfolgen.
- Die Supabase-Demodaten und die leere Initialisierungsdatei wurden mit dem ungenutzten Entwicklungsprofil und seinem Reset-Skript entfernt. Danach verblieben acht SQL-Dateien. Die sieben eingebundenen Upstream-Skripte bleiben bis zum geprüften Ersatz erhalten.
- [Aufgaben, Prüfungen und Support](data-access.md#typed-coursework-exams-and-support) verwenden 77 typisierte Leseansichten und 24 Gruppen von Schreibregeln. Der lokale Vergleich unter PostgreSQL 17 umfasst auch die Rechte von Unternehmen und die Vertraulichkeit von Abgaben.
- [Lernpfade, Arbeitsbereiche und Teilnahme](data-access.md#typed-pathways-workspace-and-participants) verwenden typisierte Builder für 92 weitere Ansichten und 15 Gruppen von Schreibregeln. Die Quizbewertung prüft die tatsächliche Abfrage des Rust-DAO. Die zugehörigen Reader-Definitionen müssen beim Update gemeinsam mit dem Backend installiert werden.
- [Academy, Profile und Uploads](data-access.md#typed-academy-reader) verwenden typisierte Builder für 47 weitere Ansichten und 21 Gruppen von Schreibregeln. Lokale PostgreSQL-17-Vergleiche decken auch die geschützte Kalenderabfrage, delegierte Rollen und den erneuten Dateizugriff ab.
- [Lernpakete, LTI und xAPI](data-access.md#typed-learning-packages-and-lti) verwenden 27 typisierte Ansichten und 66 Befehlsziele. Der xAPI-Export prüft die tatsächliche Abfrage des Rust-DAO. Lokal wurden acht Ereignisarten, gesperrte Zugriffe und die Zeilengrenze geprüft. Für die Umstellung müssen die Reader-Ansichten auf PostgreSQL 17 aktualisiert werden.
- [Integration, Kursverwaltung und Aufträge](data-access.md#typed-portal-and-order-access) verwenden weitere 45 typisierte Ansichten und 72 Befehlsziele. Der Paketbau übergibt das Prüfen und Bereitstellen der Cargo-Quellen an Rust.
- [Lastmessung für isolierte Testsysteme](../../../deploy/hostinger/monitoring/README.md) mit 15 oder 25 Sitzungen läuft über Rust. Der lokale HTTP-Test verwendet synthetische Antworten. Der bestehende Systemtest benötigt weiterhin die lokale Supabase-Umgebung mit Edge.
- [Selfhost-Prüfung](../../../deploy/hostinger/selfhost/README.md#verification-and-limits) in Rust ersetzt zwei Node-Skripte. Der lokale Test rendert das Kompatibilitätsprofil, den Übergang mit deaktiviertem Edge-Dienst und das eigenständige Schema-5-Profil. Alle 66 Routen wurden mit Envoy 1.40.2 über Loopback geprüft. Der Containerstart und KVM 1 bleiben separat nachzuweisen.
- [Dienstkonten und Zeitpläne](data-access.md#shared-worker-installation-guards) nutzen gemeinsame typisierte Rollenprüfungen. Für Wartung, Kursstart, Auth-Ereignisse und Push stimmen 455 lokale Lesevergleiche überein. Die aktive Konfiguration auf KVM 1 bleibt offen.
- [Geplante Veröffentlichungen](data-access.md#typed-publication-scheduler) verwenden 36 typisierte Ansichten. Die lokale Prüfung umfasst 560 Lesevergleiche sowie neun erlaubte und neun abgelehnte Schreibzugriffe. Der aktive Zeitplan auf KVM 1 ist separat zu prüfen.
- [Benachrichtigungen und Veröffentlichungen](data-access.md#typed-notification-and-publication-checks) nutzen typisierte Filter für 17 Quellen. Lokal stimmten 180 Leseergebnisse und alle geprüften Rechte überein. Beide Versionen bestanden je sechs Schreibprüfungen. Die Trigger sind weiterhin vorhanden.
- [Firmenimporte und Kursbenachrichtigungen](data-access.md#typed-import-receipts-and-course-offer-mail) verwenden zwei typisierte Ansichten und 16 Schreibziele. Auf PostgreSQL 17 stimmten 672 Ergebnisse überein. Je Version bestanden 27 Schreibprüfungen bis zur lokalen Versandwarteschlange.
- [Kontoverwaltung und Einladungen](data-access.md#typed-account-management-and-invitation-reservations) nutzen für zwölf Ansichten und 20 Schreibziele SeaQuery. Auf PostgreSQL 17 stimmten lokal 4.680 Ergebnisse überein. Beide Versionen bestanden je 25 Schreibprüfungen.
- [Branding, Anfragen und Qualifikationsnachweise](data-access.md#typed-branding-enquiry-and-qualification-access) verwenden 19 typisierte Ansichten und 20 Schreibziele. Sechs Journalansichten nutzen ebenfalls SeaQuery. PostgreSQL 17 lieferte lokal 4.620 übereinstimmende Ergebnisse und identische 452 Aktionsnamen. Je Version bestanden 14 Schreibprüfungen.
- [Einschreibungen, Einladungen und Upload-Reservierungen](data-access.md#typed-enrolments-invitations-and-upload-reservations) nutzen für weitere 33 Ansichten und 33 Schreibziele SeaQuery. PostgreSQL 17 lieferte lokal 7.320 übereinstimmende Ergebnisse. Beide Versionen bestanden je 23 Schreibprüfungen.
- [Kurseditor, Klassen und Kursserien](data-access.md#typed-course-editor-classes-and-series) nutzen SeaQuery für 26 Ansichten und 37 Schreibziele. Auf PostgreSQL 17 stimmten lokal 7.290 Ergebnisse und die vergebenen Rechte überein. Je Version bestanden 26 Schreibprüfungen, darunter Zugriffe auf fremde Klassen und Änderungen an bereits vergebenen Kursen.
- [Kurskatalog, interne Kommentare und Aufgaben](data-access.md#typed-course-library-teaching-comments-and-task-workflows) verwenden für weitere 33 Ansichten und 36 Befehlsziele SeaQuery. PostgreSQL 17 lieferte lokal 14.640 übereinstimmende Ergebnisse. Je Version bestanden 22 Schreibprüfungen, sieben Prüfungen zur Sichtbarkeit von Vorlagenkommentaren und 25 Prüfungen zu Abhängigkeiten beim Unternehmenswechsel.
- [Wiki, Wissensdatenbank und Forum](data-access.md#typed-wiki-knowledge-and-forum-access) nutzen SeaQuery für 24 Ansichten und 33 Befehlsziele. Auf PostgreSQL 17 stimmten lokal 10.560 Ergebnisse überein. Je Version bestanden 21 Schreibprüfungen für Veröffentlichungen, Anhänge, Antworten, Empfänger, Kategorien, Modulzuordnungen und Protokolle.
- [Unterrichtsnachweise und Zeiterfassung](data-access.md#typed-delivery-evidence-and-staff-operations) verwenden zusammen mit Favoriten, Mailtests und Tokenzugriffen SeaQuery für 14 Ansichten und 32 Befehlsziele. Auf PostgreSQL 17 stimmten lokal 7.605 Ergebnisse überein. Je Version bestanden 17 Schreibprüfungen und vier Prüfungen der registrierten Rechnungsabfrage mit gebundenen Parametern.
- [Verträge und Suche](data-access.md#typed-agreement-access-and-unified-search) verwenden SeaQuery für 19 Ansichten und fünf Befehlsziele. Auf PostgreSQL 17 stimmten lokal 1.026 Ergebnisse überein. Je Version bestanden 16 Schreibprüfungen für Vertragsprüfung, Registrierung, Benachrichtigungen und Protokolle.
- [Profile, Qualifikationen und persönliche Einstellungen](data-access.md#typed-profiles-qualifications-and-preferences) nutzen SeaQuery für 24 Ansichten und 18 Befehlsziele. Auf PostgreSQL 17 stimmten lokal 8.112 Ergebnisse überein. Je Version bestanden 16 Schreibprüfungen für Zertifikate, Konten und Kalender.
- [Änderungsanträge und Unternehmensverwaltung](data-access.md#typed-change-requests-and-organisation-access) verwenden für 33 Ansichten und 26 Befehlsziele SeaQuery. Auf PostgreSQL 17 stimmten 6.864 lokale Ergebnisse auf elf Routen überein. Je Version bestanden 15 Schreibprüfungen für Unternehmensanträge, Auftragszuweisungen, LMS-Einstellungen und Unternehmensanlage.
- [Auftragskorrekturen und Vertretungen](data-access.md#typed-direct-corrections-and-replacements) nutzen für 13 Ansichten und 43 Befehlsziele SeaQuery. PostgreSQL 17 lieferte lokal auf acht Routen 4.704 übereinstimmende Ergebnisse. Elf Schreibprüfungen je Version deckten auch fremde Aufträge, abweichende Lehrkräfte und unzulässige Vertretungsangebote ab.
- [Zustelloptionen und Mailverwaltung](data-access.md#typed-delivery-settings-and-mail-writer) nutzen für sechs Ansichten, 18 Befehlsziele und die Rechteprüfung typisierte Abfragen. Der Mail-Installer nutzt eine Transaktion. Lokal stimmten 816 Ergebnisse überein. Die Tests mit einer Vault-Nachbildung ersetzen keine Prüfung der installierten Erweiterung auf KVM 1.
- [Kurs- und Auftragshinweise](data-access.md#typed-course-and-assignment-notices) nutzen für 26 weitere Ansichten typisierte Abfragen. PostgreSQL 17 lieferte in 874 Vergleichen mit und ohne optionale Website-Tabellen dieselben Ergebnisse. Die Prüfung der Tabellen erfolgt vor der Installation der Ansichten in einer gemeinsamen Abfrage.
- [Posteingang und Vertretungsangebote](data-access.md#typed-inbox-and-replacement-links) verwenden typisierte Abfragen für 20 Ansichten und zwei Schreibziele. Auf PostgreSQL 17 stimmten 1.134 Ergebnisse überein. Nur das Schreibkonto konnte den Lesestatus eigener Nachrichten ändern. Der direkte Zugriff auf die interne Kontaktansicht blieb gesperrt.
- [Rechnungshinweise und Maildiagnose](data-access.md#typed-receipt-recipients-and-mail-diagnostics) verwenden typisierte Abfragen für zwölf Ansichten, drei Befehlsziele und fünf Katalogprüfungen. Lokal stimmten 285 Ergebnisse und je zwölf Schreibversuche überein. Die isolierte Triggerinstallation bleibt bis zum Nachweis der externen Aufrufer erhalten. Es wurden keine Nachrichten versendet.
- [Serienrechnungen und Einreichung](data-access.md#typed-invoice-series-and-submissions) verwenden typisierte Abfragen für 15 Ansichten und 17 Befehlsziele. Auf PostgreSQL 17 stimmten 1.944 Ergebnisse überein. Beide Versionen erlaubten je acht Schreibversuche und blockierten acht unzulässige. Die lokale Prüfung ersetzt keinen Abgleich mit KVM 1.
- [Rechnungsprüfungen und Zahlungen](data-access.md#typed-invoice-reviews-and-payments) verwenden typisierte Abfragen für fünf Ansichten und 14 Zugriffsziele. Auf PostgreSQL 17 stimmten 630 Ergebnisse mit der Vorgängerversion überein. Je Version wurden elf Schreibversuche und die Sperre bei aufgehobener Zahlungsauswahl geprüft. Die Testdaten waren lokal und synthetisch.
- [Finanzzugriff](data-access.md#typed-finance-access) verwendet für alle 33 Ansichten in `reader/access.rs` typisierte Abfragen. Weitere 23 Ansichten für Unternehmen, Rechnungen, Zahlungen, Honorare, Provisionen und Personal sind umgestellt. Der lokale Vergleich auf PostgreSQL 17 umfasste 18 Szenarien je Ansicht mit und ohne Abfragebeschränkung. Die produktiven Finanzdaten auf KVM 1 sind separat abzugleichen.
- [Finanzprognose und Kontoeinstellungen](data-access.md#typed-forecast-and-account-inputs) nutzen typisierte Abfragen für 15 Ansichten und 11 Schreibziele. Auf PostgreSQL 17 stimmten 180 Ansichtsergebnisse und 25 Prüfungen der Sichtbarkeit über Schreibzugänge mit der vorherigen Version überein. 192 Reader-Tests und 12 DAO-Prüfungen bestanden. Produktionsbeträge bleiben gesondert zu prüfen.
- [Anmeldung und API-Zugriff](data-access.md#typed-login-and-api-access) verwenden typisierte Abfragen für MFA, Identität, Installationszugriff, Konten, Token-Metadaten und vier Schreibzugriffe. Lokal bestanden 187 Reader-Tests und 12 DAO-Prüfungen. PostgreSQL 17 lieferte in 53 Vergleichsfällen dieselben Ergebnisse wie zuvor. Zusätzliche Schreibproben bestätigten die Bindung an Zielkonto und Route sowie den Leseschutz des Token-Hashes. Der Abgleich auf KVM 1 steht aus.
- [Typisierte Raumabfragen](data-access.md#typed-room-sources) ersetzen die Textersetzung in der Löschvorschau. Die 13 Abfragen nutzen je nach Zugriff lokale Abfragen oder private Ansichten. PostgreSQL 17 bestand lokal 42 Fälle je Version einschließlich separater Schreibrolle und mehrerer Unternehmenszugehörigkeiten. KVM 1 bleibt offen.
- [Raumprüfung und Kontaktübergabe](data-access.md#isolated-room-review-and-contact-handover) verwenden typisierte Abfragen für die Sichtbarkeit, Inhaltsschlüssel, Vertragsdownloads und Kontaktübergabe. Sechs wiederverwendete Raumabfragen verwiesen trotz lokaler Definitionen auf separate Leseransichten. Fehler auf PostgreSQL 17 reproduziert und behoben. 19 Raum- und Inhaltsfälle, 20 Übergabe- und Zugriffsfälle und 131 Sperr- und Rechteeinträge lokal geprüft. KVM 1 bleibt offen.
- [Gemeinsame Löschvorschau und Ausführung](data-access.md#shared-deletion-preview-and-execution-queries) verwenden typisierte Abfragen für die Rollenprüfung, Dokumente, Konten, Spaltenfreigaben und Planbelege. Der Ausführungsinstaller liest keine SQL-Fragmente mehr aus Vorschau-Skripten. Lokaler PostgreSQL-17-Vergleich auf 232 Testtabellen mit 775 übereinstimmenden Rechte- und Ansichtseinträgen. Weitere Projektionen, dynamische DDL, Datenbank-Prüfsummen und KVM 1 bleiben offen.
- [Kontoreferenzen und Ausführungsrechte](data-access.md#account-references-and-execution-access) sind für direkte Auth-Verweise, Inventar, Kontoziele und die zusätzlichen Zugriffsprüfungen typisiert. PostgreSQL 17 bestand lokal 64 Prüfungen je Version. Vorschauvorlagen, dynamische DDL, Prüfsummen in der Datenbank und KVM 1 bleiben offen.
- [Dynamische Löschziele und Abschluss](data-access.md#dynamic-removal-targets-and-completion) verwenden typisierte Katalogabfragen, Freigaben und Abschlussprüfungen. Lokaler PostgreSQL-17-Vergleich mit zehn Fällen je Version und wiederholter Installation dreier Testtrigger bestanden. DDL-Schablonen für dynamische Bezeichner und der Produktionsabgleich bleiben offen.
- [Löschrechte und Storage-Freigaben](data-access.md#removal-access-and-storage-permits) verwenden typisierte Abfragen für die Rollenprüfung, Konten, Zuweisungen und Storage. Lokaler Vergleich mit PostgreSQL 17 einschließlich tatsächlicher Löschversuche unter Zeilenrichtlinien bestanden. Dynamische Zielansichten, bestehende Triggerlogik und der Abgleich auf KVM 1 bleiben offen.
- [Privilegierte Rollen, Passwörter und Journalzugriffe](data-access.md#privileged-roles-password-setup-and-transition-journals)
  nutzen typisierte Abfragen. Reader und Wartungsprogramm bauen lokal. Nach Zusammenführung
  der Tests für vier Journalquellen bestanden 157 Reader-, 48 Wartungs- und 12 DAO-Tests.
  PostgreSQL 17 bestätigte vier Auth-Konfigurationen, 56 Rollen- und Passwortfälle, 18 Schreibfälle
  und die Aktualisierung von acht Triggern. Der Produktivabgleich bleibt offen.
- [Kontodienst und Academy](data-access.md#identity-scope-and-academy-seats) nutzen 27 typisiert
  erzeugte Ansichten und eine gemeinsame Abfrage für belegte Plätze. 155 Reader- und 12 DAO-Tests
  bestanden. 106 lokale PostgreSQL-Vergleiche deckten Berechtigungen, Rollenvergabe, Profilmodi,
  Sitzplatzdaten und die Übergabe der Profilanlage ab. Die Übergabe wurde nur mit Testdaten geprüft
  und jeweils zurückgerollt. KVM 1 wurde dabei nicht geändert.
- [Aktivitätsprotokoll und Profilanlage](data-access.md#activity-events-and-profile-provisioning)
  nutzen typisierte Prüfungen für 65 Aktivitätstrigger und vier Profilansichten. Lokal bestanden
  152 Reader- und 12 DAO-Tests. Unter PostgreSQL 17 stimmten zwölf Schreibfälle im Protokoll und
  24 Fälle der Profilanlage überein. Die produktiven Trigger bleiben bis zum Abgleich erhalten.
- Rust erzeugt [36 LTI-Ansichten und die Kalenderzugriffsregeln](data-access.md#lti-worker-and-calendar-access)
  mit SeaQuery. Lokal bestanden 151 Reader- und 12 DAO-Tests. Unter PostgreSQL 17 stimmten
  beide Sitzungsvarianten, 50 LTI-Fälle und 32 Kalenderfälle mit dem bisherigen Stand überein.
  Die gemeinsame Prüfung für sechs Kalender- und 17 Lerntrigger lief mit synthetischen Routinen.
  Ein echter Start über ein externes Lernsystem und der Produktionsabgleich bleiben offen.
- Die [Firmenintegration und Webhooks](data-access.md#company-integration-and-webhook-delivery)
  nutzen 27 typisiert erzeugte Ansichten einschließlich der signaturgeschützten Journalquelle.
  Lokal bestanden 150 Reader- und 12 DAO-Tests. Unter PostgreSQL 17 stimmten 21 Integrationsfälle,
  fünf Webhook-Fälle und 17 Rollenprüfungen überein. Auslieferung und Queue-Zuständigkeit auf
  KVM 1 bleiben offen.
- Alle 26 Ansichten für Mail- und Push-Versand, Empfänger und Erinnerungen nutzen typisierte Rust-Abfragen. Lokal auf PostgreSQL 17 bestanden 66 Ergebnisvergleiche und 14 Schreibprüfungen. Zwei Verbindungen prüften Sperren und Freigabe einer Nachricht. Nur die passende Kennung konnte den Versand abschließen. 147 Reader- und zwölf DAO-Tests bestanden. Es wurden keine Nachrichten verschickt. Dienstzuständigkeit und Versand auf KVM 1 bleiben offen.
- Rechnungs- und Beleguploads verwenden vier typisierte Benutzerzugriffe und sieben Dienstansichten. Sechs Dienste teilen die Rollenprüfung, der Maildienst prüft zusätzlich Vault-Rechte. Lokal auf PostgreSQL 17 bestanden 42 Ergebnisvergleiche, 18 Schreibprüfungen und 34 Rollenprüfungen sowie 144 Reader- und zwölf DAO-Tests. Die installierten Rollen auf KVM 1 sind noch zu prüfen.
- Der allgemeine Dateidienst erstellt neun Lese- und 16 Schreibansichten sowie Installations-, Anhangs- und Versionsprüfungen mit SeaQuery. Die Anmeldung und Rollenprüfung teilt er mit dem LMS-Dateidienst. Lokal stimmten unter PostgreSQL 17 Rechte und Spalten mit und ohne Tabelle für Website-Anfragen überein. 65 Ergebnisvergleiche, zehn Schreibprüfungen, 142 Reader-Tests und zwölf DAO-Tests bestanden. Der Abgleich mit den Betriebsrollen und Dateien auf KVM 1 steht aus.
- Die Lernübersicht nutzt 14 typisierte Abfragen. Der Dateidienst erzeugt 23 Zugriffs- und Schreibansichten über einen Rust-DAO. Auf PostgreSQL 17 bestanden lokal 43 Prüfungen zur Lernübersicht und 45 zum Dateidienst. Nach Rechteentzug blieb die Freigabe einer vorhandenen Upload-Sperre möglich, die Änderung des Dokumentstatus gesperrt. 139 Reader- und 12 DAO-Tests bestanden. Die vorgelagerten Berechtigungsabfragen sind im folgenden Schritt erfasst.
- Der LMS-Dateidienst erstellt sechs weitere Abfragen für Uploads, Berechtigungen und Abgabefristen mit SeaQuery. PostgreSQL 17 lieferte lokal für sieben Quellansichten identische Metadaten und Rechte. 57 Vergleiche, 141 Reader-Tests und 12 DAO-Tests bestanden. Die Datenbank prüft beim Zugriff weiterhin unter anderem Zeitgrenzen und Sperren. Die installierten Rollen und der Betrieb auf KVM 1 sind noch zu prüfen.
- Vier weitere Ansichten und sieben Befehlsdefinitionen für Uploadstatus, Abschlussdokumente, Erinnerungen, Wiki und Quiz nutzen typisierte Rust-Abfragen. Lokal auf PostgreSQL 17 stimmten Metadaten und Rechte von zwölf Ansichten mit und ohne Schreibrolle sowie 35 Ergebnisvergleiche überein. Schreibtests liefen in zurückgerollten Transaktionen. 137 Reader- und 12 DAO-Tests bestanden. Bestehende Trigger bleiben bis zum Betriebsnachweis erhalten.
- Rust erzeugt vier Ansichten und den Schreibzugriff für Lernbenachrichtigungen mit SeaQuery. Lokal unter PostgreSQL 17 stimmten 22 Empfängerfälle sowie Spalten und Rechte mit und ohne Schreibrolle überein. Für 19 LMS-Trigger prüft eine gemeinsame Katalogabfrage die vorhandene Definition. Tests mit synthetischen Routinen deckten auch veränderte Rechte und unbekannte Trigger ab. 135 Reader- und 12 DAO-Prüfungen bestanden. Der Abgleich der installierten Routinen auf KVM 1 steht aus.
- Für Lernunterlagen und Einschreibungen erzeugt Rust 18 weitere Ansichten und 25 Befehlsdefinitionen über SeaQuery. Die Prüfungen der beiden Einschreibetrigger verwenden typisierte Katalogabfragen. Lokal bestanden 90 Einschreibefälle und 68 Dateivergleiche sowie zusätzliche Prüfungen für Website-Anhänge, leere Kurse und veränderte Trigger. Die Trigger selbst und ihre Kompatibilitätsbedingungen bleiben bis zum Abgleich der produktiven Aufrufer erhalten. Siehe [Lernunterlagen und Einschreibungen](data-access.md#learning-files-and-enrolment-revisions).
- Für Kursmaterialien, H5P und SCORM verwenden zwölf weitere Ansichten und 23 Befehlsdefinitionen typisierte Builder. Die Nachweisliste lädt unterschriebene Inhalte nur für die aktuelle Seite. Bei einem Wechsel der Lehrkraft bleibt die nächste Revisionsnummer verfügbar, ohne die früheren Nachweise offenzulegen. Siehe [Kursmaterialien und Nachweise](data-access.md#course-materials-and-lesson-history).
- Für Durchführung, Anwesenheit und Unterrichtsnachweise sind 23 weitere Leseansichten und 27 Befehlsdefinitionen auf SeaQuery umgestellt. Lokal stimmten 52 Ansichten in beiden Schreibkonfigurationen sowie 82 Zugriffsfälle und neun Signaturversuche mit dem bisherigen Stand überein. Die Datenbank prüft weiterhin unter anderem Lizenzfristen und den Signaturzeitpunkt. Siehe [Durchführung und Anwesenheit](data-access.md#delivery-attendance-and-lesson-signatures).
- Für Kursfeedback und Bewertungen verwenden 26 Ansichten und 11 Befehlsdefinitionen typisierte Builder. Die Anwesenheitsstatistik zählt fortlaufend in Rust und hält höchstens 50 angezeigte Personen und einen weiteren Treffer für die Seitennavigation bereit. Solange der Kurs läuft, liest die Statistik keine Bewertungen. Siehe [Feedback und Anwesenheit](data-access.md#evaluations-feedback-and-attendance).
- Für Rechnungsregister, Zahlungen und Lernfortschritt erzeugt Rust 42 Leseansichten und 25 Befehlsdefinitionen mit SeaQuery. Auf PostgreSQL 17 stimmten 70 Ansichten einschließlich der erzeugten Hilfsansichten in beiden Schreibkonfigurationen mit dem bisherigen Stand überein. 113 lokale Vergleichsfälle prüften unter anderem die Sichtbarkeit von Rechnungsdaten, den eigenen Lernfortschritt und den Kursabschluss. Zugriffsprüfungen und das Auflösen von JSON-Listen laufen weiterhin in PostgreSQL. Siehe [Rechnungen und Lernfortschritt](data-access.md#accounting-settlements-and-learning-progress).
- Kalender und Trainingsblöcke verwenden 26 typisierte Leseansichten und 30 Befehlsdefinitionen. Lokal wurden 58 Ansichten, 55 Rollen- und Routenkombinationen sowie zwölf Angebotszustände verglichen. Rust entscheidet über die moderierte Zuweisung und prüft Einladungsfristen. Der lokale Vergleich mit der bisherigen Entscheidung deckt zwölf Zustände ab. Die Datenbank beschränkt weiterhin die sichtbaren Aufträge. Vor der API den Reader mit `block_offer_facts` installieren. Die bisherige Ansicht bleibt für ältere Clients. Siehe [Kalender und Trainingsblöcke](data-access.md#calendar-and-training-blocks).
- Unterricht, Lernverwaltung und Betriebsplanung im JSON-Editor verwenden 16 typisierte Leseansichten und zwölf Sperr- oder Schreibdefinitionen. Lokal wurden 40 Szenarien und gesonderte Zugriffe mit Rollenwechsel geprüft. Siehe [Kurswerkzeuge](data-access.md#course-tools-learning-and-operational-plans).
- Der JSON-Planungskatalog, die Planungseinstellungen und die Preisberechtigungen nutzen acht typisierte Leseansichten und 34 Befehlsdefinitionen. Der lokale Abgleich umfasst 47 generierte Ansichten, 40 Szenarien und separate Schreibprüfungen für Entwürfe und Importbelege. Siehe [JSON-Kursplanung](data-access.md#json-course-planning).
- Forderungen, Rechnungseingang, Zahlungen und Gutschriften verwenden zehn typisierte Leseansichten und 22 Befehlsdefinitionen. Auf PostgreSQL 17 wurden 75 Kombinationen aus Rollen und Routen sowie separate Schreib- und Dokumentprüfungen lokal verglichen. Siehe [Forderungen](data-access.md#customer-receivables).
- Finanzanalyse, Abgleich und Spesen nutzen für 34 Leseansichten, neun Schreibansichten und das zugehörige Journal typisierte SeaQuery-Ausdrücke. Der lokale Vergleich auf PostgreSQL 17 umfasst 20 Lesekontexte und separate Schreibversuche mit Rollenwechsel. Einzelheiten stehen im [Datenzugriff](data-access.md#analytics-reconciliation-and-expenses).
- Der Rust-Ersatz für die private Dokumentregistrierung bestand 22 Prüfgruppen auf PostgreSQL 17. Die SQL-Testdatei ist entfernt. Alle 290 früheren SQL-Texte im Aktivitätsregister sind durch Prüfsummen ersetzt. Der Installer vergleicht den früheren Schreibbefehl für Rechnungspositionen per SHA-256. Der aktuelle Schreibbefehl wird weiterhin bytegenau verglichen. Die aktive Triggerlogik bleibt separat abzulösen. Der repositoryweite Textscan markiert nach dem Entfernen früherer Abfragetexte 661 Dateien zur Prüfung. Darunter sind auch Kommentare und Tests. Die 33 früheren Signaturen für 28 Ansichten sind als Prüfsummen erfasst. Auf PostgreSQL 17.12 bestanden 7.784 Vergleiche der erzeugten Zugriffsbedingungen und 705 weitere Prüfungen für Aufträge, Terminbuchungen und Academy. Die sechs neuen [DAO-Integrationstests](data-access.md#isolated-dao-contracts) bestanden mit isolierten Tabellen auf PostgreSQL 17.12. Geprüft wurden sechs Schreibziele für Termine, Lernmaterialien, Lernpfade, Bewertung, Honorarabrechnung und Benachrichtigungsdetails. Die produktiven Rollen, Views und Trigger sind separat zu prüfen.


### Konten, Erinnerungen und Zustellung

16 frühere Schreibbefehle für Konten, Einladungen, Mail, Erinnerungen und Push-Schlüssel sind im Installer als SHA-256-Prüfsummen hinterlegt. Die aktuellen Signaturen stammen aus den Rust-DAOs. Ein ungenutzter Befehl für den Passwortmodus entfällt. Der Installer braucht weiterhin den genauen Wortlaut der Aktivitätsabfragen für den Abgleich alter und aktueller Trigger. Diese Abfragen sind aus der Anwendungsbibliothek entfernt. Lokal bestanden 28 Reader-Tests, zwölf DAO-Prüfungen und 288 Vergleiche der Prüfsummenbedingungen auf PostgreSQL 17 mit Originaltexten, veränderten Befehlen und fremden Kanälen. Die Ausgaben für Reader, Maildienst, drei Varianten des Kontodienstes und Triggerinventar waren bytegleich mit `c01753d`. Die Prüfung der installierten Trigger auf KVM 1 steht aus.

### Kalender und Dienstprotokolle

Die Kalender-DAO verwendet sieben typisierte Operationen und erzeugt ihre Signaturen bei Bedarf einmal pro Prozess. Die Datei `calendar_effects_sql.rs` entfällt. Der Installer enthält weiterhin den ursprünglichen Wortlaut für die sechs Kalender-Trigger und die Profilsperre. Vier ältere Schreibbefehle der Datei-, Lern-, Abrechnungs- und LTI-Dienste sind durch SHA-256-Prüfsummen ersetzt.

Im lokalen Profil `finance-db` bestanden 514 reguläre und 25 separat auf PostgreSQL 17 ausgeführte Bibliothekstests, 30 Reader-Tests und 37 Wartungstests. Elf Installer-Ausgaben stimmten bytegenau mit `f72e0e8` überein. 30 Vergleiche prüften die sechs Kalender-Trigger mit früheren und aktuellen Definitionen sowie einem abweichenden Login. Die Triggerinventur erkannte alle sechs absichtlich abweichenden Testfunktionen. Der Nachweis bezieht sich auf isolierte Testdaten.

### Verwaltungsprotokoll und Veröffentlichung

Die Bibliotheksmodule `admin_activity.rs` und `admin_worker_activity.rs` sind entfernt. Zehn historische Schreibbefehle liegen nur noch als SHA-256-Prüfsummen im Installer vor. Die vier Journalquellen für Konten, Unternehmensintegration, Löschungen und Veröffentlichung sind fest an den jeweiligen Dienst gebunden. Die Triggerdefinition für geplante Veröffentlichungen benötigt weiterhin den ursprünglichen Befehlstext. Die aktuelle Änderung führt der Rust-DAO aus.

16 lokal erzeugte Installer-Ausgaben waren bytegleich mit `6600892`, einschließlich beider Löschdienste sowie Einrichtung und Aktualisierung der Veröffentlichungsansichten. Auf PostgreSQL 17 bestanden 160 Vergleiche der Prüfsummenbedingungen mit historischen, geänderten und dienstfremden Befehlen.

### Transaktionen und geplante Veröffentlichungen

- Acht feste Tabellensperren und die sofortige Integritätsprüfung verwenden einen gemeinsamen typisierten Rust-DAO. Die PostgreSQL-Befehle bleiben technische Ausnahmen. Die Academy liest die Migrationshistorie über den typisierten Status-DAO. Der Scan zählt noch drei Aufrufstellen ohne gebundene Argumente für Sperren, Integritätsprüfung und Snapshot-Import.
- Zwei Verbindungen auf lokalem PostgreSQL 17 bestätigten das Überspringen gesperrter Aufträge und Pläne, eine Terminverschiebung und geänderte Prüferdaten sowie Öffnen und Schließen. Der Versuch verwendete vereinfachte Testansichten. Ein echter Serialisierungskonflikt bleibt wiederholbar. Eine veraltete Auftragsversion blockiert die Veröffentlichung.
- Im lokalen Test mit voreingestelltem REPEATABLE READ sah die Academy-Schreibtransaktion den zwischenzeitlich gespeicherten Nutzer. Die Löschprüfung bestätigte die Zuordnung von Tabellenname und Objekt-ID nach der Sperre. Ein kollidierender Schreibzugriff löste bei der Wartung wie vorgesehen SQLSTATE 55P03 aus. Der Abgleich mit den installierten Ansichten und Rollen auf KVM 1 ist offen.

### Academy-Status und Zustandsprüfung

Der produktive Operator liest Status und Kontingente über Rust-DAOs. Der Zugriff auf eine Compose-Installation setzt einen zum ausgewählten Container gehörenden Unix-Socket voraus. Die frühere Übergabe von Abfragen an psql und die historischen Antwortformate liegen ausschließlich im Testwerkzeug `academy_inventory_fixture`. Die Befehle `--inventory-plan` und `--read-inventory` werden vom produktiven Operator abgelehnt. Beim strikten Abgleich des Migrationsjournals muss je Version genau ein Element an Position eins vorliegen.

Eine temporäre PostgreSQL-17-Datenbank mit vereinfachten Tabellen und signierten Testdaten bestätigte `status`, `exact_status` und `inventory`. Zwei Dokumentversionen mit 60 und 30 Bytes erreichten das Kontingent von 90 Bytes. Eine abweichende Lizenz und eine fehlende Identität ergaben jeweils Exitcode 42, ein fehlendes Tabellenobjekt Exitcode 1. Die Tests für den Compose-Socket verwenden eine simulierte Docker-Antwort. Die installierten Profile und Produktionsdaten auf KVM 1 sind separat zu prüfen.

### Academy-Datenexport

Der [Linux-Operator](../../../deploy/academy/OFFBOARDING.md) führt die Übergabe mit `luminovia-academy --offboard` aus. Die Installation bleibt während des Exports gegen eine parallele Sicherung gesperrt. Docker liefert nur die zur Prüfung nötigen Felder. Der Operator prüft die Identität und den privaten Storage-Mount vor und nach dem Export. Erst nach erfolgreichem Abschluss aller Datenbankprozesse beginnt der Abruf der Dateien. Sie werden einzeln gegen Größe und SHA-256 geprüft. Das ZIP geht direkt an Age. Empfängerformat und Inhalt der Übergabe bleiben erhalten.

Die Python-Exportsteuerung und ihre Tests wurden durch Rust ersetzt. Auch das vorherige Protokoll zum separaten Packen entfällt. Das unabhängige Werkzeug für die vollständige Sicherung und Wiederherstellung verwendet weiterhin Python. Der Storage-Client benötigt die schreibgeschützte Einbindung aus der Anleitung.

Lokal bestanden 36 Rust-Tests des Academy-Operators, davon fünf mit echter Verschlüsselung und simulierten Datenquellen. Die Docker-CLI verarbeitete die Inventurvorlage über eine isolierte API-Simulation. Der statisch gelinkte Linux-Client übertrug im lokalen HTTP-Test 2.560.218 gzip-kodierte Bytes unverändert. Sieben Rust-Tests prüfen die Transportgrenzen. Die Prüfung mit den echten Containern des Zielhosts steht aus.
