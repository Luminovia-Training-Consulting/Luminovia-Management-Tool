/** Bilingual labels for calendar navigation, display and filters. */
import i18n from "../../lib/i18n";

const values = {
  navigation: ["Zeitraum wechseln", "Change date range"],
  previous: ["Vorheriger Zeitraum", "Previous date range"],
  next: ["Nächster Zeitraum", "Next date range"],
  today: ["Heute", "Today"],
  chooseDate: ["Datum wählen", "Choose date"],
  date: ["Datum", "Date"],
  jumpDateHelp: [
    "Springe in der aktuellen Kalenderansicht zu einem Datum.",
    "Jump to a date in the current calendar view.",
  ],
  goToDate: ["Datum anzeigen", "Show date"],
  view: ["Kalenderansicht", "Calendar view"],
  dayGridMonth: ["Monat", "Month"],
  timeGridWeek: ["Woche", "Week"],
  timeGridDay: ["Tag", "Day"],
  listMonth: ["Termine", "Agenda"],
  calendarScope: ["Kalenderbereich", "Calendar scope"],
  weeklyCalendar: ["Kalenderwoche", "Calendar week"],
  scrollWeek: [
    "Seitlich scrollen, um alle Wochentage zu sehen.",
    "Scroll horizontally to see all days of the week.",
  ],
  selectFromGrid: [
    "Wechsle zu Monat, Woche oder Tag, um einen Termin direkt im Kalender auszuwählen.",
    "Switch to Month, Week or Day to select an appointment directly on the calendar.",
  ],
  selectPeriod: [
    "Tippe auf einen freien Zeitpunkt oder ziehe über mehrere Zeiten oder Tage. Auf dem Touchscreen zum Ziehen kurz gedrückt halten.",
    "Tap a free time, or drag across times or days. On touchscreens, press and hold before dragging.",
  ],
  planCourse: [
    "Kurs aus dem Kalender planen",
    "Plan a course from the calendar",
  ],
  teachingDate: ["Unterrichtstag", "Teaching date"],
  openCourseDraft: ["Kursentwurf öffnen", "Open course draft"],
  selectCoursePeriod: [
    "Wähle einen Unterrichtstag oder einen Zeitraum im Kalender. Bei einer ganztägigen Auswahl startet der Entwurf am ersten Tag.",
    "Choose a teaching date or time range on the calendar. An all-day selection starts the draft on the first day.",
  ],
  courseCalendar: ["Kurskalender", "Course calendar"],
  showCourseCalendar: ["Kurskalender öffnen", "Open course calendar"],
  showPrivateCalendar: ["Privaten Kalender öffnen", "Open private calendar"],
  displayTool: ["Anzeige", "Display"],
  filters: ["Kalenderfilter", "Calendar filters"],
  activeFilters: ["{{count}} aktiv", "{{count}} active"],
  customer: ["Unternehmen", "Company"],
  allCustomers: ["Alle Unternehmen", "All companies"],
  unavailableCustomer: [
    "Gewähltes Unternehmen ohne sichtbare Termine",
    "Selected company has no visible events",
  ],
  noFilterMatches: [
    "Keine geladenen Termine passen zu den Filtern.",
    "No loaded events match the filters.",
  ],
  calendarColors: ["Kalenderfarben", "Calendar colors"],
  calendarColorsHelp: [
    "Diese privaten Farben gelten nur für dein Kalenderkonto. Von Unternehmen erstellte Einträge behalten einen gut lesbaren hellen Hintergrund.",
    "These private colors apply only to your calendar account. Entries created by companies retain a readable light background.",
  ],
  personalColor: ["Eigene private Termine", "Private appointments"],
  assignmentColor: [
    "Kurse und bestätigte Aufträge ohne Unternehmen",
    "Courses and confirmed assignments without a company",
  ],
  customerColor: [
    "Von Unternehmen erstellte Kurse und Aufträge",
    "Courses and assignments created by companies",
  ],
  calendarColorsSave: ["Kalenderfarben speichern", "Save calendar colors"],
  calendarColorsSaving: ["Speichern …", "Saving …"],
  calendarColorsSaved: [
    "Deine Kalenderfarben wurden gespeichert.",
    "Your calendar colors were saved.",
  ],
  calendarColorsFailed: [
    "Die Kalenderfarben konnten nicht gespeichert werden.",
    "Calendar colors could not be saved.",
  ],
  calendarColorsConflict: [
    "Kalenderfarben wurden parallel geändert. Lade den aktuellen Stand, bevor du erneut speicherst.",
    "Calendar colors changed concurrently. Load the latest colors before saving again.",
  ],
  calendarColorsReload: ["Aktuelle Farben laden", "Load latest colors"],
  calendarColorsRefreshed: [
    "Die aktuellen Farben sind geladen. Prüfe deine Änderungen und speichere sie erneut.",
    "The latest colors are loaded. Review your changes and save them again.",
  ],
  calendarColorBlue: ["Hellblau", "Light blue"],
  calendarColorMint: ["Mint", "Mint"],
  calendarColorYellow: ["Hellgelb", "Light yellow"],
  calendarColorPeach: ["Pfirsich", "Peach"],
  calendarColorLilac: ["Lila", "Lilac"],
  calendarColorPink: ["Rosa", "Pink"],
  calendarColorSlate: ["Blaugrau", "Slate blue"],
  topics: ["Themen & Tags", "Topics & tags"],
  addTopic: ["Thema hinzufügen", "Add a topic"],
  selectedTopics: ["Gewählte Themen", "Selected topics"],
  unavailableTopic: ["Nicht mehr verfügbares Thema", "Unavailable topic"],
  removeTopic: ["Thema {{topic}} entfernen", "Remove topic {{topic}}"],
  clear: ["Filter zurücksetzen", "Clear filters"],
  search: ["Kalendertermine suchen", "Search calendar events"],
  type: ["Terminart", "Event type"],
  all: ["Alle Terminarten", "All event types"],
  private: ["Private Termine", "Personal events"],
  assignment: ["Aufträge", "Assignments"],
  assignmentUnavailable: [
    "Für den verlinkten Auftrag ist kein bestätigter Termin verfügbar.",
    "No confirmed session is available for the linked assignment.",
  ],
  dismissAssignmentLink: ["Hinweis schließen", "Dismiss notice"],
  global: ["Globale Termine", "Global events"],
  course: ["Kurstermine", "Course sessions"],
  scope: [
    "Unternehmen und Themen filtern die geladenen Kurstermine. Mehrere Themen gelten alternativ. Die Titelsuche erfasst geladene Termine im sichtbaren Zeitraum.",
    "Company and topic filters apply to loaded course sessions. Multiple topics match any selected topic. Title search covers loaded events in the visible range.",
  ],
} as const;
for (const [language, index] of [
  ["de", 0],
  ["en", 1],
] as const)
  i18n.addResourceBundle(
    language,
    "calendarFilter",
    Object.fromEntries(
      Object.entries(values).map(([key, pair]) => [key, pair[index]]),
    ),
    true,
    true,
  );
