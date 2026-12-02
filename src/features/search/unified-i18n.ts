/** Search controls are translated; authored result titles are not. */
import i18n from "../../lib/i18n";

const de = {
  title: "Universelle Suche",
  hint: "Durchsuche freigegebene Inhalte und persönliche Unterlagen. Jeder Abruf prüft deine aktuellen Rechte.",
  query: "Suchbegriff",
  kind: "Bereich",
  all: "Alle Bereiche",
  search: "Suchen",
  more: "Weitere Treffer laden",
  offline: "Verbinde dich mit dem Internet, um die Suche zu verwenden.",
  empty: "Keine sichtbaren Treffer gefunden.",
  chatScanLimitAll:
    "Dein Chatverlauf ist zu groß für die Suche über alle Bereiche. Wähle einen einzelnen Bereich wie Dateien oder Kurse. Nachrichten kannst du direkt im jeweiligen Chat durchsuchen.",
  chatScanLimitChat:
    "Dein Chatverlauf ist zu groß für die Suche über alle Chats. Öffne die gewünschte Unterhaltung und suche dort nach der Nachricht.",
  chooseSearchArea: "Suchbereich auswählen",
  openConversations: "Chats öffnen",
  jobs: "Aufträge",
  files: "Dateien",
  wiki: "Fachartikel",
  forum: "Forum",
  chats: "Chatnachrichten",
  people: "Personen",
  courses: "Kurse",
  clients: "Unternehmen",
  contracts: "Verträge",
  finance: "Rechnungen",
};
const en: Record<keyof typeof de, string> = {
  title: "Universal search",
  hint: "Search authorised content and personal documents. Each request checks your current access.",
  query: "Search term",
  kind: "Area",
  all: "All areas",
  search: "Search",
  more: "Load more results",
  offline: "Connect to the internet to use search.",
  empty: "No visible matches found.",
  chatScanLimitAll:
    "Your chat history is too large to search across all areas. Choose an individual area such as Files or Courses. To find a message, search within its conversation.",
  chatScanLimitChat:
    "Your chat history is too large to search across all conversations. Open the conversation and search for the message there.",
  chooseSearchArea: "Choose a search area",
  openConversations: "Open chats",
  jobs: "Jobs",
  files: "Files",
  wiki: "Articles",
  forum: "Forum",
  chats: "Chat messages",
  people: "People",
  courses: "Courses",
  clients: "Companies",
  contracts: "Contracts",
  finance: "Invoices",
};
i18n.addResourceBundle("de", "unifiedSearch", de);
i18n.addResourceBundle("en", "unifiedSearch", en);
