import i18n from "../../lib/i18n";

const labels = {
  title: ["LMS-Analysen", "LMS analytics"],
  description: [
    "Teilnahme, Anwesenheit und Abschlüsse nach Kurs und Zeitraum",
    "Participation, attendance and completion by course and period",
  ],
  unavailable: [
    "Für deine Rolle sind derzeit keine LMS-Analysen verfügbar.",
    "LMS analytics are currently unavailable for your role.",
  ],
  companyScopeAmbiguous: [
    "Deinem Konto sind mehrere Unternehmen zugeordnet. Die Unternehmensauswertung erfordert eine eindeutige Zuordnung.",
    "Your account belongs to several companies. Company analytics requires a single confirmed company.",
  ],
  offline: [
    "Stelle eine Verbindung her, um die aktuellen Kurszahlen zu laden.",
    "Connect to load current course figures.",
  ],
  scope: ["Auswertung für", "Report scope"],
  personal: ["Meine Kurse", "My courses"],
  company: ["Unternehmen", "Company"],
  staff: ["Kursverwaltung", "Course management"],
  organisation: ["Unternehmen auswählen", "Select company"],
  allOrganisations: [
    "Alle zugänglichen Unternehmen",
    "All accessible companies",
  ],
  period: ["Zeitraum", "Date range"],
  around: ["Rund um den aktuellen Monat", "Around the current month"],
  historyYear: ["Letzte zwölf Monate bis heute", "Last twelve months to date"],
  nextQuarter: ["Nächste 90 Tage", "Next 90 days"],
  custom: ["Benutzerdefiniert", "Custom"],
  status: ["Kursstatus", "Course status"],
  all: ["Alle Status", "All statuses"],
  draft: ["Entwurf", "Draft"],
  upcoming: ["Bevorstehend", "Upcoming"],
  running: ["Läuft", "In progress"],
  finished: ["Beendet", "Finished"],
  archived: ["Archiviert", "Archived"],
  resetFilters: ["Filter zurücksetzen", "Reset filters"],
  reportFilters: ["Auswertung filtern", "Filter report"],
  search: ["Kurs oder Klasse suchen", "Search course or class"],
  appliedSearch: ["Suchbegriff „{{search}}“", "Search term “{{search}}”"],
  applySearch: ["Suchen", "Search"],
  zone: ["Zeitzone der Auswertung: {{zone}}", "Report time zone: {{zone}}"],
  cohortBasis: [
    "Der Zeitraum bezieht sich auf den ersten Kurstermin. Bei Kursen ohne Termin zählt das Erstelldatum. Die Teilnehmendenzahlen zeigen den aktuellen Stand je Kurs.",
    "The date range uses the first course session. Courses without sessions use their creation date. Participant counts show the current state of each course.",
  ],
  courses: ["Kurse", "Courses"],
  selectionTotals: [
    "Kennzahlen zur gesamten Auswahl",
    "Metrics for the full selection",
  ],
  upcomingCourses: ["Bevorstehende Kurse", "Upcoming courses"],
  participants: ["Eindeutige Teilnehmende", "Unique participants"],
  enrolments: ["Teilnahmen je Kurs", "Enrolments across courses"],
  completions: ["Abgeschlossene Teilnahmen", "Completed enrolments"],
  completionRate: [
    "Anteil abgeschlossener Teilnahmen",
    "Share of enrolments completed",
  ],
  certificates: ["Gültige Abschlussnachweise", "Valid completion records"],
  sessions: ["Kurstermine", "Course sessions"],
  minutes: ["Geplante Kurszeit", "Scheduled course time"],
  coursesOverTime: [
    "Beendete und bevorstehende Kurse je Monat",
    "Finished and upcoming courses by month",
  ],
  participantsOverTime: [
    "Teilnahmen und Abschlüsse nach Kursstart",
    "Enrolments and completions by course start",
  ],
  attendance: ["Erfasste Anwesenheit", "Recorded attendance"],
  present: ["Anwesend", "Present"],
  absent: ["Abwesend", "Absent"],
  excused: ["Entschuldigt", "Excused"],
  attendanceEmpty: [
    "In der Auswahl liegen noch keine Anwesenheits- oder Abwesenheitseinträge vor.",
    "There are no present or absent records for this selection yet.",
  ],
  attendanceBasis: [
    "Die Quote nutzt bestätigte Einträge für beendete Termine. Entschuldigte und unmarkierte Einträge fließen nicht in die Quote ein.",
    "The rate uses verified records for finished sessions. Excused and unmarked entries are excluded from the rate.",
  ],
  attendanceRate: ["Anwesenheitsquote", "Attendance rate"],
  month: ["Monat", "Month"],
  data: ["Diagrammdaten als Tabelle", "Chart data table"],
  courseBreakdown: ["Kennzahlen je Kurs", "Metrics by course"],
  coursePageResults: [
    "Kurse auf dieser Seite · {{shown}} von {{total}}",
    "Courses on this page · {{shown}} of {{total}}",
  ],
  course: ["Kurs", "Course"],
  class: ["Klasse", "Class"],
  courseStart: ["Kursstart", "Course start"],
  courseStatistics: ["Kursstatistik", "Course statistics"],
  courseStatisticsFor: [
    "Kursstatistik für {{course}}",
    "Course statistics for {{course}}",
  ],
  courseGradebook: [
    "Notenübersicht für {{course}}",
    "Gradebook for {{course}}",
  ],
  empty: [
    "Für diese Auswahl wurden keine Kurse gefunden.",
    "No courses match this selection.",
  ],
  assessment: [
    "Bewertungen und Abgaben je Kurs",
    "Assessments and submissions by course",
  ],
  assessmentBasis: [
    "Kennzahlen-Version {{version}}. Jede Kennzahl benötigt mindestens {{minimum}} beitragende Teilnehmende je Kurs. Prozentmittel für Noten zählen nur zuletzt freigegebene Prozentnoten.",
    "Metric version {{version}}. Each measure requires at least {{minimum}} contributing learners per course. The grade average uses the latest published percentage grades only.",
  ],
  assessmentPage: [
    "Die Bewertungen und Abgaben beziehen sich auf dieselbe Kursseite.",
    "Assessments and submissions use the same course page.",
  ],
  quiz_learners: [
    "Teilnehmende mit Quizversuch",
    "Learners with a quiz attempt",
  ],
  quiz_attempts: ["Quizversuche", "Quiz attempts"],
  quiz_passes: [
    "Teilnehmende mit bestandenem Quiz",
    "Learners with a passing quiz",
  ],
  quiz_best_average: [
    "Quizmittelwert der Bestversuche (%)",
    "Mean best quiz score (%)",
  ],
  published_grades: ["Freigegebene Noten", "Published grades"],
  published_grade_average: [
    "Mittelwert der Prozentnoten (%)",
    "Mean percentage grade (%)",
  ],
  submission_learners: ["Teilnehmende mit Abgabe", "Learners with submissions"],
  submission_attempts: ["Aufgabenabgaben", "Assignment submissions"],
  released_reviews: [
    "Abgaben mit freigegebener Bewertung",
    "Submissions with released assessment",
  ],
  competency_learners: [
    "Teilnehmende mit Kompetenzbewertung",
    "Learners with competency decisions",
  ],
  competency_decisions: [
    "Kompetenzbewertungen der aktuellen Kursfassung",
    "Competency decisions on the current course revision",
  ],
  reportCsv: ["CSV dieser Seite", "CSV for this page"],
  reportXlsx: ["XLSX dieser Seite", "XLSX for this page"],
  reportPrint: ["Diese Seite drucken", "Print this page"],
  reportPreparing: ["Auswertung wird vorbereitet …", "Preparing report…"],
  reportExportError: [
    "Die aktuelle Auswertung konnte nicht exportiert werden.",
    "Could not export the current report.",
  ],
  reportStart: ["Beginn der Auswertung", "Report start"],
  reportEnd: ["Ende der Auswertung", "Report end"],
  reportZone: ["Zeitzone", "Time zone"],
  exportMinutes: [
    "Geplante Kurszeit (Minuten)",
    "Scheduled course time (minutes)",
  ],
  printedPage: ["Kursseite {{page}}", "Course page {{page}}"],
  metricVersion: ["Kennzahlen-Version", "Metric version"],
  previous: ["Vorherige Seite", "Previous page"],
  next: ["Nächste Seite", "Next page"],
  page: ["Seite {{page}} von {{pages}}", "Page {{page}} of {{pages}}"],
} as const;

for (const [locale, index] of [
  ["de", 0],
  ["en", 1],
] as const) {
  i18n.addResourceBundle(
    locale,
    "learningAnalytics",
    Object.fromEntries(
      Object.entries(labels).map(([key, value]) => [key, value[index]]),
    ),
  );
}
