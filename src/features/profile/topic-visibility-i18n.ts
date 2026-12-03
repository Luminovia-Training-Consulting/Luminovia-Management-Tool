import i18n from "../../lib/i18n";

const entries = {
  title: [
    "Fachgebiete im Personenverzeichnis",
    "Expertise in the people directory",
  ],
  help: [
    "Du entscheidest, ob berechtigte Unternehmen deine Fachgebiete sehen und nach ihnen suchen können. Andere Dozierende sehen deine Fachgebiete nicht. Du selbst und Personen mit Berechtigung zur Qualifikationsprüfung behalten ihren Zugriff.",
    "Choose whether authorised companies can see and search for your expertise. Other lecturers cannot see your expertise. You and authorised qualification reviewers keep access.",
  ],
  visible: [
    "Meine Fachgebiete im Personenverzeichnis und Profil anzeigen",
    "Show my expertise in the people directory and profile",
  ],
  save: ["Sichtbarkeit speichern", "Save visibility"],
  saved: ["Sichtbarkeit gespeichert.", "Visibility saved."],
  error: [
    "Die Sichtbarkeit wurde nicht bestätigt. Dein Entwurf bleibt erhalten.",
    "The visibility change was not confirmed. Your draft is preserved.",
  ],
  conflict: [
    "Die Sichtbarkeit wurde inzwischen geändert. Lade den aktuellen Stand neu.",
    "Visibility changed elsewhere. Reload the current settings.",
  ],
  reload: ["Sichtbarkeit neu laden", "Reload visibility"],
} as const;
for (const [language, index] of [
  ["de", 0],
  ["en", 1],
] as const)
  i18n.addResourceBundle(
    language,
    "topicVisibility",
    Object.fromEntries(
      Object.entries(entries).map(([key, pair]) => [key, pair[index]]),
    ),
    true,
    true,
  );
