/**
 * DE/EN UI resources for the platform namespace. Module import registers these strings with
 * i18next; authored business content is not translated.
 */
import i18n from "../../lib/i18n";

const pairs: Record<string, [string, string]> = {
  companyRejectedHeading: ["Abgelehnte Dozierende", "Rejected lecturers"],
  companyRejectedHelp: [
    "Diese Personen können diesen Auftrag nicht erneut annehmen, solange du die Ablehnung nicht aufhebst.",
    "These people cannot claim this assignment again while the rejection remains in place.",
  ],
  companyRejectionRelease: ["Ablehnung aufheben", "Lift rejection"],
  companyRejectionReleaseConfirm: [
    "Ablehnung verbindlich aufheben",
    "Confirm lifting rejection",
  ],
  companyRejectionReleaseHelp: [
    "Die Person darf den Auftrag wieder annehmen. Damit wird sie nicht automatisch zugewiesen.",
    "The person may claim the assignment again. This does not assign them automatically.",
  ],
  companyRejectionListError: [
    "Die Liste abgelehnter Dozierender konnte nicht geladen werden.",
    "The list of rejected lecturers could not be loaded.",
  ],
  companyRejectionReleaseError: [
    "Die Ablehnung konnte nicht aufgehoben werden. Bitte versuche es erneut.",
    "The rejection could not be lifted. Please try again.",
  ],
  companyOpenJob: ["Auftrag öffnen", "Open assignment"],
  companyOtherJobs: ["Weitere Aufträge", "Other assignments"],
  companyDecisionHeading: ["Dozierende bestätigen", "Confirm lecturers"],
  companyReviewStaffing: ["Besetzung prüfen", "Review staffing"],
  companyDecisionEmpty: [
    "Für diesen Auftrag ist keine aktuelle Entscheidung zur Besetzung hinterlegt.",
    "There is no current staffing decision for this assignment.",
  ],
  companyDecisionLoading: [
    "Entscheidungen werden geladen …",
    "Loading decisions …",
  ],
  companyDecisionFailed: [
    "Die Entscheidung konnte nicht geladen oder gespeichert werden. Bitte erneut versuchen; für bereits berechnete Aufträge wende dich an die Verwaltung.",
    "The decision could not be loaded or saved. Please retry; contact management if the assignment was already invoiced.",
  ],
  companyDecisionPending: ["Entscheidung offen", "Decision pending"],
  companyDecisionAccepted: ["Bestätigt", "Accepted"],
  companyDecisionReviewRequired: [
    "Ablehnung vorgemerkt – Abrechnung muss geprüft werden; der Einsatz bleibt bestehen.",
    "Rejection recorded – finance review pending; the assignment remains active.",
  ],
  companyFinanceReviews: [
    "Vorgemerkte Ablehnungen mit Rechnung",
    "Rejection requests with invoices",
  ],
  companyFinanceHint: [
    "Die Rechnung und der Einsatz bleiben bestehen. Prüfe die Abrechnung und kläre die Ablehnung über die bestehenden Rechnungs- und Auftragsabläufe.",
    "The invoice and assignment remain active. Review the billing and resolve the rejection through the existing invoice and assignment workflows.",
  ],
  companyFinanceResolve: ["Prüfung abschließen", "Complete review"],
  companyFinanceResolveHint: [
    "Storniere oder lehne zuerst alle zugehörigen Rechnungen ab und kläre aktive Zahlungen. Danach wird der Einsatz verbindlich freigegeben. Historische Rechnungen bleiben erhalten.",
    "First cancel or reject every related invoice and resolve any active payments. The assignment is then released. Historical invoices remain available.",
  ],
  companyFinanceNote: [
    "Dokumentation der Prüfung (mindestens 10 Zeichen)",
    "Review notes (at least 10 characters)",
  ],
  companyFinanceResolveConfirm: [
    "Prüfung abschließen und Einsatz freigeben",
    "Complete review and release assignment",
  ],
  companyFinanceResolveError: [
    "Die Prüfung konnte nicht abgeschlossen werden. Prüfe Rechnungs- und Zahlungsstatus sowie den Einsatzbeginn und versuche es erneut.",
    "The review could not be completed. Check invoice and payment status and the assignment start, then retry.",
  ],
  companyFinanceNone: [
    "Keine vorgemerkten Ablehnungen mit Rechnung.",
    "No pending rejection requests with invoices.",
  ],
  companyDecisionAutomatic: ["Automatisch bestätigt", "Automatically accepted"],
  companyDecisionDeadline: [
    "Ohne Entscheidung automatisch bestätigt ab {{deadline}} ({{zone}}).",
    "Automatically accepted without a decision after {{deadline}} ({{zone}}).",
  ],
  companyDecisionAccept: ["Bestätigen", "Accept"],
  companyDecisionReject: ["Ablehnen", "Reject"],
  companyDecisionRejectHint: [
    "Bis zum Beginn wird der Einsatz storniert; bei aktiven Angeboten wird der freie Platz wieder veröffentlicht. Ist bereits eine Rechnung vorhanden, wird die Ablehnung stattdessen vorgemerkt und die Abrechnung geprüft; der Einsatz bleibt bestehen.",
    "Before the start, the assignment is cancelled; positions on active offers are reopened. If an invoice exists, the rejection is recorded for finance review and the assignment remains active.",
  ],
  location: ["Ort / Link", "Location / link"],
  unknownGross: [
    "{{count}} angenommene Bestandsaufträge haben keine volle Preis-/Plattformhistorie. Ihre Dozierendenhonorare sind enthalten; unbekannte volle Preise werden nicht als null Euro ausgegeben.",
    "{{count}} accepted legacy assignments have no full-fee/platform history. Their lecturer compensation is included; unknown full fees are not presented as zero.",
  ],
  invoiceLabels: ["Rechnungslabels", "Invoice labels"],
  editInvoiceLabels: ["Rechnungslabels bearbeiten", "Edit invoice labels"],
  labelsHint: [
    "Bis zu 10 Labels mit je höchstens 50 Zeichen, durch Kommas getrennt.",
    "Up to 10 labels of 50 characters each, separated by commas.",
  ],
  allLabels: ["Alle Labels", "All labels"],
  labelsInvalid: [
    "Bitte prüfe Anzahl und Länge der Labels.",
    "Check the number and length of the labels.",
  ],

  organisations: ["Organisation", "Organisation"],
  allOrganisations: ["Alle Organisationen", "All organisations"],
  chooseOrganisation: ["Organisation auswählen", "Choose an organisation"],
  internalStaffing: [
    "Interner Einsatz für eigene Dozierende. Die Abrechnung erfolgt außerhalb des Portals.",
    "Internal assignment for company lecturers. Any payroll is handled outside the portal.",
  ],
  newRequest: ["Kurs anfragen", "Request a course"],
  importCompanyCourse: ["Kurs per JSON importieren", "Import course from JSON"],
  requests: ["Kursanfragen & Aufträge", "Course requests & assignments"],
  linkedRequestUnavailable: [
    "Die verlinkte Anfrage ist nicht verfügbar.",
    "The linked request is unavailable.",
  ],
  linkedCompanyContactUnavailable: [
    "Die Kontakte des verlinkten Unternehmens sind nicht verfügbar.",
    "The linked company’s contacts are unavailable.",
  ],
  noRequests: ["Noch keine Kursanfragen vorhanden.", "No course requests yet."],
  noMembership: [
    "Deinem Konto ist noch keine aktive Organisation zugeordnet.",
    "Your account has no active organisation membership yet.",
  ],
  requestBudget: ["Budget", "Budget"],
  requestBudgetUnit: ["Abrechnung", "Pricing basis"],
  requestBudgetFixed: [
    "Pauschal für den Gesamtauftrag",
    "Fixed price for the entire assignment",
  ],
  requestBudgetFixedAmount: [
    "Höchstbetrag für den Auftrag",
    "Maximum assignment amount",
  ],
  requestBudgetDayAmount: [
    "Höchstbetrag pro Unterrichtstag",
    "Maximum amount per teaching day",
  ],
  requestBudgetHourAmount: [
    "Höchstbetrag pro Unterrichtsstunde",
    "Maximum amount per teaching hour",
  ],
  requestBudgetUnitAmount: [
    "Höchstbetrag pro Unterrichtseinheit",
    "Maximum amount per teaching unit",
  ],
  requestBudgetTotal: ["Maximales Gesamtbudget", "Maximum total budget"],
  requestBudgetPreviewPending: [
    "Gib einen gültigen Betrag ein und ergänze die für die Abrechnung benötigten Angaben.",
    "Enter a valid amount and complete the details required for this pricing basis.",
  ],
  requestBudgetDayCalculation_one: [
    "{{rate}} × {{count}} Unterrichtstag",
    "{{rate}} × {{count}} teaching day",
  ],
  requestBudgetDayCalculation_other: [
    "{{rate}} × {{count}} Unterrichtstage",
    "{{rate}} × {{count}} teaching days",
  ],
  requestBudgetHourCalculation_one: [
    "{{rate}} × {{hours}} Unterrichtsstunde",
    "{{rate}} × {{hours}} teaching hour",
  ],
  requestBudgetHourCalculation_other: [
    "{{rate}} × {{hours}} Unterrichtsstunden",
    "{{rate}} × {{hours}} teaching hours",
  ],
  requestBudgetUnitCalculation_one: [
    "{{rate}} × {{count}} Unterrichtseinheit",
    "{{rate}} × {{count}} teaching unit",
  ],
  requestBudgetUnitCalculation_other: [
    "{{rate}} × {{count}} Unterrichtseinheiten",
    "{{rate}} × {{count}} teaching units",
  ],
  requestBudgetDaysHint: [
    "Jeder geplante Unterrichtstag zählt einmal.",
    "Each scheduled teaching day counts once.",
  ],
  requestBudgetHoursHint: [
    "Die Dauer der geplanten Unterrichtstermine wird anteilig berechnet.",
    "The total is prorated from the duration of the scheduled sessions.",
  ],
  requestBudgetUnitsHint: [
    "Maßgeblich ist die Anzahl der Unterrichtseinheiten in den Kursdetails.",
    "The total uses the number of teaching units in the course details.",
  ],
  requestBudgetInvalid: [
    "Prüfe den Betrag und die Abrechnung. Das Gesamtbudget darf höchstens 1.000.000 betragen.",
    "Check the amount and pricing basis. The total budget cannot exceed 1,000,000.",
  ],
  grossRate: ["Voller Auftragspreis je Einheit", "Full contract fee per unit"],
  grossTotal: ["Voller Auftragspreis gesamt", "Full total contract fee"],
  platformPercent: ["Plattformanteil (%)", "Platform share (%)"],
  lecturerShare: ["Dozierendenhonorar", "Lecturer compensation"],
  regularLecturer: ["Dozent:in", "Lecturer"],
  seniorLecturer: ["Senior-Dozent:in", "Senior lecturer"],
  privateCompensation: ["Honorar geschützt", "Compensation restricted"],
  compensationPolicy: ["Vergütungsregeln", "Compensation policy"],
  compensationPolicyHint: [
    "Diese vertraulichen Regeln sind ausschließlich für die Administration sichtbar. Bereits vereinbarte Honorare bleiben erhalten.",
    "These confidential rules are visible only to administration. Already accepted compensation is preserved.",
  ],
  policyMissing: [
    "Lege vor der Veröffentlichung die Vergütungsregeln fest.",
    "Set the compensation policy before publishing an offer.",
  ],
  regularPercent: [
    "Dozent:in – Honorar vom Auftragspreis (%)",
    "Lecturer – compensation from contract fee (%)",
  ],
  seniorPercent: [
    "Senior-Dozent:in – Honorar vom Auftragspreis (%)",
    "Senior lecturer – compensation from contract fee (%)",
  ],
  savePolicy: ["Vergütungsregeln speichern", "Save compensation policy"],
  reloadPolicy: ["Aktuelle Regeln laden", "Load current policy"],
  policySaved: [
    "Vergütungsregeln wurden bestätigt.",
    "Compensation policy confirmed.",
  ],
  policyError: [
    "Die Regeln wurden nicht bestätigt. Prüfe deine Eingaben und lade bei einer parallelen Änderung die aktuellen Werte neu.",
    "The policy was not confirmed. Check your entries and reload the current values after a concurrent change.",
  ],
  platformShare: ["Plattformanteil", "Platform share"],
  splitHint: [
    "Das verbindliche Honorar wird bei der Annahme serverseitig gespeichert und bleibt danach unverändert.",
    "The server records the binding fee at acceptance. Accepted terms stay unchanged.",
  ],
  feeBasis: [
    "Preisaufteilung der Vergütung; keine Umsatzsteuerberechnung.",
    "Compensation fee split; no tax calculation.",
  ],
  requestSubmitted: ["Eingereicht", "Submitted"],
  requestPublished: ["Veröffentlicht", "Published"],
  requestAssigned: ["Lehrkraft zugeteilt", "Lecturer assigned"],
  requestCancelled: ["Storniert", "Cancelled"],
  cancelRequest: ["Anfrage stornieren", "Cancel request"],
  cancelTitle: ["Anfrage stornieren?", "Cancel request?"],
  cancelHint: [
    "Nur eine noch nicht veröffentlichte Anfrage kann storniert werden.",
    "Only a request that has not been published can be cancelled.",
  ],
  publishRequest: [
    "Als Lehrauftrag veröffentlichen",
    "Publish teaching assignment",
  ],
  publishHint: [
    "Prüfe alle Termine und den vollen Auftragspreis. Dozierende sehen ausschließlich ihr eigenes Honorar.",
    "Review every session and the full contract fee. Lecturers see only their compensation.",
  ],
  assignedTeacher: ["Zugewiesene Lehrkraft", "Assigned lecturer"],
  unassigned: ["Noch keine Lehrkraft zugeteilt", "No lecturer assigned yet"],
  requestVolume: ["Angefragtes Auftragsvolumen", "Requested assignment volume"],
  confirmedSpend: ["Bestätigte Auftragssumme", "Confirmed assignment spend"],
  monthlyAcceptedSpending: [
    "Angenommene Auftragssummen pro Monat",
    "Accepted assignment fees by month",
  ],
  monthlyAcceptedSpendingHint: [
    "Die letzten zwölf Monate aus unveränderlichen, angenommenen Bruttopreisen in der jeweiligen Originalwährung und Unternehmenszeitzone. Historische Stornierungen bleiben in den Annahmen enthalten; dies ist keine Zahlungsübersicht.",
    "The last twelve months of immutable accepted gross fees, in each original currency and company time zone. Historical cancellations remain in accepted totals; this is not a payment report.",
  ],
  noAcceptedSpending: [
    "Noch keine angenommenen Aufträge mit bekanntem Bruttopreis.",
    "No accepted assignments with a known gross fee yet.",
  ],
  companySpendingExport: [
    "Auftragssummen als CSV laden",
    "Download fees as CSV",
  ],
  companySpendingExportBusy: ["CSV wird erstellt …", "Preparing CSV …"],
  companySpendingExportFailed: [
    "Die aktuellen Auftragssummen konnten nicht exportiert werden.",
    "The current accepted fees could not be exported.",
  ],
  companySpendingExportOrganisation: ["Unternehmen", "Company"],
  companySpendingExportMonth: ["Monat", "Month"],
  companySpendingExportCurrency: ["Währung", "Currency"],
  acceptedAssignmentsCount: [
    "{{count}} angenommene Aufträge",
    "{{count}} accepted assignments",
  ],
  acceptedAssignmentsCount_one: [
    "{{count}} angenommener Auftrag",
    "{{count}} accepted assignment",
  ],
  teachers: ["Zugewiesene Lehrkräfte", "Assigned lecturers"],
  revenue: [
    "Auftragsvolumen & Plattformerlöse",
    "Assignment volume & platform revenue",
  ],
  revenueScope: ["Besetzung", "Assignment status"],
  allRevenue: ["Alle Aufträge", "All jobs"],
  confirmedRevenue: ["Mit Übernahme", "With accepted assignments"],
  unassignedRevenue: ["Ohne Übernahme", "Without accepted assignments"],
  confirmedClaims: ["{{count}} Übernahmen", "{{count}} accepted assignments"],
  confirmedClaims_one: ["{{count}} Übernahme", "{{count}} accepted assignment"],
  confirmedMargin: [
    "Plattformgewinn aus Übernahmen",
    "Platform profit on accepted assignments",
  ],
  marginBasis: [
    "Summe der bekannten Plattformanteile vor weiteren Betriebskosten. Zahlungseingänge werden separat erfasst.",
    "Known platform shares before other operating expenses. Receipts are tracked separately.",
  ],
  revenueSearch: [
    "Aufträge, Unternehmen oder Dozierende suchen",
    "Search assignments, companies or lecturers",
  ],
  revenueHint: [
    "Angebotsvolumen und angenommene Konditionen getrennt, jeweils in der Originalwährung.",
    "Offer volume and accepted terms shown separately, in the original currency.",
  ],
  offeredGross: ["Bekanntes volles Angebotsvolumen", "Known full offer fees"],
  acceptedGross: [
    "Bekannte angenommene Auftragssumme",
    "Known accepted full contract fees",
  ],
  acceptedNet: [
    "Vereinbarte Dozierendenhonorare",
    "Accepted lecturer compensation",
  ],
  dashboardFinance: ["Finanzüberblick", "Finance snapshot"],
  dashboardShare: [
    "{{percent}} Plattformanteil am bekannten Auftragswert",
    "{{percent}} platform share of known contract value",
  ],
  acceptedPlatform: [
    "Bekannter vereinbarter Plattformanteil",
    "Known accepted platform share",
  ],
  revenueEmpty: [
    "Noch keine Aufträge mit hinterlegter Preisaufteilung.",
    "No assignments with a recorded fee split yet.",
  ],
  exportRevenue: ["Aufteilung als CSV", "Export fee split CSV"],
  exportRevenuePending: ["CSV wird vorbereitet …", "Preparing CSV…"],
  exportRevenueFailed: [
    "Die aktuelle Preisaufteilung konnte nicht exportiert werden.",
    "Could not export the current fee split.",
  ],
  courseShareFixedMode: [
    "Fester Plattformanteil für den gesamten Auftrag",
    "Fixed platform share for the entire assignment",
  ],
  courseShareFixedAmount: ["Plattformanteil gesamt", "Total platform share"],
  courseShareFixedLecturer: ["Dozierendenhonorar gesamt", "Total lecturer fee"],
  courseShareFixedHint: [
    "Der Rest des Kundenpreises ist das Dozierendenhonorar.",
    "The remainder of the customer price is the lecturer fee.",
  ],
  courseShareFixedRecorded: [
    "Fester Plattformanteil gesamt {{amount}}",
    "Fixed total platform share {{amount}}",
  ],
  configurePrice: ["Preisaufteilung bearbeiten", "Edit fee split"],
  pricingTitle: ["Auftragspreis & Aufteilung", "Assignment price & split"],
  confirmedGrossTotal: [
    "Auftragspreis für bestätigte Positionen",
    "Total fee for confirmed positions",
  ],
  confirmedPosition: ["Bestätigte Position", "Confirmed position"],
  grossPositionTotal: ["Auftragspreis je Position", "Total fee per position"],
  offeredGrossBudget: ["Bruttobudget laut Angebot", "Quoted gross budget"],
  acceptedImmutable: [
    "Die angenommene Preisaufteilung ist unveränderlich.",
    "The accepted fee split is immutable.",
  ],
  legacyPricing: [
    "Bestandsauftrag ohne hinterlegte Plattformaufteilung. Sein vereinbartes Honorar bleibt erhalten.",
    "Legacy assignment without a recorded platform split. Its accepted compensation is retained.",
  ],
  savePrice: ["Preisaufteilung speichern", "Save fee split"],
  priceFailed: [
    "Die Preisaufteilung wurde nicht bestätigt. Prüfe die Eingaben und den aktuellen Auftragsstatus.",
    "The fee split was not confirmed. Check your input and the current assignment status.",
  ],
  netTotal: ["Dozierendenhonorar gesamt", "Total lecturer compensation"],
  ownCompensation: ["Dein vereinbartes Honorar", "Your accepted compensation"],
  searchRequests: ["Anfragen suchen", "Search requests"],
  companyRequestsHeading: ["Kursanfragen", "Course requests"],
  moreCompanyRequests: ["Weitere Anfragen anzeigen", "Show more requests"],
  visibleCompanyRequests: [
    "{{shown}} von {{total}} Anfragen angezeigt",
    "{{shown}} of {{total}} requests shown",
  ],
  companyRequestFilters: ["Filter", "Filters"],
  pricePreview: ["Vorschau der Vergütung", "Compensation preview"],
  courseCommission: [
    "Plattformanteil für diesen Auftrag (%)",
    "Platform share for this offer (%)",
  ],
  courseShareMode: ["Berechnung des Plattformanteils", "Platform share basis"],
  courseShareCalculatedEditTotal: [
    "Gesamtbetrag aus der Abrechnungsmenge: {{amount}}",
    "Total based on the billed quantity: {{amount}}",
  ],
  courseShareMissingEditTotal: [
    "Der Gesamtbetrag lässt sich so nicht berechnen. Prüfe den Einheitspreis und die Kurstermine.",
    "The total cannot be calculated from these values. Check the unit price and scheduled sessions.",
  ],
  courseSharePercentMode: ["Prozentual", "Percentage"],
  courseShareDailyMode: [
    "Fester Betrag je Unterrichtstag",
    "Fixed amount per teaching day",
  ],
  courseShareDailyAmount: [
    "Plattformanteil je Unterrichtstag ({{currency}})",
    "Platform share per teaching day ({{currency}})",
  ],
  courseShareDailyHint: [
    "Jeder Unterrichtstag zählt einmal. Der Rest des Auftragsbetrags ist das Dozierendenhonorar.",
    "Each teaching day counts once. The rest of the assignment amount is the lecturer fee.",
  ],
  courseShareDailyInvalid: [
    "Gib einen Betrag mit höchstens zwei Nachkommastellen ein.",
    "Enter an amount with at most two decimal places.",
  ],
  courseShareDailyMissingDays: [
    "Ergänze die Unterrichtstermine mit gültigen Beginn- und Endzeiten.",
    "Add teaching sessions with valid start and end times.",
  ],
  courseShareDailyMissingTotal: [
    "Gib einen gültigen Auftragspreis ein.",
    "Enter a valid assignment price.",
  ],
  courseShareDailyExceeds: [
    "Der gesamte Plattformanteil darf den Auftragspreis nicht übersteigen.",
    "The total platform share cannot exceed the assignment price.",
  ],
  courseShareDailyUnavailable: [
    "Wähle ein Unternehmen ohne aktive Kundenvorlage oder verwende einen prozentualen Anteil.",
    "Select a company without an applied customer preset or use a percentage.",
  ],
  courseShareDailyCalculation_one: [
    "{{amount}} × {{count}} Unterrichtstag = {{total}} Plattformanteil",
    "{{amount}} × {{count}} teaching day = {{total}} platform share",
  ],
  courseShareDailyCalculation_other: [
    "{{amount}} × {{count}} Unterrichtstage = {{total}} Plattformanteil",
    "{{amount}} × {{count}} teaching days = {{total}} platform share",
  ],
  courseShareDailyRecorded: [
    "Fester Plattformanteil je Unterrichtstag: {{amount}}",
    "Fixed platform share per teaching day: {{amount}}",
  ],
  courseCommissionDefault: [
    "Standard sind {{percent}} %. Der Rest des Auftragspreises ist das Dozierendenhonorar.",
    "The default is {{percent}}%. The rest of the assignment price is the lecturer fee.",
  ],
  courseCommissionHint: [
    "Ohne Eingabe gelten die hinterlegten Rollen- und individuellen Honorarsätze.",
    "Leave blank to use the configured role and individual lecturer rates.",
  ],
  courseCommissionNetHint: [
    "Leer lassen, um das Honorar ohne Plattformanteil einzugeben. Ein eingetragener Anteil wechselt zum vollen Auftragspreis.",
    "Leave blank to enter the fee without a platform share. An entered share switches to the full customer price.",
  ],
  courseCommissionRequired: [
    "Gib den Plattformanteil für diesen Auftrag an.",
    "Enter the platform share for this assignment.",
  ],
  courseCommissionPreview: [
    "Dozierendenhonorar und Plattformanteil",
    "Lecturer fee and platform share",
  ],
  invalidSessions: [
    "Prüfe die Termine und ihre Zeitzone. Ende und Beginn müssen eindeutig und in der richtigen Reihenfolge liegen.",
    "Check the sessions and their time zone. Start and end must be unambiguous and correctly ordered.",
  ],
  requestContentHint: [
    "Beschreibe die Lehrinhalte oder hänge ein Lehrmaterial an.",
    "Describe what will be taught or attach teaching material.",
  ],
  requestTeachingMaterial: [
    "Lehrmaterial (optional)",
    "Teaching material (optional)",
  ],
  requestSubmissionContentRequired: [
    "Beschreibe die Lehrinhalte oder hänge ein Lehrmaterial an, um die Anfrage zu senden.",
    "Describe what will be taught or attach teaching material before submitting the request.",
  ],
  requestMaterialUploadFailed: [
    "Die Datei konnte nicht als Lehrmaterial bestätigt werden. Prüfe sie oder wähle eine andere Datei.",
    "The file could not be confirmed as teaching material. Check it or select a different file.",
  ],
  requestContentRequired: [
    "Ergänze eine Beschreibung der Lehrinhalte oder freigegebene Lehrmaterialien in der Anfrage, bevor du den Auftrag veröffentlichst.",
    "Add a description of what will be taught or share teaching materials in the request before publishing the offer.",
  ],
  requestFailed: [
    "Die Anfrage wurde nicht bestätigt. Deine Eingaben bleiben erhalten.",
    "The request was not confirmed. Your entries are retained.",
  ],
  addSession: ["Termin hinzufügen", "Add session"],
  newCustomer: ["Neues Unternehmen anlegen", "Create a company"],
  existingCustomer: [
    "Vorhandenes Unternehmen (optional)",
    "Existing company (optional)",
  ],
  invoiceSearch: ["Rechnungen durchsuchen", "Search invoices"],
  invoiceStatus: ["Rechnungsstatus", "Invoice status"],
  allStatuses: ["Alle Status", "All statuses"],
  allCurrencies: ["Alle Währungen", "All currencies"],
  revenueFilters: ["Umsätze filtern", "Filter revenue"],
  resetRevenueFilters: ["Umsatzfilter zurücksetzen", "Reset revenue filters"],
  revenueMatches_one: ["{{count}} Auftrag", "{{count}} assignment"],
  revenueMatches_other: ["{{count}} Aufträge", "{{count}} assignments"],
  requestStatus: ["Anfragestatus", "Request status"],
  platformVisibility: [
    "Volle Auftragspreise und Plattformanteile sind nur für die autorisierten Rollen sichtbar.",
    "Full contract fees and platform shares are shown only to authorised roles.",
  ],
  splitCorrectionOpen: [
    "Honorar & Aufteilung korrigieren",
    "Correct fee & split",
  ],
  splitCorrectionTitle: [
    "Honorar & Aufteilung nach Besetzung korrigieren",
    "Correct fee & split after assignment",
  ],
  splitCorrectionGrossLocked: [
    "Der vereinbarte Kundenpreis (Brutto) bleibt nach der Bestätigung gesperrt. Du kannst die interne Aufteilung über ein neues Dozierendenhonorar oder den Plattformanteil anpassen.",
    "The confirmed customer price (gross) remains locked after confirmation. You can adjust the internal split by entering a new lecturer fee or target platform share.",
  ],
  splitCorrectionModeNet: [
    "Neues Dozierendenhonorar",
    "New lecturer fee (net)",
  ],
  splitCorrectionModePercent: [
    "Ziel-Plattformanteil (%)",
    "Target platform share (%)",
  ],
  splitCorrectionModeFixed: [
    "Ziel-Plattformanteil (Betrag)",
    "Target platform share (amount)",
  ],
  splitCorrectionNetRate: [
    "Neuer Einheitssatz netto ({{currency}})",
    "New net unit rate ({{currency}})",
  ],
  splitCorrectionNetTotal: [
    "Neues Gesamthonorar netto ({{currency}})",
    "New net total fee ({{currency}})",
  ],
  splitCorrectionPlatformPercent: ["Plattformanteil (%)", "Platform share (%)"],
  splitCorrectionPlatformFixed: [
    "Plattformanteil gesamt ({{currency}})",
    "Total platform share ({{currency}})",
  ],
  splitCorrectionReason: [
    "Begründung (mindestens 5 Zeichen)",
    "Reason (at least 5 characters)",
  ],
  splitCorrectionReasonPlaceholder: [
    "z. B. angepasste Aufteilung nach Rücksprache",
    "e.g. adjusted split after review",
  ],
  splitCorrectionSubmit: [
    "Korrektur verbindlich speichern",
    "Save split correction",
  ],
  splitCorrectionCancel: ["Abbrechen", "Cancel"],
  splitCorrectionUnavailable: [
    "Diese Buchung kann derzeit nicht direkt korrigiert werden (z. B. bereits abgerechnet, in Prüfung, begonnen oder ohne Berechtigung).",
    "This assignment cannot be corrected directly right now (e.g. already invoiced, under review, started, or missing permission).",
  ],
  splitCorrectionInvalidRange: [
    "Das Dozierendenhonorar muss größer als 0 und darf höchstens so hoch wie der Bruttopreis sein.",
    "The lecturer fee must be greater than 0 and cannot exceed the gross price.",
  ],
  splitCorrectionInvalidReason: [
    "Bitte gib eine Begründung mit mindestens 5 Zeichen an.",
    "Please enter a reason with at least 5 characters.",
  ],
  splitCorrectionPreviewGross: [
    "Kundenpreis (gesperrt)",
    "Customer price (locked)",
  ],
  splitCorrectionPreviewPlatform: ["Plattformanteil", "Platform share"],
  splitCorrectionPreviewNet: ["Dozierendenhonorar (neu)", "Lecturer fee (new)"],
  splitCorrectionSaved: [
    "Die korrigierte Aufteilung wurde gespeichert.",
    "The corrected split has been saved.",
  ],
  splitCorrectionConflict: [
    "Der Auftrag wurde zwischenzeitlich geändert (409). Bitte lade den Stand neu.",
    "The assignment changed in the meantime (409). Please reload and try again.",
  ],
  splitCorrectionBadRequest: [
    "Ungültige Werte oder der Vorgang ist gesperrt (22023). Prüfe Honorgrenzen und Abrechnungsstatus.",
    "Invalid values or the assignment is locked (22023). Check fee limits and billing status.",
  ],
  splitCorrectionDenied: [
    "Keine Berechtigung zur Korrektur dieser Preisaufteilung (42501).",
    "You do not have permission to correct this fee split (42501).",
  ],
};
for (const [language, index] of [
  ["de", 0],
  ["en", 1],
] as const)
  i18n.addResourceBundle(
    language,
    "platform",
    Object.fromEntries(Object.entries(pairs).map(([k, v]) => [k, v[index]])),
    true,
    true,
  );
