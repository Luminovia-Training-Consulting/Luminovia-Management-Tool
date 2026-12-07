/** Bilingual CMS LMS navigation and focused course-selection copy. */
import i18n from "../../lib/i18n";

const copy = {
  title: ["LMS", "LMS"],
  description: [
    "Kurse, Lernprogramme und Unterrichtswerkzeuge an einem Ort.",
    "Find courses, learning programmes and teaching tools in one place.",
  ],
  sections: ["LMS-Bereiche", "LMS sections"],
  courses: ["Kurse", "Courses"],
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
