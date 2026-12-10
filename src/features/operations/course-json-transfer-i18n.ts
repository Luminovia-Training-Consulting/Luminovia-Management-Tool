/** Labels for the portal's reviewed JSON transfer and scoped downloads in both languages. */
import i18n from "../../lib/i18n";

const labels = {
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
    "Importiere eine Kursvorlage oder einen Kursentwurf für dein Unternehmen. Ein Auftrag wird zur Prüfung eingereicht.",
    "Import a template or course draft for your company. An assignment request is submitted for review.",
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
    "Wähle eine Luminovia-JSON-Datei und prüfe Inhalt und Ziel vor dem Import.",
    "Choose a Luminovia JSON file and review its contents and destination before importing.",
  ],
  chooseFile: ["JSON-Datei auswählen", "Choose JSON file"],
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
  unmatchedDeliverySession: [
    "Eine abweichende Durchführung gehört zu keinem eindeutigen Termin im Paket. Prüfe Start und Ende des Termins und der Abweichung.",
    "A delivery override does not match exactly one scheduled session in the package. Check both the session and override dates.",
  ],
  unmatchedTopics: [
    "Mindestens ein Thema lässt sich im Zielportal nicht eindeutig zuordnen. Vergleiche die Themen des Pakets mit dem aktiven Themenkatalog.",
    "At least one topic does not match exactly one active entry in the destination portal. Compare the package topics with its active catalogue.",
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
    "Das Paket enthält keine Dateien.",
    "The package contains no files.",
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
  offline: [
    "Für den Import ist eine Internetverbindung erforderlich.",
    "An internet connection is required to import.",
  ],
  offerTerms: [
    "Auftragsbeschreibung und Bedingungen",
    "Assignment description and terms",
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
    "Im Zielportal kann ein berechtigtes, eindeutig passendes Konto separat zugewiesen werden.",
    "An authorised matching account can be assigned separately in the destination portal.",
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
