import i18n from "../../lib/i18n";

const copy = {
  title: ["Klausur planen", "Schedule exam"],
  schedule: ["Klausurzeitplan", "Exam schedule"],
  paperName: ["Klausurname", "Exam name"],
  visible: ["Ankündigung sichtbar ab", "Show announcement from"],
  starts: ["Bearbeitung beginnt", "Exam opens"],
  ends: ["Abgabeschluss", "Submission deadline"],
  pass: ["Bestanden ab (%)", "Pass threshold (%)"],
  save: ["Zeitfenster speichern", "Save exam schedule"],
  scheduleConflict: [
    "Der Zeitplan oder der Stand der Klausur wurde geändert. Beim Laden des aktuellen Plans werden deine Eingaben verworfen.",
    "The schedule or exam activity has changed. Loading the current schedule discards your unsaved edits.",
  ],
  reloadSchedule: ["Aktuellen Zeitplan laden", "Load current schedule"],
  invalidScheduleTime: [
    "Gib gültige Uhrzeiten ein. Beim Wechsel der Sommerzeit können einzelne Uhrzeiten ausfallen oder doppelt vorkommen.",
    "Enter valid local times. Some times can be skipped or repeated during a daylight saving transition.",
  ],
  hint: [
    "Das PDF und die Abgabe sind erst zwischen Start und Abgabeschluss verfügbar. Start und Ende müssen in den Kurstagen liegen.",
    "The PDF and submission are available between the start and deadline. Both must be within the course dates.",
  ],
  extraTime: ["Individuelle Bearbeitungszeit", "Individual exam time"],
  extraTimeHint: [
    "Lege vor Prüfungsbeginn zusätzliche Minuten für einzelne Teilnehmende fest. 0 setzt die reguläre Abgabefrist wieder ein.",
    "Assign extra minutes before the exam opens. Enter 0 to restore the standard deadline.",
  ],
  extraTimeLearner: ["Teilnehmende Person", "Participant"],
  extraTimeSelect: ["Person auswählen", "Choose a participant"],
  extraTimeMinutes: ["Zusätzliche Minuten", "Additional minutes"],
  saveExtraTime: ["Bearbeitungszeit speichern", "Save exam time"],
  reloadExtraTime: ["Zeitregel neu laden", "Reload allowance"],
  extraTimeConflict: [
    "Das Zeitfenster läuft bereits oder die Zeitregel wurde geändert. Lade die aktuellen Daten.",
    "The exam has opened or the allowance changed. Reload the current details.",
  ],
  requiredSchedule: [
    "Speichere zuerst das Zeitfenster, um das Aufgabenblatt freizugeben.",
    "Save the exam schedule before publishing the paper.",
  ],
  upcoming: [
    "Die Bearbeitung hat noch nicht begonnen.",
    "The exam has not opened yet.",
  ],
  ended: ["Das Zeitfenster ist beendet.", "The exam window has closed."],
  waitForPaper: [
    "Das Zeitfenster läuft. Die Kursleitung muss das Aufgabenblatt noch freigeben, bevor du abgeben kannst.",
    "The exam window is open. The course team must publish the paper before you can submit.",
  ],
  submissionUnavailable: [
    "Die Abgabe ist derzeit nicht verfügbar.",
    "Submission is currently unavailable.",
  ],
  file: ["Ausgefüllte Klausur", "Completed exam"],
  stage: ["Datei hochladen", "Upload file"],
  scanReady: [
    "Dateiformat geprüft. Bestätige jetzt die Abgabe. Bei aktiviertem Malware-Schutz erfolgt eine zusätzliche Prüfung vor der Freigabe.",
    "File format checked. Confirm the submission now. Malware scanning also applies if enabled for this installation.",
  ],
  submit: ["Verbindlich abgeben", "Submit exam"],
  submitted: ["Abgegeben am {{date}}", "Submitted on {{date}}"],
  working: ["Wird verarbeitet …", "Working…"],
  saved: ["Gespeichert.", "Saved."],
  failed: [
    "Vorgang konnte nicht bestätigt werden. Prüfe Angaben, Zeitfenster und Zugriffsrechte.",
    "The operation could not be confirmed. Check the details, exam window and access.",
  ],
  grading: ["Klausurbewertungen", "Exam grades"],
  grade: ["Erreicht (%)", "Score (%)"],
  saveDraft: ["Bewertungen speichern", "Save grades"],
  publish: ["Bewertungen veröffentlichen", "Publish grades"],
  gradingWait: [
    "Die Korrektur beginnt nach Ablauf aller individuellen Abgabefristen.",
    "Grading opens after all individual submission deadlines have passed.",
  ],
  noGradeParticipants: [
    "Noch keine Teilnehmenden für diese Klausur.",
    "There are no participants for this exam yet.",
  ],
  gradeConflict: [
    "Die Klausur oder ihre Bewertungen wurden geändert. Lade die aktuellen Bewertungen, bevor du weiterarbeitest. Lokale Eingaben werden dabei verworfen.",
    "The exam or its grades changed. Load the current grades before continuing. This discards unsaved edits.",
  ],
  reviewCurrentGrades: ["Aktuelle Bewertungen laden", "Load current grades"],
  invalidGrade: [
    "Gib einen ganzen Prozentwert zwischen 0 und 100 ein.",
    "Enter a whole percentage from 0 to 100.",
  ],
  publishIncomplete: [
    "Vergib mindestens eine Bewertung und korrigiere alle eingereichten Klausuren, bevor du die Ergebnisse veröffentlichst.",
    "Enter at least one grade and mark every submitted exam before publishing.",
  ],
  publishHint: [
    "Veröffentlichte Bewertungen sind für die jeweiligen Teilnehmenden und berechtigte Unternehmen sichtbar.",
    "Published grades are visible to each participant and authorised company viewers.",
  ],
  published: ["Bewertungen veröffentlicht.", "Grades published."],
  notSubmitted: ["Keine Abgabe", "No submission"],
  downloadSubmission: ["Abgabe herunterladen", "Download submission"],
  results: ["Klausurergebnisse", "Exam results"],
  pdfResults: ["Ergebnisse der PDF-Klausur", "PDF exam results"],
  average: ["Durchschnitt {{score}}", "Average {{score}}"],
  scoped: [
    "Durchschnitt der für dich freigegebenen Kurse.",
    "Average of the course results you can access.",
  ],
  passed: ["Bestanden", "Passed"],
  notPassed: ["Nicht bestanden", "Did not pass"],
  empty: [
    "Keine veröffentlichten Klausurergebnisse.",
    "No published exam results.",
  ],
  learnerProfile: ["Klausurergebnisse von {{name}}", "{{name}}’s exam results"],
} satisfies Record<string, [string, string]>;

for (const [language, index] of [
  ["de", 0],
  ["en", 1],
] as const) {
  i18n.addResourceBundle(
    language,
    "timedExam",
    Object.fromEntries(
      Object.entries(copy).map(([key, pair]) => [key, pair[index]]),
    ),
    true,
    true,
  );
}
