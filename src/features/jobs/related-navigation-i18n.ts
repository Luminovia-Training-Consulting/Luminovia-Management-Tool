import i18n from "../../lib/i18n";

const pairs = {
  related: ["Verbundene Bereiche", "Related areas"],
  course: ["Kursarbeitsraum öffnen", "Open course workspace"],
  courseDetails: ["Kursverwaltung öffnen", "Open course operations"],
  courseTools: ["Kurs & Chat", "Course & chat"],
  assignmentChats: ["Auftragschat", "Assignment chat"],
  personalAssignment: ["Mein Auftrag", "My assignment"],
  assignmentData: ["Meine Auftragsdaten", "My assignment details"],
  assignmentBilling: ["Abrechnung öffnen", "Open billing"],
  offerDiscussion: ["Fragen zum Angebot", "Questions about the offer"],
  checkingAvailability: [
    "Deine Zuordnung und dein Kalender werden geprüft …",
    "Checking your assignment and calendar …",
  ],
  lecturer_course: ["Dozierenden-Chat öffnen", "Open lecturer chat"],
  participant_course: ["Teilnehmenden-Chat öffnen", "Open participant chat"],
  unavailable: [
    "Verknüpfte Bereiche konnten nicht geladen werden.",
    "Related areas could not be loaded.",
  ],
  retry: ["Erneut versuchen", "Try again"],
} as const;
for (const [language, index] of [
  ["de", 0],
  ["en", 1],
] as const)
  i18n.addResourceBundle(
    language,
    "jobRelated",
    Object.fromEntries(
      Object.entries(pairs).map(([key, pair]) => [key, pair[index]]),
    ),
    true,
    true,
  );
