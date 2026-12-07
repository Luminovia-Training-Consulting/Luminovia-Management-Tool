import i18n from "../../lib/i18n";
const texts = {
  ratings: ["Dozierendenbewertungen", "Instructor ratings"],
  classes: ["Unternehmensklassen verwalten", "Manage company classes"],
  participants: [
    "Teilnehmende des Unternehmens verwalten",
    "Manage company participants",
  ],
  company: ["Unternehmen", "Company"],
  chooseCompany: ["Unternehmen auswählen", "Choose a company"],
  noCompanies: [
    "Für dieses Konto ist kein Unternehmen verfügbar.",
    "This account has no available companies.",
  ],
  companyPrompt: [
    "Wähle ein Unternehmen, um seine Klassen und Teilnehmenden zu verwalten.",
    "Choose a company to manage its classes and participants.",
  ],
  openClasses: ["Zu den Klassen", "Go to classes"],
  openParticipants: ["Zu den Teilnehmenden", "Go to participants"],
  classRoster: ["Teilnehmende einer Klasse", "Class roster"],
  chooseClass: ["Klasse auswählen", "Choose a class"],
  emptyClass: [
    "Dieser Klasse sind noch keine Teilnehmenden zugeordnet.",
    "No participants are assigned to this class yet.",
  ],
  addPerson: [
    "Person aus dem Unternehmen hinzufügen",
    "Add someone from the company",
  ],
  choosePerson: ["Person auswählen", "Choose a participant"],
  assign: ["Der Klasse zuordnen", "Assign to class"],
  remove: ["Aus Klasse entfernen", "Remove from class"],
  removeName: [
    "{{name}} aus der Klasse entfernen",
    "Remove {{name}} from the class",
  ],
  changeClass: [
    "Diese Person wechselt von {{from}} zu {{to}}.",
    "This participant will move from {{from}} to {{to}}.",
  ],
  failed: [
    "Die Zuordnung konnte nicht gespeichert werden. Prüfe die aktuelle Klassenliste.",
    "The assignment could not be saved. Check the current class roster.",
  ],
  inviteToClass: [
    "Neue Person in diese Klasse einladen",
    "Invite someone new to this class",
  ],
  classUnavailable: [
    "Diese Klasse ist für dieses Unternehmen nicht verfügbar.",
    "This class is unavailable for this company.",
  ],
  saved: ["Klassenliste aktualisiert.", "Class roster updated."],
  offline: [
    "Für die Unternehmensverwaltung ist eine Verbindung erforderlich.",
    "Connect to manage company classes and participants.",
  ],
} as const;
for (const [index, language] of ["de", "en"].entries()) {
  i18n.addResourceBundle(
    language,
    "companyLms",
    Object.fromEntries(
      Object.entries(texts).map(([key, values]) => [key, values[index]]),
    ),
    true,
    true,
  );
}
