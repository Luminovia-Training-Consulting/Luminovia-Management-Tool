/**
 * DE/EN UI resources for the commercial namespace. Module import registers these strings with
 * i18next; authored business content is not translated.
 */
import i18n from "../../lib/i18n";

const pairs: Record<string, [string, string]> = {
  openFinanceAssignment: ["Auftrag öffnen", "Open assignment"],
  personalConfirmedWork: [
    "Meine bestätigten Aufträge",
    "My confirmed assignments",
  ],
  personalConfirmedWorkBasis: [
    "Der erste Kurstermin bestimmt den Zeitraum. Angezeigt wird das gesamte vereinbarte Honorar je Währung.",
    "The first course date determines the period. Your full agreed fee is shown by currency.",
  ],
  personalConfirmedBillableCount: [
    "Bestätigte Aufträge mit Honorar",
    "Confirmed assignments with a fee",
  ],
  personalConfirmedFee: [
    "Vereinbartes Honorar ({{currency}})",
    "Agreed fee ({{currency}})",
  ],
  personalFeeUnavailable: [
    "Vereinbarte Honorare konnten nicht geladen werden.",
    "Agreed fees could not be loaded.",
  ],
  personalFeePeriod: ["Zeitraum", "Date range"],
  personalFeePeriodAll: ["Alle Zeiträume", "All dates"],
  personalFeePeriod90: ["Nächste 90 Tage", "Next 90 days"],
  personalFeeCalendarYear: ["Kalenderjahr {{year}}", "Calendar year {{year}}"],
  personalInvoiceSummary: ["Rechnungen und Zahlungen", "Invoices and payments"],
  personalInvoiceSummaryBasis: [
    "Rechnungsbeträge, offene Beträge und erfasste Zahlungen für alle sichtbaren Zeiträume.",
    "Invoiced and outstanding amounts and recorded payments across all visible periods.",
  ],
  personalInternalWorkDetails: [
    "Interne Kurse und Termine",
    "Internal courses and dates",
  ],
  internalFinanceAssignments: [
    "Bestätigte interne Durchführungen",
    "Confirmed internal courses",
  ],
  internalFinanceAssignmentsHint: [
    "Interne Honorare werden außerhalb der Rechnungsstellung im Portal abgerechnet.",
    "Internal fees are settled outside portal invoicing.",
  ],
  financeCourseDates: ["Kurstermine", "Course dates"],
  internalCoursePriceTitle: ["Preis und Aufteilung", "Price and allocation"],
  internalPersonal: ["Dozierendenhonorar", "Personal fee"],
  internalFeeTitle: ["Dozierendenhonorar", "Instructor fee"],
  internalFeeFixed: ["Pauschale für den Kurs", "Flat course fee"],
  internalFeeInvalidPercent: [
    "Gib einen Anteil von 0 bis 100 % mit höchstens zwei Nachkommastellen ein.",
    "Enter a percentage from 0 to 100 with up to two decimal places.",
  ],
  internalFeeInvalidRate: [
    "Gib einen Honorarsatz von 0 bis 1.000.000 mit höchstens zwei Nachkommastellen ein.",
    "Enter a fee rate from 0 to 1,000,000 with up to two decimal places.",
  ],
  internalFeeOverBudget: [
    "Das Honorar von {{fee}} übersteigt den Gesamtpreis von {{price}}. Prüfe den Honorarsatz oder den Preis.",
    "The fee of {{fee}} exceeds the total price of {{price}}. Check the fee rate or the price.",
  ],
  internalFeeInvalidSchedule: [
    "Für diese Honorargrundlage werden gültige Kurstermine benötigt. Prüfe die Termine oder wähle eine Pauschale.",
    "This fee basis requires valid session dates. Check the dates or choose a flat fee.",
  ],
  internalPriceInvalidRate: [
    "Gib einen Preis von 0,01 bis 1.000.000 mit höchstens zwei Nachkommastellen ein.",
    "Enter a price from 0.01 to 1,000,000 with up to two decimal places.",
  ],
  internalPriceInvalidTotal: [
    "Der berechnete Gesamtpreis muss zwischen 0,01 und 1.000.000 liegen.",
    "The calculated total must be between 0.01 and 1,000,000.",
  ],
  internalFeeBasis: ["Honorargrundlage", "Fee basis"],
  internalFeeRate: ["Honorarsatz", "Fee rate"],
  internalFeePercentage: [
    "Prozent vom Kundenpreis",
    "Percentage of customer price",
  ],
  internalFeePreview: [
    "Dozierendenhonorar {{personal}} · Plattformanteil {{platform}}",
    "Instructor fee {{personal}} · Platform share {{platform}}",
  ],
  internalPlatform: ["Plattformanteil", "Platform share"],
  internalUnits: ["UE pro Tag (optional)", "Units per day (optional)"],
  internalPause: ["Pause je Termin in Minuten", "Break per session in minutes"],
  internalPriceBasis: ["Preisgrundlage", "Price basis"],
  internalPriceFixed: ["Gesamtpreis", "Total price"],
  internalPriceDay: ["Pro Kurstag", "Per teaching day"],
  internalPriceHour: ["Pro Stunde", "Per hour"],
  internalMaxUnits: [
    "Maximale UE pro Tag (optional)",
    "Maximum units per day (optional)",
  ],
  internalQuantityUnit: ["UE", "teaching units"],
  internalQuantityDay_one: ["Kurstag", "day"],
  internalQuantityDay_other: ["Kurstage", "days"],
  internalQuantityHour_one: ["Stunde", "hour"],
  internalQuantityHour_other: ["Stunden", "hours"],
  internalBreakTarget: [
    "Termin für die Pause ({{zone}})",
    "Break session ({{zone}})",
  ],
  internalBreakSession: ["{{number}} · {{date}}", "{{number}} · {{date}}"],
  internalBreakHint: [
    "Feste UE pro Tag, eine Pause in Minuten und einzelne Pausenzeiten können nur jeweils einzeln verwendet werden.",
    "Use only one of fixed units per day, a break in minutes or individual break times.",
  ],
  internalBreakStart: ["Beginn der Pause", "Break start"],
  internalBreakEnd: ["Ende der Pause", "Break end"],
  internalBreakAdd: ["Pause hinzufügen", "Add break"],
  internalBreakRemove: ["Pause entfernen", "Remove break"],
  internalPriceUnit: ["Pro Unterrichtseinheit", "Per teaching unit"],
  internalSavedPrice: ["Gespeicherter Gesamtpreis", "Saved total"],
  internalPriceTotal: ["Gesamtpreis", "Total price"],
  internalPriceRate: ["Preis je Einheit", "Price per unit"],
  internalPriceCalculated: [
    "{{quantity}} {{unit}} · Gesamtpreis {{amount}}",
    "{{quantity}} {{unit}} · Total price {{amount}}",
  ],
  internalPriceMissingSchedule: [
    "Prüfe Preis und Termine. Pausen müssen innerhalb des Termins liegen und dürfen sich nicht überschneiden. Teile Termine über Mitternacht für Pausenfenster oder ein zeitbasiertes Tageslimit auf.",
    "Check the rate and dates. Breaks must fit the session and must not overlap. Split overnight sessions before adding break windows or a time-based daily limit.",
  ],
  internalPriceUnitHint: [
    "Leer lassen für die Berechnung nach Termindauer abzüglich Pausen (45 Minuten je UE). Eine feste UE-Zahl gilt bereits netto.",
    "Leave blank to use scheduled time less breaks (45 minutes per unit). Explicit units already exclude breaks.",
  ],
  internalCoursePriceMissing: ["Nicht hinterlegt", "Not recorded"],
  internalCoursePriceSave: [
    "Preis und Honorar speichern",
    "Save price and fee",
  ],
  internalCoursePriceSaved: [
    "Preis und Honorar gespeichert.",
    "Price and fee saved.",
  ],
  internalCoursePriceImport: [
    "Kundenpreise nach Zeitraum erfassen",
    "Enter customer prices by date",
  ],
  internalCoursePriceImportHint: [
    "Der erste Kurstermin bestimmt den Preis. Bereits eingetragene abweichende Preise bleiben geschützt.",
    "The first course date determines the price. Existing prices with a different value are protected.",
  ],
  internalCoursePricePeriods: [
    "Preiszeiträume als JSON",
    "Price periods as JSON",
  ],
  internalCoursePricePeriodNumber: ["Zeitraum {{number}}", "Period {{number}}"],
  internalCoursePriceFrom: ["Von", "From"],
  internalCoursePriceThrough: ["Bis", "Through"],
  internalCoursePriceAmount: ["Kundenpreis", "Customer price"],
  internalCoursePriceAddPeriod: ["Zeitraum hinzufügen", "Add period"],
  internalCoursePriceRemovePeriod: ["Zeitraum entfernen", "Remove period"],
  internalCoursePriceJsonOptional: ["JSON einfügen", "Paste JSON"],
  internalCoursePriceApplySingle: [
    "Preis für einen Auftrag speichern",
    "Save price for one assignment",
  ],
  internalCoursePriceNoMatch: [
    "Kein Kurs im aktuellen Filter beginnt in diesen Zeiträumen.",
    "No course in the current selection starts within these periods.",
  ],
  internalCoursePriceForm: [
    "Zeiträume im Formular eingeben",
    "Enter periods in the form",
  ],
  internalCoursePriceInvalid: [
    "Prüfe die Beträge und Datumsangaben. Zeiträume dürfen sich nicht überschneiden.",
    "Check amounts and dates. Periods must not overlap.",
  ],
  internalCoursePriceApply: [
    "Kundenpreise für {{count}} Aufträge speichern",
    "Save customer prices for {{count}} assignments",
  ],
  internalCoursePriceImportError: [
    "Die Preise konnten nicht gespeichert werden. Prüfe, ob ein Auftrag bereits einen anderen Kundenpreis hat.",
    "The prices could not be saved. Check whether an assignment already has a different customer price.",
  ],
  internalCoursePricesSaved: [
    "{{count}} Kundenpreise gespeichert.",
    "{{count}} customer prices saved.",
  ],
  noDocument: [
    "Für diesen älteren Eintrag ist noch keine geprüfte PDF-Fassung hinterlegt.",
    "This older record has no checked PDF version yet.",
  ],
  invoiceBasis: [
    "Vergütung aus angenommenen Aufträgen; keine Steuerberechnung.",
    "Compensation from accepted assignments; no tax calculation.",
  ],
  voidPayment: ["Zahlungseintrag stornieren", "Void payment record"],
  voidReason: ["Grund der Stornierung", "Reason for voiding"],
  voidHint: [
    "Korrigiere einen irrtümlichen Zahlungseintrag. Der Verlauf bleibt erhalten. Es wird keine Bankbewegung ausgelöst.",
    "Correct an erroneous payment record. Its history is retained. This does not initiate a bank transaction.",
  ],
  voided: ["Storniert", "Voided"],
  dates: ["Zeitraum", "Dates"],
  details: ["Rechnungsdetails", "Invoice details"],
  maxClaims: [
    "Bis zu 50 Aufträge pro Rechnung.",
    "Up to 50 assignments per invoice.",
  ],

  contracts: ["Verträge", "Contracts"],
  adminContractsIntro: [
    "Verträge von Dozierenden hinterlegen, verwalten und Empfangsbestätigungen einsehen.",
    "Register and manage lecturer contracts and view receipt acknowledgements.",
  ],
  contractsIntro: [
    "Deine ausgeführten Verträge und Ergänzungen – nachvollziehbar nach Version und Dokument.",
    "Your executed contracts and addenda, with a clear version and document history.",
  ],
  allPeople: ["Alle Dozierenden anzeigen", "Show all lecturers"],
  ownOnly: ["Meine Unterlagen", "My documents"],
  register: ["Ausgeführten Vertrag hinterlegen", "Register executed contract"],
  registerHint: [
    "Lade einen unterschriebenen Vertrag hoch oder prüfe eine vorhandene PDF. Mit der Freischaltung gilt der Vertrag für den angegebenen Zeitraum.",
    "Upload a signed agreement or review a pending PDF. Approval activates the agreement for the specified period.",
  ],
  chooseContractInstead: ["Vorhandene PDF auswählen", "Choose existing PDF"],
  uploadContractInstead: ["Neue PDF hochladen", "Upload new PDF"],
  contractCandidate: ["Hochgeladene Vertragsdatei", "Uploaded contract file"],
  pendingReview: [
    "Vertragsdateien zur Prüfung · {{count}}",
    "Contract files awaiting review · {{count}}",
  ],
  reviewPdf: ["PDF zur Prüfung herunterladen", "Download PDF for review"],
  contractCandidateHint: [
    "Hier stehen nur noch nicht freigeschaltete PDFs. Prüfe Unterschrift und Gültigkeit vor der Freischaltung.",
    "Only pending PDFs appear here. Check the signature and validity period before approval.",
  ],
  selectContractCandidate: ["Datei auswählen", "Select a file"],
  person: ["Dozent:in", "Lecturer"],
  selectPerson: ["Person auswählen", "Choose a person"],
  title: ["Titel", "Title"],
  kind: ["Art", "Type"],
  master: ["Rahmenvertrag", "Master contract"],
  addendum: ["Ergänzung", "Addendum"],
  parent: ["Zugehöriger Vertrag", "Parent contract"],
  selectParent: ["Vertrag auswählen", "Choose a contract"],
  effective: ["Gültig ab", "Effective from"],
  expires: ["Gültig bis", "Expires at"],
  noExpiry: ["Kein Ablaufdatum", "No expiry date"],
  zone: ["Zeitzone", "Time zone"],
  contractPdf: ["Ausgeführter Vertrag als PDF", "Executed contract PDF"],
  pdfHint: [
    "PDF · maximal 100 MiB · Freigabe nach Formatprüfung und gegebenenfalls Malware-Prüfung",
    "PDF · up to 100 MiB · available after format validation and any configured malware scan",
  ],
  dropPdf: [
    "Oder eine unterschriebene PDF hier ablegen.",
    "Or drop an executed PDF here.",
  ],
  dropInvoicePdf: [
    "Oder eine Rechnungs-PDF hier ablegen.",
    "Or drop an invoice PDF here.",
  ],
  uploading: [
    "PDF wird hochgeladen und geprüft … {{progress}} %",
    "Uploading and checking PDF … {{progress}}%",
  ],
  uploadFailed: [
    "Das PDF wurde nicht hochgeladen oder freigegeben. Prüfe Dateityp, Größe und Verbindung und versuche es erneut.",
    "The PDF was not uploaded or approved. Check its type, size and connection and retry.",
  ],
  uploadScannerUnavailable: [
    "Die Sicherheitsprüfung für Dateien ist derzeit nicht erreichbar. Bitte versuche es später erneut.",
    "The file security scanner is currently unavailable. Please try again later.",
  ],
  uploadScanRejected: [
    "Die Datei wurde von der Sicherheitsprüfung abgelehnt und nicht gespeichert.",
    "The file was rejected by the security scan and was not saved.",
  ],
  uploadAccessDenied: [
    "Dir fehlt die Berechtigung zum Hochladen dieser Datei.",
    "You do not have permission to upload this file.",
  ],
  uploadFileSize: [
    "Die Datei ist zu groß oder leer. Bitte wähle eine PDF bis maximal 100 MiB.",
    "The file is too large or empty. Please choose a PDF up to 100 MiB.",
  ],
  uploadUnsupportedType: [
    "Es werden nur PDF-Dateien (.pdf) akzeptiert.",
    "Only PDF files (.pdf) are accepted.",
  ],
  uploadAccountChanged: [
    "Dein Konto wurde gewechselt. Bitte lade die Seite neu und versuche es erneut.",
    "Your account changed. Please reload the page and try again.",
  ],
  fileReady: ["PDF geprüft und bereit.", "PDF checked and ready."],
  profileContract: ["Mein Vertrag", "My contract"],
  contractHistory: ["Vertragsverlauf", "Contract history"],
  ownContractFiles: ["Eigene Vertragsdateien", "Your contract files"],
  ownContractFilesIntro: [
    "Management oder Administration prüft deinen hochgeladenen Vertrag und schaltet ihn frei. Für die Auftragsübernahme brauchst du außerdem einen Lebenslauf im Profil und freie Termine.",
    "Management or administration reviews and activates your uploaded agreement. To accept assignments, you also need a CV in your profile and availability on all dates.",
  ],
  ownContractUpload: ["Eigenen Vertrag hochladen", "Upload your contract"],
  registerSave: [
    "Vertrag prüfen und freischalten",
    "Review and activate contract",
  ],
  saved: ["Gespeichert.", "Saved."],
  failed: [
    "Die Änderung wurde nicht bestätigt. Bitte prüfe die Eingaben und versuche es erneut.",
    "The change was not confirmed. Check your input and try again.",
  ],
  active: ["Aktiv", "Active"],
  expired: ["Abgelaufen", "Expired"],
  setActive: ["Vertrag aktivieren", "Activate contract"],
  setExpired: ["Vertrag als abgelaufen markieren", "Mark contract expired"],
  statusConfirm: ["Vertragsstatus ändern?", "Change contract status?"],
  statusHint: [
    "Der Status von „{{title}}“ wird geändert. Bereits bestätigte Auftragskonditionen bleiben erhalten.",
    "The status of “{{title}}” will change. Previously confirmed assignment terms are retained.",
  ],
  download: ["Dokument herunterladen", "Download document"],
  version: ["Version {{version}}", "Version {{version}}"],
  checksum: ["SHA-256-Prüfsumme", "SHA-256 checksum"],
  acknowledge: ["Empfang bestätigen", "Acknowledge receipt"],
  acknowledgeLabel: [
    "Ich habe diese Vertragsfassung erhalten und zur Kenntnis genommen.",
    "I have received and read this contract version.",
  ],
  acknowledgeHint: [
    "Diese Bestätigung dokumentiert den Empfang dieser Fassung. Sie ist keine elektronische Unterschrift.",
    "This acknowledgement records receipt of this version. It is not an electronic signature.",
  ],
  acknowledged: [
    "Empfang bestätigt am {{date}}",
    "Receipt acknowledged on {{date}}",
  ],
  noContracts: [
    "Noch keine Vertragsunterlagen hinterlegt.",
    "No contract documents have been added yet.",
  ],
  finance: ["Honorare & Rechnungen", "Earnings & invoices"],
  originalCurrency: [
    "Beträge bleiben in ihrer Originalwährung. Es erfolgt keine Umrechnung.",
    "Amounts remain in their original currency. No conversion is applied.",
  ],
  moreFinanceRows: ["Weitere Einträge laden", "Load more entries"],
  financeRowsCount: [
    "{{shown}} von {{total}} Einträgen angezeigt",
    "Showing {{shown}} of {{total}} entries",
  ],
  earnings: ["Vereinbarte Honorare", "Accepted earnings"],
  financeSummary: [
    "Honorare und Zahlungen im Überblick",
    "Fees and payments summary",
  ],
  financeSummaryBasis: [
    "Alle sichtbaren Zeiträume, je Originalwährung. Honorare stammen aus bestätigten Aufträgen. Rechnungsbeträge, offene Beträge und erfasste Zahlungen stammen aus den jeweiligen Rechnungen.",
    "All visible periods, by original currency. Fees come from confirmed assignments. Invoiced and outstanding amounts and recorded payments come from their invoices.",
  ],
  expected: ["Erwartet", "Expected"],
  invoiceReviewStage: ["Prüfung erforderlich", "Review required"],
  invoiceEarly: ["Früh im Zahlungsziel", "Before the payment-term midpoint"],
  invoiceHalfTerm: [
    "Zahlungsziel zur Hälfte verstrichen",
    "Payment term past halfway",
  ],
  invoiceDueSoon: ["Bald fällig", "Due soon"],
  invoiceOverdue: ["Überfällig", "Overdue"],
  invoicePaidStatus: ["Bezahlt", "Paid"],
  invoiceOutstanding: ["Offener Betrag", "Outstanding"],
  invoiceFilters: ["Rechnungen filtern", "Filter invoices"],
  resetInvoiceFilters: [
    "Rechnungsfilter zurücksetzen",
    "Reset invoice filters",
  ],
  invoiceMatches_one: ["{{count}} Rechnung", "{{count}} invoice"],
  invoiceMatches_other: ["{{count}} Rechnungen", "{{count}} invoices"],
  invoiceMatchesLoaded_one: [
    "{{count}} Rechnung geladen",
    "{{count}} invoice loaded",
  ],
  invoiceMatchesLoaded_other: [
    "{{count}} Rechnungen geladen",
    "{{count}} invoices loaded",
  ],
  loadMoreInvoices: ["Weitere Rechnungen laden", "Load more invoices"],
  invoiceExportLoading: [
    "Rechnungsexport wird vorbereitet",
    "Preparing invoice export",
  ],
  invoiceExportFailed: [
    "Der Rechnungsexport konnte nicht vollständig geladen werden. Versuche es erneut.",
    "The complete invoice export could not be loaded. Try again.",
  ],
  financeTrends: ["Monatliche Entwicklung", "Monthly trends"],
  earningsTrendSource: [
    "Eigene oder ausdrücklich freigegebene Honorare nach lokalem Terminmonat; Originalwährungen bleiben getrennt.",
    "Own or explicitly authorized earnings by IANA-zone session month; original currencies stay separate.",
  ],
  invoiceTrendSource: [
    "Eigene Rechnungen nach Ausstellungsmonat; Eingänge und offene Beträge bleiben getrennt.",
    "Own invoices by issue month; received and outstanding amounts stay separate.",
  ],
  invoicePaidTrend: ["Eingegangen", "Received"],
  invoiceOutstandingTrend: ["Offen", "Outstanding"],
  completed: ["Abgeschlossen", "Completed"],
  invoiced: ["In Rechnung gestellt", "Invoiced"],
  paid: ["Bezahlt", "Paid"],
  submitted: ["Eingereicht", "Submitted"],
  approved: ["Freigegeben", "Approved"],
  rejected: ["Abgelehnt", "Rejected"],
  cancelled: ["Storniert", "Cancelled"],
  invoices: ["Rechnungen", "Invoices"],
  submitCourseInvoice: ["Für diesen Kurs abrechnen", "Invoice this course"],
  createInvoice: ["Rechnung einreichen", "Submit invoice"],
  resubmitInvoice: [
    "Korrigierte Rechnung einreichen",
    "Submit corrected invoice",
  ],
  resubmitInvoiceHint: [
    "Prüfe die Aufträge aus Rechnung {{number}}. Verwende eine neue Rechnungsnummer und lade das korrigierte PDF hoch.",
    "Review the assignments from invoice {{number}}. Use a new invoice number and upload the corrected PDF.",
  ],
  invoiceNumberConflict: [
    "Diese Rechnungsnummer ist bereits vergeben. Verwende eine neue Nummer.",
    "This invoice number is already in use. Enter a new number.",
  ],
  invoiceClaimAlreadyInvoiced: [
    "Mindestens einer der ausgewählten Aufträge ist bereits abgerechnet. Prüfe deine Rechnungsliste.",
    "At least one selected assignment has already been invoiced. Check your invoice list.",
  ],
  invoiceSubmitting: ["Rechnung wird eingereicht …", "Submitting invoice…"],
  invoiceSubmittedReceipt: [
    "Rechnung {{number}} wurde eingereicht.",
    "Invoice {{number}} was submitted.",
  ],
  viewSubmittedInvoice: ["Rechnung ansehen", "View invoice"],
  invoiceHint: [
    "Wähle deine Aufträge und das zugehörige Rechnungs-PDF. Der Gesamtbetrag wird aus den bestätigten Auftragskonditionen übernommen.",
    "Select your assignments and the matching invoice PDF. The total comes from the accepted assignment terms.",
  ],
  invoiceNumber: ["Rechnungsnummer", "Invoice number"],
  issued: ["Rechnungsdatum", "Issue date"],
  due: ["Fällig am", "Due date"],
  invoicePdf: ["Rechnung als PDF", "Invoice PDF"],
  chooseClaims: ["Aufträge auswählen", "Select assignments"],
  noEligibleClaims: [
    "Aktuell sind keine weiteren Aufträge für eine Rechnung verfügbar.",
    "No additional assignments are currently available for invoicing.",
  ],
  invoiceSave: ["Rechnung einreichen", "Submit invoice"],
  selectedTotal: ["Ausgewählter Betrag", "Selected total"],
  oneCurrency: [
    "Wähle Aufträge in einer gemeinsamen Währung.",
    "Select assignments in the same currency.",
  ],
  client: ["Unternehmen", "Company"],
  assignment: ["Auftrag", "Assignment"],
  lecturer: ["Dozent:in", "Lecturer"],
  total: ["Gesamtbetrag", "Total"],
  received: ["Erfasste Zahlungen", "Recorded payments"],
  outstanding: ["Offen", "Outstanding"],
  status: ["Status", "Status"],
  noEarnings: [
    "Noch keine bestätigten Lehraufträge vorhanden.",
    "No confirmed teaching assignments yet.",
  ],
  noInvoices: ["Noch keine Rechnungen vorhanden.", "No invoices yet."],
  noMatchingInvoices: [
    "Keine Rechnung passt zu deiner Suche oder den gewählten Filtern.",
    "No invoices match your search or selected filters.",
  ],
  linkedInvoiceUnavailable: [
    "Diese Rechnung kann derzeit nicht zur Prüfung geöffnet werden.",
    "This invoice is currently unavailable for review.",
  ],
  linkedOwnInvoiceUnavailable: [
    "Die verlinkte Rechnung ist nicht verfügbar.",
    "The linked invoice is unavailable.",
  ],
  linkedReviewUnavailable: [
    "Diese Prüfanforderung ist derzeit nicht verfügbar.",
    "This review request is currently unavailable.",
  ],
  linkedSeriesUnavailable: [
    "Die verlinkte Rechnungsserie ist nicht verfügbar.",
    "The linked invoice series is unavailable.",
  ],
  exportEarnings: ["Honorare als CSV", "Export earnings CSV"],
  earningsExportLoading: [
    "Honorarexport wird vorbereitet",
    "Preparing earnings export",
  ],
  earningsExportFailed: [
    "Der Honorarexport konnte nicht abgeschlossen werden. Versuche es erneut.",
    "The earnings export could not be completed. Try again.",
  ],
  exportInvoices: ["Rechnungen als CSV", "Export invoices CSV"],
  financeReportExports: [
    "Finanzberichte exportieren",
    "Export finance reports",
  ],
  invoiceListExportTitle: ["Rechnungsliste", "Invoice list"],
  review: ["Rechnung prüfen", "Review invoice"],
  reviewHint: [
    "Prüfe das hinterlegte PDF und die zugeordneten Aufträge, bevor du den Status änderst.",
    "Review the stored PDF and linked assignments before changing the status.",
  ],
  reviewNote: ["Notiz zur Prüfung", "Review note"],
  invoiceReviewRequired: [
    "Diese stornierte oder teilweise freigegebene Buchung muss vor einer Rechnung geprüft werden.",
    "This cancelled or partially released assignment needs review before invoicing.",
  ],
  requestInvoiceReview: ["Prüfung anfordern", "Request review"],
  invoiceReviewPending: ["Prüfung angefordert", "Review requested"],
  invoiceReviewResolved: ["Prüfung abgeschlossen", "Review completed"],
  invoiceReviewQueue: [
    "Prüfung stornierter und teilweise freigegebener Buchungen",
    "Review cancelled and partially released assignments",
  ],
  invoiceReviewCancelled: ["Buchung storniert", "Assignment cancelled"],
  invoiceReviewPartial: [
    "Teilweise freigegebener Block",
    "Partially released block",
  ],
  invoiceReviewSchedule: [
    "Terminplan weicht vom angenommenen Block ab",
    "Scheduled sessions differ from the accepted block",
  ],
  invoiceReviewResolutionNote: [
    "Prüfnotiz (mindestens 10 Zeichen)",
    "Review note (at least 10 characters)",
  ],
  resolveInvoiceReview: ["Prüfung dokumentieren", "Record review"],
  invoiceReviewAuditNote: [
    "Dies dokumentiert nur die Prüfung; Rechnung und Zahlungsstatus werden nicht geändert.",
    "This records the review only; it does not change the invoice or payment status.",
  ],
  openInvoiceException: [
    "Ausnahmeabrechnung vorbereiten",
    "Prepare an exceptional invoice",
  ],
  manageInvoiceException: ["Freigabe verwalten", "Manage approval"],
  invoiceExceptionHelp: [
    "Wähle die ausgeführte Vertragsfassung und gib den geprüften Betrag und die vereinbarte Fälligkeit an. Die Freigabe erlaubt die Einreichung einer Schlussrechnung.",
    "Select the executed contract version and enter the reviewed amount and agreed due date. Approval allows the lecturer to submit a final invoice.",
  ],
  invoiceExceptionContract: ["Vertragsfassung", "Contract version"],
  invoiceExceptionContractVersion: [
    "Vertragsfassung {{version}}",
    "Contract version {{version}}",
  ],
  invoiceExceptionMissingContract: [
    "Keine passende ausgeführte Vertragsfassung gefunden.",
    "No matching executed contract version is available.",
  ],
  invoiceExceptionNotReady: [
    "Das Portal kann den Auftrag derzeit nicht für eine Schlussrechnung freigeben. Prüfe den Auftragsstatus, die verbleibenden Termine und bereits eingereichte Rechnungen.",
    "This assignment is currently unavailable for final invoice approval. Check its status, remaining sessions and any existing invoices.",
  ],
  invoiceExceptionMaximum: ["Höchstbetrag: {{amount}}", "Maximum: {{amount}}"],
  invoiceExceptionUseWorksheet: [
    "Geprüfte Summe aus Berechnung übernehmen",
    "Use reviewed worksheet total",
  ],
  invoiceExceptionAmount: [
    "Geprüfter Betrag ({{currency}})",
    "Reviewed amount ({{currency}})",
  ],
  invoiceExceptionDue: ["Vereinbarte Fälligkeit", "Agreed due date"],
  invoiceExceptionApprove: [
    "Schlussrechnung zur Einreichung freigeben",
    "Allow final invoice submission",
  ],
  invoiceExceptionReady: [
    "Zur Einreichung freigegeben",
    "Ready for submission",
  ],
  invoiceExceptionRevoke: [
    "Einreichungsfreigabe widerrufen",
    "Revoke submission approval",
  ],
  invoiceExceptionRevokeNote: [
    "Widerrufsgrund (mindestens 10 Zeichen)",
    "Reason for revocation (at least 10 characters)",
  ],
  invoiceExceptionConflict: [
    "Die Freigabe konnte wegen eines geänderten Auftrags oder einer vorhandenen Rechnung nicht angewendet werden. Prüfe den aktuellen Stand.",
    "The approval could not be applied because the assignment changed or an invoice exists. Check the current status.",
  ],
  financePendingInvoiceExceptions: [
    "Ausnahmerechnungen zur Einreichung freigegeben",
    "Exceptional invoices awaiting submission",
  ],
  approvedInvoiceExceptions: [
    "Freigegebene Ausnahmeabrechnungen",
    "Approved exceptional invoices",
  ],
  submitInvoiceException: [
    "Ausnahmerechnung einreichen",
    "Submit exceptional invoice",
  ],
  invoiceExceptionPdfHelp: [
    "Lade die Schlussrechnung als PDF hoch. Betrag und Fälligkeit werden aus der Freigabe übernommen.",
    "Upload the final invoice PDF. The amount and due date come from the approval.",
  ],
  correctionHeading: [
    "Korrektur überzahlter Abschläge",
    "Correction of excess interim payments",
  ],
  correctionPropose: [
    "Überzahlung zur Prüfung vorlegen",
    "Propose an overpayment correction",
  ],
  correctionProposalHelp: [
    "Prüfe Vertragsfassung, Abschlagszahlungen und die vereinbarte Rückzahlungsfrist. Die dozierende Person erhält den Vorschlag zur Bestätigung.",
    "Verify the contract version, interim receipts and agreed repayment date. The lecturer receives the proposal for confirmation.",
  ],
  correctionSend: ["Korrektur vorlegen", "Submit correction proposal"],
  correctionReviewed: [
    "Geprüfter Gesamtanspruch",
    "Reviewed total entitlement",
  ],
  correctionInterimPaid: ["Gezahlte Abschläge", "Paid instalments"],
  correctionBalance: [
    "Saldo nach Abschlägen",
    "Balance after interim payments",
  ],
  correctionRepaymentAgreed: ["Vereinbarte Rückzahlung", "Agreed repayment"],
  correctionOutstanding: ["Offene Rückzahlung", "Remaining repayment"],
  correctionEvidence: [
    "Verrechnete Zahlungsbelege",
    "Credited payment records",
  ],
  correctionExport: [
    "Korrekturbeleg als CSV",
    "Download correction receipt as CSV",
  ],
  correctionAcknowledge: ["Korrektur bestätigen", "Acknowledge correction"],
  correctionConfirmDetails: [
    "Ich habe Vertragsfassung, Betrag, Zahlungsbelege und Fälligkeit geprüft und bestätige die Korrektur.",
    "I reviewed the contract version, amount, payment records and due date and agree to this correction.",
  ],
  correctionDispute: ["Korrektur beanstanden", "Dispute correction"],
  correctionWithdraw: ["Korrektur zurückziehen", "Withdraw correction"],
  correctionVoid: [
    "Rückzahlungseintrag berichtigen",
    "Void recorded repayment",
  ],
  correctionReason: [
    "Begründung (mindestens 10 Zeichen)",
    "Reason (at least 10 characters)",
  ],
  correctionDisputeReason: ["Einwand", "Dispute"],
  correctionWithdrawReason: ["Rücknahmegrund", "Withdrawal reason"],
  correctionCancel: ["Abbrechen", "Cancel"],
  correctionReceipt: ["Rückzahlungsbeleg", "Repayment receipt"],
  correctionReceiptReference: [
    "Referenz des Zahlungseingangs",
    "Repayment reference",
  ],
  correctionReceivedOn: ["Eingangsdatum", "Date received"],
  correctionReceiptVoided: ["Eintrag berichtigt", "Entry voided"],
  correctionRepaymentHistory: ["Erfasste Rückzahlungen", "Recorded repayments"],
  correctionRecordReceipt: [
    "Rückzahlungseingang erfassen",
    "Record received repayment",
  ],
  correctionActualReceiptHelp: [
    "Erfasse nur bereits erhaltenes Geld. Verwende das tatsächliche Eingangsdatum, auch wenn es vor der Bestätigung liegt.",
    "Record money already received. Use the actual receipt date, including when it precedes acknowledgement.",
  ],
  correctionDuplicateReceipt: [
    "Diese Zahlungsreferenz wurde bereits erfasst.",
    "This repayment reference has already been recorded.",
  ],
  correctionConflict: [
    "Der Stand der Korrektur hat sich geändert. Lade die aktuellen Daten und prüfe den offenen Betrag.",
    "The correction has changed. Reload the latest details and check the outstanding amount.",
  ],
  correctionStatus_proposed: [
    "Bestätigung ausstehend",
    "Awaiting confirmation",
  ],
  correctionStatus_stale: [
    "Erneute Finanzprüfung erforderlich",
    "Finance review required",
  ],
  correctionStatus_disputed: ["Beanstandet", "Disputed"],
  correctionStatus_acknowledged: [
    "Bestätigt · Rückzahlung offen",
    "Acknowledged · repayment outstanding",
  ],
  correctionStatus_settled: [
    "Rückzahlung vollständig erfasst",
    "Repayment fully recorded",
  ],
  correctionStatus_withdrawn: ["Zurückgezogen", "Withdrawn"],
  invoiceSeriesManage: ["Rechnungsserie öffnen", "Open invoice series"],
  invoiceSeriesInterim: ["Abschlagsrechnung", "Interim invoice"],
  invoiceSeriesFinal: [
    "Schlussrechnung mit Verrechnung",
    "Final invoice with credits",
  ],
  invoiceSeriesInterimHelp: [
    "Prüfe die bereits erbrachte Leistung, die Vertragsfassung und die vereinbarte Fälligkeit des Abschlags.",
    "Review the delivered work, contract version and agreed interim due date.",
  ],
  invoiceSeriesFinalHelp: [
    "Gib den gesamten geprüften Anspruch ein. Erfasste Abschlagszahlungen werden abgezogen. Bei einem Restbetrag von null schließt die PDF den Vorgang nach der Rechnungsprüfung ab.",
    "Enter the full reviewed entitlement. Recorded interim payments are applied as credits. If the balance is zero, the PDF closes the series after invoice review.",
  ],
  invoiceSeriesDue: ["Fällig am {{date}}", "Due {{date}}"],
  invoiceSeriesPayable: [
    "Rechnungsbetrag: {{amount}}",
    "Invoice amount: {{amount}}",
  ],
  invoiceSeriesReconciled: [
    "Verrechnete Abschlagszahlungen: {{amount}}",
    "Credited interim payments: {{amount}}",
  ],
  invoiceSeriesGross: [
    "Geprüfter Gesamtanspruch: {{amount}}",
    "Reviewed total entitlement: {{amount}}",
  ],
  invoiceSeriesGrossField: [
    "Geprüfter Gesamtanspruch ({{currency}})",
    "Reviewed total entitlement ({{currency}})",
  ],
  invoiceSeriesReceived: [
    "Erfasste Abschlagszahlungen: {{amount}}",
    "Recorded interim payments: {{amount}}",
  ],
  invoiceSeriesFullyCredited: ["Vollständig verrechnet", "Fully credited"],
  invoiceSeriesWaiting: [
    "Rechnungsserien zur Einreichung",
    "Invoices in a series awaiting submission",
  ],
  invoiceSeriesNeedsReview: [
    "Erneute Prüfung erforderlich",
    "Further review required",
  ],
  invoiceSeriesRevoked: ["Freigabe widerrufen", "Approval revoked"],
  invoiceSeriesStale: [
    "Die Abrechnungsgrundlage hat sich geändert. Die Finanzverwaltung muss die Rechnungsserie erneut prüfen.",
    "The settlement basis changed. Finance must review the invoice series again.",
  ],
  invoiceSeriesApprove: ["Einreichung freigeben", "Allow invoice submission"],
  invoiceSeriesUnavailable: [
    "Zurzeit kann keine weitere Rechnung freigegeben werden. Prüfe den Auftragsstand, offene Freigaben und die erfassten Zahlungen.",
    "Another invoice is currently unavailable. Check the assignment, outstanding approvals and recorded payments.",
  ],
  invoiceSeriesSubmitInterim: [
    "Abschlagsrechnung einreichen",
    "Submit interim invoice",
  ],
  invoiceSeriesSubmitFinal: [
    "Schlussrechnung mit Verrechnung einreichen",
    "Submit final invoice with credits",
  ],
  invoiceSeriesPdfHelp: [
    "Lade die Rechnung als PDF hoch. Fälligkeit und Rechnungsbetrag stammen aus der Freigabe.",
    "Upload the invoice PDF. Its due date and amount come from the approval.",
  ],
  invoiceSeriesCorrectionLocked: [
    "Diese Zahlung wurde in einer Schlussrechnung verrechnet. Storniere zuerst die Schlussrechnung und erfasse dann die Korrektur.",
    "This payment was credited on a final invoice. Cancel the final invoice before recording the correction.",
  ],
  invoiceNotReady: [
    "Der letzte geplante Unterrichtstermin hat noch nicht geendet.",
    "The last scheduled session has not ended yet.",
  ],
  invoiceZeroAmount: [
    "Für diesen Auftrag beträgt das Honorar 0,00 und kann nicht abgerechnet werden.",
    "This assignment has a 0.00 fee and cannot be invoiced.",
  ],
  invoiceSeriesWarning: [
    "Rechnungsserien konnten nicht geladen werden. Du kannst eine normale Rechnung dennoch einreichen; der Server prüft automatisch, ob eine Serie vorliegt.",
    "Invoice series could not be loaded. You can still submit a standard invoice; the server automatically enforces series exclusivity.",
  ],
  invoiceSeriesRetry: ["Erneut prüfen", "Retry check"],
  requestedClaimInvoiced: [
    "Für „{{title}}“ wurde bereits eine Rechnung eingereicht.",
    "An invoice has already been submitted for “{{title}}”.",
  ],
  requestedClaimViewInvoice: ["Rechnung ansehen", "View invoice"],
  requestedClaimReview: [
    "„{{title}}“ muss vor einer Rechnung zuerst geprüft werden.",
    "“{{title}}” requires review before an invoice can be submitted.",
  ],
  requestedClaimUpcoming: [
    "„{{title}}“ kann noch nicht abgerechnet werden. Der letzte geplante Unterrichtstermin hat noch nicht geendet.",
    "“{{title}}” cannot be invoiced yet. The last scheduled session has not ended yet.",
  ],
  requestedClaimUpcomingAt: [
    "„{{title}}“ ist erst ab {{date}} abrechenbar.",
    "“{{title}}” becomes eligible for invoicing on {{date}}.",
  ],
  requestedClaimZeroAmount: [
    "„{{title}}“ hat einen Betrag von 0,00 und kann nicht abgerechnet werden.",
    "“{{title}}” has a 0.00 amount and cannot be invoiced.",
  ],
  requestedClaimSeries: [
    "„{{title}}“ ist Teil einer Rechnungsserie. Nutze den Bereich „Rechnungsserien zur Einreichung“.",
    "“{{title}}” belongs to an invoice series. Use the “Invoices in a series awaiting submission” section.",
  ],
  requestedClaimDismiss: ["Hinweis schließen", "Dismiss notice"],
  requestedClaimNotAvailable: [
    "Der verknüpfte Auftrag ist derzeit nicht als abrechenbare Buchung verfügbar. Du kannst stattdessen einen anderen berechtigten Auftrag auswählen.",
    "The linked assignment is not currently available for invoicing. You can select another eligible assignment instead.",
  ],
  invoiceDueDefault: [
    "Ohne Angabe ist die Rechnung am {{date}} fällig (30 Tage nach Rechnungsdatum).",
    "Leave blank to use {{date}} as the due date (30 days after issue).",
  ],
  invoiceSelectionChanged: [
    "Mindestens ein ausgewählter Auftrag kann nicht mehr abgerechnet werden.",
    "At least one selected assignment can no longer be invoiced.",
  ],
  invoiceRemoveUnavailable: [
    "Nicht verfügbare Aufträge abwählen",
    "Deselect unavailable assignments",
  ],
  invoiceReviewFailed: [
    "Die Prüfung konnte nicht bestätigt werden.",
    "The review request could not be confirmed.",
  ],
  approve: ["Rechnung freigeben", "Approve invoice"],
  reject: ["Rechnung ablehnen", "Reject invoice"],
  cancelInvoice: ["Rechnung stornieren", "Cancel invoice"],
  payment: ["Zahlung eintragen", "Record payment"],
  paymentHint: [
    "Hier dokumentierst du eine bereits erfolgte Zahlung. Es wird keine Banküberweisung ausgelöst.",
    "Record a payment that has already been made. This does not initiate a bank transfer.",
  ],
  paymentAmount: ["Zahlungsbetrag", "Payment amount"],
  paymentAmountFormat: [
    "Gib einen Betrag mit höchstens zwei Nachkommastellen ein, zum Beispiel 12,34.",
    "Enter an amount with at most two decimal places, for example 12.34.",
  ],
  paymentAt: ["Zahlungszeitpunkt", "Payment date and time"],
  reference: ["Verwendungszweck / Referenz", "Payment reference"],
  paymentSave: ["Zahlung speichern", "Save payment"],
  paymentHistory: ["Zahlungsverlauf", "Payment history"],
  noPayments: ["Noch keine Zahlung erfasst.", "No payment recorded yet."],
  paymentBy: ["Erfasst von {{name}}", "Recorded by {{name}}"],
  dateInvalid: [
    "Bitte wähle gültige, eindeutige Zeitpunkte und ein späteres Ablaufdatum.",
    "Choose valid, unambiguous dates and a later expiry date.",
  ],
  invoiceDateInvalid: [
    "Das Fälligkeitsdatum darf nicht vor dem Rechnungsdatum liegen.",
    "The due date cannot be before the issue date.",
  ],
  paymentAlreadyVoided: [
    "Dieser Zahlungseintrag wurde bereits storniert. Prüfe den Zahlungsverlauf.",
    "This payment is already voided. Check the payment history.",
  ],
  duplicatePayment: [
    "Diese Zahlung wurde bereits erfasst. Prüfe den Zahlungsverlauf.",
    "This payment is already recorded. Check the payment history.",
  ],
  paymentInvalid: [
    "Der Betrag muss größer als null sein und darf den offenen Rechnungsbetrag nicht überschreiten.",
    "The amount must be positive and must not exceed the invoice balance.",
  ],
};
for (const [language, index] of [
  ["de", 0],
  ["en", 1],
] as const)
  i18n.addResourceBundle(
    language,
    "commercial",
    Object.fromEntries(
      Object.entries(pairs).map(([key, value]) => [key, value[index]]),
    ),
    true,
    true,
  );
