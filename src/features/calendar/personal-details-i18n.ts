import i18n from "../../lib/i18n";

i18n.addResourceBundle(
  "de",
  "privateCalendarDetails",
  {
    description: "Beschreibung oder Notiz",
    meetingUrl: "Meeting-Link (HTTPS)",
    openMeeting: "Meeting-Link öffnen",
    changed:
      "Dieser Termin wurde inzwischen geändert oder gelöscht. Öffne ihn erneut und prüfe den aktuellen Stand.",
    hint: "Diese Angaben sind nur für dich sichtbar. Kalenderexport und Offline-Ansicht enthalten weiterhin nur die bisherigen Basisdaten.",
  },
  true,
  true,
);
i18n.addResourceBundle(
  "en",
  "privateCalendarDetails",
  {
    description: "Description or note",
    meetingUrl: "Meeting link (HTTPS)",
    openMeeting: "Open meeting link",
    changed:
      "This appointment has changed or been deleted. Reopen it and review the latest details.",
    hint: "These details are visible only to you. Calendar export and offline view continue to include only the existing basic information.",
  },
  true,
  true,
);
