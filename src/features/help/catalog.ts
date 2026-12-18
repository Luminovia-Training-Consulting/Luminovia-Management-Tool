/**
 * Public bilingual instructions for help and fictional practice. Catalog
 * IDs and routes identify the authored sections.
 */
import type { GuideModule } from "./guide";
import lmsHelpGuides from "./lms-catalog";

// Public, authored instructions only. No account records, secrets or access grants.
const guideModules: GuideModule[] = [
  {
    id: "home",
    path: "/",
    title: { de: "Dashboard", en: "Dashboard" },
    summary: {
      de: "Dein Einstieg mit kommenden Terminen, offenen Aufgaben und persönlichen Hinweisen.",
      en: "Your starting point for upcoming sessions, outstanding tasks and personal updates.",
    },
    steps: {
      de: [
        "Prüfe die nächsten Termine und die angezeigte Zeitzone.",
        "Öffne einen Auftrag, einen Vertrag oder eine Nachricht direkt aus der Übersicht.",
        "Nutze die Navigation für weitere Bereiche; die Inhalte richten sich nach deinem Zugang.",
      ],
      en: [
        "Check upcoming sessions and the displayed time zone.",
        "Open a job, contract or message directly from the overview.",
        "Use navigation for other areas; available content depends on your access.",
      ],
    },
    problem: {
      de: "Eine Übersicht ist leer oder veraltet.",
      en: "A dashboard section is empty or out of date.",
    },
    resolution: {
      de: [
        "Prüfe die Internetverbindung und lade den betroffenen Bereich neu.",
        "Eine leere Übersicht kann bedeuten, dass noch keine für dich freigegebenen Einträge vorhanden sind.",
      ],
      en: [
        "Check your internet connection and reload the affected section.",
        "An empty overview may mean no entries have been shared with you yet.",
      ],
    },
    keywords: ["start", "übersicht", "overview", "empty", "leer"],
  },
  {
    id: "profile",
    path: "/profile",
    title: { de: "Mein Profil", en: "My profile" },
    summary: {
      de: "Pflege deine Kontaktdaten, Sprachen, Zeitzone und fachliche Expertise.",
      en: "Maintain your contact details, languages, time zone and expertise.",
    },
    steps: {
      de: [
        "Prüfe Anzeigenamen und Zeitzone, bevor du Termine planst.",
        "Wähle im Profil die Themenbereiche, die du unterrichten kannst.",
        "Deine Auswahl gilt sofort für passende Aufträge. Nachweise kannst du bei Bedarf separat hinterlegen.",
      ],
      en: [
        "Check your display name and time zone before planning sessions.",
        "Choose the subject areas you can teach in your profile.",
        "Your choices apply immediately to matching jobs. You can add evidence separately if needed.",
      ],
    },
    problem: {
      de: "Ein Auftrag erscheint nicht in deiner Übersicht.",
      en: "A job is missing from your board.",
    },
    resolution: {
      de: [
        "Prüfe, ob IT und Informatik, Business und Wirtschaft oder Sonstige Themen zum Auftrag passt.",
        "Wähle den passenden Themenbereich im Profil.",
      ],
      en: [
        "Check whether the job belongs to IT and Computing, Business and Economics or Other Subjects.",
        "Select the matching subject area in your profile.",
      ],
    },
    keywords: [
      "profil",
      "profile",
      "expertise",
      "qualifikation",
      "timezone",
      "zeitzone",
    ],
  },
  {
    id: "security",
    path: "/auth/password",
    area: "access",
    title: { de: "Anmeldung & Sicherheit", en: "Sign-in & security" },
    summary: {
      de: "Melde dich mit deinem Konto an und verwalte dein Passwort.",
      en: "Sign in with your account and manage your password.",
    },
    steps: {
      de: [
        "Öffne die Einladung und richte dein Passwort ein. Melde dich anschließend mit deiner E-Mail-Adresse und deinem Passwort an.",
        "Falls dein Konto eine zusätzliche Sicherheitsprüfung verlangt, bestätige sie mit der eingerichteten Methode.",
        "Öffne bei einem vergessenen Passwort die Wiederherstellung auf der Anmeldeseite. Gib deine E-Mail-Adresse ein und öffne den neuesten Link im Postfach des Kontos.",
      ],
      en: [
        "Open the invitation and set your password. Then sign in with your email address and your password.",
        "If your account requires an additional security check, confirm it using the method already set up.",
        "If you forget your password, open recovery on the sign-in page. Enter your email address, then open the latest link in the account's mailbox.",
      ],
    },
    problem: {
      de: "Anmeldung oder Passwort-Wiederherstellung schlägt fehl.",
      en: "Sign-in or password recovery fails.",
    },
    resolution: {
      de: [
        "Prüfe Verbindung, Konto und die Adresse des Portals. Sieh auch im Spamordner des hinterlegten Postfachs nach.",
        "Bitte die zuständige Verwaltung um Hilfe, wenn eine Einladung fehlt oder die Zustellung nicht funktioniert. Teile dabei keine Passwörter oder Codes.",
      ],
      en: [
        "Check your connection, account and portal address. Check the spam folder in the mailbox attached to your account.",
        "Ask the responsible administrator for help if the invitation or delivery is missing. Keep passwords and codes private.",
      ],
    },
    keywords: [
      "login",
      "passwort",
      "password",
      "einladung",
      "invitation",
      "recovery",
    ],
  },
  {
    id: "jobs",
    path: "/jobs",
    title: { de: "Aufträge übernehmen", en: "Claim jobs" },
    summary: {
      de: "Finde passende Lehraufträge und prüfe den vollständigen Terminblock vor der Übernahme.",
      en: "Find suitable teaching jobs and review the complete session block before claiming.",
    },
    steps: {
      de: [
        "Öffne neben den Ergebnissen Filter & Ansichten. Dort kannst du offene Aufträge filtern, persönliche Ansichten speichern und gespeicherte Ansichten wechseln. Öffne anschließend den passenden Auftrag.",
        "Prüfe alle Termine, Zeitzone, Vergütung, Anforderungen und Vertragsbedingungen.",
        "Bestätige die Bedingungen und übernimm online. Erst die erfolgreiche Datenbankbestätigung bedeutet eine Zuteilung des gesamten Blocks.",
        "Zum Rücktritt öffnest du den übernommenen Auftrag. Bei weniger als sieben Tagen bis zum ersten Termin stellst du einen begründeten Rücktrittsantrag; die Zuweisung bleibt bis zur Genehmigung durch Administration oder Management verbindlich. Die Entscheidung steht im Posteingang.",
      ],
      en: [
        "Open Filters & views beside the results to filter open jobs, save a personal view or switch to a saved one. Then open the relevant job.",
        "Review every session, time zone, fee, requirement and contractual term.",
        "Accept the terms and claim online. Only successful database confirmation allocates the complete block.",
        "To withdraw, open the assigned job. With less than seven days before its first session, submit a reasoned withdrawal request; the assignment remains binding until Administration or Management approves. Read the decision in your inbox.",
      ],
    },
    problem: {
      de: "Die Übernahme wurde abgelehnt oder ihr Ergebnis ist unklar.",
      en: "A claim was rejected or its result is unclear.",
    },
    resolution: {
      de: [
        "Lade Auftrag und Kalender neu. Prüfe, ob bereits eine bestätigte Zuteilung vorliegt, bevor du erneut übernimmst.",
        "Belegt: wähle einen anderen Auftrag. Konflikt: prüfe alle Termine. Fehlende Voraussetzung: prüfe Themenbereich und Vertrag. Offline ist keine Übernahme möglich.",
      ],
      en: [
        "Reload the job and calendar. Check for an existing confirmed assignment before claiming again.",
        "Filled: choose another job. Conflict: review every session. Missing prerequisite: check the subject area and agreement. Claims require an online connection.",
      ],
    },
    keywords: [
      "auftrag",
      "job",
      "claim",
      "rücktritt",
      "withdrawal",
      "übernehmen",
      "conflict",
      "konflikt",
      "filled",
      "belegt",
      "offline",
    ],
  },
  {
    id: "calendar",
    path: "/calendar",
    title: { de: "Kalender", en: "Calendar" },
    summary: {
      de: "Sieh bestätigte Einsätze und eigene private Termine in deiner Zeitzone.",
      en: "View confirmed assignments and your own private events in your time zone.",
    },
    steps: {
      de: [
        "Wähle die passende Kalenderansicht und den gewünschten Zeitraum.",
        "Prüfe die angezeigte Zeitzone; ein Zeitpunkt kann in Berlin und Brisbane auf unterschiedliche Uhrzeiten fallen.",
        "Erstelle oder bearbeite eigene private Termine. Bestätigte Aufträge erscheinen aus der Zuteilung.",
      ],
      en: [
        "Choose a calendar view and the desired date range.",
        "Check the displayed time zone; the same instant can have different local times in Berlin and Brisbane.",
        "Create or edit your own private events. Confirmed jobs appear from their assignments.",
      ],
    },
    problem: {
      de: "Ein Termin scheint verschoben oder fehlt.",
      en: "An event seems shifted or is missing.",
    },
    resolution: {
      de: [
        "Vergleiche Profilzeitzone, Kalenderanzeige und Terminzeit; beachte die Sommerzeit in Europe/Berlin.",
        "Prüfe die Ansicht und den Zeitraum. Private Termine anderer Personen sind nicht freigegeben.",
      ],
      en: [
        "Compare your profile time zone, calendar display and session time; account for daylight saving in Europe/Berlin.",
        "Check the view and date range. Other people's private events are not shared.",
      ],
    },
    keywords: [
      "kalender",
      "calendar",
      "termin",
      "event",
      "dst",
      "sommerzeit",
      "timezone",
    ],
  },
  {
    id: "availability",
    path: "/availability",
    title: { de: "Verfügbarkeit", en: "Availability" },
    summary: {
      de: "Pflege eigene Zeitfenster und entscheide bewusst, was für die Einsatzplanung geteilt wird.",
      en: "Maintain your availability windows and deliberately choose what scheduling staff may see.",
    },
    steps: {
      de: [
        "Erfasse ein verfügbares oder gesperrtes Zeitfenster mit der richtigen Zeitzone.",
        "Prüfe die Freigabe für die Planung; private Notizen bleiben privat.",
        "Speichere online und prüfe das Ergebnis auf Überschneidungen.",
      ],
      en: [
        "Add an available or blocked window with the correct time zone.",
        "Review scheduling visibility; private notes remain private.",
        "Save online and check the result for overlaps.",
      ],
    },
    problem: {
      de: "Eine Sperrzeit überschneidet sich mit einem bestätigten Auftrag.",
      en: "A blocked window overlaps a confirmed assignment.",
    },
    resolution: {
      de: [
        "Prüfe den gesamten bestätigten Terminblock und korrigiere das Zeitfenster.",
        "Eine Sperrzeit storniert keinen Auftrag. Kläre notwendige Änderungen mit der zuständigen Planung.",
      ],
      en: [
        "Review the complete confirmed session block and correct the window.",
        "A blocked window does not cancel an assignment. Discuss required changes with the scheduling team.",
      ],
    },
    keywords: [
      "verfügbarkeit",
      "availability",
      "blockout",
      "sperrzeit",
      "planung",
    ],
  },
  {
    id: "chats",
    area: "communication",
    path: "/chats",
    title: { de: "Chats", en: "Chats" },
    summary: {
      de: "Tausche dich in freigegebenen Direkt-, Gruppen- und Kurschats aus.",
      en: "Communicate in authorised direct, group and course chats.",
    },
    steps: {
      de: [
        "Öffne einen vorhandenen Chat oder beginne eine Direktnachricht über ein freigegebenes Profil.",
        "Prüfe die Mitglieder und den Kontext, bevor du Inhalte teilst. Du kannst eine Datei ablegen oder über die Dateiauswahl anhängen.",
        "Sende online und warte auf die Bestätigung. Dozierenden- und Teilnehmendenkommunikation haben getrennte Zugänge.",
      ],
      en: [
        "Open an existing chat or start a direct message from an authorised profile.",
        "Check membership and context before sharing content. Drop one file into the composer or attach it through the file picker.",
        "Send online and wait for confirmation. Lecturer and participant communication have separate access.",
      ],
    },
    problem: {
      de: "Eine Nachricht fehlt oder ein Chat ist nicht mehr zugänglich.",
      en: "A message is missing or a chat is no longer accessible.",
    },
    resolution: {
      de: [
        "Prüfe Verbindung und Sendestatus und lade den Chat neu, bevor du denselben Inhalt erneut sendest.",
        "Ein entfernter Chat-Zugang ist kein Ladefehler. Frage die Gruppenverantwortlichen nach der Mitgliedschaft; Administratoren haben keinen allgemeinen Direktnachrichten-Zugriff.",
      ],
      en: [
        "Check the connection and send status; reload before resending the same content.",
        "Revoked chat access is not a loading error. Ask the group owner about membership; administrators have no blanket access to direct messages.",
      ],
    },
    keywords: [
      "chat",
      "nachricht",
      "message",
      "mitglied",
      "member",
      "attachment",
      "anhang",
    ],
  },
  {
    id: "files",
    path: "/files",
    title: { de: "Dateizentrale", en: "File centre" },
    summary: {
      de: "Lade freigegebene Dokumente hoch, prüfe Versionen und öffne zulässige Dateien.",
      en: "Upload authorised documents, review versions and open permitted files.",
    },
    steps: {
      de: [
        "Öffne für deine Dateien Mein Konto → Meine Dateien. Berechtigte Mitarbeitende finden die Dateizentrale unter Verwaltung → Dateien.",
        "Wähle den richtigen Dokumentkontext und prüfe die Freigabe.",
        "Lade eine Datei im erlaubten Format und Größenlimit hoch. Format und Inhalt werden geprüft. Bei aktiviertem Malware-Schutz erfolgt eine zusätzliche Prüfung vor der Freigabe.",
        "Öffne die freigegebene Version oder ersetze sie über die Versionsfunktion.",
      ],
      en: [
        "Open My account → My files for your files. Authorised staff can find the file centre under Administration → Files.",
        "Choose the correct document context and review its visibility.",
        "Upload a permitted format within the size limit. Format and content are checked. Malware scanning also applies if enabled for this installation.",
        "Open the released version or replace it through the version workflow.",
      ],
    },
    problem: {
      de: "Eine Datei ist gesperrt, wird geprüft oder ein Downloadlink ist abgelaufen.",
      en: "A file is blocked, awaiting validation or its download link has expired.",
    },
    resolution: {
      de: [
        "Prüfe Format, Größe und Validierungsstatus. Eine Datei in Quarantäne darf nicht geöffnet werden.",
        "Öffne den Download erneut aus dem Portal, um die aktuelle Berechtigung zu prüfen. Teile keine privaten Downloadlinks als dauerhafte Freigabe.",
      ],
      en: [
        "Check the format, size and validation status. Malware scanning also applies if enabled for this installation. Quarantined files cannot be opened.",
        "Open the download again from the portal to check current access. Do not use private download links as permanent sharing links.",
      ],
    },
    keywords: [
      "datei",
      "file",
      "upload",
      "download",
      "scan",
      "quarantäne",
      "quarantine",
      "pdf",
      "version",
    ],
  },
  {
    id: "search",
    path: "/search",
    title: { de: "Portalsuche", en: "Portal search" },
    summary: {
      de: "Durchsuche die für dich freigegebenen Portalinhalte an einer Stelle.",
      en: "Search portal content you are authorised to access in one place.",
    },
    steps: {
      de: [
        "Gib mindestens zwei Zeichen in die Portalsuche ein.",
        "Prüfe Treffer aus Aufträgen, Dateien, Nachrichten und Wissen.",
        "Öffne einen Treffer; die Berechtigung wird im Zielbereich erneut geprüft.",
      ],
      en: [
        "Enter at least two characters in portal search.",
        "Review results from jobs, files, messages and knowledge.",
        "Open a result; access is checked again in its destination.",
      ],
    },
    problem: {
      de: "Eine Suche liefert keinen Treffer.",
      en: "Search returns no results.",
    },
    resolution: {
      de: [
        "Verwende einen kürzeren eindeutigen Begriff mit mindestens zwei Zeichen und prüfe den zuständigen Bereich direkt.",
        "Die Suche erweitert keine Berechtigungen. Private oder nicht freigegebene Inhalte bleiben verborgen.",
      ],
      en: [
        "Try a shorter distinctive term of at least two characters and check the relevant section directly.",
        "Search does not expand access. Private or unshared content remains hidden.",
      ],
    },
    keywords: ["suche", "search", "finden", "find", "results", "treffer"],
  },
  {
    id: "courses",
    area: "courses",
    path: "/courses",
    title: { de: "Kurse & Vorlagen", en: "Courses & templates" },
    summary: {
      de: "Unterscheide wiederverwendbare Kursvorlagen von konkreten Durchführungen mit Terminen.",
      en: "Distinguish reusable course templates from actual course runs with sessions.",
    },
    steps: {
      de: [
        "Suche eine freigegebene Vorlage oder Durchführung.",
        "Prüfe Beschreibung, Themen und bei Durchführungen die konkreten Termine.",
        "Mit Verwaltungsrecht kannst du Vorlagen mit einem optionalen Budget speichern und geplante Kurse und Aufträge im selben Bereich bearbeiten.",
      ],
      en: [
        "Find an authorised template or course run.",
        "Review the description, topics and, for runs, the actual sessions.",
        "With management access, save templates with an optional budget and edit planned courses and assignments in the same area.",
      ],
    },
    problem: {
      de: "Eine Vorlage hat noch keinen buchbaren Termin.",
      en: "A template has no scheduled session yet.",
    },
    resolution: {
      de: [
        "Eine Vorlage beschreibt Inhalte; erst eine Durchführung besitzt konkrete Termine.",
        "Prüfe die Durchführungen und den zugehörigen veröffentlichten Auftrag oder frage die Kursplanung.",
      ],
      en: [
        "A template describes content; an actual course run has scheduled sessions.",
        "Check the runs and related published job or ask the scheduling team.",
      ],
    },
    keywords: [
      "kurs",
      "course",
      "template",
      "vorlage",
      "durchführung",
      "run",
      "baustein",
      "building block",
    ],
  },
  {
    id: "course-json",
    area: "courses",
    path: "/courses",
    title: {
      de: "Kurse per JSON oder ZIP importieren",
      en: "Import courses from JSON or ZIP",
    },
    summary: {
      de: "Übernimm Kursvorlagen und Terminblöcke und prüfe Ziele, Zuweisungen und vorhandene Treffer.",
      en: "Transfer course templates and teaching blocks, and review destinations, assignments and existing matches.",
    },
    steps: {
      de: [
        "Öffne in der Kursliste Planung und Import. Wähle die JSON-Dateien oder das ZIP aus und prüfe die Zeitzone und Termine in der Vorschau.",
        "Unternehmenskonten wählen ihr eigenes Zielunternehmen und speichern Entwürfe oder reichen Aufträge zur Prüfung ein.",
        "Als Verwaltung kannst du ein aktives Dozentenkonto für eine Dateigruppe oder in den Details einer einzelnen Datei auswählen. Prüfe getrennte Parallelgruppen vor der Bestätigung.",
      ],
      en: [
        "Open Planning and import in the course list. Select the JSON files or ZIP and check the time zone and sessions in the preview.",
        "Company accounts select their own destination company and save drafts or submit assignments for review.",
        "Staff can choose an active lecturer account for a file group or in an individual file's details. Review separate parallel groups before confirming.",
      ],
    },
    problem: {
      de: "Ein Ziel, ein Dozentenkonto oder die Serverbestätigung fehlt.",
      en: "A destination, lecturer account or server confirmation is missing.",
    },
    resolution: {
      de: [
        "Prüfe die Zielunternehmen pro Datei und bei internen Aufträgen die Dozierendenliste des Zielunternehmens. Öffne vorhandene Treffer aus der Vorschau.",
        "Wiederhole unbestätigte Importe in derselben Vorschau. Nenne dem Support den betroffenen Bereich und die sichtbare Fehlermeldung. Bereinige Anhänge vor dem Senden.",
      ],
      en: [
        "Check the destination company per file and the destination roster for internal assignments. Open existing matches from the preview.",
        "Retry unconfirmed imports in the same preview. Give support the affected section and visible error message. Remove private data from attachments before sending.",
      ],
    },
    keywords: [
      "kursimport",
      "json",
      "zip",
      "unternehmen",
      "lecturer",
      "duplicate",
      "dozentenkonto",
    ],
  },
  {
    id: "people",
    path: "/people",
    title: { de: "Dozierendenverzeichnis", en: "Lecturer directory" },
    summary: {
      de: "Finde freigegebene Dozierendenprofile und deren sichtbare fachliche Angaben.",
      en: "Find authorised lecturer profiles and their visible expertise.",
    },
    steps: {
      de: [
        "Suche nach Namen oder fachlichen Angaben.",
        "Öffne ein Profil und prüfe die sichtbar freigegebenen Informationen.",
        "Beginne bei entsprechendem Zugang eine Direktnachricht aus dem Profil.",
      ],
      en: [
        "Search by name or expertise.",
        "Open a profile and review its shared information.",
        "Start a direct message from the profile when your access permits it.",
      ],
    },
    problem: {
      de: "Kontaktdaten oder Nachweise sind nicht sichtbar.",
      en: "Contact details or evidence are not visible.",
    },
    resolution: {
      de: [
        "Profile zeigen nur für deinen Zugang freigegebene Angaben.",
        "Bitte die Person oder die zuständige Verwaltung um die benötigte Freigabe; private Dokumente gehören nicht ins öffentliche Verzeichnis.",
      ],
      en: [
        "Profiles show only information shared with your access level.",
        "Ask the person or responsible administrator for appropriate access; private evidence does not belong in the public directory.",
      ],
    },
    keywords: [
      "personen",
      "people",
      "dozierende",
      "lecturers",
      "contact",
      "kontakt",
    ],
  },
  {
    id: "client",
    path: "/courses",
    title: { de: "Unternehmensportal", en: "Company portal" },
    summary: {
      de: "Prüfe die für dein Unternehmenskonto freigegebenen Kurs- und Auftragsinformationen.",
      en: "Review course and commission information shared with your client account.",
    },
    steps: {
      de: [
        "Öffne deine freigegebenen Kurse und Beauftragungen.",
        "Prüfe Termine, Umfang und die für dich sichtbaren kaufmännischen Angaben.",
        "Erstelle bei entsprechendem Zugang eine Kursbeauftragung und prüfe ihre Bestätigung.",
      ],
      en: [
        "Open your shared courses and commissions.",
        "Review dates, scope and the commercial details visible to you.",
        "Create a course commission when authorised and check its confirmation.",
      ],
    },
    problem: {
      de: "Ein erwarteter Kursauftrag des Unternehmens fehlt.",
      en: "An expected client commission is missing.",
    },
    resolution: {
      de: [
        "Prüfe, ob du mit dem richtigen eingeladenen Unternehmenskonto angemeldet bist.",
        "Bitte die zuständige Verwaltung um Prüfung der Organisationszuordnung. Andere Unternehmen und private Dozierendenunterlagen bleiben geschützt.",
      ],
      en: [
        "Check that you signed in with the correct invited client account.",
        "Ask the responsible administrator to check your organisation assignment. Other companies and lecturers' private documents remain protected.",
      ],
    },
    keywords: ["auftraggeber", "client", "commission", "beauftragung", "kunde"],
  },
  {
    id: "my-reviews",
    area: "courses",
    path: "/my-reviews",
    title: { de: "Kursbewertungen", en: "Course reviews" },
    summary: {
      de: "Bewerte Kurse, für die dein Teilnehmendenkonto eine Bewertung abgeben darf.",
      en: "Review courses your participant account is eligible to rate.",
    },
    steps: {
      de: [
        "Wähle einen zur Bewertung freigegebenen Kurs.",
        "Vergib eine Bewertung und einen sachlichen Kommentar ohne private Daten.",
        "Speichere online; eigene Bewertungen lassen sich im vorgesehenen Ablauf bearbeiten oder zurücknehmen.",
      ],
      en: [
        "Choose a course available for review.",
        "Add a rating and factual feedback without private data.",
        "Save online; use the provided workflow to edit or withdraw your own review.",
      ],
    },
    problem: {
      de: "Ein Kurs kann noch nicht bewertet werden.",
      en: "A course cannot be reviewed yet.",
    },
    resolution: {
      de: [
        "Prüfe, ob der Kurs beendet ist und dein Konto als teilnahmeberechtigt zugeordnet wurde.",
        "Lade nach einer Änderung neu; bei einer Versionsmeldung prüfe die aktuelle Bewertung, bevor du erneut speicherst.",
      ],
      en: [
        "Check whether the course has ended and your account has an eligible enrolment.",
        "Reload after a change; if a version conflict occurs, review the current rating before saving again.",
      ],
    },
    keywords: [
      "bewertung",
      "review",
      "rating",
      "feedback",
      "teilnehmende",
      "participant",
    ],
  },
  {
    id: "contracts",
    area: "finance",
    path: "/profile#profile-own-contract",
    title: { de: "Verträge", en: "Contracts" },
    summary: {
      de: "Prüfe die für dich freigegebenen Vertragsversionen, Laufzeiten und Bestätigungen.",
      en: "Review authorised contract versions, effective dates and acknowledgements.",
    },
    steps: {
      de: [
        "Öffne Mein Vertrag in deinem Profil. Frühere Fassungen und Nachträge stehen im Vertragsverlauf.",
        "Prüfe Dokument, Version und Gültigkeitszeitraum vor einer Bestätigung.",
        "Bestätige nur die tatsächlich gelesene Version und kontrolliere den gespeicherten Beleg.",
      ],
      en: [
        "Open My contract in your profile. Earlier versions and addenda are in the contract history.",
        "Review the document, version and effective dates before acknowledging it.",
        "Acknowledge only the version you have read and check the saved receipt.",
      ],
    },
    problem: {
      de: "Ein Vertrag fehlt oder erfüllt die Auftragsvoraussetzung nicht.",
      en: "A contract is missing or does not meet the job prerequisite.",
    },
    resolution: {
      de: [
        "Prüfe die erforderliche Vertragsversion sowie Beginn und Ablaufdatum.",
        "Bitte die zuständige Vertragsverwaltung um Klärung. Eine Bestätigung ersetzt keine rechtliche Prüfung oder pauschale elektronische Signatur.",
      ],
      en: [
        "Check the required contract version, effective date and expiry.",
        "Ask the responsible contract administrator to resolve it. An acknowledgement does not establish legal review or general electronic-signature validity.",
      ],
    },
    keywords: [
      "vertrag",
      "contract",
      "agreement",
      "acknowledgement",
      "bestätigung",
      "ablauf",
    ],
  },
  {
    id: "analytics",
    area: "finance",
    path: "/analytics",
    title: { de: "Analysen", en: "Analytics" },
    summary: {
      de: "Vergleiche vergangene und geplante Aufträge, Unterrichtszeiten und Beträge in deiner Ansicht.",
      en: "Compare past and upcoming assignments, teaching hours and amounts in your view.",
    },
    steps: {
      de: [
        "Wähle einen Zeitraum oder gib ein eigenes Anfangs- und Enddatum ein.",
        "Wechsle zwischen Aufträgen und Unterrichtsstunden. Öffne die Tabellen für die Monatswerte.",
        "Wähle im Finanzverlauf eine verfügbare Kennzahl und die passende Währung.",
      ],
      en: [
        "Choose a reporting period or enter your own start and end dates.",
        "Switch between assignments and teaching hours. Open the tables for monthly values.",
        "In the financial trend, choose an available metric and its currency.",
      ],
    },
    problem: {
      de: "Welche Zahlen sieht mein Unternehmen?",
      en: "Which figures can my company see?",
    },
    resolution: {
      de: [
        "Die Unternehmensansicht zeigt die eigenen Aufträge, Auftragshonorare und die eigenen erfassten Zahlungen.",
        "Wähle die Währung des Auftrags, um die zugehörigen Beträge zu sehen.",
      ],
      en: [
        "The company view shows its own assignments, contract fees and its recorded payments.",
        "Choose the contract currency to see the corresponding amounts.",
      ],
    },
    keywords: ["Statistik", "Prognose", "statistics", "forecast"],
  },
  {
    id: "finance",
    area: "finance",
    path: "/finance",
    title: { de: "Finanzen & Rechnungen", en: "Finance & invoices" },
    summary: {
      de: "Prüfe bestätigte Honorare und verfolge Rechnungen und Zahlungen im zulässigen Umfang.",
      en: "Review accepted fees and track invoices and payments within your access.",
    },
    steps: {
      de: [
        "Prüfe bestätigte Einsätze und deren unveränderliche Vergütungs- und Währungsschnappschüsse.",
        "Ordne zulässige noch nicht abgerechnete Positionen einer Rechnung mit geprüftem PDF zu.",
        "Kontrolliere Rechnungsnummer, Fälligkeit und gespeicherten Status; Zahlungsverwaltung erfordert eigene Berechtigung.",
      ],
      en: [
        "Review confirmed assignments and their immutable fee and currency snapshots.",
        "Assign eligible unbilled items to an invoice with an approved PDF.",
        "Check invoice number, due date and saved status; payment administration requires separate access.",
      ],
    },
    problem: {
      de: "Ein Betrag stimmt nach einer Vorlagenänderung scheinbar nicht mehr.",
      en: "An amount seems different after a template change.",
    },
    resolution: {
      de: [
        "Maßgeblich sind die bei Übernahme akzeptierten Beträge und die ursprüngliche Währung; spätere Vorlagenänderungen ändern diese nicht.",
        "Prüfe vorhandene Rechnungszuordnungen und vergleiche keine unterschiedlichen Währungen ohne eigene nachvollziehbare Umrechnung.",
      ],
      en: [
        "The accepted amount and original currency at claim time are authoritative; later template changes do not change them.",
        "Check existing invoice allocations and do not compare different currencies without a separate explicit conversion.",
      ],
    },
    keywords: [
      "finanzen",
      "finance",
      "rechnung",
      "invoice",
      "honorar",
      "fee",
      "zahlung",
      "payment",
      "currency",
    ],
  },
  {
    id: "lecturer-finance",
    area: "finance",
    path: "/admin/finance/analytics?view=lecturer",
    title: { de: "Dozierendenfinanzen", en: "Lecturer finances" },
    summary: {
      de: "Admin und Management mit Finanzberechtigung können Aufträge, Honorare, Rechnungen und Zahlungen eines Dozentenkontos auswerten.",
      en: "Admins and managers with finance access can review assignments, fees, invoices and payments for one lecturer account.",
    },
    steps: {
      de: [
        "Öffne die Finanzanalyse der Verwaltung und wähle Dozierendenfinanzen. Suche das Konto und bestätige den Zeitraum.",
        "Unter Aufträge im Zeitraum siehst du die bestätigten Kurse mit Namen, Terminen und dem vereinbarten Honorar. Wähle bei Bedarf Weitere Aufträge laden.",
        "Prüfe die Monatswerte in ihrer Originalwährung. Das Honorar zählt beim ersten aktiven Termin, Rechnungen beim Ausstellungsdatum und Zahlungen beim tatsächlichen Zahlungsdatum.",
        "Lade CSV oder JSON für das ausgewählte Konto und den Zeitraum herunter. Beide Formate enthalten die vollständige Auftragsliste und die Monatswerte. Lass die Ansicht geöffnet, bis der Download startet.",
      ],
      en: [
        "Open staff finance analytics and choose Lecturer finances. Find the account and confirm the date range.",
        "Under Assignments in this period, review the confirmed courses by name, schedule and agreed fee. Choose Load more assignments when available.",
        "Review monthly figures in their original currency. Fees follow the first active session, invoices their issue date, and cash its actual payment date.",
        "Download CSV or JSON for the chosen account and date range. Both formats include the complete assignment list and monthly figures. Keep the report open until the download starts.",
      ],
    },
    problem: {
      de: "Warum unterscheiden sich Auftragshonorare, Monatswerte und Zahlungen?",
      en: "Why do assignment fees, monthly totals and payments differ?",
    },
    resolution: {
      de: [
        "Die Auftragsliste zeigt das volle Honorar für jeden Kurs mit einem Termin im Zeitraum. In den Monatswerten zählt das Honorar zum ersten aktiven Termin. Der offene Betrag bezieht sich auf die im gewählten Zeitraum ausgestellten Rechnungen.",
        "Mit der Berechtigung für Kundenpreise siehst du den aufgezeichneten Kundenpreis und im Auftrag den zuletzt vereinbarten Plattformanteil. Die Monatswerte verwenden die ursprüngliche Aufteilung. Beträge bleiben in ihrer Originalwährung.",
      ],
      en: [
        "The assignment list shows the whole fee for any course with a session in the period. Monthly figures count that fee at the first active session. Outstanding balances apply to invoices issued in the selected range.",
        "With customer price access, you can see the recorded customer price and the latest agreed platform share for the assignment. Monthly figures use the original split. Amounts stay in their original currency.",
      ],
    },
    keywords: [
      "dozierende",
      "lecturer",
      "finanzanalyse",
      "honorar",
      "rechnungen",
      "zahlungen",
      "csv",
      "json",
    ],
  },
  {
    id: "clients",
    area: "administration",
    path: "/clients",
    title: { de: "Unternehmen", en: "Companies" },
    summary: {
      de: "Verwalte Organisationen und geschäftliche Kontakte mit entsprechender Berechtigung.",
      en: "Manage organisations and business contacts with the required permission.",
    },
    steps: {
      de: [
        "Suche zuerst nach einer vorhandenen Organisation, um Doppelanlagen zu vermeiden.",
        "Pflege die benötigten Geschäftsdaten und Kontakte.",
        "Prüfe verknüpfte Kurse. Wenn du einen verwendeten Unternehmenskontakt löschen möchtest, wähle in der Löschvorschau zuerst einen Ersatz aus derselben Firma oder entferne seine Zuordnungen.",
      ],
      en: [
        "Search for an existing organisation before creating a duplicate.",
        "Maintain the required business details and contacts.",
        "Review linked courses. To remove an assigned business contact, use the deletion preview to choose a replacement from the same company or clear the links first.",
      ],
    },
    problem: {
      de: "Die Unternehmensverwaltung ist nicht verfügbar.",
      en: "The company directory is unavailable.",
    },
    resolution: {
      de: [
        "Prüfe, ob dein Konto die Organisationsverwaltung ausführen darf.",
        "Bitte die zuständige Verwaltung um Prüfung. Ein Dozierendenzugang gewährt keinen allgemeinen Zugriff auf Unternehmenskontakte.",
      ],
      en: [
        "Check whether your account may manage organisations.",
        "Ask the responsible administrator to check. Lecturer access does not grant general access to company contacts.",
      ],
    },
    keywords: ["kunde", "client", "organisation", "organization", "kontakt"],
  },
  {
    id: "support",
    area: "communication",
    path: "/support",
    title: { de: "Supporttickets", en: "Support tickets" },
    summary: {
      de: "Ein Problem melden, Rückfragen beantworten und den Verlauf unter Meine Tickets nachlesen.",
      en: "Report a problem, answer follow-up questions and review the conversation under My tickets.",
    },
    steps: {
      de: [
        "Öffne nach der Anmeldung Hilfe & Support → Meine Tickets.",
        "Wähle Problem melden. Beschreibe den betroffenen Bereich, deine letzte Aktion und die sichtbare Fehlermeldung. Entferne private Daten aus Anhängen.",
        "Öffne dein Ticket für Antworten, Rückfragen und Statusänderungen. Berechtigte Supportmitarbeitende bearbeiten Tickets unter Verwaltung → Plattformbetrieb → Supporttickets.",
      ],
      en: [
        "After signing in, open Help & support → My tickets.",
        "Choose Report a problem. Describe the affected section, your last action and the visible error message. Remove private data from attachments.",
        "Open your ticket for replies, follow-up questions and status updates. Authorised staff handle tickets in Administration → Platform operations → Support tickets.",
      ],
    },
    problem: {
      de: "Du kannst dich gerade nicht anmelden oder dein Ticket ist abgeschlossen.",
      en: "You cannot sign in right now or your ticket has been completed.",
    },
    resolution: {
      de: [
        "Nutze bei Anmeldeproblemen den vereinbarten Kontaktweg zur zuständigen Verwaltung.",
        "Wenn das Problem erneut auftritt, öffne das vorhandene Ticket mit einer Begründung wieder, sofern diese Aktion verfügbar ist.",
      ],
      en: [
        "For sign-in problems, contact the responsible administrator through your agreed support channel.",
        "If the problem returns, reopen the existing ticket with a reason when the action is available.",
      ],
    },
    keywords: ["support", "ticket", "fehler", "problem", "rückfrage", "bug"],
  },
  {
    id: "api",
    path: "/api",
    area: "integrations",
    title: {
      de: "API-Dokumentation und Integrationen",
      en: "API documentation and integrations",
    },
    summary: {
      de: "Schnittstellen nachschlagen, benötigte Berechtigungen prüfen oder OpenAPI herunterladen.",
      en: "Look up endpoints, check required permissions or download OpenAPI.",
    },
    steps: {
      de: [
        "Öffne Hilfe & Support → API & Integrationen. Die Übersicht und Swagger beschreiben die Schnittstellen der aktuellen Installation.",
        "Suche nach Beschreibung, HTTP-Methode oder Pfad. Prüfe bei der Operation die Zugangsvoraussetzungen und Beispiele.",
        "Lade OpenAPI-JSON für die Integration herunter. Nutze bei einer Supportanfrage nur den Pfad, die Methode und bereinigte Fehlerinformationen.",
      ],
      en: [
        "Open Help & support → API & integrations. The overview and Swagger describe the endpoints of the current installation.",
        "Search by description, HTTP method or path. Check the operation for access requirements and examples.",
        "Download OpenAPI JSON for your integration. When asking support, share only the path, method and redacted error details.",
      ],
    },
    problem: {
      de: "Ein Aufruf meldet einen abgelaufenen Zugang oder fehlende Rechte.",
      en: "A request reports expired access or missing permissions.",
    },
    resolution: {
      de: [
        "Prüfe, ob die URL zur richtigen Installation und der Zugang zum vorgesehenen Konto gehört.",
        "Prüfe die in der Dokumentation genannten Berechtigungen. Bewahre Zugriffsdaten in der Integration auf.",
      ],
      en: [
        "Check that the URL points to the right installation and the credentials belong to the intended account.",
        "Review the permissions documented for the operation. Store credentials within the integration.",
      ],
    },
    keywords: [
      "api",
      "swagger",
      "openapi",
      "schnittstelle",
      "webhook",
      "endpoint",
    ],
  },
  {
    id: "forum",
    area: "communication",
    path: "/chats/forum",
    title: { de: "Forum", en: "Forum" },
    summary: {
      de: "Besprich fachliche Fragen in freigegebenen Themen und Antworten.",
      en: "Discuss questions in authorised topics and replies.",
    },
    steps: {
      de: [
        "Suche zuerst nach einer bestehenden Diskussion.",
        "Erstelle ein passendes Thema oder antworte sachlich im vorhandenen Verlauf.",
        "Nutze bei Bedarf die Meldefunktion; Moderation erfordert einen passenden Zugang.",
      ],
      en: [
        "Search for an existing discussion first.",
        "Create an appropriate topic or reply factually in its existing thread.",
        "Use reporting when needed; moderation requires the appropriate access.",
      ],
    },
    problem: {
      de: "Eine Diskussion lässt keine neue Antwort zu.",
      en: "A discussion does not accept new replies.",
    },
    resolution: {
      de: [
        "Prüfe, ob das Thema gesperrt oder archiviert ist und dein Zugang noch gilt.",
        "Wende dich bei Moderationsfragen an die zuständigen Moderierenden und veröffentliche keine privaten Chat-Inhalte.",
      ],
      en: [
        "Check whether the topic is locked or archived and your access is still valid.",
        "Contact the responsible moderators about moderation and do not publish private chat content.",
      ],
    },
    keywords: [
      "forum",
      "diskussion",
      "discussion",
      "reply",
      "antwort",
      "moderation",
      "locked",
    ],
  },
  {
    id: "notifications",
    area: "communication",
    path: "/notifications",
    title: { de: "Benachrichtigungen", en: "Notifications" },
    summary: {
      de: "Verfolge persönliche Portalhinweise und öffne deren aktuell freigegebene Ziele.",
      en: "Track your personal portal notifications and open currently authorised destinations.",
    },
    steps: {
      de: [
        "Öffne die Benachrichtigungsglocke oder die vollständige Liste.",
        "Lies den Hinweis und öffne bei Bedarf den verknüpften Datensatz.",
        "Markiere Hinweise als gelesen und passe optionale Meldungen in Einstellungen an.",
      ],
      en: [
        "Open the notification bell or full inbox.",
        "Read the notice and open its linked record if needed.",
        "Mark notices read and adjust optional notifications in Settings.",
      ],
    },
    problem: {
      de: "Ein Hinweisziel ist nicht mehr verfügbar oder eine optionale Meldung fehlt.",
      en: "A notification destination is no longer available or an optional notice is missing.",
    },
    resolution: {
      de: [
        "Verknüpfte Datensätze können archiviert oder nicht mehr freigegeben sein; der Hinweis gibt keine zusätzliche Berechtigung.",
        "Prüfe deine Einstellungen und lade die Liste neu. Portalhinweise bedeuten nicht automatisch E-Mail- oder Push-Zustellung.",
      ],
      en: [
        "Linked records may be archived or no longer shared; a notice does not grant extra access.",
        "Check your preferences and reload the inbox. An in-app notice does not automatically mean email or push delivery.",
      ],
    },
    keywords: [
      "notification",
      "benachrichtigung",
      "glocke",
      "bell",
      "unread",
      "ungelesen",
      "email",
      "push",
    ],
  },
  {
    id: "topics",
    area: "administration",
    path: "/topics",
    title: { de: "Themen & Tools", en: "Topics & tools" },
    summary: {
      de: "Erkunde die Themenhierarchie, alternative Begriffe und zugehörige Kursvorlagen.",
      en: "Explore the topic hierarchy, aliases and related course templates.",
    },
    steps: {
      de: [
        "Suche einen Fachbegriff oder einen alternativen Namen.",
        "Prüfe übergeordnete Themen und zugehörige freigegebene Vorlagen.",
        "Mit Verwaltungsrecht lassen sich Begriffe pflegen oder archivieren; bestehende Verweise bleiben berücksichtigt.",
      ],
      en: [
        "Search for a subject or alias.",
        "Review parent topics and related authorised templates.",
        "With management access, maintain or archive terms while preserving existing references.",
      ],
    },
    problem: {
      de: "Ein Begriff fehlt in einer neuen Auswahl.",
      en: "A term is missing from a new selection.",
    },
    resolution: {
      de: [
        "Suche nach einem Alias und prüfe, ob der Begriff archiviert wurde.",
        "Bitte die Themenverwaltung um Prüfung, statt denselben Begriff mehrfach neu anzulegen.",
      ],
      en: [
        "Search for an alias and check whether the term was archived.",
        "Ask the taxonomy administrator to check instead of creating duplicate terms.",
      ],
    },
    keywords: [
      "thema",
      "topic",
      "tool",
      "alias",
      "taxonomy",
      "taxonomie",
      "skill",
    ],
  },
  {
    id: "settings",
    path: "/settings",
    title: { de: "Einstellungen", en: "Settings" },
    summary: {
      de: "Stelle Sprache, Farbschema und optionale Hinweise in den persönlichen Einstellungen ein.",
      en: "Set your language, theme and optional notifications in personal settings.",
    },
    steps: {
      de: [
        "Öffne dein Profilmenü und wähle Deutsch oder Englisch sowie Hell, Dunkel oder System.",
        "Prüfe in Einstellungen, welche optionalen Hinweise du erhalten möchtest.",
        "Speichere die Benachrichtigungswünsche online und kontrolliere die Bestätigung.",
      ],
      en: [
        "Open your account menu and choose German or English and Light, Dark or System.",
        "Review which optional notifications you want in Settings.",
        "Save notification preferences online and check confirmation.",
      ],
    },
    problem: {
      de: "Eine Einstellung wurde nicht übernommen.",
      en: "A preference was not applied.",
    },
    resolution: {
      de: [
        "Prüfe die Verbindung für gespeicherte Benachrichtigungswünsche; bei einem Versionskonflikt lade den aktuellen Stand.",
        "Sprache und Darstellung werden bestmöglich im Browser gespeichert. Bei blockiertem Browserspeicher kann nach einem Neustart der Standard erscheinen.",
      ],
      en: [
        "Check the connection for saved notification preferences; reload the current state after a version conflict.",
        "Language and appearance are stored in the browser on a best-effort basis. Blocked browser storage may restore defaults after reopening.",
      ],
    },
    keywords: [
      "einstellung",
      "settings",
      "language",
      "sprache",
      "theme",
      "dark",
      "dunkel",
      "preference",
    ],
  },
  {
    id: "admin",
    area: "administration",
    path: "/courses?section=catalogue",
    title: { de: "Auftragsverwaltung", en: "Job administration" },
    summary: {
      de: "Plane Termine, Besetzung und Konditionen unter Kurse und Aufträge. Du entscheidest, wann du einen Auftrag veröffentlichst.",
      en: "Plan sessions, staffing and terms in Courses and assignments. You decide when to publish an assignment.",
    },
    steps: {
      de: [
        "Lege unter Kurse und Aufträge einen Entwurf an und ergänze Termine, Unternehmen und Anforderungen. Ein Vorlagenbudget ist ein Vorschlag. Prüfe deshalb den konkreten Auftragspreis und die Vergütung.",
        "Pro Kursdurchführung gibt es höchstens einen unveröffentlichten Auftragsentwurf. Bearbeite einen vorhandenen Entwurf am Kurs. Wenn der Kurs weitere Aufträge zulässt, findest du die Aktion zum Anlegen ebenfalls dort.",
        "Prüfe Besetzung, Konditionen und Sichtbarkeit. Nutze Veröffentlichung prüfen, wenn der Auftrag für die gewählte Zielgruppe sichtbar werden soll.",
        "Öffne für Stornierungen, Rücktritte, Krankmeldungen und Übergaben die Änderungsanträge oder den betroffenen Auftrag.",
      ],
      en: [
        "Create a draft in Courses and assignments and add the sessions, company and requirements. A template budget is a starting point. Review the assignment price and compensation for this assignment.",
        "Each course run can have one unpublished assignment draft. Edit an existing draft from the course. If the course allows further assignments, use its action to create one there.",
        "Review staffing, terms and visibility. Select Review publication when the assignment should become visible to the chosen audience.",
        "Open Change requests or the relevant assignment for cancellation, withdrawal, sickness or handover.",
      ],
    },
    problem: {
      de: "Ein Auftrag lässt sich nicht veröffentlichen oder wurde parallel geändert.",
      en: "A job cannot be published or changed concurrently.",
    },
    resolution: {
      de: [
        "Prüfe Pflichtfelder, gültige Termine, Voraussetzungen und Berechtigungen.",
        "Lade bei einer Versionsmeldung neu. Akzeptierte Vergütungen und bestätigte Einsätze dürfen durch Entwurfsänderungen nicht überschrieben werden.",
      ],
      en: [
        "Check required fields, valid sessions, prerequisites and permissions.",
        "Reload after a version conflict. Draft changes must not overwrite accepted fees or confirmed assignments.",
      ],
    },
    keywords: [
      "admin",
      "publish",
      "veröffentlichen",
      "budget",
      "preis",
      "entwurf",
      "draft",
      "cancel",
      "stornieren",
      "reopen",
    ],
  },
  {
    id: "accounts",
    area: "administration",
    path: "/admin/accounts",
    title: { de: "Konten & Einladungen", en: "Accounts & invitations" },
    summary: {
      de: "Verwalte Konten und Einladungen im Umfang deiner serverseitigen Berechtigungen.",
      en: "Manage accounts and invitations within your server-side permissions.",
    },
    steps: {
      de: [
        "Suche vor einer Einladung nach einem vorhandenen Konto.",
        "Prüfe E-Mail-Adresse und die zulässige Rolle sorgfältig.",
        "Sende die Einladung ausdrücklich und prüfe das tatsächliche Ergebnis.",
      ],
      en: [
        "Search for an existing account before inviting someone.",
        "Check the email address and permitted role carefully.",
        "Send the invitation explicitly and check the actual result.",
      ],
    },
    problem: {
      de: "Eine Einladung ist fehlgeschlagen oder kommt nicht an.",
      en: "An invitation failed or does not arrive.",
    },
    resolution: {
      de: [
        "Prüfe zuerst den tatsächlichen Kontostatus, bevor du eine Einladung erneut sendest.",
        "Kontrolliere Adresse, Spamordner und den eingerichteten Mailversand mit der zuständigen Verwaltung. Ein angelegtes Konto beweist keine E-Mail-Zustellung.",
      ],
      en: [
        "Check the actual account state before resending an invitation.",
        "Check the address, spam folder and configured mail delivery with the administrator. A created account does not prove email delivery.",
      ],
    },
    keywords: [
      "konto",
      "account",
      "invite",
      "einladung",
      "role",
      "rolle",
      "email",
      "smtp",
    ],
  },
  {
    id: "admin-people",
    area: "administration",
    path: "/people#people-search",
    title: {
      de: "Zugänge & Qualifikationsprüfung",
      en: "Access & qualification review",
    },
    summary: {
      de: "Prüfe Expertise und verwalte Zugänge mit den jeweils erforderlichen Verwaltungsrechten.",
      en: "Review expertise and manage access with the respective administrative permissions.",
    },
    steps: {
      de: [
        "Öffne unter Dozierende das Profil und wähle Qualifikationen und Nachweise.",
        "Vergleiche angegebene Expertise mit dem Nachweis und einem gegebenenfalls erforderlichen Ablaufdatum.",
        "Bestätige die Prüfung oder sperre einen Zugang nur im vorgesehenen berechtigten Ablauf.",
      ],
      en: [
        "Open the lecturer’s profile and select Qualifications and evidence.",
        "Compare declared expertise with evidence and any required expiry date.",
        "Confirm verification or suspend access only through the authorised workflow.",
      ],
    },
    problem: {
      de: "Eine Verifizierung oder Zugangssperre wird abgelehnt.",
      en: "A verification or access suspension is rejected.",
    },
    resolution: {
      de: [
        "Prüfe die Rechte für Benutzerverwaltung und Qualifikationsprüfung sowie die Gültigkeit des Nachweises.",
        "Eigene Sperren und Änderungen am letzten geschützten Verwaltungskonto sind eingeschränkt. Kläre die Änderung mit einer weiteren berechtigten Person.",
      ],
      en: [
        "Check user-management and qualification-review permissions and evidence validity.",
        "Self-suspension and changes to the last protected administrator are restricted. Resolve the change with another authorised person.",
      ],
    },
    keywords: [
      "verify",
      "verifizieren",
      "qualification",
      "qualifikation",
      "suspend",
      "sperren",
      "expiry",
    ],
  },
  {
    id: "audit",
    area: "administration",
    path: "/admin/audit",
    title: { de: "Verwaltungslog", en: "Activity log" },
    summary: {
      de: "Prüfe freigegebene Verwaltungsereignisse mit aktuellem Auditrecht.",
      en: "Review authorised administrative events with current audit permission.",
    },
    steps: {
      de: [
        "Wähle einen zulässigen Zeitraum und die benötigte Ereignisart.",
        "Prüfe die erlaubten Metadaten und lade bei Bedarf weitere Ergebnisse.",
        "Das Protokoll umfasst die letzten 30 Tage. In der Administration kannst du es nach Bestätigung leeren.",
      ],
      en: [
        "Choose an allowed date range and event type.",
        "Review permitted metadata and load more results when needed.",
        "The log covers the last 30 days. Administrators can clear it after confirming.",
      ],
    },
    problem: {
      de: "Das Protokoll zeigt keine Ereignisse oder verweigert den Zugriff.",
      en: "The log shows no events or denies access.",
    },
    resolution: {
      de: [
        "Prüfe Zeitraum, Filter und aktuelles Auditrecht.",
        "Nicht jede Aktivität ist Teil dieses Verwaltungslogs. Sammle für eine Rückfrage nur Zeitpunkt, Bereich und sichtbare Fehlermeldung, keine Geheimnisse.",
      ],
      en: [
        "Check date range, filters and current audit permission.",
        "Not every activity belongs in this activity log. For support, collect only time, section and visible error text, never secrets.",
      ],
    },
    keywords: [
      "audit",
      "log",
      "protokoll",
      "history",
      "historie",
      "diagnose",
      "diagnostic",
    ],
  },
];

const recovery = [
  {
    title: { de: "Verbindung oder Laden", en: "Connection or loading" },
    body: {
      de: "Prüfe zuerst deine Internetverbindung. Lade den betroffenen Bereich erneut. Offline kannst du keine Aufträge übernehmen, Nachrichten senden oder Dateien hochladen. Eine lokale Anzeige bestätigt keine Speicherung.",
      en: "Check your internet connection first. Reload the affected section. You cannot claim jobs, send messages or upload files offline. A local display does not confirm a saved change.",
    },
    topic: "jobs",
  },
  {
    title: {
      de: "Speichern oder Übernahme unklar",
      en: "Unclear save or claim result",
    },
    body: {
      de: "Prüfe den aktuellen Datensatz und zugehörige Bestätigungen, bevor du eine Aktion wiederholst. Bei einer Versionsmeldung lade den aktuellen Stand und gleiche deine Änderungen ab. Erfolgreiche Aufträge gelten für den gesamten Terminblock.",
      en: "Check the current record and related confirmations before repeating an action. After a version conflict, reload the current state and reconcile your changes. A successful assignment covers the entire session block.",
    },
    topic: "jobs",
  },
  {
    title: { de: "Zugriff verweigert", en: "Access denied" },
    body: {
      de: "Prüfe das angemeldete Konto und bitte die zuständige Verwaltung, deine Berechtigung zu prüfen. Private Termine, Direktnachrichten und Vertragsunterlagen werden nicht durch einen allgemeinen Admin-Zugang freigegeben.",
      en: "Check the signed-in account and ask the responsible administrator to review your permission. Private events, direct messages and contract documents are not shared through blanket administrator access.",
    },
    topic: "security",
  },
  {
    title: { de: "Datei noch nicht verfügbar", en: "File not yet available" },
    body: {
      de: "Prüfe Größenlimit, zulässigen Dateityp und Validierungsstatus. Bei aktiviertem Malware-Schutz erfolgt eine zusätzliche Prüfung vor der Freigabe. Öffne einen abgelaufenen Download erneut aus dem Portal; umgehe keine Quarantäne oder Berechtigungsprüfung.",
      en: "Check the size limit, allowed file type and validation status. Malware scanning also applies if enabled for this installation. Reopen an expired download from the portal; never bypass quarantine or permission checks.",
    },
    topic: "files",
  },
  {
    title: {
      de: "App-Aktualisierung oder Darstellung",
      en: "App update or appearance",
    },
    body: {
      de: "Sichere noch nicht gespeicherte Eingaben, bevor du die angebotene App-Aktualisierung ausführst oder neu lädst. Prüfe Sprache und Farbschema im Profilmenü. Die PWA-Installation hängt von Browser und Gerät ab; private Inhalte sind kein Offline-Archiv.",
      en: "Preserve unsaved input before applying an offered app update or reloading. Check language and theme in your account menu. PWA installation depends on your browser and device; private content is not an offline archive.",
    },
    topic: "settings",
  },
];

export default { modules: [...guideModules, ...lmsHelpGuides], recovery };
