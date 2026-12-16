# Betriebswerkzeuge und Freigabeprüfung

## Pfade im Release

Die Pfadprüfung in `backend/src/bin/common/release_paths.rs` wird von drei Rust-Einstiegspunkten genutzt.

| Einstieg | Geprüfte Eingabe |
| --- | --- |
| `luminovia-release-check` | Dateien im Manifest und zurückgestellte Installationspfade nach den Regeln von `deploy/hostinger/updates/updater.py` |
| `luminovia-maintenance --plan-activation-v2` | Aktuelle und vorherige Backenddateien ohne den getrennt veröffentlichten Ordner `site/` |
| `scripts/revamp/migration-history/src/runtime/owners.rs` | Neue native und gemischte Storage-Pakete nach den strengeren Erzeugungsregeln von `deploy/hostinger/updates/package.mjs`, zusätzlich zum bestehenden Komponentenverzeichnis |

Die gemeinsame Prüfung begrenzt Namen auf 250 UTF-16-Codeeinheiten und schließt Verzeichniswechsel, leere Pfadteile und private Checkout-Verzeichnisse aus. Für ältere Backend-Manifeste bleibt die Ausnahme für `.env.example` erhalten. Beim Paketbau sind alle mit `.env` beginnenden Pfadteile sowie ASCII-Leerzeichen und Steuerzeichen ausgeschlossen. Das Verfahren prüft Dateinamen. Die Überprüfung von Symlinks, Dateityp, Größe, Inhalt und Prüfsumme bleibt beim jeweiligen Leser.

## Lokaler Nachweis

Drei eigenständige Rust-Tests bestanden. Sie prüfen erlaubte Wurzeln, Altbestand, verbotene Pfadteile und die Längengrenze mit Zeichen, die eine oder zwei UTF-16-Codeeinheiten belegen. In einem separaten lokalen Vergleich entsprachen 1.317 Pfade sowohl den Entscheidungen von Python `allowed_path` im Bestandsmodus als auch denen von Node `safePath` im Paketmodus. Der Vergleich verwendete die beiden isolierten Funktionen ohne Installationszugriff. Er ist eine Stichprobe.

```sh
workdir=$(mktemp -d)
rustc +1.100.1 --edition 2024 --test backend/src/bin/common/release_paths.rs -o "$workdir/release-paths"
"$workdir/release-paths"
```

Dieser Nachweis umfasst keine Paketinstallation, Wiederherstellung, Dienstumschaltung oder Liveprüfung auf KVM 1.

## Paketquellen und Kompatibilität

Der Rust-Planer liefert mit `release-inputs` die Zuordnung von Quelldateien zu Paketpfaden für die Profile `mixed`, `storage-edge` und `native`. Nur das gemischte Profil erlaubt den früheren Reset. Die nativen Profile verlangen den Rust-Monitor mit dem bisherigen Startpfad und übernehmen vom früheren Envoy nur Einstiegsskript und Hauptkonfiguration. Node prüft die Quelldateien vor dem Einfügen und erstellt weiterhin das Archiv.

`release-bootstrap` prüft Pfade und Größen gegen das gemeinsame Rust-Verzeichnis der Datenbankstarts. Die Profile 1 bis 4 verwenden sieben Startskripte, Profil 5 verwendet vier. Ein leerer früherer Platzhalter wird ausgelassen. Unbekannte Dateien, doppelte Pfade und fehlende Pflichtdateien führen zum Abbruch. Für Profil 5 gleicht Rust außerdem die Entfernungslisten des tatsächlich verpackten Updaters mit den bekannten Edge-Pfaden und den vier Prüfsummen der auslaufenden Compose-Eingaben ab. Diese Prüfung entfernt selbst keine Datei.

Für neue Installationen und Teilnachweise prüft `package-history` das Archiv und die anschließenden Einzeldateien in Rust. Der Paketbau liest die historischen Dateien aus einem privaten temporären Verzeichnis und räumt es auch bei Fehlern auf. Für einzelne Migrationen verwendet er die geprüften Namen. Ein erneuter Verzeichnisdurchlauf entfällt. Beim lokalen Abgleich mit dem früheren Leser waren Namen, Reihenfolge und Bytes aller 784 Archiveinträge identisch.

Lokal bestanden 109 Rust-Tests des Migrationswerkzeugs einschließlich des isolierten PostgreSQL-Tests sowie 39 Pakettests. Die Installation und der Abgleich der laufenden Dienste auf KVM 1 bleiben separat nachzuweisen.

## Dienstdateien im Paketbau

Der Rust-Planer prüft mit `release-services` die vollständige Ausgabe von `git ls-tree -r -z` gegen die Dienstliste des gewählten Compose-Profils. Er akzeptiert jede erwartete Datei genau einmal als regulären, nicht ausführbaren Blob mit vollständiger Objekt-ID. Bei fehlenden, doppelten oder fremden Einträgen sowie abgeschnittenen Antworten verwirft er die Liste bereits vor dem Einlesen der Dateiinhalte. Die Anfrage ist einschließlich JSON-Escapes auf 64 KiB begrenzt. Node prüft die freigegebenen Pfade nochmals vor dem Zugriff und vergleicht die gelesenen Bytes mit den Git-Objekt-IDs.

Die beiden Rust-Tests im Modul `artifacts/services.rs` bestanden. Im lokalen Abgleich mit Git und der Node-Aufrufstelle stimmten alle 58 Dateien im eigenständigen und alle 60 Dateien im Übergangsprofil überein. Für beide Profile wurde zusätzlich eine unvollständige Liste abgelehnt. Drei ausgewählte Node-Pakettests für Überwachung, Dateipfade und Symlinks bestanden ebenfalls.

## Releaseprüfung für gemischte Pakete

Auch Pakete ohne mitgelieferte Rust-Dienste durchlaufen `release-runtime mixed`. Der Rust-Planer des Paketbaus prüft die Compose-Dateien aus dem vorbereiteten Paket, die Dienstliste, feste Image-Digests, die neun Datenbank-Mounts und die Freigabe des PostgreSQL-17-Images. Ein ungültiger Kandidatennachweis blockiert die Veröffentlichung auch bei vorhandener manueller Freigabe.

Für die isolierte Updateprobe liest `migration-history maintenance-inventory ROOT [ZIEL]` die geprüften Archivdaten und die nachfolgenden Dateien einmal ein. Aus denselben Bytes entstehen das Inventar mit SHA-256 und bei angegebenem Ziel ein neues privates Verzeichnis für die Probe. Vor der Ausführung prüft der Aufrufer die Dateinamen und Inhalte. Der Rust-DAO erzeugt mit SeaQuery die Leseabfrage für das Journal. Vor der Ausführung akzeptiert `verify-journal prefix` nur eine lückenlose Folge ab der ersten Quelle. Danach verlangt `verify-journal complete` das gesamte Inventar. Beide prüfen Version, Name und die vollständige Liste der Anweisungen. Für die isolierte Probe schreibt der Runner genau einen unveränderten Quelltext pro Version. Die abschließende Prüfung erkennt Änderungen während der API-Tests. Der Storage-only-Pfad bleibt von der Ausführung historischer Migrationen getrennt.

Die isolierte Updateprobe verwendet `maintenance-queries` für die Bereitschaft von Auth, Storage und der Realtime-Publikation, die Datenbankgröße, das Journal und den Vergleich der Rollen und Mitgliedschaften. `maintenance-replay` erzeugt pro Datei die Transaktion mit Sperre, Zeitlimits und Journaleintrag. Der Aufrufer prüft vorab die Quelldateien gegen das Inventar. Die fünf historischen Ausnahmen ohne eigene Transaktionsgrenzen sind an Dateinamen und SHA-256 gebunden.

SeaQuery erzeugt die Abfragen, die Tabelle und den Schreibbefehl. Für die isolierte psql-Sitzung ohne Parameterbindung wird der ursprüngliche Quelltext im Journaleintrag als UTF-8-Hexwert übertragen. Das Anlegen des festen Schemas bleibt als technische Ausnahme in `journal_dao.rs`, da SeaQuery 1.0 dafür keinen Builder bereitstellt. Die Transaktionsgrenzen und die auf positive, begrenzte Millisekunden geprüften `SET LOCAL`-Anweisungen liegen in `replay.rs`. Academy verwendet dieselben Rust-Funktionen für die Transaktionen und den Journalzugriff.

Der direkte Aufruf `migration-history academy-upgrade` prüft die aktive Lizenz mit `luminovia-academy`, das private Compose-Ziel mit `luminovia-maintenance` und den gestoppten Zugang über den lokalen Docker-Socket. Die Quellbytes stammen direkt aus dem lizenzierten Git-Commit. `academy-release-inventory COMMIT` prüft den Checkout und gibt das Inventar ohne Datenbankzugriff aus. Der ältere Einstieg `--migrate` startet dieselbe Rust-Prüfung. Der Kompatibilitätspfad benötigt Rust 1.100.1 und den lokalen Cargo-Cache für den Offline-Build mit Sperrdatei. `academy-upgrade` hält die Sitzungssperre vom ersten Zielabgleich bis zur abschließenden Kontrolle. Rust prüft die Supabase-Dienste, die Installationskennung, die Edition und bei internen Datenbanken zehn geschützte Tabellen. Nur eine unveränderte, lückenlose Folge von Journaleinträgen ist fortsetzbar. Nach der letzten Transaktion wird das gesamte Journal erneut geprüft und PostgREST zum Neuladen aufgefordert. Im Storage-only-Profil bleibt die historische Wiedergabe gesperrt.

Eine lokale PostgreSQL-17-Probe über einen Unix-Socket deckte Fehlversuche, Rollback, Datenübernahme und konkurrierende Wiederholungen mit synthetischen Migrationen ab. Die echte Compose-Umgebung, die vollständige Bestandsaktualisierung und KVM 1 sind damit noch offen.

Für neue PostgreSQL-Images prüft `migration-history verify-pg-proof` die Nachweise vor Übernahme und erneut vor Freigabe. Die Stufe `structure` prüft Format, Prüfsumme und Angaben zum Probelauf. Für die Freigabe verlangt `candidate` das vollständige Inventar des Kandidaten oder `installed` den festgelegten Stand mit allen 784 Quellen. Ein historischer Teilnachweis reicht dafür nicht aus. Die Prüfung des Inventars belegt allein keinen Datenabgleich auf KVM 1.

Der tägliche Workflow baut den Prüfer aus dem festgelegten Basis-Commit vor dem Download der Kandidaten und vor Ausgabe des GitHub-App-Tokens. Er übergibt den absoluten Programmpfad über `LUMINOVIA_PG_PROOF_VERIFIER`. Das Programm liest die Angaben über die Standardeingabe und erbt keine Umgebungsvariablen. Nur lokal ohne `GH_TOKEN` und `GITHUB_TOKEN` darf die Wartung den Prüfer bei Bedarf über Cargo bauen.

Für isolierte Probeläufe schreibt `migration-history stage-migrations ROOT ZIEL` die geprüften Quellen in ein neues Verzeichnis. `stage-workspace ROOT ZIEL` legt zusätzlich die Supabase-Konfiguration und Vorlagen ab und verlangt das geprüfte Archiv. Verschwindet das Archiv, bricht der Aufruf ab. Bestehende Ziele und Ziele im Supabase-Quellbaum sind ausgeschlossen. Unter Unix erhalten Verzeichnisse den Modus `0700` und Dateien `0600`. Konfiguration und einzelne Vorlagen sind auf jeweils 1 MiB begrenzt, alle Vorlagen zusammen auf 128 Dateien und 8 MiB.

Der lokale Launcher benötigt den Rust-Planer mit dem vorab gefüllten Cargo-Cache (`cargo +1.100.1 fetch --locked --manifest-path scripts/revamp/migration-history/Cargo.toml`). Er baut ihn offline aus dem Werkzeug-Checkout und entfernt den temporären Arbeitsbereich auch bei Abbruch des CLI-Aufrufs. Lose lokale Installationen ohne Archiv laufen weiterhin direkt im vorhandenen Verzeichnis. Storage-only bleibt vom Replay ausgeschlossen. Die Startprüfung und die API-Dokumentation verwenden getrennte Rust-Befehle. `startup-digest ROOT` prüft auf leere oder ausschließlich kommentierte Dateien und hasht die sortierten Dateinamen mit ihren unveränderten Inhalten. `source-inventory VERZEICHNIS` bildet den Fingerabdruck der geordneten Versions- und Hashpaare. Beide Ausgaben bleiben mit dem bisherigen Format kompatibel.

Der Wiederherstellungsvergleich und lokale Testhelfer starten über JavaScript den Rust-Befehl `decode-prefix`. Er überprüft das gesamte komprimierte Archiv vor der ersten Ausgabe und liefert einen Längenindex mit den Originalbytes. Die Lesebefehle brauchen weder Datenbankzugang noch Replay-Rechte. Die Node-Aufrufer und die Prüfung loser Dateien in einzelnen Testhelfern bleiben im Bestand.

Die lokale GitHub-Vorschau verwendet `migration-history preview-delta COMMIT [VORHER]` aus dem vertrauenswürdigen Launcher. Rust liest die Git-Objekte gebündelt aus dem Vorschau-Repository, prüft die Blob-IDs und den Archivinhalt und vergleicht Namen und Bytes der bestehenden Versionen. Änderungen, Löschungen und rückdatierte Ergänzungen brechen den Vergleich ab. Die Erstinstallation liefert Pfade und Prüfsummen. Für neue Migrationen einer bestehenden Vorschau kommen bei Bedarf Prüfgründe hinzu. Der Prozess gibt keinen SQL-Quelltext aus und schreibt keine neue `migration-sources.json`. Der Rust-Test bindet die Einstufung aller 784 historischen Quellen an die Referenzergebnisse der bisherigen Python-Prüfung. Das betrifft die Vorschau. Der produktive Python-Updater bleibt gesondert abzulösen.

Der Paketbau ruft für den installierten Stand `installed-sources` auf. Rust prüft den Build `d9d0bed6`, den Git-Status des optionalen Archivs und dessen exakte SHA-256-Prüfsumme, ohne es zu entpacken. Im inkrementellen Profil sind nur reguläre Dateien mit gültigem Kalendertag und eindeutiger Version nach dem letzten historischen Eintrag erlaubt. Im Storage-only-Profil sind weitere Migrationsdateien ausgeschlossen. Der Modus `fixture` wird nur bei ausgeschalteter Git-Prüfung in lokalen Pakettests verwendet.

Die tägliche Wartung verwendet für Storage-only `verify-installed-proof`. Der vorab gebaute Rust-Prüfer validiert die lokalen Quellen und den Imagenachweis im selben Prozess. Der Nachweis erfordert weiterhin die vollständige geprüfte Inventarliste. Der Befehl liest keine Produktionsdatenbank. Der JavaScript-Code für die Prüfung des installierten Stands ist entfernt. Die getrennte Verarbeitung historischer Archivbytes für Teilnachweise und Neuinstallationen bleibt erhalten.

Bei einer Storage-only-Aktualisierung erzeugt der Rust-DAO in `backend/src/bin/maintenance/history_dao.rs` die Journalabfrage mit SeaQuery. Das geprüfte Kandidatenprogramm liefert sie mit `--emit-storage-history` aus der isolierten Umgebung. Der installierte Controller akzeptiert ausschließlich die Bytes mit dem hinterlegten SHA-256-Wert. Er setzt für die einzelne psql-Transaktion den Schreibschutz, den Katalogsuchpfad und zehn Sekunden Zeitlimit. `--verify-storage-history` verifiziert alle 784 vollständigen Einträge. Zeile 785 weist einen zusätzlichen Eintrag nach. Bei einem fehlenden Befehl oder einem abweichenden Hash wird die Aktualisierung abgebrochen. Ein geänderter Abfragetext braucht deshalb vor seiner Auslieferung eine passende Freigabe im installierten Controller.

Auf einem isolierten PostgreSQL 17 waren die Ergebnisse gegenüber der früheren Abfrage für den vollständigen Archivbestand bytegleich. Die Prüfung lehnte jeweils eine fehlende Zeile, eine zusätzliche Zeile, einen Nullwert und ein Array aus zwei Anweisungen ab. Im lokalen Test ersetzte ein Unix-Socket den Docker-Transport. Systemd, Docker und die Installation auf KVM 1 wurden dabei nicht geprüft. Die Prüfung des gemischten Altprofils und die Verwaltung manueller Freigaben verbleiben im Python-Updater.

Für das native Storage-Profil erzeugt `luminovia-maintenance --emit-schedule-facts` die 16 Abfragen zu Zeitplänen, Triggern und Identitätsrechten über den typisierten Rust-DAO. Der Updater prüft vor der Ausführung die SHA-256-Prüfsumme der gesamten Ausgabe. Bei Änderungen müssen Abfragen und Prüfsumme gemeinsam geprüft werden. Die drei festen `SET LOCAL`-Anweisungen setzen den technischen Kontext für die Rollenprüfung innerhalb derselben schreibgeschützten Transaktion. `--verify-schedule-sources` berechnet die Prüfsumme der installierten Auth-Funktion in Rust. Der v2-Einstieg bleibt für bereits installierte ältere Controller erhalten.

Auf PostgreSQL 17 ergab der lokale Vergleich mit synthetischen Daten 15 identische Ergebniszeilen nach Normalisierung der Funktionsprüfsumme. Neun fehlerhafte Eingaben wurden abgelehnt. Die tatsächliche Dienstbelegung, laufende Verbraucher und das Bestandsupdate auf KVM 1 sind separat zu prüfen.

Bei vollständigen Updates im Storage-Profil liefert `luminovia-maintenance --emit-database-probes` zwei gemeinsam per SHA-256 gebundene DAO-Abfragen. Die Größenabfrage liest die aktuelle Datenbankgröße. Der Katalog liefert je Datenbank die gespeicherte und die tatsächliche Sortierversion. `--check-database-collations` vergleicht beide in Rust. Fehlende, doppelte oder mehr als 4.096 Einträge führen zum Abbruch. Der Updater prüft die Freigabe und die Datenbanknamen vor dem ersten Eingriff. Nur Namen aus ASCII-Buchstaben, Ziffern, Bindestrichen und Unterstrichen sind für automatische Wartung zugelassen. Nach der Wartung wird der Katalog erneut gelesen. Die administrativen Befehle `REINDEX DATABASE` und `ALTER DATABASE … REFRESH COLLATION VERSION` bleiben im Controller. Ältere Profile ohne garantiert verfügbares Wartungsprogramm behalten ihre eigenen Abfragen. Das Storage-Profil bricht bei fehlender oder veränderter Abfrage ab.

Im isolierten PostgreSQL-17-Test wurden die Größe und der fehlerfreie Katalog geprüft. Beide Verfahren meldeten dieselbe eigens angelegte Testdatenbank mit abweichender Sortierversion. Die Freigabe und die Reihenfolge der Wartungsbefehle wurden mit simulierten Aufrufen geprüft. Auf KVM 1 wurde keine Wartung ausgeführt.

Der Aktivierungsplan v2 führt die ausgewählten Edge- und Zustelldateien getrennt auf. Der Controller prüft die Vollständigkeit beider Listen vor der Unterbrechung der Dienste und übernimmt die Prüfsummen aus dem verifizierten Manifest. Ausgelassene Worker gelangen nicht in das neue Installationsjournal. Der gesonderte Nachweis für lokal geänderte Dateien bleibt erhalten. Bereits installierte Controller können weiterhin das v1-Format anfordern. Bei 128 lokalen Vergleichen mit 175 Pfaden stimmten die Aktivierungsentscheidungen beider Rust-Versionen und des Mischprofils überein.

Bei zurückgestellten Dateien erhält der Rust-Planer den relativen Pfad und das Ergebnis des lokalen Prüfsummenvergleichs. Ein lokal bearbeiteter Rest allein löst keine Dienstunterbrechung aus. Liegt die Originaldatei wieder vor, plant Rust die vollständige Aktualisierung. Der Controller prüft die Datei erneut, bevor er sie entfernt. Bringt ein neues Paket den Pfad wieder mit und weicht der lokale Inhalt von beiden Versionen ab, bricht das Update mit `reintroduced_runtime_file_locally_modified` ab. Der Betreiber muss die Änderung vor dem nächsten Versuch abgleichen.

`luminovia-release-check --installed-residuals` weist die frühere Compose-Datei und die Quellen `logs.sql`, `pooler.sql` und `webhooks.sql` als Gruppe `compose` aus. Die Bereinigung gilt nur für nachweislich installierte Dateien im Quellbaum. Datenbankobjekte und Volumes bleiben unberührt. Für vorherige Updates ohne aufgezeichnete Prüfsumme wird keine nachträgliche Löschberechtigung angenommen. Für 67 Pfade wurden lokal beide Ergebnisse des Prüfsummenvergleichs simuliert. Ein Dateisystemtest prüfte den Ablauf mit einer geänderten und danach wiederhergestellten Kopie von `logs.sql`.

Für Storage-only prüft `luminovia-maintenance --check-release-health` den neuen Stand vor der Freigabe bei vollständigen Updates und nach der Freigabe bei allen Updates. Der Controller sammelt die Zustände der acht bis zehn erwarteten Container mit einem Docker-Aufruf pro Prüfung. An Rust gehen ausschließlich Namen, Zustandsfelder und die Antworten der öffentlichen JWKS- und Funktionsabfragen. Private Gateway-Adressen, Transport, HTTP-Status und der bytegenaue Vergleich der Startseite bleiben beim Controller. Für ältere Profile und die Prüfung eines zuvor installierten Stands bleibt der bisherige Pfad erhalten.

Der Rust-Monitor prüft den öffentlichen Schlüsselsatz parallel zur Auth-Erreichbarkeit. Beide müssen für den Status `auth=ok` erfolgreich sein. Updater und Monitor lehnen doppelte JSON-Felder und private Schlüsselparameter ab. Lokal wurden Docker CLI 29.9.2 und der gebaute Rust-Prüfer mit einer simulierten Docker-Schnittstelle für alle vier Kombinationen aus Edge und Mail-Relay geprüft. Dies belegt die Datenübergabe. Der echte Dienstzustand und das Update auf KVM 1 bleiben separat zu prüfen.

Bei älteren Imagenachweisen prüft `release-prefix` die exakten, geordneten Pfade und SHA-256-Werte der 784 Migrationen sowie die Prüfsumme über Versionen und Inhalte. Ein Teilnachweis erfordert das authentifizierte Archiv. Die Prüfung gleicht ihn mit dem Anfang der Paketliste ab. Nur bei vollständigem Nachweis kann der Paketbau für diesen Vergleich die freigegebenen Metadaten verwenden. Der installierte Datenbankstand ist davon unabhängig auf dem Zielhost zu prüfen.

Im lokalen Test mit den Compose-Dateien des Repositories ergaben vollständiges Archiv und freigegebene Metadaten dieselben zehn Image-Einträge. Die Pakettests decken außerdem abweichende Startskripte, fehlende Archive, geänderte Reihenfolgen und die Ablehnung vor der Veröffentlichung ab.

## Academy-Export

Der Rust-Operator `luminovia-academy --offboard` prüft die Installation und die privaten Container, liest den Datenbestand und verifiziert Größe und SHA-256 jeder Datei. Er übergibt den ZIP-Datenstrom direkt an `age` und veröffentlicht das verschlüsselte Archiv nach erfolgreicher Abschlussprüfung. Die Schritte `--offboard-read` und `--offboard-filter` sind intern. Der Export benötigt auf dem Linux-Host Root-Rechte, die Docker-CLI mit Compose und `age`. Python und Node sind für den Export entfallen.

Der statische Rust-Client `luminovia-storage-export` läuft im Storage-Container. Er verwendet den dort vorhandenen Schlüssel über die lokale Schnittstelle und überträgt die gespeicherten Bytes einschließlich komprimierter Inhalte unverändert. Die [Betriebsanleitung](../../../deploy/academy/OFFBOARDING.md) beschreibt die schreibgeschützte Einbindung für das Wartungsfenster, den Aufruf und die Rückkehr zur regulären Compose-Konfiguration.

## Verbleibende Betriebspfade

| Aufgabe | Iststand und Bedingung für die Ablösung |
| --- | --- |
| Releasebau | `deploy/hostinger/updates/package.mjs` sammelt Git-Dateien, prüft Hashes, startet den Rust-Planer und erstellt das Archiv. Node bleibt hierfür erforderlich. Vor der Entfernung die vollständigen Dateilisten, Rechte, Manifestwerte und Ablehnungsfälle der unterstützten Paketprofile vergleichen. |
| Aktualisierung | `deploy/hostinger/updates/updater.py` übernimmt Download, Prüfung, Sperren, Dateiaustausch und Dienstwechsel. Die native Aktivierungsplanung ersetzt einen Teil der Entscheidungen. Vor der Umschaltung auf einen neuen Controller auch unterbrochene Aktualisierungen und das Verhalten bei laufenden Schreibzugriffen prüfen. |
| Sicherung und Wiederherstellung | `deploy/hostinger/backups/complete_backup.py`, `recovery_reader.py`, `unpack_complete.py` und `restore_complete.mjs` bleiben eigene Werkzeuge. Der Paketbau erzeugt `database-summary.sql` mit Rust und SeaQuery. Die Betriebswerkzeuge prüfen die SHA-256-Summe vor Ausführung. Die installierten Units und ihre Prüfsummenabhängigkeiten vor einer Entfernung abgleichen. |
| Überwachung | In den nativen Profilen 4 und 5 startet die native Unit `luminovia-maintenance --deployment-monitor`. Alte Units verwenden `native-monitor-launcher.py` unter dem bisherigen Pfad. Mischprofile enthalten weiterhin `deployment_monitor.py`. Der installierte Dienst auf KVM 1 wurde hier nicht abgefragt. |
| Zurücksetzen | `deploy/hostinger/reset-live.py` und die zugehörigen Systemd-Dateien sind für ältere Profile vorgesehen. Storage-Pakete schließen diese drei Pfade aus. Die bisherige Funktion benötigt den alten Migrationsablauf. |

Die genannten Programme sind Teil des Betriebs oder der Paketierung. Welche davon auf einem konkreten Host aktiv sind, ergibt sich aus den installierten Units und dem freigegebenen Manifest.
