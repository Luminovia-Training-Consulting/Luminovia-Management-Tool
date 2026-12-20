/**
 * DE/EN UI resources for the taxonomy namespace. Module import registers these strings with
 * i18next; authored business content is not translated.
 */
import i18n from "../../lib/i18n";
// Static UI resources use the namespace's shared interpolation and pluralization contract.
// Authored content is separate from these i18next interface strings.
const de = {
  title: "Themen, Tools & Programmiersprachen",
  help: "Ein gemeinsamer Katalog für Profile, Kursvorlagen und Aufträge. Aliasse helfen bei der Suche; angegebene Kenntnisse bleiben an dieselbe Kennung gebunden.",
  loading: "Katalog wird aktualisiert …",
  search: "Katalog durchsuchen",
  kind: "Art",
  all: "Alle Arten",
  topic: "Thema",
  tool: "Tool",
  language: "Programmiersprache",
  archived: "Archiviert",
  includeArchived: "Archivierte Einträge einschließen",
  new: "Eintrag erstellen",
  edit: "Bearbeiten",
  createTitle: "Katalogeintrag erstellen",
  editTitle: "Katalogeintrag bearbeiten",
  labelDe: "Bezeichnung (Deutsch)",
  labelEn: "Bezeichnung (Englisch)",
  descriptionDe: "Beschreibung (Deutsch)",
  descriptionEn: "Beschreibung (Englisch)",
  aliases: "Aliasse (mit Komma trennen)",
  aliasesHelp:
    "Bis zu 20 alternative Suchbegriffe mit jeweils höchstens 120 Zeichen.",
  parent: "Übergeordneter Eintrag",
  noParent: "Kein übergeordneter Eintrag",
  currentParentUnavailable: "Aktueller übergeordneter Eintrag",
  archive: "Archivieren",
  restore: "Wiederherstellen",
  archiveHelp:
    "Bestehende Zuordnungen bleiben erhalten. Aktive Untereinträge müssen zuerst archiviert werden; neue Zuordnungen sind danach gesperrt.",
  confirmArchive: "Eintrag archivieren?",
  confirmRestore: "Eintrag wiederherstellen?",
  cancel: "Abbrechen",
  save: "Speichern",
  saving: "Wird gespeichert …",
  saved: "Änderung gespeichert.",
  invalid: "Bitte Angaben und Feldlängen prüfen.",
  error:
    "Änderung nicht gespeichert. Prüfe Angaben, Elternbezug, Berechtigung und die aktuelle Version.",
  conflict:
    "Dieser Eintrag wurde zwischenzeitlich geändert. Lade den aktuellen Stand und prüfe deine Änderungen.",
  related: "Zugängliche Kursvorlagen",
  noRelated: "Keine für dich zugängliche Kursvorlage zugeordnet.",
  empty: "Keine passenden Katalogeinträge.",
  readOnly:
    "Der Katalog ist für dich lesbar. Änderungen erfordern die aktuelle Katalogberechtigung.",
  exportActive: "Aktive Treffer als JSON exportieren",
  exportHint:
    "Nur aktive Treffer dieser Liste. Der Tabellenimport legt neue Einträge ohne übergeordnete Themen und Kursverknüpfungen an.",
  exportSession: "Prüfe das aktive Konto und melde dich erneut an.",
  exportError:
    "Prüfe die Feldlängen und einzelne Aliasnamen auf Kommas. Grenze bei mehr als 1 MiB die Suche ein.",
  limit:
    "Bis zu 500 Einträge. Verfeinere die Suche bei umfangreichen Katalogen.",
  reload: "Aktuellen Stand laden",
  currentParent: "Untergeordnet zu {{name}}",
  offline: "Zum Speichern ist eine Online-Verbindung erforderlich.",
};
const en: Record<keyof typeof de, string> = {
  title: "Topics, tools & programming languages",
  help: "One shared catalogue for profiles, course templates and jobs. Aliases help with discovery; declared expertise stays attached to the same identity.",
  loading: "Updating catalogue …",
  search: "Search catalogue",
  kind: "Kind",
  all: "All kinds",
  topic: "Topic",
  tool: "Tool",
  language: "Programming language",
  archived: "Archived",
  includeArchived: "Include archived entries",
  new: "Create entry",
  edit: "Edit",
  createTitle: "Create catalogue entry",
  editTitle: "Edit catalogue entry",
  labelDe: "Label (German)",
  labelEn: "Label (English)",
  descriptionDe: "Description (German)",
  descriptionEn: "Description (English)",
  aliases: "Aliases (comma separated)",
  aliasesHelp:
    "Up to 20 alternative search terms, each at most 120 characters.",
  parent: "Parent entry",
  noParent: "No parent entry",
  currentParentUnavailable: "Current parent entry",
  archive: "Archive",
  restore: "Restore",
  archiveHelp:
    "Existing references remain. Archive active children first; new selections are denied afterwards.",
  confirmArchive: "Archive this entry?",
  confirmRestore: "Restore this entry?",
  cancel: "Cancel",
  save: "Save",
  saving: "Saving …",
  saved: "Changes saved.",
  invalid: "Check the values and field lengths.",
  error:
    "Changes were not saved. Check values, parent relationships, permissions and the current version.",
  conflict:
    "This entry changed while you were editing. Reload the current version and review your changes.",
  related: "Accessible course templates",
  noRelated: "No course template accessible to you is linked.",
  empty: "No matching catalogue entries.",
  readOnly:
    "You can read the catalogue. Editing requires the current catalogue permission.",
  exportActive: "Export active results as JSON",
  exportHint:
    "Only active results in this list. Table import creates new entries without parent topics or course links.",
  exportSession: "Check the active account and sign in again.",
  exportError:
    "Check field lengths and commas within individual aliases. Refine the search if the file exceeds 1 MiB.",
  limit: "Up to 500 entries. Refine the search for larger catalogues.",
  reload: "Reload current version",
  currentParent: "Child of {{name}}",
  offline: "Saving requires an online connection.",
};
i18n.addResourceBundle("de", "taxonomy", de);
i18n.addResourceBundle("en", "taxonomy", en);
