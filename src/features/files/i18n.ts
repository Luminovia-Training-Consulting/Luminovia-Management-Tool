/**
 * DE/EN UI resources for the files namespace. Module import registers these strings with
 * i18next; authored business content is not translated.
 */
import i18n from "../../lib/i18n";

const pairs: Record<string, [string, string]> = {
  title: ["Dateizentrale", "File centre"],
  description: [
    "Materialien und persönliche Dokumente sicher an einem Ort.",
    "Keep materials and personal documents together securely.",
  ],
  jobTitle: ["Auftragsdateien", "Job attachments"],
  jobAdd: ["Auftragsdatei hinzufügen", "Add job attachment"],
  jobRemove: ["Anhang entfernen", "Remove attachment"],
  jobRemoveNamed: ["Anhang entfernen: {{name}}", "Remove attachment: {{name}}"],
  jobRemoveTitle: [
    "Anhang vom Auftrag entfernen?",
    "Remove attachment from this job?",
  ],
  jobRemoveDescription: [
    "{{name}} wird vom Auftrag entfernt. Die geprüften Versionen bleiben im Archiv erhalten.",
    "{{name}} will be removed from the job. Existing format-validated versions are retained in the archive.",
  ],
  upload: ["Datei hochladen", "Upload file"],
  contractsReference: ["Verträge öffnen", "Open contracts"],
  courseMaterials: ["Kursmaterialien öffnen", "Open course materials"],
  choose: ["Datei auswählen", "Choose file"],
  chooseAnother: ["Andere Datei auswählen", "Choose another file"],
  removeSelection: ["Auswahl entfernen", "Remove selection"],
  types: [
    "PDF, Bilder, TXT und Office-Dateien · bis 100 MiB. Format und Inhalt werden geprüft. Bei aktiviertem Malware-Schutz erfolgt eine zusätzliche Prüfung vor der Freigabe.",
    "PDF, images, TXT and Office files · up to 100 MiB. Format and content are checked. Malware scanning also applies if enabled for this installation.",
  ],
  sourceTypes: [
    "Nur die Original-PDF mit der Prüfsumme dieser Quelle. Das Format wird geprüft. Bei aktiviertem Malware-Schutz erfolgt eine zusätzliche Prüfung vor der Freigabe.",
    "Use the original PDF matching this source checksum. Its format is checked. Malware scanning also applies if enabled for this installation.",
  ],
  source_mismatch: [
    "Diese PDF gehört zu einer anderen Dateiversion. Wähle die Originaldatei dieser Quelle.",
    "This PDF is a different revision. Choose the original file for this source.",
  ],
  scope: ["Freigabe", "Sharing"],
  personal: ["Nur persönlich", "Personal only"],
  room: ["Chat-Mitglieder", "Chat members"],
  job_before: ["Vor der Übernahme sichtbar", "Visible before claiming"],
  job_after: ["Nach der Übernahme sichtbar", "Visible after claiming"],
  kind: ["Kategorie", "Category"],
  material: ["Material", "Material"],
  cv: ["Lebenslauf", "CV"],
  certificate: ["Qualifikationsnachweis", "Qualification evidence"],
  contract: ["Vertrag", "Contract"],
  invoice: ["Rechnung", "Invoice"],
  avatar: ["Profilbild", "Profile picture"],
  chat: ["Chat-Anhang", "Chat attachment"],
  file: ["Datei", "File"],
  download: ["Herunterladen", "Download"],
  preview: ["Vorschau", "Preview"],
  details: ["Dateidetails", "File details"],
  detailsType: ["Dateityp", "File type"],
  detailsSize: ["Dateigröße", "File size"],
  detailsBytes: ["Byte", "bytes"],
  detailsVersion: ["Aktuelle Version", "Current version"],
  detailsScan: ["Formatprüfung", "Format check"],
  detailsLoading: ["Wird geladen …", "Loading…"],
  detailsUnavailable: ["Nicht verfügbar", "Unavailable"],
  rename: ["Umbenennen", "Rename"],
  archive: ["Archivieren", "Archive"],
  archiveTitle: ["Datei archivieren?", "Archive file?"],
  archiveDescription: [
    "{{name}} ist danach nicht mehr verfügbar. Bestehende Versionen bleiben für die Aufbewahrung erhalten.",
    "{{name}} will no longer be available. Existing versions are retained for record keeping.",
  ],
  name: ["Dateiname", "File name"],
  moreActions: ["Weitere Aktionen", "More actions"],
  moreActionsForFile: [
    "Weitere Aktionen für {{name}}",
    "More actions for {{name}}",
  ],
  versions: ["Versionen", "Versions"],
  version: ["Version {{number}}", "Version {{number}}"],
  clean: ["Format geprüft", "Format checked"],
  quarantined: ["In Quarantäne", "Quarantined"],
  scanning: ["Wird geprüft", "Checking"],
  scan_error: ["Prüfung ausstehend", "Check pending"],
  rejected: ["Gesperrt", "Rejected"],
  allFiles: ["Alle Dateien", "All files"],
  documentUnavailable: [
    "Diese Datei ist nicht verfügbar.",
    "This file is unavailable.",
  ],
  empty: ["Noch keine Dateien vorhanden.", "No files yet."],
  noMatches: [
    "Keine Dateien für diese Suche oder Filter gefunden.",
    "No files match this search or these filters.",
  ],
  clearFilters: ["Suche und Filter zurücksetzen", "Clear search and filters"],
  search: ["Dateien suchen", "Search files"],
  filterOptions: ["Ordner und Tags filtern", "Filter by folder and tags"],
  activeFilters_one: ["1 Filter aktiv", "1 active filter"],
  activeFilters_other: ["{{count}} Filter aktiv", "{{count}} active filters"],
  tagFilter: ["Eigenes Tag filtern", "Filter by your tag"],
  folderFilter: ["Eigenen Ordner filtern", "Filter by your folder"],
  exactFilter: [
    "Vollständiger Tag oder Ordnername, unabhängig von Groß- und Kleinschreibung.",
    "Enter the full tag or folder name. Matching ignores case.",
  ],
  unfiledOnly: ["Nur ohne eigenen Ordner", "Only without your folder"],
  refreshFiles: ["Dateiliste aktualisieren", "Refresh file list"],
  loadMoreFiles: ["Weitere Dateien laden", "Load more files"],
  loadingFiles: ["Weitere Dateien werden geladen …", "Loading more files…"],
  loadedFiles_one: ["1 Datei geladen", "1 file loaded"],
  loadedFiles_other: ["{{count}} Dateien geladen", "{{count}} files loaded"],
  discoveryOffline: [
    "Neue Suchergebnisse und Änderungen benötigen eine Onlineverbindung.",
    "An online connection is required for new search results and changes.",
  ],
  organise: ["Persönlich organisieren", "Organise for me"],
  organisationPrivate: [
    "Diese Tags und dieser virtuelle Ordner sind nur für dein Konto sichtbar. Dateibesitz, Freigabe und Dateiinhalte werden dadurch nicht verändert.",
    "These tags and this virtual folder are visible to your account only. File ownership, sharing and contents remain unchanged.",
  ],
  ownTags: ["Eigene Tags", "Your tags"],
  ownFolder: ["Eigener virtueller Ordner", "Your virtual folder"],
  tagsHint: [
    "Ein Tag pro Zeile, höchstens 20 mit je 60 Zeichen.",
    "One tag per line, up to 20 tags of 60 characters each.",
  ],
  folderHint: [
    "Eine private Bezeichnung bis 80 Zeichen; leer lässt die Datei ungeordnet. Dies ist kein Speicherpfad.",
    "A private label of up to 80 characters; leave blank for unfiled. This is not a storage path.",
  ],
  saveOrganisation: ["Eigene Ordnung speichern", "Save my organisation"],
  organisationError: [
    "Das Speichern konnte nicht bestätigt werden. Prüfe Werte und aktuellen Dateizugriff.",
    "Saving could not be confirmed. Check values and current file access.",
  ],
  organisationStale: [
    "Deine Ordnung wurde inzwischen geändert. Der Entwurf bleibt erhalten; lade die aktuelle Fassung vor einer neuen Bearbeitung.",
    "Your organisation changed in the meantime. Your draft is retained; reload the current version before editing again.",
  ],
  organisationReload: [
    "Aktuelle Ordnung laden und Entwurf schließen",
    "Reload current organisation and close draft",
  ],
  uploading: [
    "Übertragung {{percent}} % · anschließend Formatprüfung",
    "Uploading {{percent}}% · format check follows",
  ],
  saved: ["Datei gespeichert; Format geprüft.", "File stored; format checked."],
  file_size: [
    "Die Datei muss zwischen 1 Byte und 100 MiB groß sein.",
    "Files must be between 1 byte and 100 MiB.",
  ],
  unsupported_type: [
    "Dateityp oder Inhalt wird nicht unterstützt.",
    "The file type or content is not supported.",
  ],
  scan_rejected: [
    "Die Datei hat die Format- oder Inhaltsprüfung nicht bestanden und kann nicht heruntergeladen werden.",
    "The file failed format or content validation and cannot be downloaded.",
  ],
  scanner_unavailable: [
    "Die Dateiprüfung konnte nicht abgeschlossen werden. Die Datei bleibt gesperrt. Bitte später erneut versuchen.",
    "File validation could not be completed. The file remains unavailable. Please retry later.",
  ],
  error: [
    "Die Dateianfrage ist fehlgeschlagen oder der Zugriff wurde entzogen.",
    "The file request failed or access was revoked.",
  ],
  file_not_found: [
    "Diese Dateiversion wurde im Speicher nicht gefunden. Bitte wende dich an die Verwaltung.",
    "This file version was not found in storage. Contact your administrator.",
  ],
  file_not_clean: [
    "Diese Dateiversion steht noch nicht zum Download bereit.",
    "This file version is not ready for download.",
  ],
  download_unavailable: [
    "Der Dateidienst ist vorübergehend nicht verfügbar. Bitte versuche es erneut.",
    "The file service is temporarily unavailable. Try again.",
  ],
  download_access_denied: [
    "Du hast keinen Zugriff mehr auf diese Datei.",
    "You no longer have access to this file.",
  ],
  download_sign_in: [
    "Bitte melde dich erneut an und versuche den Download noch einmal.",
    "Sign in again, then retry the download.",
  ],
  replace: ["Neue Version hochladen", "Upload a new version"],
  uploaded: ["Hochgeladen", "Uploaded"],
  noPreview: [
    "Für diesen Dateityp steht der sichere Download zur Verfügung.",
    "Use the secure download for this file type.",
  ],
  view: ["Datei öffnen", "Open file"],
};
for (const lng of ["de", "en"] as const)
  i18n.addResourceBundle(
    lng,
    "files",
    Object.fromEntries(
      Object.entries(pairs).map(([k, v]) => [k, v[lng === "de" ? 0 : 1]]),
    ),
    true,
    true,
  );
