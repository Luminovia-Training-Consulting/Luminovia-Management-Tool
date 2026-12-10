/** Labels and date basis for the internal report in both portal languages. */
import i18n from "../../lib/i18n";

const labels = {
  title: ["Dozierendenfinanzen", "Lecturer finances"],
  overview: ["Übersicht", "Overview"],
  navigation: ["Finanzanalysen", "Finance analytics"],
  intro: [
    "Honorare, Rechnungen und Zahlungen für ein Dozentenkonto auswerten.",
    "Review fees, invoices and payments for one lecturer account.",
  ],
  search: ["Dozierende suchen", "Search lecturers"],
  applySearch: ["Suchen", "Search"],
  account: ["Dozentenkonto", "Lecturer account"],
  selectAccount: ["Konto auswählen", "Select an account"],
  accountLimit: [
    "Die Suche zeigt bis zu 50 Konten. Suche bei Bedarf nach dem Namen.",
    "Search shows up to 50 accounts. Search by name to narrow the results.",
  ],
  emptyAccounts: [
    "Keine passenden Konten gefunden.",
    "No matching accounts found.",
  ],
  emptyReport: [
    "Für dieses Konto liegen im gewählten Zeitraum keine Finanz- oder Unterrichtsdaten vor.",
    "There are no finance or teaching records for this account in the selected date range.",
  ],
  offline: [
    "Verbinde dich mit dem Internet, um aktuelle Dozierendenfinanzen zu laden.",
    "Connect to the internet to load current lecturer finances.",
  ],
  assignments: [
    "Auftragsstarts im Zeitraum",
    "Assignment starts in this period",
  ],
  assignmentDetails: ["Aufträge im Zeitraum", "Assignments in this period"],
  assignmentWorkload: [
    "Im gewählten Zeitraum · {{sessions}} · {{hours}}",
    "Selected period · {{sessions}} · {{hours}}",
  ],
  assignmentBasis: [
    "Die Liste erfasst alle Aufträge mit Unterricht im Zeitraum. Die Honorare hier gelten jeweils für den gesamten Auftrag.",
    "This list includes every assignment with teaching in the selected period. Each fee covers the whole assignment.",
  ],
  assignmentCount: ["Aufträge mit Unterricht", "Assignments with teaching"],
  upcoming: ["Bevorstehend", "Upcoming"],
  in_progress: ["Laufend", "In progress"],
  completed: ["Abgeschlossen", "Completed"],
  assignmentFee: ["Vereinbartes Honorar", "Agreed fee"],
  assignmentGross: ["Erfasster Kundenpreis", "Recorded customer price"],
  assignmentPlatform: [
    "Plattformanteil laut Vereinbarung",
    "Agreed platform share",
  ],
  amountNotRecorded: ["Nicht hinterlegt", "Not recorded"],
  assignmentFeeTotal: [
    "Gesamthonorare · {{currency}}",
    "Total assignment fees · {{currency}}",
  ],
  outsidePeriodFee: [
    "Das Honorar gehört zum ersten Termin außerhalb dieses Zeitraums.",
    "This fee is attributed to the first session, outside these dates.",
  ],
  internalBilling: ["Keine Abrechnung im Portal", "No billing in the portal"],
  emptyAssignments: [
    "Keine aktiven Unterrichtstermine für dieses Konto im gewählten Zeitraum.",
    "No active teaching sessions for this account in the selected period.",
  ],
  moreAssignments: ["Weitere Aufträge laden", "Load more assignments"],
  loadingAssignments: ["Aufträge werden geladen …", "Loading assignments…"],
  sessions: ["Unterrichtstermine", "Teaching sessions"],
  teachingTime: ["Unterrichtszeit", "Teaching time"],
  fees: ["Vereinbarte Honorare", "Agreed fees"],
  invoiced: ["Rechnungsbeträge", "Amounts invoiced"],
  outstanding: ["Noch offen", "Outstanding"],
  paid: ["Ausgezahlt nach Rückzahlungen", "Paid after repayments"],
  invoices: ["Rechnungen", "Invoices"],
  gross: ["Erfasste Kundenpreise", "Recorded customer prices"],
  platform: ["Erfasste Plattformanteile", "Recorded platform shares"],
  missingGross: ["Fehlende Kundenpreiswerte", "Missing customer price records"],
  currencyTotals: ["Beträge in {{currency}}", "Amounts in {{currency}}"],
  month: ["Monat", "Month"],
  monthlyWorkload: [
    "Unterricht und Auftragsstarts",
    "Teaching and assignment starts",
  ],
  monthlyTeaching: ["Unterricht je Monat", "Teaching by month"],
  monthlyFinance: [
    "Monatswerte in {{currency}}",
    "Monthly amounts in {{currency}}",
  ],
  trends: ["Monatsverlauf", "Monthly trend"],
  trendCurrency: ["Währung für den Verlauf", "Trend currency"],
  reportBasis: ["Berechnungsgrundlage", "How amounts are calculated"],
  basisTeaching: [
    "Aufträge und aktuell vereinbarte Honorare zählen zum ersten aktiven Unterrichtstermin. Die Unterrichtszeit umfasst die Terminabschnitte im gewählten Zeitraum.",
    "Assignments and currently agreed fees count on the first active teaching session. Teaching time covers the parts of sessions within the selected period.",
  ],
  basisInvoices: [
    "Rechnungsbeträge und offene Beträge beziehen sich auf Rechnungen aus dem gewählten Zeitraum. Der offene Betrag ergibt sich abzüglich erfasster Zahlungen.",
    "Invoiced and outstanding amounts refer to invoices issued in the selected period. Outstanding amounts deduct recorded payments.",
  ],
  basisCash: [
    "Auszahlungen zählen zum Zahlungsdatum, Rückzahlungen zum Datum des Rückeingangs. Beträge bleiben in ihrer Originalwährung.",
    "Payments count on the payment date and repayments on the date received. Amounts use their original currencies.",
  ],
  basisGross: [
    "Kundenpreise und Plattformanteile stammen aus der ursprünglichen Auftragsabrechnung. Die Auswertung weist fehlende Kundenpreiswerte aus.",
    "Customer prices and platform shares come from the original assignment ledger. The report counts missing customer price records.",
  ],
  help: ["Hilfe zur Auswertung", "Report help"],
  csv: ["CSV herunterladen", "Download CSV"],
  json: ["JSON herunterladen", "Download JSON"],
  preparing: ["Export wird vorbereitet …", "Preparing export…"],
  exportError: [
    "Der Export konnte nicht erstellt werden.",
    "The export could not be created.",
  ],
} as const;

for (const [locale, index] of [
  ["de", 0],
  ["en", 1],
] as const) {
  i18n.addResourceBundle(
    locale,
    "lecturerFinance",
    Object.fromEntries(
      Object.entries(labels).map(([key, value]) => [key, value[index]]),
    ),
  );
}
