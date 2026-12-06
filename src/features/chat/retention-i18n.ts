import i18n from "../../lib/i18n";

const pairs = {
  settingsTitle: ["Chatverlauf", "Chat history"],
  globalScope: [
    "Diese Vorgabe gilt portalweit für alle Chats, die keine eigene Löschfrist haben.",
    "This default applies across the portal to chats without their own retention setting.",
  ],
  globalTitle: ["Globale Löschfristen", "Global retention"],
  roomTitle: ["Löschfrist für diesen Chat", "Retention for this chat"],
  policy: ["Nachrichten automatisch löschen", "Automatically delete messages"],
  inherit: ["Globale Einstellung übernehmen", "Use the global setting"],
  disabled: ["Keine automatische Löschung", "No automatic deletion"],
  hours8: ["Nach 8 Stunden", "After 8 hours"],
  hours168: ["Nach 7 Tagen", "After 7 days"],
  hours336: ["Nach 14 Tagen", "After 14 days"],
  effective: [
    "Aktuelle Einstellung: {{period}}.",
    "Currently applied: {{period}}.",
  ],
  roomDescription: [
    "Die gewählte Frist gilt für bisherige und neue Nachrichten in diesem Chat. Du kannst eine eigene Frist setzen oder die globale Einstellung übernehmen.",
    "The selected period applies to existing and new messages in this chat. Set a custom period or use the global setting.",
  ],
  globalDescription: [
    "Die globale Frist gilt für bisherige und neue Nachrichten in Chats, die die Vorgabe übernehmen.",
    "The global period applies to existing and new messages in chats that use the default.",
  ],
  readOnly: [
    "Nur berechtigte Personen können die Löschfrist ändern.",
    "Only authorised people can change the retention setting.",
  ],
  confirm: [
    "Ich bestätige, dass bereits ältere Nachrichten dadurch endgültig gelöscht werden können.",
    "I confirm that this can permanently delete existing older messages.",
  ],
  attachments: [
    "Verknüpfte Dateien werden über ihre eigene Dateiverwaltung gelöscht.",
    "Linked files are deleted through their own file controls.",
  ],
  failed: [
    "Die Einstellung konnte nicht gespeichert werden.",
    "The retention setting could not be saved.",
  ],
  conflict: [
    "Die Einstellung wurde inzwischen geändert. Lade sie neu und prüfe deine Auswahl.",
    "The setting has changed. Reload it and review your selection.",
  ],
  save: ["Löschfrist speichern", "Save retention setting"],
} as const;

for (const [language, index] of [
  ["de", 0],
  ["en", 1],
] as const)
  i18n.addResourceBundle(
    language,
    "chatRetention",
    Object.fromEntries(
      Object.entries(pairs).map(([key, pair]) => [key, pair[index]]),
    ),
    true,
    true,
  );
