/**
 * DE/EN UI resources for the people namespace. Module import registers these strings with
 * i18next; authored business content is not translated.
 */
import i18n, { accountIdentifierLabels } from "../../lib/i18n";
// Static UI resources use the namespace's shared interpolation and pluralization contract.
// Authored content is separate from these i18next interface strings.
const de = {
  companyFeedbackDirectory: "Dozierende und Bewertungen",
  companyFeedbackHelp:
    "Bestätigte Qualifikationen und Unterrichtserfahrung ansehen. Einzelne anonymisierte Bewertungen stammen aus Kursen deiner Unternehmen.",
  companyFeedbackBooked: "Profile bereits gebuchter Dozierender",
  companyFeedbackView: "Bewertungen und Qualifikationen ansehen",
  companyFeedbackQualifications: "Bestätigte Qualifikationen",
  companyFeedbackNoQualifications:
    "Noch keine gültigen bestätigten Qualifikationen.",
  companyFeedbackHours: "{{hours}} bestätigte Unterrichtsstunden bei Luminovia",
  companyFeedbackRater: "Unternehmen",
  companyFeedbackPrevious: "Vorherige Seite",
  companyFeedbackNext: "Nächste Seite",
  people: "Dozierende",
  directoryHelp:
    "Themen, Erfahrungen und Bewertungen kennenlernen. Private Kontaktdaten und Honorare bleiben geschützt.",
  search: "Person suchen",
  topicFilter: "Thema filtern",
  allTopics: "Alle Themen",
  empty: "Keine passenden Profile gefunden.",
  open: "Profil öffnen",
  moreProfiles: "Weitere Profile anzeigen",
  shownProfiles: "{{shown}} von {{total}} geladenen Profilen angezeigt",
  publicId: accountIdentifierLabels[0],
  details: "Öffentliche Profilangaben",
  detailsHelp:
    "Diese Angaben sind für berechtigte Mitglieder sichtbar. Gib deine Lehrerfahrung in Jahren an.",
  country: "Land",
  languages: "Sprachen (mit Komma trennen)",
  experience: "Lehrerfahrung (Jahre)",
  luminoviaTeachingHours: "Bestätigte Unterrichtszeit bei Luminovia",
  hoursValue: "{{value}} Std.",
  previousExperience: "Bisherige Angabe",
  save: "Speichern",
  saved: "Gespeichert",
  pending: "Wird gespeichert …",
  error:
    "Die Änderung wurde nicht gespeichert. Bitte Angaben und Berechtigung prüfen.",
  courses: "Kursverlauf",
  upcoming: "Kommende Kurse",
  current: "Aktuelle Kurse",
  past: "Vergangene Kurse",
  noCourses: "Keine Kurse in diesem Zeitraum.",
  state: "Zeitraum",
  allStates: "Alle Zeiträume",
  expertise: "Themen & Kenntnisse",
  verified: "Geprüft",
  selfDeclared: "Selbst angegeben",
  noTopics: "Noch keine Themen angegeben.",
  ratings: "Unternehmensbewertungen",
  noReviews: "Noch keine Bewertungen.",
  recentReviews:
    "Die Liste zeigt die 100 neuesten Bewertungen. Bewertende Personen bleiben anonym.",
  rating: "Bewertung",
  ratingValue: "{{value}} von 5",
  ratingCount: "{{count}} Bewertungen",
  participant: "Kursteilnehmende Person",
  self: "Deine Bewertung",
  reviewTasks: "Dozent:innen bewerten",
  reviewOffline:
    "Verbinde dich mit dem Internet, um aktuelle Bewertungen zu öffnen.",
  reviewHelp:
    "Nach einem abgeschlossenen Kurs können Teilnehmende und zuständige Unternehmenskontakte die Dozent:innen bewerten. Der Name der bewertenden Person wird anderen Mitgliedern nicht angezeigt.",
  noReviewTasks:
    "Aktuell sind keine abgeschlossenen Kurse zur Bewertung freigegeben.",
  comment: "Deine Rückmeldung",
  submit: "Bewertung speichern",
  deleteReview: "Eigene Bewertung zurückziehen",
  deleteHelp:
    "Die Rückmeldung wird aus dem Profil entfernt. Diese Änderung kann über eine neue Bewertung rückgängig gemacht werden.",
  choose: "Bitte auswählen",
  message: "Nachricht schreiben",
  back: "Zur Übersicht",
  noBio: "Noch keine Beschreibung hinterlegt.",
  conflict:
    "Die Bewertung wurde zwischenzeitlich geändert. Bitte neu laden und deine Angaben erneut prüfen.",
};
const en: typeof de = {
  companyFeedbackDirectory: "Lecturers and reviews",
  companyFeedbackHelp:
    "See verified qualifications and teaching experience. Individual anonymized reviews come from your companies’ courses.",
  companyFeedbackBooked: "Profiles of previously booked lecturers",
  companyFeedbackView: "View reviews and qualifications",
  companyFeedbackQualifications: "Verified qualifications",
  companyFeedbackNoQualifications: "No current verified qualifications.",
  companyFeedbackHours: "{{hours}} confirmed teaching hours at Luminovia",
  companyFeedbackRater: "Company",
  companyFeedbackPrevious: "Previous page",
  companyFeedbackNext: "Next page",
  people: "Lecturers",
  directoryHelp:
    "Discover topics, experience and reviews. Private contact details and fees stay protected.",
  search: "Search people",
  topicFilter: "Filter topic",
  allTopics: "All topics",
  empty: "No matching profiles.",
  open: "Open profile",
  moreProfiles: "Show more profiles",
  shownProfiles: "Showing {{shown}} of {{total}} loaded profiles",
  publicId: accountIdentifierLabels[1],
  details: "Public profile details",
  detailsHelp:
    "These details are visible to authorised members. Enter your teaching experience in years.",
  country: "Country",
  languages: "Languages (comma separated)",
  experience: "Teaching experience (years)",
  luminoviaTeachingHours: "Approved teaching time at Luminovia",
  hoursValue: "{{value}} h",
  previousExperience: "Previous entry",
  save: "Save",
  saved: "Saved",
  pending: "Saving …",
  error: "The change was not saved. Check your details and permissions.",
  courses: "Course history",
  upcoming: "Upcoming courses",
  current: "Current courses",
  past: "Past courses",
  noCourses: "No courses in this period.",
  state: "Period",
  allStates: "All periods",
  expertise: "Topics & expertise",
  verified: "Verified",
  selfDeclared: "Self declared",
  noTopics: "No topics yet.",
  ratings: "Company reviews",
  noReviews: "No reviews yet.",
  recentReviews:
    "The list shows the 100 latest reviews. Reviewers remain anonymous.",
  rating: "Rating",
  ratingValue: "{{value}} out of 5",
  ratingCount: "{{count}} reviews",
  participant: "Course participant",
  self: "Your review",
  reviewTasks: "Review lecturers",
  reviewOffline: "Connect to the internet to open your current reviews.",
  reviewHelp:
    "Participants and authorised company contacts can review lecturers after a course has ended. Other members do not see the reviewer's name.",
  noReviewTasks: "No completed courses are currently available for review.",
  comment: "Your feedback",
  submit: "Save review",
  deleteReview: "Withdraw your review",
  deleteHelp:
    "The feedback is removed from the profile. You can restore it by submitting a new review.",
  choose: "Please select",
  message: "Send message",
  back: "Back to directory",
  noBio: "No biography yet.",
  conflict:
    "This review changed while you were editing. Reload and check your changes.",
};
i18n.addResourceBundle("de", "people", de);
i18n.addResourceBundle("en", "people", en);
