import i18n from "../../lib/i18n";

i18n.addResourceBundle("de", "instructorRatings", {
  heading: "Bewertungen aus abgeschlossenen Kursen",
  basis:
    "Die Auswertung berücksichtigt Bewertungen durch Teilnehmende und das Unternehmen aus dessen abgeschlossenen Kursen.",
  offline: "Die Bewertungen sind online verfügbar.",
  unavailable:
    "Für diese Auswahl sind keine Premium-LMS-Bewertungen verfügbar.",
  unnamed: "Name nicht hinterlegt",
  empty:
    "Für dieses Unternehmen gibt es noch keine Dozierenden aus abgeschlossenen Kursen.",
});

i18n.addResourceBundle("en", "instructorRatings", {
  heading: "Ratings from completed courses",
  basis:
    "Uses participant and company feedback from this company’s completed courses.",
  offline: "Connect to view instructor ratings.",
  unavailable: "Premium LMS ratings are unavailable for this selection.",
  unnamed: "Name unavailable",
  empty:
    "There are no instructors from completed courses for this company yet.",
});
