import i18n from "../../lib/i18n";

const pairs: Record<string, [string, string]> = {
  evaluations: ["Kursbewertungen", "Course evaluations"],
  evaluationIncomplete: [
    "Die Bewertungen öffnen nach dem letzten Kurstermin.",
    "Evaluations open after the final course session.",
  ],
  evaluationTarget: [
    "Wen oder was bewertest du?",
    "Who or what are you evaluating?",
  ],
  "evaluationRater.learner": ["Teilnehmende", "Participants"],
  "evaluationRater.company": ["Unternehmen", "Company"],
  "evaluationRater.lecturer": ["Dozierende", "Instructors"],
  "evaluationKind.lecturer": ["Dozent:in", "Instructor"],
  "evaluationKind.company": ["Unternehmen", "Company"],
  "evaluationKind.course": ["Kursniveau", "Course difficulty"],
  "evaluationKind.class": ["Klasse", "Class"],
  "evaluationKind.participant": ["Teilnehmende Person", "Participant"],
  evaluationFormerSubject: ["Früherer Eintrag", "Former subject"],
  evaluationAs: ["{{subject}} · als {{role}}", "{{subject}} · as {{role}}"],
  evaluationScore: ["Sterne auswählen", "Choose a star rating"],
  evaluationStars_one: ["{{count}} Stern", "{{count}} star"],
  evaluationStars_other: ["{{count}} Sterne", "{{count}} stars"],
  evaluationDifficulty: ["Anspruch des Kurses", "Course difficulty"],
  difficultyScale: [
    "1 · Sehr leicht bis 5 · Sehr anspruchsvoll",
    "1 · Very easy to 5 · Very challenging",
  ],
  "evaluationDifficulty.1": ["1 · Sehr leicht", "1 · Very easy"],
  "evaluationDifficulty.2": ["2 · Leicht", "2 · Easy"],
  "evaluationDifficulty.3": ["3 · Mittel", "3 · Moderate"],
  "evaluationDifficulty.4": ["4 · Anspruchsvoll", "4 · Challenging"],
  "evaluationDifficulty.5": ["5 · Sehr anspruchsvoll", "5 · Very challenging"],
  evaluationComment: ["Kommentar (optional)", "Comment (optional)"],
  evaluationCommentHint: [
    "Berechtigte sehen deinen Kommentar ohne Absender. Beschreibe deine Erfahrung sachlich und lasse Namen und persönliche Angaben weg.",
    "People with access can read your comment without a byline. Describe your experience in factual terms and omit names and personal details.",
  ],
  evaluationSave: ["Bewertung speichern", "Save evaluation"],
  evaluationSaving: ["Bewertung wird gespeichert …", "Saving evaluation…"],
  evaluationSaved: ["Bewertung gespeichert.", "Evaluation saved."],
  evaluationSaveError: [
    "Die Speicherung konnte nicht bestätigt werden. Versuche es mit denselben Eingaben erneut.",
    "The save could not be confirmed. Try again with the same values.",
  ],
  evaluationConflict: [
    "Diese Bewertung wurde inzwischen geändert. Lade die aktuelle Fassung, bevor du erneut speicherst.",
    "This evaluation changed. Reload the current revision before saving again.",
  ],
  evaluationReload: ["Aktuelle Bewertung laden", "Reload current evaluation"],
  evaluationMine: ["Deine Bewertungen", "Your evaluations"],
  evaluationResults: [
    "Bewertungen aus dem Kurs",
    "Evaluations from this course",
  ],
  evaluationEmpty: [
    "Für deine Kursansicht sind noch keine Bewertungen vorhanden.",
    "No evaluations are available for your course view yet.",
  ],
  evaluationAverage_one: [
    "{{average}} von 5 · {{count}} Bewertung",
    "{{average}} out of 5 · {{count}} evaluation",
  ],
  evaluationAverage_other: [
    "{{average}} von 5 · {{count}} Bewertungen",
    "{{average}} out of 5 · {{count}} evaluations",
  ],
  evaluationComments: ["Einzelbewertungen", "Individual evaluations"],
  evaluationCommentsEmpty: [
    "Es gibt keine Einzelbewertungen.",
    "There are no individual evaluations.",
  ],
  evaluationPrevious: ["Vorherige Seite", "Previous page"],
  evaluationNext: ["Nächste Seite", "Next page"],
};

for (const [index, locale] of ["de", "en"].entries()) {
  i18n.addResourceBundle(
    locale,
    "learning",
    Object.fromEntries(
      Object.entries(pairs).map(([key, values]) => [key, values[index]]),
    ),
    true,
    true,
  );
}
