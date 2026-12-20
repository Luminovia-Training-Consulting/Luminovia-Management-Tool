/** Labels for the portal's reviewed JSON transfer and scoped downloads in both languages. */
import i18n from "../../lib/i18n";

const labels = {
  invalidCourseData: [
    "Der Server hat die Kursdaten abgelehnt. Prüfe Titel, Zeitzone, Termine und die Reihenfolge der Unterrichtszeiten unter course und run.",
    "The server rejected the course data. Check the title, time zone, dates and session order in course and run.",
  ],
  invalidOfferData: [
    "Der Server hat den Auftrag abgelehnt. Prüfe unter offer die Vergütung, Zielgruppe, Bedingungen und den Bezug zur Durchführung.",
    "The server rejected the assignment. Check the pricing, audience, terms and course link in offer.",
  ],
  invalidMaterialData: [
    "Der Server konnte den Anhang nicht zuordnen. Prüfe Kategorie und Zielgruppe unter materials sowie den zugehörigen Auftrag oder Kurs.",
    "The server could not attach the file. Check its category and audience in materials and the associated assignment or course.",
  ],
  diagnosticSyntax: [
    "Ungültiges JSON. Prüfe Anführungszeichen, Kommas und Klammern.",
    "Invalid JSON. Check quotes, commas and brackets.",
  ],
  diagnosticUnknown: [
    "Nicht vorgesehenes Feld. Vergleiche die Struktur mit dem Schema.",
    "Unexpected field. Compare the structure with the schema.",
  ],
  diagnosticSize: [
    "Die JSON-Datei darf nicht leer oder größer als 34 MiB sein.",
    "The JSON file must be nonempty and no larger than 34 MiB.",
  ],
  diagnosticFileSize: [
    "Die Größe des Anhangs stimmt nicht mit size_bytes überein.",
    "The attachment size does not match size_bytes.",
  ],
  diagnosticDigest: [
    "Die Prüfsumme des Anhangs stimmt nicht mit den Dateidaten überein.",
    "The attachment checksum does not match the file contents.",
  ],
  diagnosticType: [
    "Wert fehlt oder hat den falschen Datentyp.",
    "Missing value or wrong data type.",
  ],
  diagnosticSmall: [
    "Wert oder Anzahl liegt unter dem Minimum.",
    "Value or count is below the minimum.",
  ],
  diagnosticLarge: [
    "Wert oder Anzahl überschreitet das Limit.",
    "Value or count exceeds the limit.",
  ],
  diagnosticFormat: [
    "Ungültiges Format oder unzulässiger Wert.",
    "Invalid format or unsupported value.",
  ],
  diagnosticItem: ["Eintrag {{index}}", "Item {{index}}"],
  diagnosticMaterial: ["Anhang {{index}}", "Attachment {{index}}"],
  diagnosticImport: ["Import-ID {{id}}", "Import ID {{id}}"],
  diagnosticTrace: ["Server-ID {{id}}", "Server ID {{id}}"],
  diagnosticLookup: [
    "Die Suche nach einem bereits importierten Anhang ist fehlgeschlagen. Prüfe Verbindung und Zugriffsrechte.",
    "The check for a previously imported attachment failed. Check your connection and permissions.",
  ],
  diagnosticScanner: [
    "Der Virenscanner ist nicht erreichbar. Wiederhole den Import in dieser Ansicht, sobald der Dienst wieder verfügbar ist.",
    "The virus scanner is unavailable. Retry the import in this view once the service is back online.",
  ],
  diagnosticRejected: [
    "Der Virenscanner hat den Anhang abgelehnt. Prüfe die Datei vor einem neuen Import.",
    "The virus scanner rejected the attachment. Check the file before starting a new import.",
  ],
  diagnosticUploadAccess: [
    "Der Dateidienst hat den Upload verweigert. Prüfe Schreibrechte und verfügbaren Speicherplatz.",
    "The file service denied the upload. Check write permissions and available storage.",
  ],
  diagnosticUploadConflict: [
    "Die gespeicherte Version stimmt nicht mehr mit dem Anhang überein. Prüfe die Datei vor einem neuen Import.",
    "The stored version no longer matches the attachment. Check the file before starting a new import.",
  ],
  diagnosticUploadTimeout: [
    "Die JSON-Prüfung war erfolgreich. Der Dateidienst hat den Anhang nicht rechtzeitig bestätigt (HTTP 408). Der Kurs wurde in diesem Versuch nicht gespeichert. Versuche es mit derselben Import-ID erneut.",
    "JSON validation passed. The file service timed out before confirming the attachment (HTTP 408). This attempt did not save the course. Retry with the same import ID.",
  ],
  diagnosticUpload: [
    "Der Dateidienst hat den Upload nicht bestätigt. Prüfe die Verbindung und versuche es in dieser Ansicht erneut.",
    "The file service did not confirm the upload. Check the connection and retry in this view.",
  ],
  diagnosticStaging: [
    "Der Anhang konnte vor dem Speichern nicht bereitgestellt werden. Prüfe Dateiformat und Freigabe.",
    "The attachment could not be prepared before saving. Check the file format and clearance.",
  ],
  exportSession: [
    "Die Sitzung konnte nicht bestätigt werden. Prüfe das aktive Konto und melde dich bei Bedarf erneut an.",
    "Your session could not be verified. Check the active account and sign in again if needed.",
  ],
  exportAccess: [
    "Der Server hat den Export verweigert. Prüfe die Leserechte für die ausgewählten Kursdaten und Anhänge.",
    "The server denied the export. Check read access to the selected course data and attachments.",
  ],
  exportUnavailable: [
    "Die Exportfunktion fehlt auf dem Server. Prüfe den Stand der Datenbankmigrationen.",
    "The export function is missing on the server. Check the database migrations.",
  ],
  exportAttachmentChanged: [
    "Ein Anhang hat sich geändert. Lade die Kursdaten neu und wiederhole den Export.",
    "An attachment changed. Reload the course data and repeat the export.",
  ],
  exportSource: [
    "Die Exportquelle ist nicht mehr eindeutig. Öffne den gewünschten Kurs oder Auftrag erneut.",
    "The export source cannot be identified. Reopen the course or assignment.",
  ],
  courseData: ["Kursdaten (JSON)", "Course data (JSON)"],
  orderData: ["Auftragsdaten (JSON)", "Assignment data (JSON)"],
  readinessSettingsJson: [
    "Vorbereitung per JSON bearbeiten",
    "Edit preparation with JSON",
  ],
  exportView: [
    "Kursansicht als JSON herunterladen",
    "Download course view as JSON",
  ],
  exportCompanyCoursePackage: [
    "Kurs für Import exportieren",
    "Export course for import",
  ],
  exportTemplateView: [
    "Kursvorlage als JSON herunterladen",
    "Download course template as JSON",
  ],
  companyImportDescription: [
    "Wähle JSON-Dateien oder ein ZIP mit Kursdaten für dein Unternehmen. Ein Auftrag wird zur Prüfung eingereicht.",
    "Choose JSON files or a ZIP with course data for your company. An assignment request is submitted for review.",
  ],
  companyPrivateOptions: [
    "Firmenimporte enthalten nur Kursdaten. Dateien und Durchführung verwaltest du im Kursraum.",
    "Company imports contain course data only. Manage files and delivery settings in the course workspace.",
  ],
  companyOfferOptions: [
    "Eine Firmenanfrage benötigt einen eigenständigen Auftrag mit Bruttobudget. Dozentenzuweisung und Vergütungsaufteilung werden separat geprüft.",
    "A company request needs a standalone assignment with a gross budget. Lecturer allocation and fee splits are reviewed separately.",
  ],
  companyOfferCourseOptions: [
    "Das Auftragspaket enthält Kurseinstellungen. Importiere den Kursentwurf separat.",
    "This assignment package includes course settings. Import the course draft separately.",
  ],
  companyExampleCourse: [
    "Kursentwurf mit Terminen",
    "Course draft with sessions",
  ],
  companyExampleOffer: [
    "Auftragsanfrage mit Bruttobudget",
    "Assignment request with a gross budget",
  ],
  submitCompanyOffer: [
    "Auftragsanfrage einreichen",
    "Submit assignment request",
  ],
  submittedCompanyOffer: [
    "Die Auftragsanfrage wurde zur Prüfung eingereicht.",
    "The assignment request was submitted for review.",
  ],
  openCompanyRequest: ["Auftragsanfrage ansehen", "Open assignment request"],
  importTitle: ["JSON importieren", "Import JSON"],
  importDescription: [
    "Wähle JSON-Dateien oder ein ZIP und prüfe Inhalt und Ziel vor dem Import.",
    "Choose JSON files or a ZIP and review their contents and destinations before importing.",
  ],
  chooseFile: ["JSON- oder ZIP-Dateien auswählen", "Choose JSON or ZIP files"],
  archiveInvalid: [
    "Das ZIP „{{filename}}“ konnte nicht gelesen werden. Wähle ein unverschlüsseltes ZIP mit gültigen JSON-Dateien bis 34 MiB je Datei.",
    "The ZIP “{{filename}}” could not be read. Choose an unencrypted ZIP with valid JSON files up to 34 MiB each.",
  ],
  archiveEmpty: [
    "In der Auswahl wurden keine importierbaren Kurs-JSON-Dateien gefunden.",
    "No importable course JSON files were found in the selection.",
  ],
  batchReview: ["Import prüfen", "Review batch import"],
  batchReviewHelp: [
    "Prüfe für jede Datei den Inhalt und das Ziel. Du kannst alle fertigen Dateien gemeinsam importieren.",
    "Review the contents and destination of each file. You can import all ready files together.",
  ],
  batchPublishHelp: [
    "Die Veröffentlichung nutzt die Zielgruppe und eine angegebene Dozierendenperson aus der Datei. Ohne Dozierendenangabe bleibt der Auftrag für seine Zielgruppe offen.",
    "Publication uses the audience and any lecturer specified in the file. If no lecturer is specified, the assignment stays open to its audience.",
  ],
  batchCompanyHelp: [
    "Kurse werden als Entwürfe gespeichert. Geeignete Aufträge werden zur Prüfung eingereicht.",
    "Courses are saved as drafts. Eligible assignments are submitted for review.",
  ],
  batchFiles: ["Ausgewählte JSON-Dateien", "Selected JSON files"],
  batchReading: [
    "JSON-Dateien werden geprüft ({{count}}) …",
    "Checking JSON files ({{count}})…",
  ],
  batchReadError: [
    "Die Dateien konnten nicht gemeinsam geprüft werden. Wähle bis zu {{files}} Dateien mit insgesamt höchstens {{megabytes}} MiB.",
    "The files could not be reviewed together. Choose up to {{files}} files totalling no more than {{megabytes}} MiB.",
  ],
  batchProgress: [
    "{{ready}} bereit · {{imported}} importiert · {{failed}} fehlgeschlagen · {{skipped}} übersprungen",
    "{{ready}} ready · {{imported}} imported · {{failed}} failed · {{skipped}} skipped",
  ],
  batchPublishingImpact: [
    "{{published}} Aufträge zur Veröffentlichung, davon {{assigned}} direkt zugewiesen. {{drafts}} weitere Dateien bleiben im Entwurf oder in den Vorlagen.",
    "{{published}} assignments to publish, including {{assigned}} direct allocations. {{drafts}} other files are saved as drafts or templates.",
  ],
  batchPublish: [
    "Importieren und Aufträge veröffentlichen",
    "Import and publish assignments",
  ],
  publicationRecorded: ["Bestandsauftrag", "Existing assignment record"],
  recordedApply: ["Bestandsauftrag erfassen", "Record existing assignment"],
  recordedHelp: [
    "Erfasst eine bereits begonnene interne Durchführung mit Dozentenzuweisung. Der Auftrag bleibt außerhalb der Stellenbörse und der Abrechnung.",
    "Records an internal course that has already started and its named lecturer. The assignment stays outside the job board and billing.",
  ],
  recordedTermsInvalid: [
    "Ein Bestandsauftrag benötigt eine interne Zuweisung und Auftragsbedingungen ohne Abrechnungsdaten.",
    "An existing assignment record requires internal allocation and terms without billing data.",
  ],
  recordedScheduleInvalid: [
    "Ein Bestandsauftrag benötigt mindestens einen bereits begonnenen Termin.",
    "An existing assignment record needs at least one session that has already started.",
  ],
  internalExistingTarget: [
    "Vorhandenen Auftrag auswählen",
    "Choose existing assignment",
  ],
  internalAutomaticTarget: [
    "Automatisch nach Dozentenkonto abgleichen",
    "Match by lecturer account automatically",
  ],
  internalParallelCopy: [
    "Als eigene parallele Durchführung importieren",
    "Import as a separate parallel course",
  ],
  batchReviewDuplicate: [
    "Als separaten Kurs prüfen",
    "Review as a separate course",
  ],
  batchSkipFile: ["Diese Datei überspringen", "Skip this file"],
  batchMatchedFiles_one: [
    "1 Datei mit vorhandenen Treffern",
    "1 file with existing matches",
  ],
  batchMatchedFiles: [
    "{{count}} Dateien mit vorhandenen Treffern",
    "{{count}} files with existing matches",
  ],
  batchSkipMatches: ["Alle Treffer überspringen", "Skip all matches"],
  batchResetMatches: ["Trefferauswahl zurücksetzen", "Reset match choices"],
  batchRepeatedTarget: [
    "Dieser Auftrag ist bereits für eine andere Datei ausgewählt. Wähle einen anderen Auftrag oder überspringe eine Datei.",
    "Another file already targets this assignment. Choose another assignment or skip one file.",
  ],
  batchParallelGroups: [
    "{{count}} Gruppen in dieser Auswahl haben denselben Namen, dasselbe Zielunternehmen und dieselben Termine. Prüfe, ob es getrennte Durchführungen sind.",
    "{{count}} groups in this selection have the same name, destination company and dates. Check whether they represent separate deliveries.",
  ],
  batchConfirmParallelGroups: [
    "Die aufgeführten Dateien sind getrennte Parallelgruppen",
    "The listed files are separate parallel groups",
  ],
  batchParallelBasePending: [
    "Der erste Auftrag dieser Parallelgruppe wurde noch nicht bestätigt. Prüfe den Treffer oder wiederhole den Import nach der Bestätigung.",
    "The first assignment in this parallel group has not been confirmed. Review the match or retry after confirmation.",
  ],
  batchRequestLimit: [
    "Das stündliche Auftragslimit ist erreicht. Bereits importierte Aufträge bleiben gespeichert. Wiederhole die offenen Importe später.",
    "The hourly assignment limit was reached. Completed imports remain saved. Retry the pending imports later.",
  ],
  batchCompanyTarget: [
    "Zielunternehmen für mehrere Dateien",
    "Destination company for multiple files",
  ],
  batchApplyCompany: [
    "Für ungeklärte Ziele übernehmen",
    "Apply to files without a destination",
  ],
  batchApplyCompanyAll: [
    "Für alle offenen Dateien übernehmen",
    "Apply to all remaining files",
  ],
  batchLecturerName: [
    "Zieldozentenkonto für mehrere Dateien",
    "Destination lecturer account for multiple files",
  ],
  batchLecturerGroup: [
    "Dateien für Dozentenzuweisung",
    "Files for lecturer assignment",
  ],
  batchLecturerGroupPrompt: ["Dateigruppe auswählen", "Choose a file group"],
  batchLecturerCompanyGroup: [
    "Zielunternehmen {{name}} ({{count}})",
    "Destination company {{name}} ({{count}})",
  ],
  batchLecturerCompanyGroupHint: [
    "Wähle ein Zielunternehmen, um die Dateiauswahl einzugrenzen.",
    "Choose a destination company to narrow the file selection.",
  ],
  batchLecturerGroupAll: [
    "Alle internen Aufträge ({{count}})",
    "All internal assignments ({{count}})",
  ],
  batchLecturerGroupAllAssignments: [
    "Alle vorbereiteten Zuweisungen ({{count}})",
    "All assignments with staffing options ({{count}})",
  ],
  batchLecturerGroupUnassigned: [
    "Ohne Dozentenzuordnung",
    "Without an assigned lecturer",
  ],
  batchApplyLecturer: [
    "Konto für Auswahl übernehmen ({{count}})",
    "Apply account to selected files ({{count}})",
  ],
  batchApplyLecturerAction: [
    "Dozentenkonto übernehmen",
    "Apply lecturer account",
  ],
  batchRowLecturer: ["Zieldozentenkonto", "Destination lecturer account"],
  batchPlatformLecturerHint: [
    "Aktive Dozentenkonten der Plattform. Die Auswahl ist unabhängig vom Zielunternehmen.",
    "Active lecturer accounts on the platform. Selection is independent of the destination company.",
  ],
  batchChooseLecturer: ["Dozentenkonto auswählen", "Choose a lecturer account"],
  batchLecturerSearch: ["Dozierende suchen", "Search lecturers"],
  batchLecturerFromFile: [
    "Zuordnung aus der Datei",
    "Use assignment from file",
  ],
  batchLecturerChooseGroup: [
    "Wähle zuerst eine Dateigruppe für die Dozentenzuweisung aus.",
    "Choose a file group for the lecturer assignment first.",
  ],
  batchLecturerLoading: [
    "Dozentenkonten werden geladen.",
    "Loading lecturer accounts.",
  ],
  batchLecturerLoadError: [
    "Die Dozentenkonten konnten nicht geladen werden.",
    "Lecturer accounts could not be loaded.",
  ],
  batchRetryLecturerRoster: ["Konten erneut laden", "Reload accounts"],
  batchMarketplaceLecturerEmpty: [
    "Für diese Auswahl gibt es keine passenden aktiven Konten. Suche nach einem anderen Namen oder prüfe die Dateigruppe.",
    "No active accounts match this selection. Search for another name or check the file group.",
  ],
  batchLecturerDuplicateName: [
    "{{name}} · Konto {{id}}",
    "{{name}} · Account {{id}}",
  ],
  internalPriceHelp: [
    "Prüfe das zugewiesene Konto und den Gesamtwert. Beim Bestätigen werden die Aufträge intern zugewiesen und die Preise direkt übernommen. Bestehende abweichende Preise bleiben geschützt.",
    "Review the account and total. Confirming assigns the orders internally and saves the prices. Existing different prices are protected.",
  ],
  internalPriceSaved: [
    "Interne Zuweisung und Auftragspreis bestätigt.",
    "Internal assignment and order price confirmed.",
  ],
  internalPriceSummary: [
    "Auftragswert {{amount}} · 100 % Plattform · persönliches Honorar 0 €",
    "Order value {{amount}} · 100% platform · personal fee €0",
  ],
  internalPriceExisting: [
    "Bei gleichem Unternehmen, Kurs, Terminen und Konto wird ein fehlender Preis ergänzt. Wähle einen freien künftigen Auftrag aus, um ihn zu besetzen. Bestehende Zuweisungen bleiben geschützt.",
    "Only a missing price can be added when company, course, schedule and account match. Select a vacant upcoming assignment to staff it. Existing assignments are protected.",
  ],
  internalPriceConflict: [
    "Für diesen Auftrag ist bereits ein anderer Preis gespeichert. Der bestehende Preis bleibt erhalten.",
    "A different price is already saved for this order. The existing price is unchanged.",
  ],
  internalPricePermission: [
    "Für diesen Import brauchst du die Berechtigung, Finanzen zu verwalten und Kundenpreise zu sehen.",
    "This import requires permission to manage finances and view gross prices.",
  ],
  internalPriceInvalid: [
    "Prüfe den internen Auftragspreis, das Unternehmen und die direkte Zuweisung.",
    "Check the internal order price, company and direct assignment.",
  ],
  internalAccountRequired: [
    "Das Konto aus der Datei ist nicht eindeutig. Wähle ein aktives Dozentenkonto aus.",
    "The account in the file could not be matched uniquely. Select an active lecturer account.",
  ],
  internalPriceApply: [
    "Zuweisung und Preise bestätigen und importieren",
    "Confirm assignment and prices and import",
  ],
  internalPriceTargets_one: ["1 Auftrag · {{name}}", "1 order · {{name}}"],
  internalPriceTargets: [
    "{{count}} Aufträge · {{name}}",
    "{{count}} orders · {{name}}",
  ],
  batchAssign: [
    "Importieren und Dozierende zuweisen",
    "Import and assign lecturers",
  ],
  batchStaffingImpact: [
    "{{assigned}} interne Aufträge werden den genannten Dozierenden zugewiesen. {{drafts}} weitere Dateien bleiben im Entwurf oder in den Vorlagen.",
    "{{assigned}} internal assignments go to the specified lecturers. {{drafts}} other files are saved as drafts or templates.",
  ],
  batchSaveDrafts: ["Alles als Entwurf importieren", "Import all as drafts"],
  batchImport: ["Fertige Dateien importieren", "Import ready files"],
  batchSubmitCompany: [
    "Kurse importieren und Aufträge einreichen",
    "Import courses and submit assignments",
  ],
  batchNextSelection: ["Nächste Dateien auswählen", "Select another batch"],
  batchRetry: [
    "Offene Importe erneut versuchen ({{count}})",
    "Retry unfinished imports ({{count}})",
  ],
  batchImportSession: [
    "Das Portal konnte die Sitzung für den Import nicht bestätigen. Prüfe das aktive Konto und melde dich bei Bedarf erneut an.",
    "The portal could not confirm the session for this import. Check the active account and sign in again if needed.",
  ],
  batchManagementAccess: [
    "Der Kursimport erfordert im internen Portal die Rolle Admin oder Management und das Recht zur Kursverwaltung. Für enthaltene Aufträge ist zusätzlich die Auftragsverwaltung erforderlich.",
    "Course imports require the admin or management role and course management permission in the internal portal. Importing offers also requires job management permission.",
  ],
  batchTopicsAccess: [
    "Zum Anlegen fehlender Themen benötigst du die Berechtigung zur Themenverwaltung. Lass die Themen vorab anlegen oder verwende vorhandene Einträge.",
    "Creating missing topics requires permission to manage the taxonomy. Ask a manager to add the topics first or use existing entries.",
  ],
  batchCourseAccess: [
    "Der Server hat das Anlegen der Kursvorlage oder des Termins abgelehnt. Prüfe das Zielunternehmen und die Kursrechte.",
    "The server denied creation of the course template or run. Check the target company and course permissions.",
  ],
  batchOfferAccess: [
    "Der Server hat den Auftrag abgelehnt. Prüfe die Auftragsrechte und bei Bruttopreisen die Berechtigung für Bruttobeträge oder eigene Kurspreise.",
    "The server denied the offer. Check job permissions and, for gross pricing, access to gross amounts or pricing for your own courses.",
  ],
  batchMaterialAccess: [
    "Der Server hat die Materialfreigabe abgelehnt. Prüfe, ob das Lernmanagement aktiv und die hochgeladene Datei für dein Konto freigegeben ist.",
    "The server denied material sharing. Check that the LMS is enabled and the uploaded file is cleared for your account.",
  ],
  batchImportAccess: [
    "Der Server hat den Zugriff verweigert. Prüfe das Zielunternehmen und die Importrechte. Falls beides stimmt, lass den Servereintrag zum Importzeitpunkt prüfen.",
    "The server denied access. Check the destination company and import permissions. If both are correct, have the server log checked for the time of the import.",
  ],
  batchImportUnavailable: [
    "Die Importfunktion ist auf dem Server nicht verfügbar. Prüfe, ob die Datenbankmigration zum CMS-Release eingespielt wurde.",
    "The import function is unavailable on the server. Check whether the database migration for this CMS release was applied.",
  ],
  batchReceiptUnavailable: [
    "Der frühere Importbeleg passt nicht mehr zum Ziel. Prüfe, ob der Kurs noch vorhanden ist und dir angezeigt wird.",
    "The earlier receipt no longer matches an accessible destination. Check whether the course still exists and is visible to you.",
  ],
  batchTargetsRemoved: [
    "Der frühere Import war erfolgreich, aber das Ziel wurde gelöscht. Du kannst diese Datei neu importieren.",
    "The earlier import succeeded, but its destination was deleted. You can import this file again.",
  ],
  batchTargetsPartial: [
    "Ein Teil des früheren Imports ist noch vorhanden. Prüfe den vorhandenen Kurs oder Auftrag, bevor du weitere Änderungen vornimmst.",
    "Part of the previous import still exists. Review the existing course or assignment before making more changes.",
  ],
  batchRestoreRemoved: [
    "Gelöschte Ziele neu importieren ({{count}})",
    "Import deleted destinations again ({{count}})",
  ],
  batchSupportCode: ["Fehlercode {{code}}.", "Error code {{code}}."],
  batchDuplicate: [
    "Gleicher Inhalt wie {{filename}}. Diese Datei wird übersprungen.",
    "Same content as {{filename}}. This file will be skipped.",
  ],
  batchSelectedAssignee: [
    "Gewähltes Dozentenkonto · {{name}}",
    "Selected lecturer account · {{name}}",
  ],
  batchFileAssignee: [
    "Zuweisung aus der Datei an {{name}}",
    "File specifies {{name}} for assignment",
  ],
  batchAwaitingResult: [
    "Serverbestätigung steht aus.",
    "Awaiting server confirmation.",
  ],
  batchPublishWithoutAssignee: [
    "Ohne direkte Zuweisung veröffentlichen",
    "Publish without direct assignment",
  ],
  batchShowDetails: ["Datei im Detail prüfen", "Review file details"],
  batchCloseDetails: ["Dateidetails schließen", "Close file details"],
  batchCheckingExisting: [
    "Vorhandene Kurse und Aufträge werden abgeglichen …",
    "Checking for existing courses and assignments…",
  ],
  batchExistingCheckFailed: [
    "Vorhandene Einträge konnten nicht geprüft werden. Wiederhole die Prüfung vor dem Import.",
    "Existing records could not be checked. Retry the check before importing.",
  ],
  batchLoadError: [
    "Die Mehrfachauswahl konnte nicht geöffnet werden.",
    "The batch review could not be opened.",
  ],
  batchFrameworkRequired: [
    "Für dieses Unternehmen fehlt ein gültiger Rahmenvertrag. Hinterlege ihn unter „Unternehmensverträge“ und wiederhole den Import.",
    "This company needs a valid framework agreement. Upload it under Company contracts and retry the import.",
  ],
  batchExistingConflict: [
    "Doppelter Kurs oder Auftrag. Der vorhandene Eintrag wurde erkannt und diese Datei übersprungen.",
    "Duplicate course or assignment. The existing record was detected and this file was skipped.",
  ],
  batchReviewExisting: ["Aktuellen Treffer prüfen", "Review current match"],
  batchExistingFound: [
    "Ein passender Eintrag ist vorhanden. Diese Datei wird übersprungen, wenn du keine weitere Kopie anlegst.",
    "A matching record already exists. This file is skipped unless you choose to create another copy.",
  ],
  batchCreateCopy: ["Weitere Kopie importieren", "Import another copy"],
  readFile: ["JSON-Datei wird geprüft …", "Checking JSON file…"],
  invalidFile: [
    "Diese Datei ist kein gültiges Luminovia-Paket. Prüfe das Format mit dem Beispieldownload oder Schema.",
    "This file is not a valid Luminovia package. Check its format against an example or the schema.",
  ],
  exampleKind: ["Beispiel wählen", "Choose an example"],
  exampleCourse: [
    "Kurs mit Terminen und Material",
    "Course with sessions and material",
  ],
  exampleTemplate: ["Kursvorlage mit Budget", "Course template with budget"],
  exampleMarketplace: [
    "Stellenanzeige ohne Kursverknüpfung",
    "Standalone marketplace listing",
  ],
  exampleOffer: [
    "Kursauftrag mit Dozentenzuweisung",
    "Course assignment with a named lecturer",
  ],
  examplePriced: [
    "Vor-Ort-Auftrag mit Vergütungspositionen",
    "On-site assignment with compensation components",
  ],
  exampleCompany: [
    "Interner Unternehmensauftrag",
    "Internal company assignment",
  ],
  downloadExample: ["JSON-Beispiel herunterladen", "Download JSON example"],
  schema: ["JSON-Schema", "JSON schema"],
  preview: ["Import prüfen", "Review import"],
  source: ["Datei", "File"],
  topics: ["Themen", "Topics"],
  unmatchedVenue: [
    "Ein Lernort passt nicht eindeutig zu einem aktiven Standort des ausgewählten Unternehmens. Wähle das passende Unternehmen oder prüfe die Lernorte im Paket.",
    "A venue does not match exactly one active site of the selected company. Choose the correct company or review the package venues.",
  ],
  invalidDeliveryPlan: [
    "Prüfe für jeden Termin die Durchführungsart und den Standort. Online-Zugangsdaten werden beim Export entfernt. Ergänze sie vor der Veröffentlichung im Zielportal.",
    "Review the delivery mode and venue for each session. Meeting credentials are removed on export. Add them in the destination portal before publishing.",
  ],
  unmatchedDeliverySession: [
    "Eine abweichende Durchführung gehört zu keinem eindeutigen Termin im Paket. Prüfe Start und Ende des Termins und der Abweichung.",
    "A delivery override does not match exactly one scheduled session in the package. Check both the session and override dates.",
  ],
  unmatchedTopics: [
    "Mindestens ein Thema lässt sich im Zielportal nicht eindeutig zuordnen. Prüfe Typ und beide Bezeichnungen. Neue Themen erlauben topic, tool oder language und bis zu 120 Zeichen pro Bezeichnung.",
    "At least one topic does not match exactly one active entry in the destination portal. Check the kind and both labels. New topics require topic, tool or language and up to 120 characters per label.",
  ],
  course: ["Kurs", "Course"],
  template: ["Kursvorlage", "Course template"],
  offer: ["Auftrag", "Assignment"],
  offerLocation: ["Lernort im Auftrag", "Assignment venue"],
  emptyOfferLocation: ["Kein Lernort angegeben", "No venue specified"],
  trainingComponents: [
    "Vergütungspositionen aus der Datei",
    "Compensation components in the file",
  ],
  examRequired: ["Klausur erforderlich", "Exam required"],
  timeZone: ["Zeitzone", "Time zone"],
  venue: ["Lernort", "Venue"],
  online: ["Online", "Online"],
  onsite: ["Vor Ort", "On-site"],
  hybrid: ["Hybrid", "Hybrid"],
  deliveryDetails: [
    "Durchführung und abweichende Termine",
    "Delivery and session overrides",
  ],
  deliveryMode: ["Format", "Format"],
  language: ["Unterrichtssprache", "Teaching language"],
  german: ["Deutsch", "German"],
  english: ["Englisch", "English"],
  meetingPlatform: ["Meeting-Plattform", "Meeting platform"],
  teams: ["Microsoft Teams", "Microsoft Teams"],
  zoom: ["Zoom", "Zoom"],
  meet: ["Google Meet", "Google Meet"],
  webex: ["Webex", "Webex"],
  other: ["Andere Plattform", "Other platform"],
  sessions: ["Kurstermine", "Course dates"],
  details: ["Beschreibung und Kursinhalt", "Description and course content"],
  description: ["Beschreibung", "Description"],
  syllabus: ["Kursinhalt", "Course content"],
  prerequisites: ["Vorkenntnisse", "Prerequisites"],
  budget: ["Planungsbudget", "Planning budget"],
  amount: ["Betrag", "Amount"],
  totalAmount: ["Gesamtbetrag", "Total amount"],
  scheduledTotalAmount: [
    "Gesamtbetrag aus Terminen",
    "Total calculated from sessions",
  ],
  invalidPriceQuantity: [
    "Die Abrechnungsmenge muss größer als null sein. Pausen müssen genau zu einem Termin passen. Zeitangaben dürfen höchstens sechs Nachkommastellen enthalten.",
    "The billable quantity must be greater than zero. Match each break to one exact session. Use at most six fractional digits in timestamps.",
  ],
  invalidPriceTotal: [
    "Der berechnete Gesamtbetrag muss zwischen 0,01 und 9.999.999.999,99 in der gewählten Währung liegen.",
    "The calculated total must be between 0.01 and 9,999,999,999.99 in the selected currency.",
  ],
  gross: ["Auftragspreis", "Assignment price"],
  net: ["Dozierendenhonorar", "Lecturer fee"],
  per_day: ["Pro Tag", "Per day"],
  per_hour: ["Pro Stunde", "Per hour"],
  per_teaching_unit: ["Pro Unterrichtseinheit", "Per teaching unit"],
  fixed_total: ["Pauschal", "Fixed total"],
  offerCompany: ["Nur eigene Dozierende", "Company lecturers only"],
  offerMarketplace: ["Stellenbörse", "Job board"],
  requiresContract: ["Vertrag erforderlich", "Contract required"],
  claimDeadline: ["Bewerbungsfrist", "Claim deadline"],
  material: ["Kursmaterial", "Course material"],
  report: ["Bericht", "Report"],
  files: ["Dateien und Sichtbarkeit", "Files and audiences"],
  all: ["Alle Kursrollen", "All course roles"],
  staff: ["Lehrteam", "Course staff"],
  client: ["Unternehmen", "Company"],
  participants: ["Teilnehmende", "Participants"],
  job_before: ["Vor verbindlicher Zuweisung", "Before confirmation"],
  job_after: ["Nach verbindlicher Zuweisung", "After confirmation"],
  noFiles: [
    "Dieser Kurs enthält keine eingebetteten Anhänge.",
    "This course has no embedded attachments.",
  ],
  company: ["Zielunternehmen", "Destination company"],
  sourceCompanyMatched: [
    "Quellunternehmen: {{company}}. Prüfe das vorgeschlagene Ziel.",
    "Source company: {{company}}. Review the suggested destination.",
  ],
  sourceCompanyAmbiguous: [
    "Für {{company}} gibt es mehrere Treffer. Wähle das passende Ziel aus.",
    "Several companies match {{company}}. Choose the correct destination.",
  ],
  sourceCompanyUnavailable: [
    "{{company}} ist hier nicht als aktives Unternehmen vorhanden. Wähle das passende Ziel aus.",
    "{{company}} is not an active company here. Choose the correct destination.",
  ],
  noDestinationAvailable: [
    "Für dieses Paket ist ein aktives Zielunternehmen erforderlich.",
    "This package requires an active destination company.",
  ],
  chooseCompany: ["Ziel auswählen", "Select a destination"],
  noCompany: ["Ohne Unternehmen", "Without a company"],
  needsOfferPermission: [
    "Für einen Auftrag im Paket ist die Auftragsverwaltung erforderlich.",
    "An assignment in this package requires assignment management permission.",
  ],
  publish: [
    "Auftrag beim Import veröffentlichen",
    "Publish assignment on import",
  ],
  publicationSource: [
    "Veröffentlichung in der Quelle",
    "Publication in the source",
  ],
  publicationPublished: ["Veröffentlicht", "Published"],
  publicationDraft: ["Entwurf", "Draft"],
  sourceAssignee: ["Dozierende Person in der Quelle", "Lecturer in the source"],
  assign: ["{{name}} direkt zuweisen", "Assign {{name}} directly"],
  assignHelp: [
    "Die Zuweisung setzt ein eindeutig passendes, berechtigtes Dozierendenkonto voraus.",
    "The assignment requires one matching, eligible lecturer account.",
  ],
  importedAssigned: [
    "JSON-Import abgeschlossen. Der Auftrag wurde veröffentlicht und zugewiesen.",
    "JSON import completed. The assignment was published and assigned.",
  ],
  yes: ["Ja", "Yes"],
  no: ["Nein", "No"],
  offline: [
    "Für den Import ist eine Internetverbindung erforderlich.",
    "An internet connection is required to import.",
  ],
  offerTerms: [
    "Auftragsbeschreibung und Bedingungen",
    "Assignment description and terms",
  ],
  publishNeedsMeeting: [
    "Der Besprechungslink ist privat und fehlt in der JSON-Datei. Importiere den Entwurf, ergänze im Kurs unter Durchführung den Link und veröffentliche danach den Auftrag.",
    "The private meeting link is excluded from JSON. Import a draft, add the link in the course delivery settings, then publish the job.",
  ],
  publishNeedsPrice: [
    "Für die Stellenbörse sind Preis und Auftragsbedingungen erforderlich.",
    "The job board requires pricing and assignment terms.",
  ],
  publishHelp: [
    "Die Ausschreibung wird nach dem Import für die ausgewählte Zielgruppe sichtbar.",
    "The opening becomes visible to the selected audience after import.",
  ],
  reviewConfirmation: [
    "Ich habe Inhalt, Sichtbarkeit und Ziel des Imports geprüft.",
    "I reviewed the contents, visibility and destination of this import.",
  ],
  importAsDraft: ["Als Entwurf importieren", "Import as draft"],
  importTemplate: ["Vorlage importieren", "Import template"],
  importAndPublish: [
    "Importieren und Auftrag veröffentlichen",
    "Import and publish assignment",
  ],
  importing: ["JSON-Import läuft …", "Importing JSON…"],
  importError: [
    "Der Import konnte noch nicht bestätigt werden. Erneut versuchen setzt denselben Import mit den geprüften Angaben fort.",
    "The import has not been confirmed. Retry continues the same import with the reviewed details.",
  ],
  retry: ["Erneut versuchen", "Retry"],
  reviewAgain: ["Angaben erneut prüfen", "Review details again"],
  unavailableDestination: [
    "Gewähltes Unternehmen nicht mehr verfügbar",
    "Selected company is no longer available",
  ],
  assigneeNotFound: [
    "Der Name passt zu keinem eindeutigen, aktiven Dozierendenkonto. Du kannst den Auftrag ohne direkte Zuweisung importieren.",
    "The name does not match exactly one active lecturer account. You can import the assignment without assigning a lecturer immediately.",
  ],
  assigneePrerequisites: [
    "Für die Unterrichtstermine fehlt ein gültiger persönlicher Vertrag oder ein freigegebener Lebenslauf. Prüfe die Unterlagen der ausgewählten Lehrkraft.",
    "A personal contract covering the teaching dates or an approved CV is missing. Check the selected lecturer’s documents.",
  ],
  assigneeScheduleConflict: [
    "Mindestens ein Termin überschneidet sich mit einem vorhandenen Termin der ausgewählten Lehrkraft.",
    "At least one session overlaps an existing appointment for the selected lecturer.",
  ],
  batchMissingLecturerDocuments: [
    "{{count}} Zuweisungen brauchen einen gültigen Vertrag für die Unterrichtstermine und einen freigegebenen Lebenslauf. Bereits importierte Kurse bleiben gespeichert.",
    "{{count}} assignments require a valid contract for the teaching dates and an approved CV. Completed imports are saved.",
  ],
  assigneeIneligible: [
    "Die direkte Zuweisung ist für dieses Konto oder diese Termine nicht möglich. Prüfe Verfügbarkeit und Voraussetzungen oder importiere ohne direkte Zuweisung.",
    "This account cannot be assigned directly for these dates. Check availability and requirements, or import without a direct assignment.",
  ],
  invalidDeadline: [
    "Die Bewerbungsfrist muss in der Zukunft und spätestens beim ersten Unterrichtstermin liegen. Korrigiere claim_deadline in der JSON-Datei oder entferne das Feld für die Standardfrist.",
    "The claim deadline must be in the future and no later than the first session. Correct claim_deadline in the JSON file or remove it to use the default.",
  ],
  invalidOfferSchedule: [
    "Der erste Unterrichtstermin des Auftrags liegt in der Vergangenheit. Trage für den neuen Auftrag künftige Termine in der JSON-Datei ein.",
    "The first session has already started. Enter future dates in the JSON file to create the new assignment.",
  ],
  invalidOfferLocation: [
    "Ein eigener Lernort im Auftrag ist nur für einen verknüpften Vor-Ort-Kurs möglich. Verwende eine Ortsangabe ohne Zugangslinks oder Codes.",
    "A separate assignment venue requires a linked on-site course. Enter a public venue without access links or codes.",
  ],
  invalidCompensationPricing: [
    "Vergütungspositionen benötigen einen Auftrag mit Unternehmenspreis und Provisionsmodell.",
    "Compensation components require a gross-priced assignment with a commission model.",
  ],
  unmatchedCompensationSession: [
    "Eine Vergütungsposition oder Pause passt zu keinem eindeutigen Termin. Gleiche die Start- und Endzeiten mit dem Terminplan ab.",
    "A compensation component or break does not match exactly one session. Match its start and end times to the schedule.",
  ],
  unmatchedCompensationDelivery: [
    "Die Vor-Ort-Termine weichen von der Vergütungsplanung ab. Gleiche Durchführung und Vergütungspositionen im Paket ab.",
    "The on-site sessions differ from the compensation plan. Match delivery and compensation settings in the package.",
  ],
  imported: ["JSON-Import abgeschlossen.", "JSON import completed."],
  importedPublished: [
    "JSON-Import abgeschlossen. Der Auftrag wurde veröffentlicht.",
    "JSON import completed. The assignment was published.",
  ],
  openCourse: ["Kurs öffnen", "Open course"],
  openTemplate: ["Vorlage öffnen", "Open template"],
  openOffer: ["Auftrag öffnen", "Open assignment"],
  nextImport: ["Weitere JSON-Datei importieren", "Import another JSON file"],
  export: ["JSON exportieren", "Export JSON"],
  exportOffer: [
    "Auftrag als Importdatei exportieren",
    "Export importable assignment",
  ],
  exportDescription: [
    "Erstelle ein übertragbares Paket für {{title}}.",
    "Create a portable package for {{title}}.",
  ],
  includeBudget: ["Planungsbudget einschließen", "Include planning budget"],
  includeAssignee: [
    "Namen der zugewiesenen Person einschließen",
    "Include the assigned lecturer's name",
  ],
  includeAssigneeHelp: [
    "Bei internen Aufträgen enthält der Export mit Finanzberechtigung auch den gespeicherten Kundenpreis. Bestätige das Konto beim Import.",
    "For internal orders, the saved customer price is included with finance permission. Confirm the account on import.",
  ],
  includeLinkedBudget: [
    "Planungsbudget des verknüpften Kurses einschließen, falls vorhanden",
    "Include the linked course’s planning budget, if present",
  ],
  includeOfferFiles: [
    "Freigegebene Auftrags- und Kursdateien einschließen",
    "Include shared assignment and course files",
  ],
  includeFiles: [
    "Freigegebene Kursdateien einschließen",
    "Include shared course files",
  ],
  exportOmissions: [
    "Das Paket enthält die Kursplanung. Ein mitgeführter Auftrag wird nur über die Auftragsansicht exportiert. Planungsbudget und Kursdateien kannst du hinzufügen.",
    "The package includes the course plan. Export a linked assignment from its own view. You can include the planning budget and course files.",
  ],
  offerExportContents: [
    "Das Paket enthält Auftragsdaten, Bedingungen und bei einem abrechenbaren Auftrag die Preisangaben. Konten, Vertragsdokumente und Abrechnungsdaten bleiben im Portal.",
    "The package includes assignment details, terms and pricing for billable assignments. Accounts, contract documents and billing records stay in the portal.",
  ],
  exporting: ["JSON-Export wird vorbereitet …", "Preparing JSON export…"],
  exported: [
    "Die JSON-Datei wurde zum Download bereitgestellt.",
    "The JSON file is ready to download.",
  ],
  splitScheduleExport: [
    "Dieser historische Auftrag enthält andere Termine als der verknüpfte Kurs. Den vollständigen Kurs kannst du aus der Kursansicht exportieren.",
    "This historical assignment has a different schedule from the linked course. You can export the complete course from its course view.",
  ],
  companyPricingExport: [
    "Dieser historische Auftrag kombiniert interne Besetzung und individuelle Preise. Verwende die JSON-Planung am Auftrag, um die vorhandenen Daten zu exportieren.",
    "This historical assignment combines internal staffing and custom pricing. Use JSON planning on the assignment to export its current values.",
  ],
  exportError: [
    "Der Export konnte nicht abgeschlossen werden. Prüfe die Verbindung und deine Berechtigung und versuche es erneut.",
    "The export could not be completed. Check your connection and permissions and try again.",
  ],
  exportSupport: ["Exportproblem melden", "Report an export issue"],
  catalogueExportTitle: [
    "Kurse als JSON exportieren",
    "Export courses as JSON",
  ],
  catalogueExportDescManagement: [
    "Exportiere Kurse, Entwürfe, Vorlagen und optional Aufträge als strukturierte JSON-Datei.",
    "Export courses, drafts, templates and optionally assignments as a structured JSON file.",
  ],
  catalogueExportDescCompany: [
    "Exportiere die aktiven Kurse, Entwürfe und Vorlagen deiner Unternehmen ohne Preis- oder Auftragsdaten.",
    "Export active courses, drafts and templates for your companies without pricing or assignment data.",
  ],
  catalogueExportDescLecturer: [
    "Exportiere eine reduzierte Übersicht der Kurse, denen du verbindlich zugewiesen bist.",
    "Export a redacted overview of the courses you are confirmed to teach.",
  ],
  catalogueExportDescMixed: [
    "Exportiere aktive Daten deiner Unternehmen sowie eine reduzierte Übersicht eigener Lehraufträge.",
    "Export active data for your companies and a redacted overview of courses you teach.",
  ],
  catalogueExportMode: ["Auswahlmodus", "Selection mode"],
  catalogueExportModeFiltered: ["Nach Filtern auswählen", "Select by filters"],
  catalogueExportModeManual: [
    "Einzelne Kurse auswählen",
    "Select individual courses",
  ],
  catalogueExportApplyPageFilters: [
    "Aktuelle Seitenfilter übernehmen",
    "Apply current page filters",
  ],
  catalogueExportStatus: ["Status", "Status"],
  catalogueExportStatusAll: ["Alle aktiven Kurse", "All active courses"],
  catalogueExportStatusAllWithArchived: [
    "Alle inkl. Archiv",
    "All incl. archived",
  ],
  catalogueExportStatusUnpublished: [
    "Entwürfe und unveröffentlicht",
    "Drafts and unpublished",
  ],
  catalogueExportStatusOpenOffer: ["Offene Ausschreibungen", "Open offers"],
  catalogueExportStatusFilledOffer: ["Vergebene Kurse", "Assigned courses"],
  catalogueExportStatusPublished: [
    "Veröffentlichte Aufträge",
    "Published offers",
  ],
  catalogueExportStatusClosedOffer: [
    "Abgeschlossene Ausschreibungen",
    "Closed offers",
  ],
  catalogueExportStatusArchived: [
    "Nur archivierte Kurse",
    "Archived courses only",
  ],
  catalogueExportCompany: ["Unternehmen", "Company"],
  catalogueExportAllCompanies: ["Alle Unternehmen", "All companies"],
  catalogueExportLecturer: ["Dozierende", "Lecturer"],
  catalogueExportAllLecturers: ["Alle Dozierenden", "All lecturers"],
  catalogueExportSearch: ["Suche", "Search"],
  catalogueExportSearchPlaceholder: [
    "Titel, Beschreibung oder Ort",
    "Title, description or venue",
  ],
  catalogueExportSelectVisible: ["Sichtbare auswählen", "Select visible"],
  catalogueExportClearSelection: ["Auswahl leeren", "Clear selection"],
  catalogueExportNoCandidates: [
    "Keine passenden Kurse gefunden.",
    "No matching courses found.",
  ],
  catalogueExportNoTemplates: [
    "Keine passenden Vorlagen gefunden.",
    "No matching templates found.",
  ],
  catalogueExportContents: ["Exportinhalt", "Export contents"],
  catalogueExportIncludeCourses: ["Kurse einschließen", "Include courses"],
  catalogueExportIncludeTemplates: [
    "Kursvorlagen einschließen",
    "Include course templates",
  ],
  catalogueExportIncludeOffers: [
    "Auftragsdaten einschließen",
    "Include assignment details",
  ],
  catalogueExportIncludeOffersHelp: [
    "Exportiert verknüpfte nicht archivierte Aufträge mit ihren Bedingungen und ggf. Preisdaten.",
    "Exports linked non-archived assignments with their terms and pricing where available.",
  ],
  catalogueExportIncludeBudget: [
    "Planungsbudget einschließen",
    "Include planning budget",
  ],
  catalogueExportIncludeMaterials: [
    "Freigegebene Dateien einbetten (max. 24 MiB gesamt)",
    "Embed shared files (max. 24 MiB total)",
  ],
  catalogueExportIncludeAssignee: [
    "Zugewiesene Dozierende einschließen",
    "Include assigned lecturers",
  ],
  catalogueExportCoursesHeading: ["Kurse ({{count}})", "Courses ({{count}})"],
  catalogueExportTemplatesHeading: [
    "Kursvorlagen ({{count}})",
    "Course templates ({{count}})",
  ],
  catalogueExportSummary: [
    "Auswahl: {{courses}} Kurse · {{templates}} Vorlagen",
    "Selection: {{courses}} courses · {{templates}} templates",
  ],
  catalogueExportSummaryLecturer: [
    "Auswahl: {{courses}} Kurse",
    "Selection: {{courses}} courses",
  ],
  catalogueExportLoading: [
    "Kursdaten werden geladen …",
    "Loading course data…",
  ],
  catalogueExportProgress: [
    "Exportiere Element {{current}} von {{total}} …",
    "Exporting item {{current}} of {{total}}…",
  ],
  catalogueExportDone: [
    "Export abgeschlossen: {{courses}} Kurse und {{templates}} Vorlagen gespeichert ({{filename}}).",
    "Export complete: {{courses}} courses and {{templates}} templates saved ({{filename}}).",
  ],
  catalogueExportDoneWithSkipped: [
    "Export abgeschlossen: {{courses}} Kurse, {{templates}} Vorlagen gespeichert, {{skipped}} nicht verfügbare Einträge übersprungen ({{filename}}).",
    "Export complete: {{courses}} courses, {{templates}} templates saved, {{skipped}} unavailable entries skipped ({{filename}}).",
  ],
  catalogueExportEmptyError: [
    "Für die gewählte Auswahl sind keine exportierbaren Einträge mehr verfügbar.",
    "No exportable items are currently available for this selection.",
  ],
  catalogueExportMaterialLimit: [
    "Die eingebetteten Dateien überschreiten zusammen das Limit von 24 MiB. Deaktiviere die Dateieinbettung oder reduziere die Auswahl.",
    "Embedded files exceed the combined 24 MiB limit. Disable file embedding or select fewer items.",
  ],
  catalogueExportOffline: [
    "Für den Export ist eine Internetverbindung erforderlich.",
    "An internet connection is required to export.",
  ],
  catalogueExportNoDate: ["Ohne Termin", "Unscheduled"],
  catalogueExportNoCompany: ["Ohne Unternehmen", "No company"],
  catalogueExportTemplateArchived: ["Archiviert", "Archived"],
  catalogueExportAction: ["Export starten", "Start export"],
  catalogueExportCourseViewBadge: [
    "Reduzierte Kursansicht",
    "Redacted course view",
  ],
} as const;

for (const [index, locale] of ["de", "en"].entries())
  i18n.addResourceBundle(
    locale,
    "courseJsonTransfer",
    Object.fromEntries(
      Object.entries(labels).map(([key, text]) => [key, text[index]]),
    ),
    true,
    true,
  );
