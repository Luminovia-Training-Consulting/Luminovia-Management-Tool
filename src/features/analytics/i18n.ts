import i18n from "../../lib/i18n";

const labels = {
  description: [
    "Aufträge, Unterrichtszeiten und Finanzen im ausgewählten Zeitraum.",
    "Assignments, teaching time and finances for the selected period.",
  ],
  personal: ["Meine Aufträge", "My assignments"],
  company: ["Unternehmensansicht", "Company view"],
  staff: ["Management und Administration", "Management and administration"],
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
  reportWindow: ["Wie im Bericht", "Match report dates"],
  forecastMode: ["Auftragsstatus", "Forecast scope"],
  separatePeriod: [
    "Der Bericht umfasst mehr als 367 Tage. Wähle für die Kursfinanzen einen eigenen Zeitraum.",
    "This report spans more than 367 days. Select a separate period for course finances.",
  ],
  financeComparison: [
    "Bestätigte und mögliche Kursfinanzen",
    "Confirmed and potential course finances",
  ],
  currentQuarter: ["Laufendes Quartal", "Current quarter"],
  currentYear: ["Laufendes Kalenderjahr", "Current calendar year"],
  fullOccupancy: [
    "Wenn alle offenen Stellen besetzt werden",
    "If all open positions are filled",
  ],
  openVolume: ["Offenes Auftragsvolumen", "Open volume"],
  openProfit: ["Zusätzlicher Plattformgewinn", "Additional platform profit"],
  possibleRevenue: ["Möglicher Gesamtumsatz", "Possible revenue"],
  possibleProfit: ["Möglicher Plattformgewinn", "Possible platform profit"],
  potentialBasis: [
    "Der mögliche Umsatz umfasst bestätigte Aufträge, offene Stellen und bepreiste Anfragen. Zum bestätigten Gewinn kommen nur offene Stellen mit bekannter Aufteilung hinzu. Anfragen zählen nur zum Umsatz.",
    "Possible revenue includes confirmed work, open positions and priced requests. Only open positions with a known split add to confirmed profit. Requests affect revenue only.",
  ],
  partialPotential: [
    "Bei offenen Positionen fehlen Preise oder Honorare. Der Vergleich berücksichtigt nur bekannte Beträge.",
    "Some prices or fees are missing. The comparison includes known amounts only.",
  ],
  potentialUnavailable: [
    "Das offene Volumen ist momentan nicht verfügbar.",
    "Open volume is currently unavailable.",
  ],
  forecastWindow: ["Zeitraum der Kursfinanzen", "Course finance period"],
  forecastDays: ["Nächste {{count}} Tage", "Next {{count}} days"],
  nextCalendarQuarter: ["Nächstes Kalenderquartal", "Next calendar quarter"],
  calendarYear: ["Kalenderjahr", "Calendar year"],
  forecastYear: ["Kalenderjahr auswählen", "Select calendar year"],
  forecastCurrency: ["Währung der Kursfinanzen", "Course finance currency"],
  confirmedPlatformMargin: [
    "Plattformgewinn aus bestätigten Aufträgen",
    "Platform contribution from confirmed work",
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
  confirmedCourseCount: ["Bestätigte Kurse", "Confirmed courses"],
  confirmedAssignmentCount: ["Bestätigte Zuweisungen", "Confirmed allocations"],
  confirmedAssignmentCurrencyCount: [
    "Bestätigte Zuweisungen in {{currency}}",
    "Confirmed allocations in {{currency}}",
  ],
  confirmedCountScope: [
    "Kurse und Zuweisungen werden über alle Währungen gezählt.",
    "Course and allocation counts include all currencies.",
  ],
  internalRevenueMissing_one: [
    "Bei einer bestätigten internen Durchführung fehlt der Kundenpreis.",
    "One confirmed internal course has no customer price on record.",
  ],
  internalRevenueMissing_other: [
    "Bei {{count}} bestätigten internen Durchführungen fehlt der Kundenpreis.",
    "{{count}} confirmed internal courses have no customer price on record.",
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
  financeForecast: ["Bestätigte Kursfinanzen", "Confirmed course finances"],
  revenueConfirmed: [
    "Bestätigter Umsatz (bekannt)",
    "Confirmed revenue (known)",
  ],
  revenueExpected: ["Erwarteter bekannter Umsatz", "Expected known revenue"],
  revenueForecastTiming: [
    "Bestätigte und gewichtete offene Aufträge nach geplantem Kursbeginn. Die Beträge zeigen den Auftragswert; Zahlungseingänge können später folgen.",
    "Confirmed and weighted open work by scheduled course start. These amounts reflect contract value; cash may arrive later.",
  ],
  forecastCosts: ["Dozentenkosten im Monatsverlauf", "Monthly lecturer costs"],
  confirmedCosts: ["Bestätigte Dozentenkosten", "Confirmed lecturer costs"],
  confirmedForecastBasis: [
    "Verbindlich vereinbarte Beträge nach Kursbeginn. Zahlungseingänge und Auszahlungen stehen separat in den Buchungen.",
    "Confirmed contract amounts by course start. Actual receipts and payments are shown separately in the payment records.",
  ],
  confirmedMarginBasis: [
    "Erfasste Kundenpreise abzüglich der zugehörigen vereinbarten Honorare, vor weiteren Kosten und Steuern.",
    "Recorded customer prices less their agreed lecturer fees, before other costs and taxes.",
  ],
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
