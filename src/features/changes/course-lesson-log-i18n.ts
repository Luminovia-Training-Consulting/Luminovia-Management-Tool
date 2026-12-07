/** Bilingual labels for the internal class log and its authenticated signing flow. */
import i18n from "../../lib/i18n";

const de = {
  title: "Klassenbuch",
  listDescription: "Dokumentiere, was du pro Termin unterrichtet hast.",
  customerDescription:
    "Hier findest du die unterschriebenen Unterrichtseinträge deiner Kurse.",
  managementDescription:
    "Hier findest du die unterschriebenen Unterrichtseinträge der Kurse.",
  scope: "Ansicht",
  own: "Meine Termine",
  management: "Verwaltung",
  customer: "Kurse meines Unternehmens",
  emptyOwn:
    "Nach einem Unterrichtstermin kannst du hier einen Eintrag schreiben.",
  emptySigned: "Es liegen noch keine unterschriebenen Einträge vor.",
  more: "Weitere Termine",
  open: "Eintrag ansehen",
  write: "Eintrag schreiben",
  signed: "Unterschrieben",
  pending: "Eintrag offen",
  overview: "Zurück zum Klassenbuch",
  unavailable: "Dieser Klassenbucheintrag ist nicht verfügbar.",
  topic: "Thema",
  description: "Was und wie wurde unterrichtet?",
  editor: "Unterrichtseintrag schreiben",
  edit: "Neue Fassung schreiben",
  revise: "Unterrichtseintrag korrigieren",
  editHint: "Die bisher unterschriebene Fassung bleibt im Verlauf.",
  cancel: "Abbrechen",
  review: "Eintrag unterschreiben",
  approveTitle: "Klassenbucheintrag unterschreiben",
  approveDescription:
    "Du bestätigst diesen Eintrag mit deinem Portal-Konto. Die unterschriebene Fassung ist für berechtigte Kontakte des Unternehmens sichtbar.",
  approve: "Unterschrift bestätigen",
  working: "Unterschrift wird gespeichert",
  failure:
    "Die Unterschrift wurde nicht bestätigt. Dein Text ist noch vorhanden.",
  conflict:
    "Der Termin oder die Fassung hat sich geändert. Lade den aktuellen Eintrag, bevor du erneut unterschreibst.",
  reload: "Aktuellen Eintrag laden",
  receipt: "Unterschrieben von {{name}} am {{date}}",
  version: "Fassung {{revision}}",
  prior: "Frühere unterschriebene Fassungen",
  priorNotice: "Hier siehst du die letzten unterschriebenen Fassungen.",
  scheduled: "Unterrichtstermin",
} as const;

const en: Record<keyof typeof de, string> = {
  title: "Class log",
  listDescription: "Record what you taught for each scheduled session.",
  customerDescription:
    "Read the signed lesson entries for your company's courses.",
  managementDescription: "Read the signed lesson entries for courses.",
  scope: "View",
  own: "My sessions",
  management: "Administration",
  customer: "My company's courses",
  emptyOwn: "After a teaching session, you can write an entry here.",
  emptySigned: "There are no signed entries yet.",
  more: "More sessions",
  open: "View entry",
  write: "Write entry",
  signed: "Signed",
  pending: "Entry open",
  overview: "Back to class log",
  unavailable: "This class log entry is unavailable.",
  topic: "Topic",
  description: "What and how did you teach?",
  editor: "Write lesson entry",
  edit: "Write new revision",
  revise: "Correct lesson entry",
  editHint: "The previous signed revision stays in the history.",
  cancel: "Cancel",
  review: "Sign entry",
  approveTitle: "Sign class log entry",
  approveDescription:
    "You confirm this entry with your portal account. The signed revision is visible to authorised contacts at the company.",
  approve: "Confirm signature",
  working: "Recording signature",
  failure:
    "The signature could not be confirmed. Your text is still available.",
  conflict:
    "The session or revision changed. Load the current entry before signing again.",
  reload: "Load current entry",
  receipt: "Signed by {{name}} on {{date}}",
  version: "Revision {{revision}}",
  prior: "Previous signed revisions",
  priorNotice: "These are the most recent signed revisions.",
  scheduled: "Teaching session",
};

i18n.addResourceBundle("de", "courseLessonLog", de, true, true);
i18n.addResourceBundle("en", "courseLessonLog", en, true, true);
