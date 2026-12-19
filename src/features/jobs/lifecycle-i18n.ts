/**
 * DE/EN UI resources for the jobLifecycle namespace. Module import registers these strings with
 * i18next; authored business content is not translated.
 */
import i18n from "../../lib/i18n";

const en = {
  deliveryPeriod: "Delivery period",
  offeredLecturerFee: "Offered lecturer fee",
  correctSchedule: "Correct dates",
  editDetails: "Back to details",
  correctAssignment: "Correct dates and fees",
  manageAttachments: "Manage job attachments",
  scheduleLocked:
    "These dates are already linked to a course plan or a confirmed assignment.",
  invalidSchedule:
    "Check that all sessions are in the future and their times are valid and do not overlap.",
  board: "Offer board",
  boardRefresh: "Refresh board",
  boardHelp:
    "Use the status control or drag handle to move unaccepted offers. Manage accepted assignments in their detail view.",
  boardLimit:
    "The board shows the latest 500 offers. Open older offers through the offer list.",
  boardEmpty: "No offers in this column.",
  boardSearch: "Find an offer on the board",
  boardMatches: "Matching offers · {{count}}",
  boardMore: "Show {{count}} more",
  drag: "Move {{title}}",
  dragStart:
    "Moving {{title}}. Use the arrow keys to choose a column. Press Space to drop or Escape to cancel.",
  dragOver: "Target: {{status}}. No server change has been made yet.",
  dragEnd: "Drop complete. The server is checking the requested status change.",
  dragCancelled: "Move cancelled. No server change was requested.",
  dragInstructions:
    "Press Space to pick up an offer, Right or Down for the next editable column, Left or Up for the previous one, Space to drop and Escape to cancel. You can also use the status control on the card.",
  readOnly: "Accepted history: manage this offer in its detail view.",

  alreadyAssigned: "You have already accepted this job.",
  heading: "Assignment and offer history",
  assignmentHistory: "Staffing history",
  staffingHeading: "Staffing",
  offerActionsHeading: "Offer actions",
  publishBeforeAssigning: "Publish the offer to assign a lecturer.",
  help: "Cancellation releases future availability and course-chat access. Accepted terms, fees and history remain stored. Invoiced or started work needs a separate financial review.",
  cancel: "Cancel assignment",
  cancelConfirm: "Confirm cancellation",
  reason: "Reason (5–1000 characters)",
  cancelDescription:
    "This is a real cancellation of the complete teaching block. It does not record a payment or refund. The offer returns to draft until management explicitly reopens it.",
  reopen: "Reopen teaching offer",
  reopenDescription:
    "Publish the same future dates and unchanged accepted offer terms again. A new eligible lecturer must claim the complete block online.",
  empty: "No assignment has been accepted yet.",
  confirmed: "Confirmed",
  cancelled: "Cancelled",
  editAssignment: "Edit assignment",
  editAssignmentHelp: "Update the listing and manage its related details.",
  editSectionsAria: "Edit assignment sections",
  editTabDetails: "Details & content",
  editPricing: "Edit price and fee",
  editReference: "Contact and job reference",
  manageAllocation: "Class and lecturer assignment",
  edit: "Edit unaccepted offer",
  title: "Offer title",
  company: "Company assigned to this job",
  detailCompany: "Company: {{name}}",
  detailLecturers_one: "Lecturer: {{names}}",
  detailLecturers_other: "Lecturers: {{names}}",
  companyFixed:
    "This offer's company is fixed by its source or linked course activity.",
  noCompany: "No company assigned",
  customerHidden: "Company details are currently hidden",
  customerRevealAt: "Company details available from {{date}}",
  dispatch: "Company and class",
  dispatchCompany: "Company",
  dispatchClass: "Class",
  dispatchMeeting: "Meeting room",
  dispatchLecturers: "Assigned lecturers",
  messageLecturer: "Message lecturer",
  lecturerProfileCv: "Profile & CV",
  editDispatch: "Edit class",
  class: "Class assigned to this job",
  noClass: "No class",
  changeCompany: "Change company",
  noDefaultContact: "No default contact",
  noDefaultMeeting: "No room set for this class",
  pickClassForMeeting: "Select a class to see its meeting room",
  defaultContact: "Default company contact",
  companyContact: "Company contact for this job",
  defaultMeeting: "Default class meeting room",
  meetingRoom: "Open meeting room",
  refreshDispatchDefaults: "Apply current company contact and meeting room",
  description: "Offer description",
  descriptionHint:
    "Include the learning objectives and content of the assignment here.",
  location: "Location or meeting link",
  terms: "Assignment terms",
  deadline: "Claim deadline",
  deadlineZone:
    "Deadline uses the offer's displayed time zone. Leave blank for no deadline. New or changed times must be unambiguous; an unchanged existing deadline keeps its exact instant.",
  duplicate: "Duplicate as draft",
  duplicateHelp:
    "Creates an unpublished copy with its own course run and dates. Assignments, invoices, documents and chat membership are not copied.",
  copyTitle: "Title of the copy",
  saved: "The confirmed server change was saved.",
  failed:
    "The change was refused or the response failed. Refresh and review the latest state before changing the request.",
  stale:
    "This offer changed while you were editing. Close the form, refresh and review it again.",
  draft: "Unpublish",
  published: "Publish",
  reviewPublication: "Review publication",
  reviewPublicationHint:
    "Publishing makes the saved teaching offer visible to its eligible audience. Confirm when the offer is ready.",
  archived: "Archive",
  save: "Save offer",
  frozen:
    "Accepted history is preserved. Create a new course plan to change dates or accepted terms.",
};
const de: typeof en = {
  deliveryPeriod: "Durchführungszeitraum",
  offeredLecturerFee: "Angebotenes Dozierendenhonorar",
  correctSchedule: "Termine korrigieren",
  editDetails: "Zurück zu den Auftragsdaten",
  correctAssignment: "Termine und Honorar korrigieren",
  manageAttachments: "Auftragsdateien verwalten",
  scheduleLocked:
    "Diese Termine sind bereits mit einem Kursplan oder einer bestätigten Zuweisung verbunden.",
  invalidSchedule:
    "Prüfe, ob alle Termine in der Zukunft liegen, die Uhrzeiten gültig sind und sich die Termine nicht überschneiden.",
  board: "Auftragsboard",
  boardRefresh: "Board aktualisieren",
  boardHelp:
    "Ändere den Status unangenommener Aufträge per Statusauswahl oder Ziehgriff. Angenommene Aufträge verwaltest du in der Detailansicht.",
  boardLimit:
    "Das Board zeigt die neuesten 500 Aufträge. Ältere Aufträge erreichst du über die Auftragsliste.",
  boardEmpty: "Keine Aufträge in dieser Spalte.",
  boardSearch: "Aufträge im Board suchen",
  boardMatches: "Passende Aufträge · {{count}}",
  boardMore: "Weitere {{count}} anzeigen",
  drag: "{{title}} verschieben",
  dragStart:
    "{{title}} wird verschoben. Wähle mit den Pfeiltasten eine Spalte. Leertaste legt ab, Escape bricht ab.",
  dragOver: "Ziel: {{status}}. Auf dem Server wurde noch nichts geändert.",
  dragEnd: "Abgelegt. Der Server prüft die angeforderte Statusänderung.",
  dragCancelled:
    "Verschieben abgebrochen. Es wurde keine Serveränderung angefordert.",
  dragInstructions:
    "Leertaste nimmt einen Auftrag auf, Rechts oder Unten wählt die nächste bearbeitbare Spalte, Links oder Oben die vorherige, Leertaste legt ab und Escape bricht ab. Alternativ nutze die Statusauswahl auf der Karte.",
  readOnly: "Angenommene Historie: Verwaltung in der Detailansicht.",

  alreadyAssigned: "Du hast diesen Auftrag bereits übernommen.",
  heading: "Zuweisung und Auftragsverlauf",
  assignmentHistory: "Besetzungsverlauf",
  staffingHeading: "Besetzung",
  offerActionsHeading: "Auftragsaktionen",
  publishBeforeAssigning:
    "Veröffentliche das Angebot, um eine Lehrkraft zuzuweisen.",
  help: "Eine Stornierung gibt zukünftige Termine und den Kurschat frei. Angenommene Bedingungen, Honorare und Verlauf bleiben gespeichert. Bereits begonnene oder abgerechnete Arbeit benötigt eine gesonderte fachliche Prüfung.",
  cancel: "Zuweisung stornieren",
  cancelConfirm: "Stornierung bestätigen",
  reason: "Begründung (5–1000 Zeichen)",
  cancelDescription:
    "Dies storniert den gesamten Unterrichtsblock verbindlich im Portal. Es wird keine Zahlung oder Erstattung erfasst. Der Auftrag wird zum Entwurf, bis das Management ihn ausdrücklich wieder öffnet.",
  reopen: "Auftrag wieder öffnen",
  reopenDescription:
    "Veröffentlicht dieselben zukünftigen Termine mit den unveränderten Bedingungen erneut. Eine berechtigte Lehrkraft muss den gesamten Block online übernehmen.",
  empty: "Bisher wurde keine Zuweisung angenommen.",
  confirmed: "Bestätigt",
  cancelled: "Storniert",
  editAssignment: "Auftrag bearbeiten",
  editAssignmentHelp:
    "Bearbeite die Ausschreibung und die zugehörigen Auftragsdaten.",
  editSectionsAria: "Bereiche zum Bearbeiten",
  editTabDetails: "Stammdaten & Inhalte",
  editPricing: "Preis und Honorar bearbeiten",
  editReference: "Kontakt und Auftragsreferenz",
  manageAllocation: "Klasse und Dozentenzuweisung",
  edit: "Unangenommenen Auftrag bearbeiten",
  title: "Auftragstitel",
  company: "Unternehmen für diesen Auftrag",
  detailCompany: "Unternehmen: {{name}}",
  detailLecturers_one: "Dozierende: {{names}}",
  detailLecturers_other: "Dozierende: {{names}}",
  companyFixed:
    "Die Firma ist durch die Herkunft des Auftrags oder die verknüpfte Kursaktivität festgelegt.",
  noCompany: "Kein Unternehmen zugeordnet",
  customerHidden: "Unternehmensangaben sind derzeit ausgeblendet",
  customerRevealAt: "Unternehmensangaben ab {{date}} verfügbar",
  dispatch: "Unternehmen und Klasse",
  dispatchCompany: "Unternehmen",
  dispatchClass: "Klasse",
  dispatchMeeting: "Besprechungsraum",
  dispatchLecturers: "Zugewiesene Dozent:innen",
  messageLecturer: "Dozent:in anschreiben",
  lecturerProfileCv: "Profil & Lebenslauf",
  editDispatch: "Klasse bearbeiten",
  class: "Klasse für diesen Auftrag",
  noClass: "Keine Klasse",
  changeCompany: "Unternehmen wechseln",
  noDefaultContact: "Kein Standardkontakt hinterlegt",
  noDefaultMeeting: "Für diese Klasse ist kein Raum hinterlegt",
  pickClassForMeeting: "Wähle eine Klasse, um ihren Besprechungsraum zu sehen",
  defaultContact: "Standardkontakt des Unternehmens",
  companyContact: "Unternehmenskontakt für diesen Auftrag",
  defaultMeeting: "Standard-Besprechungsraum der Klasse",
  meetingRoom: "Besprechungsraum öffnen",
  refreshDispatchDefaults:
    "Aktuellen Firmenkontakt und Besprechungsraum übernehmen",
  description: "Auftragsbeschreibung",
  descriptionHint:
    "Beschreibe hier auch die Lernziele und Inhalte des Auftrags.",
  location: "Ort oder Besprechungslink",
  terms: "Auftragsbedingungen",
  deadline: "Übernahmefrist",
  deadlineZone:
    "Die Frist verwendet die angezeigte Zeitzone des Auftrags. Leer bedeutet keine Frist. Neue oder geänderte Zeiten müssen eindeutig sein; eine unveränderte bestehende Frist behält ihren exakten Zeitpunkt.",
  duplicate: "Als Entwurf kopieren",
  duplicateHelp:
    "Erstellt eine unveröffentlichte Kopie mit eigenem Kursdurchlauf und eigenen Terminen. Zuweisungen, Rechnungen, Dokumente und Chatmitglieder werden nicht kopiert.",
  copyTitle: "Titel der Kopie",
  saved: "Die bestätigte Serveränderung wurde gespeichert.",
  failed:
    "Die Änderung wurde abgelehnt oder die Antwort ist fehlgeschlagen. Aktualisiere den Stand und prüfe ihn, bevor du die Anfrage änderst.",
  stale:
    "Der Auftrag wurde während der Bearbeitung geändert. Schließe das Formular, aktualisiere und prüfe ihn erneut.",
  draft: "Veröffentlichung zurücknehmen",
  published: "Veröffentlichen",
  reviewPublication: "Veröffentlichung prüfen",
  reviewPublicationHint:
    "Mit der Veröffentlichung wird das gespeicherte Angebot für die berechtigte Zielgruppe sichtbar. Bestätige, wenn das Angebot bereit ist.",
  archived: "Archivieren",
  save: "Auftrag speichern",
  frozen:
    "Angenommene Historie bleibt erhalten. Lege für andere Termine oder angenommene Bedingungen eine neue Kursplanung an.",
};
i18n.addResourceBundle("de", "jobLifecycle", de, true, true);
i18n.addResourceBundle("en", "jobLifecycle", en, true, true);
