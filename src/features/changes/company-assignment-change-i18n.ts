/** Labels for the company submission and its management decision. */
import i18n from "../../lib/i18n";

const labels = {
  title: ["Änderung für Auftrag beantragen", "Request an assignment change"],
  panel: ["Auftragsänderungen", "Assignment changes"],
  requestHistory: ["Verlauf der Änderungsanträge", "Change request history"],
  noRequestHistory: [
    "Für diesen Auftrag sind keine Änderungsanträge vorhanden.",
    "No change requests are recorded for this assignment.",
  ],
  companyRequest: ["Unternehmensantrag", "Company request"],
  description: [
    "Wähle die Änderungen aus und begründe den Antrag. Das Management prüft ihn; bis zur Entscheidung gilt der bestehende Auftrag.",
    "Select the changes and explain the request. Management reviews it. The current assignment applies until a decision is made.",
  ],
  reviewDescription: [
    "Das Management entscheidet über den Unternehmensantrag. Eine Freigabe übernimmt die geprüften Angaben direkt in den Auftrag.",
    "Management decides on the company request. Approval applies the reviewed details directly to the assignment.",
  ],
  assignment: ["Auftrag", "Assignment"],
  assignmentTitle: ["Auftragstitel", "Assignment title"],
  jsonImport: ["Änderungen aus JSON laden", "Load changes from JSON"],
  jsonHelp: [
    "Lade eine JSON-Datei oder füge JSON ein. Das Laden ersetzt die Vorschlagsfelder. Prüfe sie anschließend und reiche den Antrag separat beim Management ein.",
    "Choose a JSON file or paste JSON. Loading replaces the proposal fields. Review them and submit the request to management separately.",
  ],
  jsonFile: ["JSON-Datei auswählen", "Choose JSON file"],
  jsonText: ["Änderungsvorschlag als JSON", "Change proposal JSON"],
  jsonExample: ["JSON-Vorlage herunterladen", "Download JSON template"],
  jsonDownloadFailed: [
    "Die JSON-Vorlage konnte nicht heruntergeladen werden.",
    "The JSON template could not be downloaded.",
  ],
  jsonLoad: ["In das Formular übernehmen", "Load into form"],
  jsonLoaded: [
    "Die Werte stehen zur Prüfung im Formular.",
    "The values are ready for review in the form.",
  ],
  jsonInvalid: [
    "Das JSON ist ungültig oder größer als 128 KiB. Prüfe das Format anhand des Beispiels.",
    "The JSON is invalid or larger than 128 KiB. Check the format against the example.",
  ],
  jsonWrongAssignment: [
    "Das JSON gehört zu einem anderen Auftrag. Wähle den passenden Auftrag oder verwende dessen JSON-Beispiel.",
    "The JSON belongs to a different assignment. Select the matching assignment or use its JSON example.",
  ],
  jsonStale: [
    "Der Auftrag wurde seit diesem JSON-Stand geändert. Öffne den Antrag mit den aktuellen Daten erneut und prüfe deinen Vorschlag.",
    "The assignment has changed since this JSON version. Reopen the request with the latest assignment and review your proposal.",
  ],
  jsonUnavailable: [
    "Mindestens ein Feld ist für diesen Auftrag nicht zur Änderung verfügbar.",
    "At least one field cannot be proposed for this assignment.",
  ],
  titleError: ["Gib einen Auftragstitel ein.", "Enter an assignment title."],
  reason: ["Begründung", "Reason"],
  reasonHelp: [
    "Beschreibe kurz, warum die Änderung nötig ist.",
    "Briefly explain why the change is needed.",
  ],
  reasonError: [
    "Gib eine Begründung mit mindestens fünf Zeichen ein.",
    "Enter a reason of at least five characters.",
  ],
  details: ["Was soll geändert werden?", "What should change?"],
  dates: ["Termine", "Dates"],
  addDate: ["Termin hinzufügen", "Add date"],
  removeDate: ["Termin {{number}} entfernen", "Remove date {{number}}"],
  start: ["Termin {{number}} beginnt", "Date {{number}} starts"],
  end: ["Termin {{number}} endet", "Date {{number}} ends"],
  dateHelp: [
    "Termine in der Auftragszeitzone {{zone}}.",
    "Dates use the assignment time zone, {{zone}}.",
  ],
  dateError: [
    "Prüfe die Start- und Endzeiten. Termine müssen in der Zukunft liegen und dürfen sich nicht überschneiden.",
    "Check the start and end times. Dates must be in the future and must not overlap.",
  ],
  location: ["Lernort", "Venue"],
  scope: ["Leistungsumfang", "Scope of work"],
  pricing: ["Auftragspreis des Unternehmens", "Company assignment price"],
  unitAmount: ["Preis je Abrechnungseinheit", "Price per billing unit"],
  totalAmount: ["Gesamtpreis", "Total price"],
  priceError: [
    "Gib einen positiven Preis mit bis zu zwei Nachkommastellen ein.",
    "Enter a positive price with up to two decimal places.",
  ],
  originalPrice: [
    "Aktuell {{price}} · {{unit}}",
    "Current {{price}} · {{unit}}",
  ],
  notProvided: ["Nicht hinterlegt", "Unavailable"],
  chooseChange: [
    "Wähle mindestens eine Änderung aus.",
    "Select at least one change.",
  ],
  sameValues: [
    "Ändere mindestens einen der ausgewählten Werte.",
    "Change at least one of the selected values.",
  ],
  submit: ["Antrag einreichen", "Submit request"],
  sent: [
    "Der Antrag wurde zur Prüfung eingereicht.",
    "The request was submitted for review.",
  ],
  open: ["Antrag ansehen", "View request"],
  decision: ["Unternehmensantrag entscheiden", "Decide company request"],
  decisionReason: ["Begründung der Entscheidung", "Reason for the decision"],
  optional: [
    "Bei Freigabe freiwillig. Für eine Ablehnung ist eine Begründung erforderlich.",
    "Optional for approval. Rejection requires a reason.",
  ],
  review: [
    "Ich habe die vorgeschlagene Änderung geprüft.",
    "I reviewed the proposed change.",
  ],
  approve: ["Freigeben und übernehmen", "Approve and apply"],
  separatePriceReview: [
    "Preisänderungen erfordern eine gesonderte kaufmännische Prüfung.",
    "Price changes require a separate finance review.",
  ],
  reject: ["Antrag ablehnen", "Reject request"],
  offline: [
    "Für diese Aktion ist eine Internetverbindung erforderlich.",
    "An internet connection is required for this action.",
  ],
  conflict: [
    "Der Auftrag oder der Antrag wurde inzwischen geändert. Lade die aktuellen Angaben erneut, bevor du entscheidest.",
    "The assignment or request has changed. Reload the latest details before making a decision.",
  ],
  overlap: [
    "Die vorgeschlagenen Termine überschneiden sich mit einer bestätigten Buchung. Die Änderung wurde nicht übernommen.",
    "The proposed dates overlap with a confirmed booking. The change was not applied.",
  ],
  unavailable: [
    "Dieser Antrag kann mit den aktuellen Angaben oder Berechtigungen nicht verarbeitet werden. Prüfe den Auftrag und die gewählten Änderungen.",
    "This request cannot be processed with the current details or permissions. Check the assignment and selected changes.",
  ],
  failure: [
    "Die Serverbestätigung fehlt. Versuche es mit denselben Angaben erneut.",
    "No server confirmation was received. Retry with the same details.",
  ],
  working: ["Der Vorgang wird gespeichert …", "Saving…"],
  decisionSaved: [
    "Die Entscheidung wurde gespeichert.",
    "The decision was saved.",
  ],
  action_submitted: [
    "Unternehmensantrag eingereicht",
    "Company request submitted",
  ],
  action_approved: [
    "Vom Management freigegeben und übernommen",
    "Approved and applied by management",
  ],
  action_rejected: ["Vom Management abgelehnt", "Rejected by management"],
} as const;

for (const [index, language] of ["de", "en"].entries())
  i18n.addResourceBundle(
    language,
    "companyAssignmentChanges",
    Object.fromEntries(
      Object.entries(labels).map(([key, text]) => [key, text[index]]),
    ),
    true,
    true,
  );
