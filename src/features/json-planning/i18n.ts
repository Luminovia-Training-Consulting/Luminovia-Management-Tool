/** German and English actions for editable planning files. */
import i18n from "../../lib/i18n";

const labels = {
  json: ["Planung per JSON", "JSON planning"],
  lmsJson: ["LMS-Einstellungen per JSON", "LMS settings with JSON"],
  editJob: ["Auftrag bearbeiten", "Edit assignment"],
  feeBasis: ["Honorar berechnen", "Calculate fee"],
  feePercentage: ["Dozierendenanteil (%)", "Lecturer share (%)"],
  feeSavedTotal: [
    "Die Korrektur speichert das berechnete Gesamthonorar als Pauschale.",
    "The correction saves the calculated fee as a fixed total.",
  ],
  feeUnitHint: [
    "Eine UE entspricht 45 Minuten Termindauer inklusive Pausen.",
    "One unit equals 45 scheduled minutes including breaks.",
  ],
  feeInvalid: [
    "Prüfe den Satz, die vereinbarte Preisgrenze und die Termine.",
    "Check the rate, agreed price limit and schedule.",
  ],
  acceptedBudgetLimit: [
    "Vereinbarter Höchstbetrag: {{amount}} je Einheit · {{total}} gesamt",
    "Agreed limit: {{amount}} per unit · {{total}} total",
  ],
  recordTitle: ["Datensatz per JSON bearbeiten", "Edit record with JSON"],
  calendarTitle: ["Kalender per JSON bearbeiten", "Edit calendar with JSON"],
  recordHelp: [
    "Lade den aktuellen Stand mit ID und Revision herunter. Ergänze deine Änderungen und übernimm sie hier.",
    "Download the current record with its ID and revision. Add your changes and apply them here.",
  ],
  calendarHelp: [
    "Lade Termine für einen Zeitraum herunter oder importiere Befehle zum Anlegen, Ändern und Entfernen.",
    "Download events for a date range or import commands to create, edit and remove them.",
  ],
  download: ["Aktuellen Stand herunterladen", "Download current record"],
  example: ["Beispiel herunterladen", "Download example"],
  schema: ["JSON-Schema herunterladen", "Download JSON schema"],
  guide: ["Anleitung herunterladen", "Download instructions"],
  choose: ["JSON-Datei auswählen", "Choose JSON file"],
  editor: ["JSON-Datei bearbeiten", "Edit JSON file"],
  target: ["Datensatz-ID", "Record ID"],
  lookupHint: [
    "Für den Download kannst du eine Auftrags-ID eingeben. Beim Import darf die ID aus der Datei kommen.",
    "Enter an assignment ID for a download. For an import, the file can supply the ID.",
  ],
  revision: ["Revision", "Revision"],
  apply: ["Änderungen übernehmen", "Apply changes"],
  saved: ["Änderungen wurden übernommen.", "Changes applied."],
  openJob: ["Auftrag ansehen", "View assignment"],
  savedCalendar: [
    "{{count}} Kalenderaktionen ausgeführt.",
    "{{count}} calendar actions applied.",
  ],
  reload: ["Aktuellen Stand laden", "Load current record"],
  invalid: [
    "Die Datei passt nicht zum Schema. Prüfe die hervorgehobene Angabe.",
    "The file does not match the schema. Check the indicated field.",
  ],
  invalidIdentity: [
    "Die Datei gehört zu einem anderen Datensatz oder Kalender.",
    "The file belongs to a different record or calendar.",
  ],
  stale: [
    "Der Stand hat sich geändert. Lade die aktuelle Revision und übertrage deine Änderungen erneut.",
    "The record has changed. Load the current revision and reapply your changes.",
  ],
  unavailable: [
    "Du hast für diese Änderung keine Berechtigung oder der Datensatz ist nicht verfügbar.",
    "You lack permission for this action or the record is unavailable.",
  ],
  failed: [
    "Die Änderungen konnten nicht übernommen werden. Prüfe Termine, Rechte und die Angaben zum Auftrag.",
    "The changes could not be applied. Check the dates, permissions and assignment details.",
  ],
  rangeInvalid: [
    "Wähle einen zusammenhängenden Zeitraum von höchstens 93 Tagen.",
    "Choose a date range of up to 93 days.",
  ],
  noCalendarCommands: [
    "In diesem Zeitraum gibt es keine bearbeitbaren Termine.",
    "This range has no editable events.",
  ],
  tooManyCalendarCommands: [
    "Wähle für eine Befehlsdatei einen Zeitraum mit höchstens 100 bearbeitbaren Terminen.",
    "Choose a range with at most 100 editable events for a command file.",
  ],
  loading: ["Daten werden geladen …", "Loading data…"],
  personal: ["Eigene Termine", "Personal events"],
  availability: ["Eigene Verfügbarkeit", "Personal availability"],
  global: ["Plattformtermine", "Platform events"],
  area: ["Kalenderbereich", "Calendar scope"],
  from: ["Von", "From"],
  to: ["Bis einschließlich", "Through"],
  reason: ["Grund für den Verlauf", "Reason for the timeline"],
  title: ["Titel", "Title"],
  description: ["Beschreibung", "Description"],
  terms: ["Auftragsbedingungen", "Assignment terms"],
  currency: ["Währung", "Currency"],
  rate: ["Abrechnungseinheit", "Rate basis"],
  per_hour: ["Pro Stunde", "Per hour"],
  per_day: ["Pro Tag", "Per day"],
  per_teaching_unit: ["Pro Unterrichtseinheit", "Per teaching unit"],
  fixed_total: ["Pauschal", "Fixed total"],
  amount: ["Honorar je Einheit", "Lecturer fee per unit"],
  total_amount: ["Honorar gesamt", "Total lecturer fee"],
  gross_amount: ["Unternehmenspreis je Einheit", "Customer price per unit"],
  gross_total_amount: ["Unternehmenspreis gesamt", "Total customer price"],
  sessions: ["Unterrichtstermine", "Teaching sessions"],
  starts: [
    "Beginn (Datum, Uhrzeit und UTC-Offset)",
    "Start (date, time and UTC offset)",
  ],
  ends: [
    "Ende (Datum, Uhrzeit und UTC-Offset)",
    "End (date, time and UTC offset)",
  ],
  startsLocal: ["Beginn", "Start"],
  endsLocal: ["Ende", "End"],
  scheduleInvalid: [
    "Prüfe Beginn, Ende und Überschneidungen der Termine.",
    "Check the start, end and overlap of the sessions.",
  ],
  add: ["Termin ergänzen", "Add session"],
  remove: ["Termin entfernen", "Remove session"],
  availabilityHelp: [
    "Vergangene Termine und Abrechnungen folgen den bestehenden Regeln.",
    "Past sessions and billing follow the existing rules.",
  ],
  jobHelp: [
    "Speichere Änderungen direkt. Der Auftragsverlauf hält die Bearbeitung fest.",
    "Save changes directly. The assignment timeline records the edit.",
  ],
  history: ["Auftragsverlauf", "Assignment history"],
  noFields: [
    "Für diese Auswahl sind keine Felder zur Bearbeitung freigegeben.",
    "No fields are available to edit for this selection.",
  ],
  newAssignment: [
    "Neuen Auftrag per JSON anlegen",
    "Create a new assignment with JSON",
  ],
  snapshotOnly: [
    "Das ist eine Kalenderübersicht. Nutze das Beispiel für neue Termine oder lade eine Befehlsdatei für Änderungen herunter.",
    "This is a calendar snapshot. Use the example for new events or download an edit command file.",
  ],
  downloadCommands: [
    "Befehle für diese Termine herunterladen",
    "Download edit commands for these events",
  ],
  calendarFileHint: [
    "Zeitangaben enthalten die Zeitzone oder den UTC-Offset. Die Befehlsdatei verwendet Termin-IDs und Revisionen.",
    "Timestamps include a time zone or UTC offset. Commands use event IDs and revisions.",
  ],
  serverReason: [
    "Die Datenbank hat die Änderung abgelehnt.",
    "The database rejected the change.",
  ],
} as const;

for (const [index, language] of ["de", "en"].entries()) {
  i18n.addResourceBundle(
    language,
    "jsonPlanning",
    Object.fromEntries(
      Object.entries(labels).map(([name, text]) => [name, text[index]]),
    ),
    true,
    true,
  );
}
