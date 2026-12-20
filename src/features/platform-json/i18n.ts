/** The central plan workspace uses the portal's German and English interface languages. */
import i18n from "../../lib/i18n";

const labels = {
  title: ["Plattform als JSON", "Platform as JSON"],
  description: [
    "Plane Änderungen an mehreren Bereichen in einer Datei. Prüfe den Plan, bevor du ihn ausführst.",
    "Plan changes across several areas in one file. Preview the plan before applying it.",
  ],
  templates: ["Vorlagen", "Templates"],
  relatedAreas: [
    "Import und Export in den Fachbereichen",
    "Import and export by area",
  ],
  courseExchange: ["Kurs- und Auftragsimport", "Course and assignment import"],
  financeExports: ["Finanzexporte", "Finance exports"],
  auditExport: ["Verwaltungslog", "Administration log"],
  chats: ["Chats", "Chats"],
  apiCatalogue: [
    "API-Operationen und Vorlagen",
    "API operations and templates",
  ],
  downloadCatalogue: [
    "Aktionskatalog herunterladen",
    "Download action catalogue",
  ],
  loadEdit: [
    "Bearbeitungsplan in den Editor laden",
    "Load edit plan into editor",
  ],
  loadReadPlan: [
    "Leseplan für die Auswahl laden",
    "Load read plan for the selection",
  ],
  chooseTarget: ["Datensatz suchen und auswählen", "Find and select a record"],
  searchTarget: ["Name oder ID suchen", "Search by name or ID"],
  search: ["Suchen", "Search"],
  selectTarget: ["Datensatz auswählen", "Select a record"],
  targetsLoading: ["Datensätze werden geladen …", "Loading records…"],
  targetsError: [
    "Die Datensätze konnten nicht geladen werden. Du kannst die ID direkt eingeben.",
    "The records could not be loaded. You can enter the ID directly.",
  ],
  noTargets: ["Keine passenden Datensätze gefunden.", "No matching records."],
  moreTargets: ["Weitere Datensätze laden", "Load more records"],
  courses: ["Aufträge und LMS", "Assignments and LMS"],
  directory: ["Unternehmen und Personen", "Companies and people"],
  calendar: ["Kalender", "Calendar"],
  platform: ["Plattformeinstellungen", "Platform settings"],
  resource: ["Bereich", "Resource"],
  action: ["Aktion", "Action"],
  read: ["Lesen und exportieren", "Read and export"],
  create: ["Anlegen", "Create"],
  update: ["Ändern", "Update"],
  archive: ["Archivieren", "Archive"],
  delete: ["Endgültig löschen", "Delete permanently"],
  recordId: ["Datensatz-ID", "Record ID"],
  idHint: [
    "Die passende ID findest du in der JSON-Ansicht des Datensatzes.",
    "Find the ID in the record's JSON view.",
  ],
  useTemplate: ["Vorlage in den Editor laden", "Load template in editor"],
  downloadTemplate: ["Vorlage herunterladen", "Download template"],
  related: [
    "Beispiel mit verknüpften Datensätzen",
    "Example with linked records",
  ],
  publishExample: [
    "Beispiel für einen veröffentlichten Auftrag",
    "Example for publishing an assignment",
  ],
  schema: ["JSON-Schema", "JSON schema"],
  editor: ["Plan", "Plan"],
  upload: ["JSON-Datei auswählen", "Choose JSON file"],
  downloadPlan: ["Plan herunterladen", "Download plan"],
  preview: ["Plan prüfen", "Preview plan"],
  previewing: ["Plan wird geprüft …", "Checking the plan…"],
  apply: ["Plan ausführen", "Apply plan"],
  applying: ["Plan wird ausgeführt …", "Applying the plan…"],
  applied: ["Plan ausgeführt.", "Plan applied."],
  readOnly: [
    "Aktueller Stand exportierbar.",
    "Current values are ready to export.",
  ],
  previewed: ["Vorschau bereit.", "Preview ready."],
  outputs: ["Ergebnis", "Result"],
  values: ["Werte anzeigen", "Show values"],
  export: ["Ergebnis herunterladen", "Download result"],
  editPlan: ["Bearbeitungsplan herunterladen", "Download edit plan"],
  version: ["Revision", "Revision"],
  lmsDisabled: [
    "Dieser Plan enthält LMS-Aktionen. Die Lernplattform ist derzeit ausgeschaltet.",
    "This plan includes LMS actions. The learning platform is currently disabled.",
  ],
  denial: [
    "Für diese Änderung fehlt die aktuelle Berechtigung oder der Datensatz ist nicht verfügbar.",
    "You lack the current permission for this action or the record is unavailable.",
  ],
  conflict: [
    "Ein Datensatz hat sich geändert. Lade die aktuelle Revision und prüfe den Plan erneut.",
    "A record changed. Load its current revision and preview the plan again.",
  ],
  invalid: [
    "Prüfe den Plan gegen das JSON-Schema und die passende Vorlage.",
    "Check the plan against the JSON schema and the corresponding template.",
  ],
  failed: [
    "Der Plan konnte nicht ausgeführt werden.",
    "The plan could not be applied.",
  ],
  noAccess: [
    "Dieser Bereich ist für Management und Administration verfügbar.",
    "This area is available to management and administrators.",
  ],
  offline: [
    "Für eine Vorschau oder Ausführung brauchst du eine Verbindung zum Portal.",
    "Previewing or applying a plan requires a connection to the portal.",
  ],
  deleteLabel: ["Löschumfang", "Deletion scope"],
  deleteConfirmation: [
    "Für das endgültige Löschen DELETE eingeben",
    "Type DELETE to permanently delete",
  ],
  blocked: [
    "Die Löschung kann mit diesem Plan nicht bestätigt werden. Prüfe den Löschumfang und die Abhängigkeiten.",
    "This plan cannot confirm deletion. Check the deletion scope and dependencies.",
  ],
  deletionInfo: [
    "Die Löschung verwendet die geprüfte Revision und das normale Löschverfahren.",
    "Deletion uses the reviewed revision and the normal deletion process.",
  ],
  deletionPending: [
    "Die Löschung wurde vorgemerkt. Den Abschluss und mögliche Hindernisse findest du in der Löschverwaltung.",
    "Deletion was queued. See the deletion workspace for completion and blockers.",
  ],
  deletionComplete: [
    "Die Löschung ist abgeschlossen.",
    "Deletion is complete.",
  ],
  deletionWorkspace: ["Löschverwaltung öffnen", "Open deletion workspace"],
  revise: [
    "Für Änderungen verwende die Revision aus einem aktuellen Export. Verknüpfungen können auf zuvor im Plan angelegte Datensätze zeigen.",
    "For edits, use the revision from a current export. References can point at records created earlier in the plan.",
  ],
  fileSize: [
    "Die JSON-Datei darf nicht leer und höchstens 512 KiB groß sein.",
    "The JSON file must be nonempty and at most 512 KiB.",
  ],
  enteredTarget: ["Vorhandenen Datensatz wählen", "Choose an existing record"],
  reasons: ["Gründe", "Reasons"],
} as const;

for (const [index, language] of ["de", "en"].entries()) {
  i18n.addResourceBundle(
    language,
    "platformJson",
    Object.fromEntries(
      Object.entries(labels).map(([name, text]) => [name, text[index]]),
    ),
    true,
    true,
  );
}
