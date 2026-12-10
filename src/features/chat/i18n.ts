/**
 * DE/EN UI resources for the chat namespace. Module import registers these strings with i18next;
 * authored business content is not translated.
 */
import i18n from "../../lib/i18n";

const pairs: Record<string, [string, string]> = {
  clearRoom: ["Chat für mich löschen", "Delete chat for me"],
  clearRoomLabel: ["{{title}} für mich löschen", "Delete {{title}} for me"],
  clearRoomDescription: [
    "„{{title}}“ verschwindet aus deiner Chatliste. Der bisherige Verlauf wird für dich ausgeblendet. Andere Mitglieder behalten ihren Verlauf. Sobald eine neue Nachricht gesendet wird, erscheint der Chat wieder.",
    "“{{title}}” will disappear from your chat list and its previous messages will be hidden for you. Other members keep their history. The chat will reappear when a new message is sent.",
  ],
  clearRoomError: [
    "Der Chat konnte nicht gelöscht werden. Bitte versuche es erneut.",
    "The chat could not be deleted. Please try again.",
  ],
  transferTitle: ["Chat-Export", "Chat export"],
  transferTitleWithImport: [
    "Chat-Export und -Import",
    "Chat export and import",
  ],
  transferDescription: [
    "Lade sichtbare Nachrichten als JSON herunter oder verwalte private Chatarchive. Anhänge bleiben im Chat.",
    "Download visible messages as JSON or manage private chat archives. Attachments stay in the chat.",
  ],
  transferArchives: ["Chatarchive", "Chat archives"],
  transferDownload: ["Verlauf herunterladen", "Download history"],
  transferDownloadOlder: [
    "Ältere Nachrichten herunterladen",
    "Download older messages",
  ],
  transferDownloaded: [
    "Chatverlauf heruntergeladen.",
    "Chat history downloaded.",
  ],
  transferPartial: [
    "500 Nachrichten wurden heruntergeladen. Du kannst den nächsten Teil separat herunterladen.",
    "500 messages were downloaded. You can download the next part separately.",
  ],
  transferImportTitle: [
    "Nachrichtenentwürfe importieren",
    "Import message drafts",
  ],
  transferImportHint: [
    "Wähle eine JSON-Datei mit bis zu fünf Textentwürfen. Prüfe den Inhalt und sende ihn anschließend unter deinem Namen in diesen Chat.",
    "Choose a JSON file with up to five text drafts. Review the content, then send it to this chat under your name.",
  ],
  transferDraftFile: ["JSON-Datei mit Entwürfen", "JSON draft file"],
  transferDraftSample: ["Beispieldatei herunterladen", "Download example file"],
  transferDraftSampleBody: [
    "Beispielentwurf. Ersetze diesen Text durch deine eigene Nachricht.",
    "Example draft. Replace this text with your own message.",
  ],
  transferReview: ["Entwürfe prüfen", "Review drafts"],
  transferSendNow_one: ["Nachricht jetzt senden", "Send message now"],
  transferSendNow_other: [
    "{{count}} Nachrichten jetzt senden",
    "Send {{count}} messages now",
  ],
  transferSent_one: ["Die Nachricht wurde gesendet.", "The message was sent."],
  transferSent_other: [
    "{{count}} Nachrichten wurden gesendet.",
    "{{count}} messages were sent.",
  ],
  transferInvalidDrafts: [
    "Die Datei enthält keine gültigen Nachrichtenentwürfe. Verwende das Format luminovia.chat.message-drafts in Version 1.",
    "The file does not contain valid message drafts. Use version 1 of the luminovia.chat.message-drafts format.",
  ],
  transferPending: ["Anfrage wird verarbeitet …", "Processing request …"],
  transferOffline: [
    "Für Chat-Exporte und -Importe brauchst du eine Verbindung.",
    "Chat imports and exports require a connection.",
  ],
  transferProtected: [
    "Für diesen geschützten Kurschat sind Exporte und Importe ausgeschaltet.",
    "Imports and exports are disabled for this protected course chat.",
  ],
  transferForbidden: [
    "Du hast für diese Aktion keinen Zugriff auf den Chat.",
    "You do not have access to perform this action in the chat.",
  ],
  transferFailure: [
    "Die Aktion konnte nicht bestätigt werden. Versuche es erneut.",
    "The action could not be confirmed. Try again.",
  ],
  linkedMessageTitle: ["Verlinkte Nachricht", "Linked message"],
  linkedMessageDescription: [
    "Die markierte Nachricht und die unmittelbar vorherigen Nachrichten.",
    "The highlighted message and the messages immediately before it.",
  ],
  linkedMessageUnavailable: [
    "Die verlinkte Nachricht ist nicht verfügbar.",
    "The linked message is unavailable.",
  ],
  jumpToNewMessages: ["Zu neuen Nachrichten", "Jump to new messages"],
  conversationTools: [
    "Suche, angeheftete Nachrichten & Hinweise",
    "Search, pinned messages & information",
  ],
  searchActive: ["Suche aktiv", "Search active"],
  mentionPeople: ["Personen erwähnen", "Mention people"],
  selectedMentions: ["Ausgewählte Erwähnungen", "Selected mentions"],
  mentionedPeople: ["Erwähnte Personen", "Mentioned people"],
  removeMention: [
    "Erwähnung von {{name}} entfernen",
    "Remove mention of {{name}}",
  ],
  currentMembers: [
    "Aktuelle Mitglieder dieser Unterhaltung",
    "Current conversation members",
  ],
  noMentionMembers: [
    "Keine weiteren Mitglieder verfügbar.",
    "No other members available.",
  ],
  mentionHint: [
    "Wähle bis zu 20 aktuelle Mitglieder. Die erste Erwähnung pro Nachricht benachrichtigt sie auch bei stummem Raum; ihre globalen Einstellungen gelten weiterhin. Getippte @Namen senden keine Erwähnung.",
    "Select up to 20 current members. The first mention per message notifies them even in a muted room; their global preferences still apply. Typed @names do not create mentions.",
  ],
  oneFileDrop: [
    "Bitte genau eine Datei ablegen.",
    "Please drop exactly one file.",
  ],
  moderateDelete: ["Gruppenbeitrag moderieren", "Moderate group message"],
  groupModerationPolicy: [
    "Gruppenverantwortliche und berechtigte, dem Raum angehörende Moderierende können Beiträge entfernen. Private Direktnachrichten bleiben auf ihre Mitglieder beschränkt.",
    "Group owners and authorized moderators who belong to this room may remove messages. Private direct messages remain restricted to their members.",
  ],
  moderationHint: [
    "Als berechtigtes Gruppenmitglied kannst du diesen Beitrag entfernen. Der Vorgang wird protokolliert; der Löschhinweis bleibt sichtbar.",
    "As an authorized group member you may remove this message. The action is recorded and a deletion notice remains visible.",
  ],
  editConflict: [
    "Die Nachricht wurde inzwischen geändert. Schließe die Bearbeitung und öffne sie erneut, um den aktuellen Stand zu laden.",
    "The message changed. Close and reopen the editor to load the current version.",
  ],
  title: ["Chats", "Chats"],
  filters: ["Filter", "Filters"],
  filtersActive: ["Filter aktiv", "Filters active"],
  filterCategory: ["Filtern nach", "Filter by"],
  filterAll: ["Alle Chats", "All chats"],
  filter_company: ["Unternehmen", "Companies"],
  filter_staff: ["Mitarbeitende", "Staff"],
  filter_course: ["Kurse", "Courses"],
  filter_lecturer: ["Dozierende", "Lecturers"],
  filterValue_company: ["Unternehmen auswählen", "Select company"],
  filterValue_staff: ["Mitarbeitende auswählen", "Select staff member"],
  filterValue_course: ["Kurs auswählen", "Select course"],
  filterValue_lecturer: ["Dozierende auswählen", "Select lecturer"],
  filterUnread: ["Ungelesen", "Unread"],
  filterAllMatches: ["Alle in dieser Kategorie", "All in this category"],
  unavailableFilterValue: [
    "Auswahl in dieser Ansicht nicht verfügbar",
    "Selection unavailable in this view",
  ],
  noFilterMatches: [
    "Keine passenden Unterhaltungen",
    "No matching conversations",
  ],
  clearFilters: ["Filter zurücksetzen", "Clear filters"],
  retryFilters: ["Chatfilter erneut laden", "Reload chat filters"],
  roomLabelSearchUnavailable: [
    "Die Suche zeigt gerade Treffer im Unterhaltungstitel. Namen und Kurse können nach erneutem Laden wieder durchsucht werden.",
    "Search currently matches conversation titles. Reload the filters to search names and courses again.",
  ],
  rooms: ["Unterhaltungen", "Conversations"],
  idleCourseRooms: [
    "Kurschats ohne Nachrichten",
    "Course chats without messages",
  ],
  newMessage: ["Neue Nachricht", "New message"],
  newGroup: ["Gruppe erstellen", "Create group"],
  lecturerLounge: ["Dozierenden-Lounge öffnen", "Open lecturer lounge"],
  noRooms: ["Hier beginnt der Austausch.", "A conversation starts here."],
  noRoomsHint: [
    "Starte eine Direktnachricht oder öffne einen deiner Kursräume.",
    "Start a direct message or open one of your course rooms.",
  ],
  noMessages: [
    "Noch ganz viel Platz für gute Gedanken.",
    "Room for good ideas.",
  ],
  noMessagesHint: [
    "Schreibe die erste Nachricht in dieser Unterhaltung.",
    "Write the first message in this conversation.",
  ],
  chooseRoom: ["Eine Unterhaltung auswählen", "Choose a conversation"],
  chooseRoomHint: [
    "Deine persönlichen Chats und Kursräume findest du links.",
    "Find your personal conversations and course rooms in the list.",
  ],
  contactTitle: [
    "Wem möchtest du schreiben?",
    "Who would you like to message?",
  ],
  contactHint: [
    "Hier siehst du die Personen, die du im Portal kontaktieren darfst.",
    "These are the people you can contact in the portal.",
  ],
  searchPeople: ["Person suchen", "Search people"],
  noContacts: [
    "Keine passenden Kontakte gefunden.",
    "No matching contacts found.",
  ],
  startDm: ["{{name}} eine Nachricht schreiben", "Message {{name}}"],
  unnamed: ["Person ohne Anzeigenamen", "Person without a display name"],
  searchRooms: ["Unterhaltungen suchen", "Search conversations"],
  searchRoomsHint: ["Chats suchen", "Search chats"],
  lastMessagePreview: [
    "Vorschau der letzten Nachricht",
    "Last message preview",
  ],
  selected: ["Ausgewählt", "Selected"],
  kind_dm: ["Direktnachricht", "Direct message"],
  kind_general: ["Dozierenden-Lounge", "Lecturer lounge"],
  kind_topic: ["Themengruppe", "Interest group"],
  kind_lecturer_course: ["Dozierenden-Kursraum", "Lecturer course room"],
  kind_participant_course: [
    "Teilnehmenden-Kursraum",
    "Participant course room",
  ],
  unread: ["{{count}} ungelesen", "{{count}} unread"],
  muted: ["Stummgeschaltet", "Muted"],
  mute: ["Unterhaltung stummschalten", "Mute conversation"],
  unmute: ["Stummschaltung aufheben", "Unmute conversation"],
  read: ["Gelesen", "Read"],
  searchMessages: ["Nachrichten durchsuchen", "Search messages"],
  runSearch: ["Suchen", "Search"],
  clearSearch: ["Suche aufheben", "Clear search"],
  noSearch: [
    "Keine Nachrichten zu dieser Suche gefunden.",
    "No messages match this search.",
  ],
  loadOlder: ["Ältere Nachrichten laden", "Load older messages"],
  loadingOlder: [
    "Ältere Nachrichten werden geladen …",
    "Loading older messages …",
  ],
  messageHistory: ["Nachrichtenverlauf", "Message history"],
  message: ["Deine Nachricht", "Your message"],
  messagePrivate: ["Private Direktnachricht", "Private direct message"],
  participantNote: [
    "Dieser Raum ist für den Austausch mit Kursteilnehmenden vorgesehen.",
    "This room is for conversations with course participants.",
  ],
  lecturerNote: [
    "Dieser Kursraum ist ausschließlich für Dozierende vorgesehen.",
    "This course room is exclusively for lecturers.",
  ],
  send: ["Nachricht senden", "Send message"],
  sending: ["Wird gesendet …", "Sending …"],
  sent: ["Nachricht gesendet.", "Message sent."],
  sendError: [
    "Die Nachricht wurde nicht bestätigt. Dein Entwurf bleibt erhalten; du kannst es erneut versuchen.",
    "The message was not confirmed. Your draft is preserved; you can try again.",
  ],
  actionError: [
    "Die Änderung konnte nicht bestätigt werden. Bitte versuche es erneut.",
    "The change could not be confirmed. Please try again.",
  ],
  accessLost: [
    "Du hast keinen Zugriff mehr auf diese Unterhaltung.",
    "You no longer have access to this conversation.",
  ],
  accessLostHint: [
    "Die Ansicht wurde geschlossen. Wähle eine andere Unterhaltung aus.",
    "This view has been closed. Choose another conversation.",
  ],
  roomUnavailable: [
    "Diese Unterhaltung ist nicht verfügbar oder du bist kein Mitglied.",
    "This conversation is unavailable or you are not a member.",
  ],
  members: ["Mitglieder", "Members"],
  manageMembers: ["Mitglieder verwalten", "Manage members"],
  membersHint: [
    "Mitglieder erhalten Zugriff auf den bisherigen Verlauf und die freigegebenen Anhänge.",
    "Members gain access to conversation history and shared attachments.",
  ],
  memberCount_one: ["{{count}} Mitglied", "{{count}} member"],
  memberCount_other: ["{{count}} Mitglieder", "{{count}} members"],
  owner: ["Gruppenverantwortung", "Group owner"],
  addMember: ["Mitglied hinzufügen", "Add member"],
  memberToAdd: ["Person hinzufügen", "Add a person"],
  removeMember: ["{{name}} entfernen", "Remove {{name}}"],
  removeConfirm: ["Mitglied entfernen?", "Remove member?"],
  removeDescription: [
    "{{name}} verliert den Zugriff auf diese Unterhaltung und ihre Anhänge.",
    "{{name}} will lose access to this conversation and its attachments.",
  ],
  remove: ["Mitglied entfernen", "Remove member"],
  membershipSaved: [
    "Die Mitgliedschaft wurde aktualisiert.",
    "Membership updated.",
  ],
  resolveOrigin: ["Zugangsgrund klären", "Resolve access basis"],
  resolveOriginTitle: [
    "Zugangsgrund für {{name}} festlegen",
    "Set access basis for {{name}}",
  ],
  resolveOriginHint: [
    "Wähle nur nach Prüfung: Ist der Zugang unabhängig vom Auftrag gewährt, bleibt er auch nach dessen Ende bestehen. Andernfalls hängt er von einem aktuellen Auftrag oder einer Einschreibung ab.",
    "Choose only after checking: independent access remains after the assignment ends. Otherwise it depends on a current assignment or enrolment.",
  ],
  originIndependent: [
    "Unabhängigen Zugang bestätigen",
    "Confirm independent access",
  ],
  originAssignment: [
    "Nur Auftrag oder Einschreibung",
    "Assignment or enrolment only",
  ],
  groupTitle: ["Neue Gruppe", "New group"],
  groupHint: [
    "Wähle einen Namen und die Personen für eure Unterhaltung.",
    "Choose a name and the people for your conversation.",
  ],
  groupName: ["Gruppenname", "Group name"],
  groupKind: ["Art der Gruppe", "Group type"],
  groupJob: ["Kursauftrag", "Course assignment"],
  selectJob: ["Kursauftrag auswählen", "Choose a course assignment"],
  selectMembers: ["Personen auswählen", "Select people"],
  groupError: [
    "Die Gruppe konnte nicht erstellt werden. Prüfe deine Auswahl und Berechtigungen.",
    "The group could not be created. Check your selection and permissions.",
  ],
  groupCreate: ["Gruppe erstellen", "Create group"],
  edited: ["bearbeitet", "edited"],
  deleted: ["Diese Nachricht wurde gelöscht.", "This message was deleted."],
  edit: ["Nachricht bearbeiten", "Edit message"],
  delete: ["Nachricht löschen", "Delete message"],
  editHint: [
    "Die Änderung wird im Verlauf als Bearbeitung gekennzeichnet.",
    "The change will be marked as an edit in the conversation.",
  ],
  deleteConfirm: ["Nachricht löschen?", "Delete message?"],
  deleteHint: [
    "Der Inhalt wird durch einen Löschhinweis ersetzt. Die Bearbeitung bleibt nachvollziehbar.",
    "The content will be replaced by a deletion notice. The action remains recorded.",
  ],
  replyAction: ["Auf Nachricht antworten", "Reply to message"],
  replyingTo: ["Antwort an {{name}}", "Replying to {{name}}"],
  cancelReply: ["Antwort abbrechen", "Cancel reply"],
  replyUnavailable: [
    "Die ursprüngliche Nachricht ist nicht verfügbar.",
    "The original message is unavailable.",
  ],
  messageActions: ["Nachrichtenaktionen", "Message actions"],
  copyMessage: ["Nachrichtentext kopieren", "Copy message text"],
  copySuccess: ["Nachrichtentext kopiert.", "Message text copied."],
  copyError: [
    "Der Nachrichtentext konnte nicht kopiert werden. Bitte wähle den Text manuell aus.",
    "The message text could not be copied. Please select the text manually.",
  ],
  reactionAdd: ["{{emoji}} hinzufügen", "Add {{emoji}}"],
  reactionRemove: ["{{emoji}} entfernen", "Remove {{emoji}}"],
  reactions: ["Reaktionen", "Reactions"],
  yourMessage: ["Du", "You"],
  attachment: ["Datei anhängen", "Attach file"],
  attachmentHint: [
    "PDF, Bilder, Office oder Text · bis 100 MiB",
    "PDF, images, Office or text · up to 100 MiB",
  ],
  attachmentScanning: [
    "Datei wird hochgeladen und auf Format geprüft … {{progress}} %",
    "Uploading and checking file format … {{progress}}%",
  ],
  attachmentFailed: [
    "Die Datei konnte nicht freigegeben werden. Versuche eine zulässige Datei erneut hochzuladen.",
    "The file could not be approved. Try uploading an allowed file again.",
  ],
  removeAttachment: [
    "Anhang aus dem Entwurf entfernen",
    "Remove attachment from draft",
  ],
  onlineOnly: [
    "Zum Senden und Hochladen brauchst du eine Verbindung.",
    "You need a connection to send messages and upload files.",
  ],
  reconnecting: ["Verbindung wird wiederhergestellt …", "Reconnecting …"],
  staffOnly: ["Nur Mitarbeitende und Dozierende", "Staff and lecturers only"],
};
for (const [language, index] of [
  ["de", 0],
  ["en", 1],
] as const) {
  i18n.addResourceBundle(
    language,
    "chat",
    Object.fromEntries(
      Object.entries(pairs).map(([key, value]) => [key, value[index]]),
    ),
    true,
    true,
  );
}
