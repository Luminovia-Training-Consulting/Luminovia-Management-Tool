/**
 * DE/EN UI resources for the dashboard namespace. Module import registers these strings with
 * i18next; authored business content is not translated.
 */
import i18n from "../../lib/i18n";

const pairs: Record<string, [string, string]> = {
  companyReviews: ["Dozent:innen bewerten", "Review lecturers"],
  workspaceIntro: [
    "Kurse, Aufträge und Zusammenarbeit – dein Überblick für heute.",
    "Courses, assignments and collaboration – your overview for today.",
  ],
  nextPreparation: [
    "Vorbereitung für den nächsten Auftrag",
    "Preparation for your next assignment",
  ],
  paidThisMonth: ["Einnahmen diesen Monat", "Income received this month"],
  monthlyForecast: ["Monatsausblick", "Monthly outlook"],
  scheduledHoursInMonth: [
    "Geplanter Unterricht · {{month}}",
    "Scheduled teaching · {{month}}",
  ],
  confirmedNewAssignmentFees: [
    "Honorar für neu beginnende Aufträge",
    "Fees for assignments yet to start",
  ],
  noNewAssignmentFees: [
    "Kein Betrag im Portal erfasst",
    "No amount recorded in the portal",
  ],
  forecastLoading: ["Monatsausblick wird geladen…", "Loading monthly outlook…"],
  forecastUnavailable: [
    "Monatsausblick nicht verfügbar",
    "Monthly outlook unavailable",
  ],
  noMonthlyPayments: [
    "Bisher keine Zahlungseingänge erfasst.",
    "No payments recorded so far.",
  ],
  openOwnFinance: ["Meine Finanzen öffnen", "Open my finances"],
  nextAssignments: ["Meine nächsten Einsätze", "My next assignments"],
  assignmentFee: ["Auftragshonorar", "Agreed assignment fee"],
  assignmentFeeUnavailable: ["Nicht verfügbar", "Unavailable"],
  internalAssignmentBilling: [
    "Keine Abrechnung im Portal",
    "No billing in the portal",
  ],
  noConfirmedAssignments: [
    "Du hast noch keine bestätigten Einsätze.",
    "You have no confirmed assignments yet.",
  ],
  moreConfirmedAssignments: [
    "Weitere bestätigte Termine findest du im Kalender.",
    "Find more confirmed sessions in the calendar.",
  ],
  customize: ["Dashboard anpassen", "Customize dashboard"],
  customizeHelp: [
    "Blende persönliche Vorschaukarten ein oder aus und ändere ihre Reihenfolge. Deine Auswahl wird für dein Konto gespeichert; Rollenrechte bleiben maßgeblich.",
    "Show or hide personal preview cards and change their order. Your choices are saved for your account; role permissions still apply.",
  ],
  moveUp: ["{{name}} nach oben", "Move {{name}} up"],
  moveDown: ["{{name}} nach unten", "Move {{name}} down"],
  saveLayout: ["Dashboard speichern", "Save dashboard"],
  cancelLayout: ["Abbrechen", "Cancel"],
  reloadLayout: ["Gespeicherte Auswahl neu laden", "Reload saved layout"],
  layoutConflict: [
    "Dein Dashboard wurde inzwischen geändert. Lade die gespeicherte Auswahl neu, bevor du speicherst.",
    "Your dashboard changed elsewhere. Reload the saved layout before saving.",
  ],
  layoutError: [
    "Die Auswahl konnte nicht gespeichert werden. Dein Entwurf bleibt erhalten.",
    "Your choices could not be saved. Your draft is preserved.",
  ],
  layoutLoadError: [
    "Deine Dashboard-Auswahl konnte nicht geladen werden. Die Standardkarten bleiben verfügbar.",
    "Your dashboard choices could not be loaded. Default cards remain available.",
  ],
  teachingDay: ["Mein Unterrichtstag", "My teaching day"],
  teachingDayHint: [
    "Deine heute verbindlich übernommenen Termine in deiner Profilzeitzone. Kursdateien werden nur mit aktuellen Zugriffsrechten angezeigt.",
    "Your confirmed sessions today in your profile time zone. Course files appear only with current access rights.",
  ],
  noTeachingToday: [
    "Heute stehen keine bestätigten Unterrichtstermine an.",
    "No confirmed teaching sessions today.",
  ],
  openTeachingLink: ["Unterrichtslink öffnen", "Open teaching link"],
  courseContact: [
    "Freigegebener Unternehmenskontakt",
    "Shared company contact",
  ],
  noCourseContact: [
    "Keine Kurskontaktperson verfügbar.",
    "No course contact is available.",
  ],
  sharedPreparation: [
    "Gemeinsame Kursvorbereitung",
    "Shared course preparation",
  ],
  sharedPreparationProgress: [
    "{{done}} von {{total}} Vorbereitungspunkten erledigt",
    "{{done}} of {{total}} preparation items complete",
  ],
  sharedPreparationHint: [
    "Gemeinsamer Kursstand; deine persönliche Vorbereitung folgt separat darunter.",
    "Shared course progress; your private preparation is separate below.",
  ],
  noSharedPreparation: [
    "Noch keine gemeinsame Checkliste vorhanden.",
    "No shared checklist has been created.",
  ],
  sharedCourseResources: [
    "Vereinbarte Materialien und Berichte",
    "Agreed materials and reports",
  ],
  noSharedCourseResources: [
    "Keine Kursfassungen für dich freigegeben.",
    "No course versions are shared with you.",
  ],
  sharedMaterial: ["Material", "Material"],
  sharedReport: ["Bericht", "Report"],
  moreSharedResources_one: [
    "{{count}} weitere freigegebene Fassung im Kursbereich.",
    "{{count}} more shared version in the course workspace.",
  ],
  moreSharedResources_other: [
    "{{count}} weitere freigegebene Fassungen im Kursbereich.",
    "{{count}} more shared versions in the course workspace.",
  ],
  openCourseMaterials: [
    "Alle freigegebenen Kursunterlagen öffnen",
    "Open all shared course materials",
  ],
  openTeachingCourse: ["Kurs ansehen", "View course"],
  moreJobDocuments: [
    "Weitere Auftragsunterlagen öffnen",
    "Open remaining assignment files",
  ],
  courseDocuments: [
    "Auftragsunterlagen (Vorschau)",
    "Assignment files (preview)",
  ],
  noCourseDocuments: [
    "Keine Auftragsunterlagen verfügbar.",
    "No assignment files are available.",
  ],
  personalPreparation: ["Meine Vorbereitung", "My preparation"],
  personalPreparationHint: [
    "Persönliche Checkliste für diesen Lehrauftrag. Diese Häkchen sind keine Freigabe oder Fortschrittsmeldung an das Unternehmen.",
    "Personal checklist for this assignment. These checks do not approve materials or report progress to the company.",
  ],
  materials_ready: [
    "Unterlagen geprüft und vorbereitet",
    "Materials reviewed and prepared",
  ],
  location_ready: [
    "Unterrichtslink oder Raum geprüft",
    "Teaching link or room checked",
  ],
  contact_ready: [
    "Ansprechperson und Kontaktweg geklärt",
    "Contact person and contact method confirmed",
  ],
  preparationError: [
    "Die Vorbereitung konnte nicht gespeichert werden oder wurde inzwischen geändert. Aktualisiere den Unterrichtstag und versuche es erneut.",
    "Preparation could not be saved or changed elsewhere. Refresh your teaching day and try again.",
  ],
  refreshTeachingDay: ["Unterrichtstag aktualisieren", "Refresh teaching day"],
  calendar: ["Mein Kalender im Blick", "My calendar at a glance"],
  calendarZone: ["Anzeige: {{zone}}", "Displayed in {{zone}}"],
  calendarHint: [
    "Deine privaten Termine der nächsten 30 Tage und bestätigten Lehraufträge.",
    "Your private events for the next 30 days and confirmed teaching assignments.",
  ],
  personal: ["Privater Termin", "Private event"],
  assignment: ["Bestätigter Lehrauftrag", "Confirmed teaching assignment"],
  noEvents: [
    "Keine bevorstehenden Termine in dieser Vorschau.",
    "No upcoming events in this preview.",
  ],
  openCalendar: ["Kalender öffnen", "Open calendar"],
  calendarRefresh: [
    "Kalendervorschau aktualisieren",
    "Refresh calendar preview",
  ],
  activity: ["Nachrichten & Meldungen", "Messages & updates"],
  notifications: ["Benachrichtigungen", "Notifications"],
  unreadNotifications: [
    "{{count}} ungelesene Meldungen",
    "{{count}} unread notifications",
  ],
  unreadMessages: [
    "{{count}} ungelesene Nachrichten",
    "{{count}} unread messages",
  ],
  noNotifications: ["Du bist auf dem aktuellen Stand.", "You're up to date."],
  offlineNotifications: [
    "Verbinde dich mit dem Internet, um Chat- und Kursmeldungen zu sehen.",
    "Connect to the internet to see chat and course notifications.",
  ],
  allNotifications: ["Posteingang öffnen", "Open inbox"],
  chats: ["Chats öffnen", "Open chats"],
  unknownActivity: ["Aktivität", "Activity"],
  noPreviewLink: ["Verweis nicht mehr verfügbar", "Link no longer available"],
  pendingContracts: [
    "Meine offenen Vertragsbestätigungen",
    "My pending contract receipts",
  ],
  contractHint: [
    "Aktuelle persönliche Verträge mit abrufbarer Dokumentfassung, deren Erhalt du noch nicht bestätigt hast.",
    "Current personal contracts with a document version whose receipt you have not acknowledged yet.",
  ],
  noContracts: [
    "Keine offenen Bestätigungen für aktuelle Verträge.",
    "No pending receipts for current contracts.",
  ],
  reviewContracts: ["Verträge prüfen", "Review contracts"],
  validUntil: ["Gültig bis {{date}}", "Valid until {{date}}"],
  recentDocuments: ["Zuletzt hinzugefügte Dateien", "Recently added files"],
  fileHint: [
    "Nur freigegebene, geprüfte Dateien, auf die dein Konto zugreifen darf.",
    "Only clean, available files that your account is allowed to access.",
  ],
  noDocuments: ["Noch keine verfügbaren Dateien.", "No available files yet."],
  openFiles: ["Dateizentrale öffnen", "Open file centre"],
  followUps: ["Verwaltung: nächste Schritte", "Management: next steps"],
  followUpHint: [
    "Aus den für dein Konto freigegebenen Aufträgen, ohne fremde private Kalenderdaten.",
    "Based on jobs available to your account, without other people's private calendar data.",
  ],
  draftJobs: [
    "{{count}} Auftragsentwürfe prüfen",
    "Review {{count}} job drafts",
  ],
  expiringJobs: [
    "{{count}} offene Aufträge mit abgelaufener Frist",
    "{{count}} open jobs past their claim deadline",
  ],
  upcomingUnfilled: [
    "{{count}} offene Lehraufträge mit Terminen in den nächsten 14 Tagen",
    "{{count}} unfilled teaching jobs with sessions within 14 days",
  ],
  unreadNotifications_one: ["1 ungelesene Meldung", "1 unread notification"],
  unreadNotifications_other: [
    "{{count}} ungelesene Meldungen",
    "{{count}} unread notifications",
  ],
  unreadMessages_one: ["1 ungelesene Nachricht", "1 unread message"],
  unreadMessages_other: [
    "{{count}} ungelesene Nachrichten",
    "{{count}} unread messages",
  ],
  draftJobs_one: ["1 Auftragsentwurf prüfen", "Review 1 job draft"],
  draftJobs_other: [
    "{{count}} Auftragsentwürfe prüfen",
    "Review {{count}} job drafts",
  ],
  expiringJobs_one: [
    "1 offener Auftrag mit abgelaufener Frist",
    "1 open job past its claim deadline",
  ],
  expiringJobs_other: [
    "{{count}} offene Aufträge mit abgelaufener Frist",
    "{{count}} open jobs past their claim deadline",
  ],
  upcomingUnfilled_one: [
    "1 offener Lehrauftrag mit Terminen in den nächsten 14 Tagen",
    "1 unfilled teaching job with sessions within 14 days",
  ],
  upcomingUnfilled_other: [
    "{{count}} offene Lehraufträge mit Terminen in den nächsten 14 Tagen",
    "{{count}} unfilled teaching jobs with sessions within 14 days",
  ],
  manageJobs: ["Aufträge verwalten", "Manage jobs"],
  shortcuts: ["Direkt weiter", "Quick links"],
  profile: ["Mein Profil", "My profile"],
  courses: ["Kursübersicht", "Course catalogue"],
  settings: ["Einstellungen", "Settings"],
  finances: ["Meine Finanzen", "My finances"],
  jobs: ["Aufträge entdecken", "Explore jobs"],
  client: ["Meine Kursaufträge", "My commissioned courses"],
  widgetError: [
    "Dieser Bereich konnte nicht geladen werden. Andere Bereiche bleiben verfügbar.",
    "This section could not be loaded. Other sections remain available.",
  ],
  retry: ["Bereich neu laden", "Reload section"],
  loading: ["Wird geladen …", "Loading…"],
  browseJobs: ["Aufträge ansehen", "Browse jobs"],
  noOpenJobs: [
    "Derzeit sind keine Aufträge offen.",
    "There are no open jobs right now.",
  ],
  noSuggestedJobs: [
    "Derzeit gibt es keine Auftragsvorschläge.",
    "There are no job suggestions right now.",
  ],
  matches: ["Passend zu deiner Expertise", "Matched to your expertise"],
  matchingHint: [
    "Vorschläge anhand deiner angegebenen Fachgebiete. Die verbindliche Prüfung erfolgt bei der Übernahme.",
    "Suggestions based on your declared expertise. Eligibility is confirmed when you claim.",
  ],
  companyFinance: ["Unternehmensfinanzen", "Company finances"],
  companyOpenCourses: ["Offene Kursaufträge", "Open course requests"],
  companyActiveCourses: ["Aktive Kurse", "Active courses"],
  companyUpcomingRuns: ["Nächste Kurstermine", "Upcoming course runs"],
  noCompanyUpcomingRuns: [
    "Derzeit stehen keine bevorstehenden Kurstermine an.",
    "There are no upcoming course runs right now.",
  ],
  companyFollowUps: [
    "Kursaufträge: nächste Schritte",
    "Course requests: next steps",
  ],
  companyFollowUpHint: [
    "Status der eingereichten und laufenden Kursaufträge deines Unternehmens.",
    "Status of your company's submitted and active course requests.",
  ],
  companyPendingRequests: [
    "{{count}} offene Kursanfragen oder Entwürfe prüfen",
    "Review {{count}} open course requests or drafts",
  ],
  companyPendingRequests_one: [
    "1 offene Kursanfrage oder Entwurf prüfen",
    "Review 1 open course request or draft",
  ],
  companyPendingRequests_other: [
    "{{count}} offene Kursanfragen oder Entwürfe prüfen",
    "Review {{count}} open course requests or drafts",
  ],
  companyExpiringCourses: [
    "{{count}} offene Kurse nach Startdatum prüfen",
    "Review {{count}} open courses past start date",
  ],
  companyExpiringCourses_one: [
    "1 offenen Kurs nach Startdatum prüfen",
    "Review 1 open course past start date",
  ],
  companyExpiringCourses_other: [
    "{{count}} offene Kurse nach Startdatum prüfen",
    "Review {{count}} open courses past start date",
  ],
  companyUpcomingUnfilled: [
    "{{count}} offene Kurse mit Terminen in den nächsten 14 Tagen",
    "{{count}} unfilled courses with sessions within 14 days",
  ],
  companyUpcomingUnfilled_one: [
    "1 offener Kurs mit Terminen in den nächsten 14 Tagen",
    "1 unfilled course with sessions within 14 days",
  ],
  companyUpcomingUnfilled_other: [
    "{{count}} offene Kurse mit Terminen in den nächsten 14 Tagen",
    "{{count}} unfilled courses with sessions within 14 days",
  ],
  manageCompanyCourses: ["Kurse verwalten", "Manage courses"],
  companyOpenOffers: ["Offene Kurse & Angebote", "Open courses & offers"],
  noCompanyOpenOffers: [
    "Derzeit sind keine offenen Kursangebote vorhanden.",
    "There are no open course offers right now.",
  ],
  companyOpenPositions: ["{{count}} offene Plätze", "{{count}} open positions"],
  companyOpenPositions_one: ["1 offener Platz", "1 open position"],
  companyOpenPositions_other: [
    "{{count}} offene Plätze",
    "{{count}} open positions",
  ],
  companySessionsCount: ["{{count}} Termine", "{{count}} sessions"],
  companySessionsCount_one: ["1 Termin", "1 session"],
  companySessionsCount_other: ["{{count}} Termine", "{{count}} sessions"],
};

for (const [language, index] of [
  ["de", 0],
  ["en", 1],
] as const)
  i18n.addResourceBundle(
    language,
    "dashboard",
    Object.fromEntries(
      Object.entries(pairs).map(([key, pair]) => [key, pair[index]]),
    ),
    true,
    true,
  );
