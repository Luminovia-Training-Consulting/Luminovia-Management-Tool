import i18n from "../../lib/i18n";
const texts = {
  classesShort: ["Klassen", "Classes"],
  participantsShort: ["Teilnehmende", "Participants"],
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
  companyContext: ["Unternehmen: {{name}}", "Company: {{name}}"],
  ambiguousCompany: [
    "Dein Konto ist mehreren aktiven Unternehmen zugeordnet. Wende dich an die Verwaltung, damit sie den Unternehmenszugang klärt.",
    "Your account belongs to more than one active company. Contact administration to resolve your company access.",
  ],
  companyPrompt: [
    "Wähle ein Unternehmen, um seine Klassen und Teilnehmenden zu verwalten.",
    "Choose a company to manage its classes and participants.",
  ],
  openClasses: ["Zu den Klassen", "Go to classes"],
  openParticipants: ["Zu den Teilnehmenden", "Go to participants"],
  classRoster: ["Teilnehmende einer Klasse", "Class roster"],
  rosterTitle: ["Klassenlisten", "Class rosters"],
  rosterFor: ["Klassenliste · {{name}}", "Class roster · {{name}}"],
  manageClassParticipants: [
    "Teilnehmende dieser Klasse verwalten",
    "Manage participants in this class",
  ],
  filterClass: ["Nach Klasse filtern", "Filter by class"],
  allClasses: ["Alle Klassen", "All classes"],
  unassignedClass: ["Ohne Klasse", "Unassigned"],
  emptyUnassigned: [
    "Alle Teilnehmenden sind einer Klasse zugeordnet.",
    "All participants are assigned to a class.",
  ],
  visibleParticipants: [
    "{{count}} von {{total}} Teilnehmenden",
    "{{count}} of {{total}} participants",
  ],
  participantPageNavigation: [
    "Seiten der Teilnehmerliste",
    "Participant list pages",
  ],
  participantPreviousPage: ["Vorherige Seite", "Previous page"],
  participantNextPage: ["Nächste Seite", "Next page"],
  participantPageRange: [
    "{{first}}–{{last}} von {{total}}",
    "{{first}}–{{last}} of {{total}}",
  ],
  chooseClass: ["Klasse auswählen", "Choose a class"],
  emptyClass: [
    "Dieser Klasse sind noch keine Teilnehmenden zugeordnet.",
    "No participants are assigned to this class yet.",
  ],
  addPerson: [
    "Person aus dem Unternehmen hinzufügen",
    "Add someone from the company",
  ],
  searchCandidates: [
    "Für Klassenwechsel nach Name, User-ID, Referenz oder Klasse suchen",
    "Find participants to move by name, User ID, reference or class",
  ],
  emptyCandidates: [
    "Für diese Suche ist niemand zum Zuordnen verfügbar.",
    "No participants are available to assign for this search.",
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
