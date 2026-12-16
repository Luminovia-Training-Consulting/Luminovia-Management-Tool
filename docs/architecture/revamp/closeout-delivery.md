# Versand und eindeutige Zuständigkeit

Die lokalen Prüfungen belegen die Paketgrenzen, die Konfiguration der mitgelieferten Units und das Verhalten der vorhandenen Rust-Binärdateien mit Testdaten. Für KVM 1 fehlen hier der installierte Stand, die tatsächlichen Prozesse, die Belegung der Warteschlangen und Zustellbelege. Es wurde keine Nachricht versendet und kein Timer aktiviert.

## Prüfstand nach Paketprofil

| Schema | Versand und Relay | Lokal geprüft |
| --- | --- | --- |
| 1 | Kompatibilitätsprofil ohne garantierte Übernahme der Zustellung | Die unveränderte Basisdatei mit Python-Relay wird von beiden nativen Prüfungen abgelehnt. |
| 2 | Der Paketplan fordert `native-delivery-v1` für Mail, Push und Webhook. Das SMTP-Relay hat eine eigene Übergabe. | Die Deklaration wurde im Paketplan nachgelesen. Kein installiertes Paket geprüft. |
| 3 | Historisches Zwischenprofil für die Übergabe der Functions | Der aktuelle Rust-Planer erzeugt dieses Schema nicht. |
| 4 | Native Zustellung, Functions und SMTP-Relay | Das lokal gerenderte Profil erfüllt `--verify-native-relay`. Die strengere Prüfung für Schema 5 lehnt es ab. |
| 5 | Wie Schema 4 mit eigener nativer Compose-Konfiguration | Beide Prüfungen akzeptieren die gerenderte Datei. Die Ausgabe enthält `native-relay-v1` und `native-compose-v1` mit beiden Vorlagenprüfsummen. |

Der [Paketplaner](../../../scripts/revamp/migration-history/src/runtime/owners.rs) bindet das Relay und die Healthcheck-Vorlage ein. Für die lokale Prüfung erhielt `migration-history compose 4` die Basisdatei und die Relay-Vorlage als JSON-Liste über die Standardeingabe. Bei `compose 5` kam die Healthcheck-Vorlage hinzu. Die Ausgabe ging unverändert an die beiden Prüfungen von `luminovia-maintenance`. Die gerenderte Vorlage allein belegt keine laufenden Container oder wirksamen Umgebungsvariablen.

## Zuständigkeiten der mitgelieferten Units

| Kanal | Auslöser | Zuständiger Prozess | Vor einer Übernahme prüfen |
| --- | --- | --- | --- |
| [Mail](../../../deploy/hostinger/finance/native-notices.md) | `luminovia-notices.timer` alle fünf Minuten UTC | `luminovia-notices --run` mit `luminovia-worker@mail.service` | Alter Mail-Timer und Dienst inaktiv und gegen Neustart gesperrt. Offene SMTP-Bestätigungen einzeln abgleichen. |
| [Push](../../../deploy/hostinger/finance/native-push.md) | `luminovia-push.timer` alle fünf Minuten UTC | `luminovia-push --run` mit demselben Mail-Worker | Alter Push-Timer und Dienst inaktiv. Zustellbelege, Gerätestand und ablaufende Reservierungen prüfen. |
| [Webhook](../../../deploy/hostinger/finance/webhook-delivery.md) | Dauerbetrieb ohne zweiten Timer | `luminovia-webhook --watch` mit `luminovia-worker@webhook.service` | Auch separat gestartete Node-Prozesse, Timer und externe Aufrufer ausschließen. |
| SMTP-Relay | Verbindungen aus dem Auth-Netz und dem Mailversand | `luminovia-worker --mail-relay` im Dienst `mail-relay` bei Schema 4 und 5 | Gerenderte und laufende Compose-Konfiguration einschließlich Worker-Socket, Authentifizierung und Healthcheck vergleichen. |

Die lokalen Servicevorlagen haben pro Kanal genau einen Startbefehl. Mail und Push sind jeweils einem Timer zugeordnet. Ihre Freigabedateien stimmen zwischen Timer und Dienst überein. Alle drei Dienste setzen ihren jeweiligen Worker über `After` und `Requisite` voraus. Der [Updater](../../../deploy/hostinger/updates/updater.py) prüft den Zustand der alten Mail- und Push-Units ausdrücklich. Für separat gestartete Webhook-Sender liefert diese Prüfung keinen Ausschluss. Eine systemd-Oneshot-Unit verhindert eine überlappende eigene Ausführung, aber keine zweite Anwendung mit denselben Zugangsdaten.

## Prüfungen wiederholen

Der [Rust-Integrationstest](../../../backend/tests/delivery_ownership.rs) prüft den tatsächlichen Wartungsbefehl mit synthetischen Fakten. Jede fehlende und doppelte Zeile muss scheitern. Die Reihenfolge darf variieren. Fremde Installationen, aktive Altplaner, ein veränderter Passwortschutz und ein doppeltes oder geändertes Relay müssen abgelehnt werden. Mail und Push melden ohne Konfiguration null Netzwerkzugriffe. Der lokale Webhook-Konfigurationscheck scheitert ohne Schlüssel wie vorgesehen.

```sh
cargo test --manifest-path backend/Cargo.toml --features finance-db --test delivery_ownership
```

Der lokale Durchlauf verwendete die vorhandenen Binärdateien und einen separat mit Rust kompilierten Testtreiber. Alle vier Fälle bestanden. Zusätzlich bestanden 59 ausgewählte Bibliothekstests für Mail, Einwilligung und Webhook-Reservierung, je sechs Tests der Push- und Webhook-Binärdateien und acht Wartungstests. Die Ergebnisse beziehen sich auf die lokal vorhandenen Programme. Ein frischer Release-Build und ein Versandtest auf dem Host sind getrennt nachzuweisen.

`--verify-schedule-owners` erwartet `native-schedules-v2` als erfolgreiche Ausgabe. Es prüft Aufbewahrung, Veröffentlichung, Alarme und Auth-Zuständigkeit. Der Eintrag `maintenance|company-course-webhook|t` bestätigt nur die Bereinigung der Zustellhistorie. Vor der Freigabe auf KVM 1 für jeden Kanal den aktiven Besitzer, offene Reservierungen, bereits bestätigte Ereignisse und den letzten Zustellversuch abgleichen. Bei ungeklärtem Ergebnis nach einer externen Annahme zuerst den Empfangsbeleg prüfen. Eine erneute Zustellung könnte dieselbe Nachricht doppelt versenden.
