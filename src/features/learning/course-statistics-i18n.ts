import i18n from "../../lib/i18n";

const copy = {
  title: ["Kursstatistik", "Course statistics"],
  attendance: ["Anwesenheit", "Attendance"],
  elapsedSessions: ["Beendete Termine", "Completed sessions"],
  enrolledParticipants: ["Teilnehmende", "Participants"],
  attendanceRate: ["Anwesenheit in %", "Attendance rate"],
  present: ["Anwesend", "Present"],
  absent: ["Abwesend", "Absent"],
  excused: ["Entschuldigt", "Excused"],
  presentShort: ["Anw.", "Pres."],
  absentShort: ["Abw.", "Abs."],
  excusedShort: ["Entsch.", "Exc."],
  unmarked: ["Offene Einträge", "Unrecorded marks"],
  attendanceBasis: [
    "Die Quote zählt anwesende und abwesende Einträge abgeschlossener Termine. Entschuldigte und offene Einträge stehen separat.",
    "The rate uses present and absent marks from completed sessions. Excused and unrecorded marks are shown separately.",
  ],
  filterAttendance: ["Anwesenheit filtern", "Filter attendance"],
  "filter.all": ["Alle Teilnehmenden", "All participants"],
  "filter.unmarked": ["Offene Einträge", "Unrecorded marks"],
  "filter.absent": ["Mit Fehlzeiten", "With absences"],
  "filter.excused": ["Mit Entschuldigungen", "With excused absences"],
  emptyFilter: [
    "Keine Teilnehmenden für diesen Filter.",
    "No participants match this filter.",
  ],
  openMarks_one: ["{{count}} Termin offen", "{{count}} unrecorded session"],
  openMarks_other: ["{{count}} Termine offen", "{{count}} unrecorded sessions"],
  roster: ["Anwesenheit nach Person", "Attendance by participant"],
  participant: ["Name", "Name"],
  unnamedParticipant: ["Name nicht hinterlegt", "Name unavailable"],
  emptyRoster: [
    "Es sind keine Teilnehmenden eingeschrieben.",
    "No participants are enrolled.",
  ],
  openRegister: [
    "Anwesenheitsliste je Termin öffnen",
    "Open session attendance register",
  ],
  instructorRatings: ["Dozierendenbewertungen", "Instructor ratings"],
  instructorRatingRules: [
    "Bewertungen für diesen Kurs zählen nach dem letzten Termin. Grün ab 4 Sternen, Gelb ab 3 und Rot unter 3.",
    "Ratings for this course count after the last session. Green from 4 stars, amber from 3 and red below 3.",
  ],
  enablePremium: [
    "Dozierendenbewertungen stehen mit aktivem Premium-LMS zur Verfügung.",
    "Instructor ratings are available when Premium LMS is active.",
  ],
  noInstructors: [
    "Es sind keine Dozierenden zugewiesen.",
    "No instructors are assigned.",
  ],
  unnamedInstructor: ["Name nicht hinterlegt", "Name unavailable"],
  openEvaluations: ["Kursbewertungen öffnen", "Open course evaluations"],
  "rating.none": ["Keine Bewertungen", "No ratings"],
  "rating.low": ["Niedrige Bewertung", "Low rating"],
  "rating.mid": ["Mittlere Bewertung", "Moderate rating"],
  "rating.high": ["Gute Bewertung", "Good rating"],
  ratingAverage_one: [
    "{{score}} von 5 · {{count}} Bewertung",
    "{{score}} out of 5 · {{count}} rating",
  ],
  ratingAverage_other: [
    "{{score}} von 5 · {{count}} Bewertungen",
    "{{score}} out of 5 · {{count}} ratings",
  ],
  previous: ["Vorherige Teilnehmende", "Previous participants"],
  next: ["Weitere Teilnehmende", "More participants"],
  offline: [
    "Für Kursstatistiken brauchst du eine Verbindung.",
    "Connect to the internet to view course statistics.",
  ],
} as const;

for (const [index, language] of ["de", "en"].entries()) {
  i18n.addResourceBundle(
    language,
    "courseStatistics",
    Object.fromEntries(
      Object.entries(copy).map(([key, text]) => [key, text[index]]),
    ),
  );
}
