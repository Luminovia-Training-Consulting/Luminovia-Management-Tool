/** Company evidence and management decisions have their own bilingual labels. */
import i18n from "../../lib/i18n";

const copy = {
  submissions: ["Rechnungseinreichungen", "Invoice submissions"],
  submitBasis: [
    "Reiche eine bereits ausgestellte Rechnung mit dem Beleg zur Prüfung ein.",
    "Submit an already issued invoice and its document for review.",
  ],
  reviewTitle: ["Eingereichte Rechnungen prüfen", "Review submitted invoices"],
  reviewBasis: [
    "Prüfe den Beleg und die zugeordneten Vereinbarungen. Nach der Freigabe erscheint die Rechnung in der Buchhaltung.",
    "Check the document and its agreements. Approval places the invoice in Accounting.",
  ],
  company: ["Unternehmen", "Company"],
  chooseCompany: ["Unternehmen auswählen", "Select a company"],
  noCompanies: [
    "Deinem Konto ist derzeit kein Unternehmen zugeordnet.",
    "Your account has no assigned company.",
  ],
  newSubmission: [
    "Rechnung zur Prüfung einreichen",
    "Submit an invoice for review",
  ],
  newDescription: [
    "Rechnung und geprüften PDF-Beleg für {{company}} einreichen.",
    "Submit the invoice and its verified PDF for {{company}}.",
  ],
  agreements: [
    "Angenommene Vereinbarungen auswählen",
    "Select accepted agreements",
  ],
  findAgreement: ["Vereinbarungen suchen", "Find agreements"],
  noMatchingAgreements: [
    "Keine Vereinbarung passt zur Suche.",
    "No agreements match the search.",
  ],
  staleAgreements: [
    "Einige der ausgewählten Vereinbarungen sind inzwischen nicht mehr verfügbar. Entferne sie und prüfe den Rechnungsbetrag erneut.",
    "Some selected agreements are no longer available. Remove them and check the invoice amount again.",
  ],
  removeStaleAgreements: [
    "Nicht mehr verfügbare Vereinbarungen entfernen",
    "Remove unavailable agreements",
  ],
  amountHint: [
    "Gib den Betrag in der Währung der Vereinbarungen ein, zum Beispiel 100,01.",
    "Enter the amount in the agreed currency, for example 100.01.",
  ],
  amountError: [
    "Gib einen positiven Betrag mit bis zu zwei Nachkommastellen ein.",
    "Enter a positive amount with up to two decimal places.",
  ],
  dateOrderError: [
    "Die Rechnung darf frühestens am Ausstellungsdatum fällig sein.",
    "The invoice cannot be due before its issue date.",
  ],
  differenceRequired: [
    "Erkläre die Abweichung vom vereinbarten Betrag mit mindestens fünf Zeichen.",
    "Explain the difference from the agreed amount in at least five characters.",
  ],
  noCandidates: [
    "Für dieses Unternehmen gibt es derzeit keine freien abrechenbaren Vereinbarungen.",
    "There are no available billable agreements for this company.",
  ],
  moreAgreements: ["Weitere Vereinbarungen laden", "Load more agreements"],
  retryMoreAgreements: [
    "Weitere Vereinbarungen erneut laden",
    "Retry loading more agreements",
  ],
  agreementRefreshFailed: [
    "Die aktuellen Vereinbarungen konnten nicht geprüft werden.",
    "The current agreements could not be verified.",
  ],
  pdf: ["Rechnungs-PDF", "Invoice PDF"],
  invalidPdf: [
    "Die PDF konnte nicht zur Prüfung übernommen werden. Wähle eine gültige Rechnungs-PDF.",
    "The PDF could not be accepted for review. Select a valid invoice PDF.",
  ],
  retryPdf: ["PDF-Upload erneut versuchen", "Retry PDF upload"],
  reusePdf: [
    "Bisherige geprüfte PDF verwenden",
    "Use the previous verified PDF",
  ],
  submit: ["Rechnung einreichen", "Submit invoice"],
  submitted: [
    "Die Rechnung wurde zur Prüfung eingereicht.",
    "The invoice was submitted for review.",
  ],
  submissionError: [
    "Die Einreichung konnte nicht bestätigt werden. Versuche es mit denselben Daten erneut.",
    "The submission could not be confirmed. Retry with the same details.",
  ],
  submissionConflict: [
    "Rechnungsnummer, Betrag oder ausgewählte Vereinbarungen stimmen nicht mit dem aktuellen Abrechnungsstand überein. Aktualisiere die Vereinbarungen und prüfe die Rechnung.",
    "The invoice number, amount or selected agreements conflict with the current billing records. Refresh the agreements and check the invoice.",
  ],
  refreshAgreements: ["Vereinbarungen aktualisieren", "Refresh agreements"],
  pending: ["In Prüfung", "Pending review"],
  approved: ["Freigegeben", "Approved"],
  rejected: ["Abgelehnt", "Rejected"],
  all: ["Alle Status", "All statuses"],
  status: ["Prüfstatus", "Review status"],
  refreshSubmissions: ["Einreichungen aktualisieren", "Refresh submissions"],
  empty: [
    "Für diese Auswahl gibt es keine Einreichungen.",
    "No submissions match this selection.",
  ],
  loadMore: ["Weitere Einreichungen laden", "Load more submissions"],
  loadingMore: [
    "Weitere Einreichungen werden geladen",
    "Loading more submissions",
  ],
  retryMore: [
    "Weitere Einreichungen erneut laden",
    "Retry loading more submissions",
  ],
  submittedOn: ["Eingereicht am {{date}}", "Submitted {{date}}"],
  reviewedOn: ["Entschieden am {{date}}", "Decided {{date}}"],
  reviewReason: ["Begründung zur Prüfung", "Review explanation"],
  approve: ["Rechnung freigeben", "Approve invoice"],
  reject: ["Einreichung ablehnen", "Reject submission"],
  approvedNotice: [
    "Die freigegebene Rechnung wurde in der Buchhaltung erfasst.",
    "The approved invoice was recorded in Accounting.",
  ],
  rejectedNotice: [
    "Die Einreichung wurde abgelehnt.",
    "The submission was rejected.",
  ],
  reviewInvoice: ["Rechnung {{number}} prüfen", "Review invoice {{number}}"],
  reviewDescription: [
    "Rechnung {{number}} von {{company}}",
    "Invoice {{number}} from {{company}}",
  ],
  download: ["Rechnungs-PDF herunterladen", "Download invoice PDF"],
  downloadError: [
    "Der Rechnungsbeleg konnte nicht geöffnet werden.",
    "The invoice document could not be opened.",
  ],
  reason: ["Begründung", "Explanation"],
  reasonHint: [
    "Bei Ablehnung oder abweichendem Betrag ist eine Begründung nötig. Das Unternehmen sieht sie.",
    "Provide an explanation for rejection or a difference in amount. The company can see it.",
  ],
  reviewError: [
    "Die Entscheidung konnte nicht gespeichert werden. Prüfe Betrag, Begründung und aktuellen Stand.",
    "The decision could not be saved. Check the amount, explanation and current status.",
  ],
  changed: [
    "Die Einreichung wurde inzwischen geändert. Öffne den aktuellen Stand erneut.",
    "The submission has changed. Open the current version to continue.",
  ],
  reviewAgreements_one: [
    "{{count}} zugeordnete Vereinbarung",
    "{{count}} linked agreement",
  ],
  reviewAgreements_other: [
    "{{count}} zugeordnete Vereinbarungen",
    "{{count}} linked agreements",
  ],
  reviewConfirmation: [
    "Ich habe den PDF-Beleg mit den Rechnungsdaten abgeglichen.",
    "I checked the PDF against the invoice details.",
  ],
  reviewUnavailable: [
    "Dein Konto hat keinen Zugriff auf die Rechnungsprüfung.",
    "Your account cannot access invoice review.",
  ],
} as const;

for (const [index, language] of ["de", "en"].entries()) {
  i18n.addResourceBundle(
    language,
    "companyInvoiceIntake",
    Object.fromEntries(
      Object.entries(copy).map(([key, messages]) => [key, messages[index]]),
    ),
    true,
    true,
  );
}
