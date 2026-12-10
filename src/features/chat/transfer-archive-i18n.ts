/** Bilingual archive actions, limits and provenance labels. */
import i18n from "../../lib/i18n";

const labels = {
  archiveDownload: ["Chat-Archiv herunterladen", "Download chat archive"],
  archiveDownloaded: [
    "Chat-Archiv heruntergeladen.",
    "Chat archive downloaded.",
  ],
  archiveFile: ["JSON-Datei für das Chat-Archiv", "Chat archive JSON file"],
  archiveFileHelp: [
    "Verwende ein Archiv oder eine Verlaufsseite aus diesem Chat. Importierte Nachrichten sind nur für dich im Archiv sichtbar und werden nicht erneut gesendet.",
    "Use an archive or history page from this chat. Imported messages are visible only to you in your archive and are never sent again.",
  ],
  archiveSave: ["Privat im Archiv speichern", "Save to my private archive"],
  archiveSaved: ["Privates Archiv gespeichert.", "Private archive saved."],
  archiveDuplicate: [
    "Diese Datei ist bereits in deinem Archiv gespeichert.",
    "This file is already saved in your archive.",
  ],
  archiveList: ["Meine gespeicherten Archive", "My saved archives"],
  archiveEmpty: [
    "Du hast für diesen Chat noch keine Archive gespeichert.",
    "You have no saved archives for this chat yet.",
  ],
  archiveOpen: ["Archiv vom {{date}} öffnen", "Open archive from {{date}}"],
  archiveHeading: ["Archiv vom {{date}}", "Archive from {{date}}"],
  archiveSavedDate: ["Gespeichert am {{date}}", "Saved {{date}}"],
  archiveTimeZone: ["Zeitzone {{zone}}", "Time zone {{zone}}"],
  archiveCount_one: [
    "{{count}} archivierte Nachricht",
    "{{count}} archived message",
  ],
  archiveCount_other: [
    "{{count}} archivierte Nachrichten",
    "{{count}} archived messages",
  ],
  archiveFromPortal: ["Bestätigte Portaldatei", "Verified portal file"],
  archiveFromLegacy: [
    "Ältere Verlaufsdatei · Herkunft der Datei ungeprüft",
    "Older history file · file origin unverified",
  ],
  archiveSourceName: ["Archivierter Name: {{name}}", "Archived name: {{name}}"],
  archiveUnknownName: [
    "Archivierter Name unbekannt",
    "Archived name unavailable",
  ],
  archiveMessageEdited: ["Bearbeitet am {{date}}", "Edited {{date}}"],
  archiveReply: ["Als Antwort archiviert", "Archived as a reply"],
  archiveAttachment: [
    "Anhang im Chat: {{name}}",
    "Attachment in chat: {{name}}",
  ],
  archiveReactions: ["Archivierte Reaktionen", "Archived reactions"],
  archiveOlder: ["Ältere Archivnachrichten", "Older archive messages"],
  archiveNewest: ["Neueste Archivnachrichten", "Newest archive messages"],
  archiveBack: ["Zur Archivübersicht", "Back to archives"],
  archiveRemove: ["Privates Archiv entfernen", "Remove private archive"],
  archiveRemoveHelp: [
    "Nur deine gespeicherte Archivkopie wird entfernt.",
    "This removes only your saved archive copy.",
  ],
  archiveConfirmRemoval: [
    "Gespeichertes Archiv entfernen",
    "Remove saved archive",
  ],
  archiveCancelRemoval: ["Entfernen abbrechen", "Cancel removal"],
  archiveRemoved: ["Privates Archiv entfernt.", "Private archive removed."],
  archiveInvalid: [
    "Die Datei ist leer, ungültig oder stammt aus einem anderen Chat.",
    "The file is empty, invalid or belongs to another chat.",
  ],
  archiveLimit: [
    "Das Archiv überschreitet 2.000 Nachrichten oder 8 MiB. Lade längere Verläufe in einzelnen Seiten herunter.",
    "The archive exceeds 2,000 messages or 8 MiB. Download longer histories as individual pages.",
  ],
  archiveQuota: [
    "Dein privater Archivspeicher ist voll. Entferne eine Kopie und versuche es erneut.",
    "Your private archive storage is full. Remove one copy and try again.",
  ],
  archiveOutdated: [
    "Die Datei konnte mit deinem aktuellen Chatverlauf nicht abgeglichen werden. Lade ein aktuelles Archiv oder eine Verlaufsseite herunter.",
    "The file could not be verified against your current chat history. Download a current archive or history page.",
  ],
} as const;

for (const [index, language] of ["de", "en"].entries())
  i18n.addResourceBundle(
    language,
    "chat",
    Object.fromEntries(
      Object.entries(labels).map(([key, value]) => [key, value[index]]),
    ),
    true,
  );
