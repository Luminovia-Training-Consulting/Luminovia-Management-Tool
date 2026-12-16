# MIG-10 · Datenabgleich auf KVM 1

**Offen.** Der Vergleich wurde lokal mit zwei getrennten PostgreSQL-17.12-Testdatenbanken und künstlichen Dateien geprüft. Es wurden keine KVM-Daten abgerufen, übertragen oder verändert.

## Vergleich vor der Abnahme

Für denselben fachlichen Stichtag zwei ruhende, autorisierte Datenstände mit separaten Datenbanknamen oder getrennten lokalen Unix-Sockets und zwei getrennten Storage-Verzeichnissen bereitstellen. Die Herkunft und den gemeinsamen Stichtag unabhängig belegen. Bei laufenden Änderungen zunächst die Differenz bis zur Umschaltung nachführen. Ausschließlich vertrauenswürdige, unveränderliche Verzeichnisse verwenden. Die Daten beider Seiten müssen denselben fachlichen Umfang und ein vergleichbares Schema haben.

Der [Rust-Prüfer](../../../backend/examples/retained_data.rs) läuft im Backend-Checkout. Für den Storage-Vergleich wird Linux mit zugänglichem `/proc/self/fd` benötigt. Der lokale Datenbankzugang über die übliche PostgreSQL-Umgebung benötigt vollständige Leserechte. Keine Kennwörter als Argumente übergeben.

```sh
cargo run --locked --features finance-db --example retained_data -- \
  "$SOCKET_BEFORE" "$DATABASE_BEFORE" "$STORAGE_BEFORE" \
  "$SOCKET_AFTER" "$DATABASE_AFTER" "$STORAGE_AFTER"
```

Der [DAO](../../../backend/examples/retained_data/dao.rs) liest die Tabellen aus dem Katalog und je Seite eine schreibgeschützte, wiederholbare Momentaufnahme. Die Einstellung `row_security=off` lässt eingeschränkte Abfragen scheitern, wenn eine Richtlinie Zeilen ausblenden würde. Sie erteilt keine zusätzlichen Rechte. Die Anwendung vergleicht SHA-256-Prüfsummen je Datensatz, einschließlich Spaltennamen, Typen, NULL-Werten und Länge der binären Werte. Wiederholte Zeilen zählen einzeln. Für Dateien gehen relativer Pfad und Inhalt in die Prüfung ein. Der Bericht enthält Tabellennamen und Anzahlen. Zeilenwerte, Dateinamen und Zugangsdaten werden nicht ausgegeben.

Der Prüfer meldet zusätzlich Abweichungen je Kategorie. Die Zahl zählt betroffene Gruppen, etwa Tabellen mit geänderten Berechtigungen. Die Namen der Rollen, Funktionskörper und Inhalte der Einstellungen erscheinen nicht im Bericht.

| Ausgabe | Umfang |
| --- | --- |
| `differing_schemas` | Eigentümer und Berechtigungen der Anwendungsschemata |
| `differing_columns` | Spalten auch leerer Tabellen, sichtbare Reihenfolge, Typen, Vorgabewerte und NULL-Zulässigkeit |
| `differing_sequences` | Definition, Eigentümer, letzter Wert und Aufrufstatus. Sequenzen müssen während der Prüfung ruhen, da ihre Position außerhalb der Transaktionssicht liegt. |
| `differing_roles` | Rollenattribute ohne Passwörter, Mitgliedschaften, globale und datenbankspezifische Einstellungen |
| `differing_policies` | Eigentümer, Rechte auf Tabellen, Ansichten, Sequenzen und Spalten sowie Zeilenrichtlinien einschließlich Aktivierung |
| `differing_routines` | Funktions- und Prozedurdefinitionen, Eigentümer, Zugriffsrechte sowie Definition und Aktivierung von Benutzertriggern. Bei Aggregaten werden Identität, Eigentümer und Rechte verglichen. |

Der Storage-Scan öffnet jede Pfadkomponente über einen festen Dateideskriptor und lehnt Links und Spezialdateien ab. Ein zweiter Metadatendurchlauf erkennt auch nach dem Lesen ausgetauschte oder geänderte Dateien.

| Exitcode | Bedeutung |
| --- | --- |
| 0 | Die erfassten Metadaten, Zeilen und Dateiinhalte stimmen überein. |
| 1 | Metadaten, Tabellen, Zeilen oder Dateien weichen ab. Ein geänderter Datensatz erscheint auf beiden Seiten als Abweichung. |
| 2 | Der Vergleich ist unvollständig, etwa wegen fehlender Rechte, leerer Kernbestände, eines Links, Zeitlimits oder mehr als fünf Millionen Zeilen beziehungsweise Verzeichniseinträgen je Seite. |

## Grenzen und Folgeprüfungen

- Der Vergleich erfasst Tabellen außerhalb von Systemschemata und reguläre Dateien im angegebenen Verzeichnis. Partitionen können zusätzlich über ihre Elterntabelle erscheinen. Binärformat-, Spalten- und Typänderungen können bei fachlich gleichen Daten Unterschiede erzeugen.
- Zusätzliche Schemaobjekte wie Indizes und Constraints, effektive Rechte im tatsächlichen Anwendungskontext, Auth-Anmeldung, externe Speicher, Verknüpfungen von Objektmetadaten zu Dateien und die Herkunft der Datenstände benötigen separate Nachweise. Für hinzukommende oder entfallende Felder eine geprüfte Zuordnung und fachliche Vergleichswerte festhalten.
- Auf KVM 1 die Abweichungen je Mandant und Primärschlüssel in der geschützten Umgebung klären. Konten, Zuweisungen, Dateien, offene Zustellungen, Journale und alle Geldbeträge je Währung prüfen. Die Gesamtabnahme erfordert zusätzlich die [Installationsprüfung](closeout-install.md) und die [Laufzeitprüfung](migration-closeout.md).

## Lokaler Teilnachweis

Zwei identische Testbestände mit je sechs Tabellen, sieben Zeilen und einer Datei ergaben Exitcode 0. Ein Cent Differenz bei gleichem Zeilenzähler, eine fehlende doppelte Profilzeile und eine gleich lange Datei mit anderem Inhalt ergaben Exitcode 1. Der isolierte Dateifehler blieb nach Berichtigung der Datenbank erkennbar. Ein symbolischer Link und eine für die Prüfrolle wirksame Zeilenrichtlinie führten jeweils zu Exitcode 2.


## Lokaler Nachweis

Zwei isolierte PostgreSQL-17-Testdatenbanken mit sechs Tabellen, vier Zeilen, einer Sequenz, einer Richtlinie, einem Trigger und je einer Datei ergaben bei gleichem Inhalt Exitcode 0. Änderungen an einer leeren Tabelle, Sequenzposition, Datenbankeinstellung, Schemarechten, Spaltenrechten, Richtlinie und Triggerzustand lösten trotz identischer Tabellenzeilen Exitcode 1 aus. Ein getrennter Versuch erkannte geänderte Ausführungs- und Sequenzrechte, einen geänderten Auth-Datensatz und geänderte Dateibytes. Ein zusätzlicher symbolischer Link führte zu Exitcode 2.
