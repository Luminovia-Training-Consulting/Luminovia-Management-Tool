/** Bilingual workflow labels for internal course and offer drafts. */
import i18n from "../../lib/i18n";

const labels = {
  offerLibrary: ["Gespeicherte Angebotsentwürfe", "Saved offer drafts"],
  offerLibraryDescription: [
    "Setze einen eigenen Entwurf fort oder öffne den bereits angelegten Auftrag.",
    "Resume your own draft or open the confirmed assignment.",
  ],
  offerCopy: ["Kopieren", "Duplicate"],
  offerDelete: ["Löschen", "Delete"],
  newOfferDraft: ["Neuen Entwurf beginnen", "Start a new draft"],
  untitledOffer: ["Angebotsentwurf ohne Titel", "Untitled offer draft"],
  openAssignment: ["Auftrag ansehen", "View assignment"],
  acceptCourseRevision: [
    "Aktuellen Kursstand übernehmen",
    "Use the current course revision",
  ],
  courseDraftDescription: [
    "Deine Änderungen werden automatisch gespeichert. Lege den Kurs als Entwurf an, sobald die Planung steht.",
    "Your changes are saved automatically. Create the course as a draft when the plan is ready.",
  ],
  courseLibrary: ["Gespeicherte Kursentwürfe", "Saved course drafts"],
  startCourse: ["Neuen Kursentwurf starten", "Start a new course draft"],
  library: ["Kurs- und Auftragsentwürfe", "Course and assignment drafts"],
  start: [
    "Kurs- und Auftragsassistent starten",
    "Start the course and assignment creator",
  ],
  empty: ["Keine gespeicherten Entwürfe.", "No saved drafts."],
  untitled: ["Kursentwurf ohne Titel", "Untitled course draft"],
  resume: ["Weiterbearbeiten", "Resume"],
  duplicate: ["Entwurf kopieren", "Duplicate draft"],
  discard: ["Entwurf löschen", "Delete draft"],
  discardDescription: [
    "Der gespeicherte Entwurf wird gelöscht.",
    "The saved draft will be deleted.",
  ],
  cancel: ["Abbrechen", "Cancel"],
  openCourse: ["Kurs ansehen", "View course"],
  continueOffer: [
    "Lehrauftrag weiter vorbereiten",
    "Continue preparing the teaching offer",
  ],
  reloadDraft: ["Gespeicherten Stand laden", "Load saved revision"],
  reloadingDraft: [
    "Gespeicherter Stand wird geladen …",
    "Loading saved revision…",
  ],
  reloadDraftFailed: [
    "Der gespeicherte Stand konnte nicht geladen werden. Deine Eingaben bleiben in diesem Fenster erhalten.",
    "The saved revision could not be loaded. Your edits are still available in this window.",
  ],
  closeDraftTitle: ["Kursassistent schließen?", "Close the course creator?"],
  discardCourseEditTitle: [
    "Kursänderungen verwerfen?",
    "Discard course edits?",
  ],
  discardCourseEditDescription: [
    "Deine letzten Änderungen an diesem Kurs sind noch nicht gespeichert.",
    "Your latest changes to this course are still unsaved.",
  ],
  closeUnsavedDraft: [
    "Die letzten Änderungen sind noch nicht gespeichert. Bleib im Assistenten, bis die automatische Speicherung abgeschlossen ist.",
    "Your latest changes are still unsaved. Stay in the editor until autosave is complete.",
  ],
  closeSavedDraft: [
    "Dein Zwischenstand ist gespeichert.",
    "Your progress has been saved.",
  ],
  closeOfferDraftTitle: [
    "Auftragsentwurf schließen?",
    "Close assignment draft?",
  ],
  closeOfferDraft: ["Auftragsentwurf schließen", "Close assignment draft"],
  closeAnyway: ["Trotzdem schließen", "Close anyway"],
  closeDraft: ["Assistent schließen", "Close creator"],
  retryAutosave: ["Speichern wiederholen", "Retry saving"],
  restoreUnsavedHelp: [
    "In diesem Fenster sind noch Änderungen vom Verbindungsabbruch vorhanden. Wiederhergestellte Änderungen werden automatisch gespeichert.",
    "This window still has unsaved edits from before the interruption. Restored edits are saved automatically.",
  ],
  restoreUnsaved: [
    "Ungespeicherte Änderungen wiederherstellen",
    "Restore unsaved edits",
  ],
  discardUnsaved: [
    "Ungespeicherte Änderungen verwerfen",
    "Discard unsaved edits",
  ],
  unchanged: [
    "Änderungen werden automatisch gespeichert.",
    "Changes are saved automatically.",
  ],
  unsaved: ["Änderungen noch offen.", "Changes are unsaved."],
  saving: ["Entwurf wird gespeichert …", "Saving draft…"],
  saved: ["Entwurf auf dem Server gespeichert.", "Draft saved on the server."],
  conflict: [
    "Dieser Entwurf wurde in einem anderen Fenster geändert. Lade die gespeicherte Fassung, um weiterzuarbeiten.",
    "This draft changed in another window. Load the saved revision to continue.",
  ],
  error: [
    "Der Vorgang konnte nicht bestätigt werden. Prüfe den Entwurf und versuche es erneut.",
    "The operation could not be confirmed. Check the draft and try again.",
  ],
  offline: [
    "Offline. Änderungen können derzeit nicht auf dem Server gespeichert werden.",
    "Offline. Changes cannot currently be saved on the server.",
  ],
  information: ["Kursinformationen", "Course information"],
  informationNav: ["Kursdaten", "Course info"],
  enquirySourceConflict: [
    "Die Kundenanfrage wurde geändert. Öffne den aktuellen Stand im Anfragepostfach.",
    "The customer enquiry changed. Open the current revision from the enquiry inbox.",
  ],
  backToEnquiries: ["Anfragepostfach öffnen", "Open enquiry inbox"],
  enquirySourceReview: [
    "Prüfe die übernommenen Texte auf private Angaben, bevor du den Kurs anlegst.",
    "Review the imported text for private details before creating the course.",
  ],
  delivery: ["Durchführung", "Delivery"],
  schedule: ["Termine", "Dates"],
  scheduleHeading: ["Terminplanung", "Session planning"],
  venueOptional: [
    "Optional. Raum oder Zugangslink kannst du später ergänzen.",
    "Optional. You can add the venue or access link later.",
  ],
  datesRequiredToFinish: [
    "Für die Durchführung brauchst du mindestens einen Termin. Deine Eingaben werden automatisch gespeichert.",
    "Add at least one session to create the course run. Your entries are saved automatically.",
  ],
  steps: ["Schritte der Kursplanung", "Course planning steps"],
  reviewStep: ["Prüfen und speichern", "Review and save"],
  editDates: ["Termine bearbeiten", "Edit dates"],
  reviewDates: ["Geplante Termine ansehen", "View scheduled sessions"],
  reviewSchedule: [
    "{{count}} geplant · {{zone}}",
    "{{count}} planned · {{zone}}",
  ],
  nextStep: ["Weiter", "Next"],
  previousStep: ["Zurück", "Back"],
  offerHint: [
    "Die Vergütung und Freigabe folgen im Lehrauftrag. Teilnehmendenzugriff wird separat eingerichtet.",
    "Configure remuneration and publication in the teaching offer. Participant access is configured separately.",
  ],
  backToDrafts: ["Zur Kursübersicht", "Back to courses"],
} as const;

for (const [language, index] of [
  ["de", 0],
  ["en", 1],
] as const)
  i18n.addResourceBundle(
    language,
    "courseCreator",
    Object.fromEntries(
      Object.entries(labels).map(([key, values]) => [key, values[index]]),
    ),
    true,
    true,
  );
