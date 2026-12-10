import i18n from "../../lib/i18n";

const labels = {
  description: [
    "Aufträge, Unterrichtszeiten und Finanzen im ausgewählten Zeitraum.",
    "Assignments, teaching time and finances for the selected period.",
  ],
  sampleNotice: [
    "Fiktive Beispieldaten. Für die Auswertung gilt der {{date}} als heutiges Datum.",
    "Fictional sample data. The report uses {{date}} as today.",
  ],
  sampleEmpty: [
    "Für diesen Zeitraum gibt es keine Beispieldaten.",
    "There is no sample data for this period.",
  ],
  sampleScenarioBasis: [
    "Beispiel für die nächsten 90 Tage. Die Annahmewahrscheinlichkeit gewichtet die Einnahmen und Kosten der offenen Aufträge.",
    "Example for the next 90 days. The acceptance probability weights revenue and costs for open work.",
  ],
  personal: ["Meine Aufträge", "My assignments"],
  company: ["Unternehmensansicht", "Company view"],
  staff: ["Management und Administration", "Management and administration"],
  scope: ["Ansicht", "View"],
  organisation: ["Unternehmen", "Company"],
  allOrganisations: [
    "Alle Unternehmen und Aufträge ohne Zuordnung",
    "All companies and unassigned work",
  ],
  period: ["Zeitraum", "Reporting period"],
  around: ["Vergangenheit und Vorschau", "History and outlook"],
  historyYear: ["Letzte 12 Monate bis heute", "Last 12 months to date"],
  nextQuarter: ["Nächste 90 Tage", "Next 90 days"],
  nextCalendarYear: ["Nächstes Kalenderjahr", "Next calendar year"],
  yearToDate: ["Dieses Jahr bis heute", "Year to date"],
  previousQuarter: [
    "Letztes abgeschlossenes Quartal",
    "Last completed quarter",
  ],
  resetFilters: ["Filter zurücksetzen", "Reset filters"],
  reportFilters: ["Auswertung filtern", "Filter report"],
  financeJsonTitle: ["Finanzanalyse", "Finance analytics"],
  financeJsonDescription: [
    "Monatliche Aufträge, Unterrichtszeiten und Beträge in Originalwährung für die gewählte Auswertung.",
    "Monthly assignments, teaching time and amounts in original currencies for the selected report.",
  ],
  financeJsonOpen: ["Exporte für diese Auswertung", "Exports for this report"],
  financeJsonDownload: ["Finanzanalyse als JSON", "Finance analytics JSON"],
  financeCsvDownload: ["Finanzanalyse als CSV", "Finance analytics CSV"],
  financeJsonPreparing: ["Auswertung wird vorbereitet …", "Preparing report…"],
  financeJsonError: [
    "Die aktuelle Finanzanalyse konnte nicht exportiert werden.",
    "Could not export the current finance report.",
  ],
  financeJsonCompanyUnavailable: [
    "Das gewählte Unternehmen ist für diese Auswertung nicht verfügbar.",
    "The selected company is unavailable for this report.",
  ],
  companySearch: ["Unternehmen suchen", "Search companies"],
  noCompanyMatches: ["Keine passenden Unternehmen", "No matching companies"],
  timelineFilter: ["Zeige im Auftragsdiagramm", "Show in the assignment chart"],
  allSeries: ["Alle Zeitstatus", "All time statuses"],
  forecastWindow: ["Vorschauzeitraum", "Forecast window"],
  forecastDays: ["Nächste {{count}} Tage", "Next {{count}} days"],
  nextCalendarQuarter: ["Nächstes Kalenderquartal", "Next calendar quarter"],
  calendarYear: ["Kalenderjahr", "Calendar year"],
  forecastYear: ["Kalenderjahr auswählen", "Select calendar year"],
  forecastCurrency: ["Währung der Vorschau", "Forecast currency"],
  platformMargin: ["Bekannte Plattformmarge", "Known platform margin"],
  confirmedPlatformMargin: [
    "Bestätigte bekannte Marge",
    "Confirmed known margin",
  ],
  scenarioPlatformMargin: [
    "Gewichtete Marge bepreister Angebote",
    "Weighted margin on priced offers",
  ],
  platformMarginBasis: [
    "Auftragshonorar abzüglich Dozentenvergütung, vor weiteren Kosten und Steuern. Bei offenen Angeboten zählt nur der bepreiste Teil; unveröffentlichte Anfragen sind hier nicht enthalten. Keine Zahlungseingänge.",
    "Contract fees less lecturer compensation, before overhead and taxes. Only priced open positions are included; unpublished requests are excluded. These are not receipts.",
  ],
  unknownPipelineMargin: [
    "Offene Plätze ohne berechenbare Marge, nicht enthalten: {{count}}.",
    "Open positions with no calculable margin, excluded: {{count}}.",
  ],
  personalScenario: [
    "Persönliches Honorarszenario",
    "Personal income scenario",
  ],
  personalScenarioBasis: [
    "Bestätigte Honorare plus deine Annahme für volle zukünftige Monate im Berichtszeitraum. Die Annahme wird nicht gespeichert. Das sind keine erwarteten Zahlungseingänge.",
    "Confirmed fees plus your assumption for full future months in the reporting period. The assumption is not saved. These are not expected cash receipts.",
  ],
  personalExtraInput: [
    "Zusatzhonorar je vollem zukünftigen Monat ({{currency}})",
    "Extra income per full future month ({{currency}})",
  ],
  personalExtra: ["Geplantes Zusatzhonorar", "Planned extra income"],
  personalEstimate: ["Honorare im Szenario", "Scenario income"],
  personalNoFullMonth: [
    "Wähle für Zusatzhonorare einen Zeitraum mit mindestens einem vollen zukünftigen Monat.",
    "To model extra income, select a range with at least one full future month.",
  ],
  personalExtraInvalid: [
    "Gib einen Betrag zwischen 0 und 1.000.000 mit höchstens zwei Nachkommastellen ein.",
    "Enter an amount from 0 to 1,000,000 with up to two decimal places.",
  ],
  personalPaymentsTrend: [
    "Meine erfassten Zahlungen im Monatsverlauf",
    "My recorded monthly payments",
  ],
  personalReceipts: [
    "Meine erfassten Zahlungseingänge",
    "My recorded receipts",
  ],
  profileOutlook: ["Meine nächsten 90 Tage", "My next 90 days"],
  profileOutlookBasis: [
    "Eigene bestätigte Aufträge, geplante Unterrichtszeit und Honorare nach Kursbeginn. Keine Zahlungsvorschau.",
    "Your confirmed assignments, scheduled teaching time and fees by course start. Not a payment forecast.",
  ],
  openPersonalAnalytics: [
    "Meine Finanzanalyse öffnen",
    "Open my finance analytics",
  ],
  emptyScenario: [
    "Für diese Währung liegen keine Vorschauwerte vor.",
    "There are no forecast values in this currency.",
  ],
  cumulative: ["Kumuliert", "Cumulative"],
  monthly: ["Monatswerte", "Monthly values"],
  financeView: ["Darstellung", "Display"],
  cumulativeData: [
    "Kumulierte Werte als Tabelle",
    "Cumulative values as a table",
  ],
  custom: ["Benutzerdefinierter Zeitraum", "Custom dates"],
  from: ["Von", "From"],
  through: ["Bis einschließlich", "Through"],
  apply: ["Zeitraum anwenden", "Apply dates"],
  invalidPeriod: [
    "Wähle einen gültigen Zeitraum von höchstens 731 Tagen.",
    "Choose a valid range of up to 731 days.",
  ],
  unavailable: [
    "Für dieses Konto sind keine Analysen verfügbar.",
    "Analytics are unavailable for this account.",
  ],
  timeZone: [
    "Zeitzone der Auswertung: {{zone}}",
    "Reporting time zone: {{zone}}",
  ],
  currency: ["Währung", "Currency"],
  past: ["Vergangen", "Past"],
  future: ["Bevorstehend", "Upcoming"],
  monthlyMetric: ["Kennzahl im Monatsvergleich", "Monthly metric"],
  assignments: ["Bestätigte Aufträge", "Confirmed assignments"],
  monthlyHours: ["Unterrichtsstunden pro Monat", "Teaching hours by month"],
  allocationNote: [
    "Jeder Auftrag zählt im Monat seines ersten aktiven Termins. Mehrtägige Aufträge zählen einmal. Freigegebene Termine sind ausgeschlossen.",
    "Each assignment counts in the month of its first active session. Multi-day assignments count once. Released sessions are excluded.",
  ],
  open: ["Offene Plätze", "Open positions"],
  openNote: [
    "Noch besetzbare Plätze in veröffentlichten Aufträgen mit künftigem Beginn.",
    "Unfilled positions in published assignments with a future start.",
  ],
  hours: ["Unterrichtszeit laut Terminplan", "Scheduled teaching time"],
  hoursNote: [
    "Vergangene und künftige Stunden stammen aus dem Terminplan. Monatsgrenzen teilen die Dauer auf.",
    "Past and upcoming hours come from the timetable. Time is split across month boundaries.",
  ],
  scheduledHours: ["{{value}} Std.", "{{value}} hr"],
  emptyHours: [
    "Keine Unterrichtszeit in diesem Zeitraum.",
    "No scheduled teaching time in this period.",
  ],
  month: ["Monat", "Month"],
  data: ["Monatswerte als Tabelle", "Monthly values as a table"],
  openTable: ["Tabelle", "Table"],
  openTableFor: ["Tabelle öffnen – {{report}}", "Open table for {{report}}"],
  financialTrend: ["Finanzverlauf", "Financial trend"],
  financeMetric: ["Kennzahl", "Metric"],
  comparison: [
    "Auftragshonorare und Dozentenvergütung vergleichen",
    "Compare contract fees and lecturer compensation",
  ],
  fees: ["Dozentenvergütung", "Lecturer compensation"],
  gross: ["Auftragshonorare", "Contract fees"],
  lecturerCash: ["Erfasste Dozentenzahlungen", "Recorded lecturer payments"],
  customerCash: [
    "Erfasste Zahlungen von Unternehmen",
    "Recorded payments from companies",
  ],
  cash: ["Erfasst", "Recorded"],
  pastConfirmed: ["Bestätigt, vergangen", "Confirmed, past"],
  futureConfirmed: ["Bestätigt, bevorstehend", "Confirmed, upcoming"],
  commitmentNote: [
    "Bestätigte Beträge werden dem ersten aktiven Termin zugeordnet. Die Vorschau umfasst bereits bestätigte Aufträge.",
    "Confirmed amounts are allocated to the first active session. The outlook includes work already confirmed.",
  ],
  cashNote: [
    "Die Monatswerte berücksichtigen erfasste Zahlungen, Rückzahlungen und Stornos zum jeweiligen Buchungsdatum.",
    "Monthly totals include recorded payments, repayments and reversals by their effective dates.",
  ],
  unknownGross_one: [
    "Bei einem bestätigten Auftrag in dieser Währung fehlt der Auftragsbetrag. Die Anzeige summiert die bekannten Beträge.",
    "One confirmed assignment in this currency has no contract amount on record. The figures sum the known amounts.",
  ],
  unknownGross_other: [
    "Bei {{count}} bestätigten Aufträgen in dieser Währung fehlt der Auftragsbetrag. Die Anzeige summiert die bekannten Beträge.",
    "{{count}} confirmed assignments in this currency have no contract amount on record. The figures sum the known amounts.",
  ],
  recordedPaymentsTrend: [
    "Erfasste Zahlungen im Monatsverlauf",
    "Recorded monthly payments",
  ],
  customerPaymentsIn: ["Zahlungseingänge von Unternehmen", "Customer receipts"],
  lecturerPaymentsOut: ["Auszahlungen an Dozierende", "Lecturer payments"],
  cashTable: ["Zahlungen als Tabelle", "Payments as a table"],
  cashScope: [
    "Dozentenzahlungen stehen in der Gesamtansicht zur Verfügung, da eine Rechnung mehrere Unternehmen betreffen kann.",
    "Lecturer payments are available in the all-company view because one invoice can cover several companies.",
  ],
  scenario: ["Vorschau für offene Aufträge", "Open work scenario"],
  revenueForecast: ["Erwarteter Umsatz", "Expected revenue"],
  financeForecast: ["Vorschau bestätigter Aufträge", "Confirmed work outlook"],
  revenueConfirmed: ["Bestätigter bekannter Umsatz", "Confirmed known revenue"],
  revenueExpected: ["Erwarteter bekannter Umsatz", "Expected known revenue"],
  revenueForecastTiming: [
    "Bestätigte und gewichtete offene Aufträge nach geplantem Kursbeginn. Die Beträge zeigen den Auftragswert; Zahlungseingänge können später folgen.",
    "Confirmed and weighted open work by scheduled course start. These amounts reflect contract value; cash may arrive later.",
  ],
  forecastCosts: ["Dozentenkosten im Monatsverlauf", "Monthly lecturer costs"],
  confirmedCosts: ["Bestätigte Dozentenkosten", "Confirmed lecturer costs"],
  forecastOptions: ["Zeitraum und Währung", "Period and currency"],
  confirmedForecastBasis: [
    "Vereinbarte Beträge nach geplantem Kursbeginn. Zahlungseingänge und Auszahlungen werden am tatsächlichen Buchungsdatum erfasst.",
    "Agreed amounts by scheduled course start. Receipts and payments are recorded on the effective payment date.",
  ],
  confirmedMarginBasis: [
    "Bekannter Auftragswert abzüglich vereinbarter Dozentenvergütung, vor weiteren Kosten und Steuern.",
    "Known contract value less agreed lecturer compensation, before other costs and taxes.",
  ],
  marginData: ["Marge je Monat", "Margin by month"],
  revenueForecastTimingShort: [
    "Auftragswerte nach geplantem Kursbeginn. Zahlungen können später eingehen.",
    "Contract values by scheduled course start. Payments may arrive later.",
  ],
  scenarioBasis: [
    "Für alle Unternehmen im gewählten Vorschauzeitraum. Die Annahmewahrscheinlichkeit gewichtet offene Plätze. Vorliegende Unternehmensanfragen fließen bei freigegebener Bruttosicht in die Auftragshonorare ein.",
    "Across all companies in the selected forecast window. The acceptance probability weights open positions. With gross finance access, submitted requests also contribute to estimated contract fees.",
  ],
  probability: ["Annahmewahrscheinlichkeit", "Acceptance probability"],
  scenarioFees: ["Geschätzte Dozentenkosten", "Estimated lecturer costs"],
  scenarioGross: [
    "Geschätzte bekannte Auftragshonorare",
    "Estimated known contract fees",
  ],
  unknownPipeline_one: [
    "Für einen offenen Platz ist die Vergütung noch unbestimmt.",
    "Compensation is undetermined for one open position.",
  ],
  unknownPipeline_other: [
    "Für {{count}} offene Plätze fehlt eine bestimmbare Vergütung.",
    "Compensation is undetermined for {{count}} open positions.",
  ],
  notAvailable: ["Keine belastbare Schätzung", "Estimate unavailable"],
} as const;

for (const [index, language] of ["de", "en"].entries()) {
  i18n.addResourceBundle(
    language,
    "analytics",
    Object.fromEntries(
      Object.entries(labels).map(([key, translations]) => [
        key,
        translations[index],
      ]),
    ),
  );
}
