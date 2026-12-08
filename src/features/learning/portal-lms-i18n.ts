/** Bilingual CMS LMS navigation and focused course-selection copy. */
import i18n from "../../lib/i18n";

const copy = {
  title: ["LMS", "LMS"],
  description: [
    "Öffne einen Kurs für Unterricht, Aufgaben und Kursorganisation.",
    "Open a course to find its teaching, assignments and administration.",
  ],
  sections: ["LMS-Bereiche", "LMS sections"],
  section: ["LMS-Bereich", "LMS section"],
  openSection: ["LMS-Bereich öffnen", "Open LMS section"],
  openSectionShort: ["Öffnen", "Open"],
  searchCourses: ["Kurse suchen", "Search courses"],
  loadMoreCourses: ["Weitere Kurse laden", "Load more courses"],
  loadingMoreCourses: ["Weitere Kurse werden geladen", "Loading more courses"],
  retryMoreCourses: [
    "Weitere Kurse erneut laden",
    "Retry loading more courses",
  ],
  planCourses: ["Kursplanung", "Course planning"],
  noMatchingCourses: [
    "Keine passenden Kurse gefunden.",
    "No matching courses.",
  ],
  manageCourses: [
    "Kurse und Aufträge verwalten",
    "Manage courses and assignments",
  ],
  courses: ["Kurse", "Courses"],
  dates: ["Kurstermine", "Course dates"],
  datesDescription: [
    "Wähle einen Kurs für Termine und Unterrichtszugang.",
    "Choose a course for its dates and classroom access.",
  ],
  attendance: ["Anwesenheitsliste", "Attendance"],
  analytics: ["Lernanalysen", "Learning analytics"],
  instructorRatings: ["Dozierendenbewertungen", "Instructor ratings"],
  attendanceDescription: [
    "Wähle einen Kurs für den Anwesenheitsstand je Termin.",
    "Choose a course to see attendance by session.",
  ],
  activities: ["Lernaktivitäten", "Learning activities"],
  activitiesDescription: [
    "Öffne Übungen, Quiz und Feedback in einem Premiumkurs.",
    "Open exercises, quizzes and feedback in a Premium course.",
  ],
  assignments: ["Aufgaben und Abgaben", "Assignments and submissions"],
  assignmentsDescription: [
    "Öffne Aufgaben und Abgaben in einem Premiumkurs.",
    "Open assignments and submissions in a Premium course.",
  ],
  grades: ["Notenübersicht", "Gradebook"],
  gradesDescription: [
    "Wähle einen Premiumkurs für Quiznoten, gewichtete Ergebnisse und Kursbewertungen.",
    "Choose a Premium course for quiz grades, weighted results and course evaluations.",
  ],
  openDates: ["Kurstermine öffnen", "Open course dates"],
  openAttendance: ["Anwesenheitsliste öffnen", "Open attendance register"],
  openOwnAttendance: ["Meine Anwesenheit öffnen", "Open my attendance"],
  openCourseCloseout: ["Kursabschluss prüfen", "Review course closeout"],
  openActivities: ["Lernaktivitäten öffnen", "Open learning activities"],
  openAssignments: [
    "Aufgaben und Abgaben öffnen",
    "Open assignments and submissions",
  ],
  openWeightedGrades: ["Gewichtete Noten öffnen", "Open weighted grades"],
  openQuizGrades: ["Quiznoten öffnen", "Open quiz grades"],
  openEvaluations: ["Kursbewertungen öffnen", "Open course evaluations"],
  openReleasedResults: [
    "Freigegebene Ergebnisse öffnen",
    "Open released results",
  ],
  courseUnavailable: [
    "Der verlinkte Kurs steht für deinen Zugang nicht zur Verfügung. Wähle einen Kurs aus der Liste.",
    "The linked course is unavailable for your account. Choose a course from the list.",
  ],
  classes: ["Schulklassen", "Classes"],
  classesDescription: [
    "Sieh die Klasse des Kurses ein oder ordne ihn einer Klasse zu.",
    "View the course class or assign the course to a class.",
  ],
  participants: ["Teilnehmende", "Participants"],
  participantsDescription: [
    "Öffne die Teilnehmerliste des Kurses.",
    "Open the participant list for the course.",
  ],
  curriculum: ["Lehrpläne", "Curricula"],
  curriculumDescription: [
    "Öffne den Lehrplan des Kurses.",
    "Open the course curriculum.",
  ],
  programmes: ["Lernprogramme", "Learning programmes"],
  exams: ["Prüfungen", "Exams"],
  examsDescription: [
    "Öffne die Prüfungen oder Korrekturen des Kurses.",
    "Open the course exams or grading workspace.",
  ],
  materials: ["Kursdokumente", "Course documents"],
  materialsDescription: [
    "Öffne die Materialien und Dateien des Kurses.",
    "Open the course materials and files.",
  ],
  schedule: ["Terminfortschritt", "Schedule progress"],
  elapsed: [
    "{{elapsed}} von {{total}} Terminen vergangen",
    "{{elapsed}} of {{total}} scheduled sessions elapsed",
  ],
  instructors: ["Dozierende", "Instructors"],
  noInstructor: ["Dozent:in noch offen", "No instructor assigned yet"],
  courseChat: ["Kurschat", "Course chat"],
  courseChatDescription: [
    "Wähle einen Premiumkurs für seinen Gruppenchat.",
    "Choose a Premium course to open its group chat.",
  ],
  openCourseChat: ["Kurschat öffnen", "Open course chat"],
  readiness: ["Kursbereitschaft", "Course readiness"],
  classLog: ["Klassenbuch", "Class log"],
  reviews: ["Dozent:innen bewerten", "Review lecturers"],
  course: ["Kurs auswählen", "Choose a course"],
  empty: [
    "Für deinen Zugang sind derzeit keine Kurse verfügbar.",
    "There are currently no courses available for your account.",
  ],
  unavailable: [
    "Dieser Bereich steht für den ausgewählten Kurs mit deinem Zugang nicht zur Verfügung.",
    "This section is unavailable for the selected course with your access.",
  ],
  openCourse: ["Kurs öffnen", "Open course"],
  openClass: ["Schulklasse öffnen", "Open class"],
  openParticipants: ["Teilnehmerliste öffnen", "Open participant list"],
  enrolParticipants: ["Teilnehmende einschreiben", "Enrol participants"],
  openCurriculum: ["Lehrplan öffnen", "Open curriculum"],
  courseOverview: ["Kursübersicht", "Course overview"],
  courseSyllabus: ["Lehrplan des Kurses", "Course syllabus"],
  openExams: ["Prüfungen öffnen", "Open exams"],
  openResults: [
    "Korrekturen und Ergebnisse öffnen",
    "Open grading and results",
  ],
  openMaterials: ["Kursdokumente öffnen", "Open course documents"],
  library: ["Materialbibliothek", "Material library"],
  offline: [
    "Verbinde dich mit dem Internet, um das LMS zu öffnen.",
    "Connect to the internet to open the LMS.",
  ],
} as const;

for (const [index, language] of ["de", "en"].entries()) {
  i18n.addResourceBundle(
    language,
    "portalLms",
    Object.fromEntries(
      Object.entries(copy).map(([key, text]) => [key, text[index]]),
    ),
  );
}
