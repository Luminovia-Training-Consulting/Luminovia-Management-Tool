import type { GuideModule } from "./guide";

const lmsHelpGuides: GuideModule[] = [
  {
    id: "lms-learning",
    path: "/lms",
    area: "courses",
    title: {
      de: "Meine Kurse und Lernmaterialien",
      en: "My courses and learning materials",
    },
    summary: {
      de: "Nimm eine Einladung an und finde Unterricht, Materialien und Kursnachrichten.",
      en: "Accept an invitation and find classes, materials and course messages.",
    },
    steps: {
      de: [
        "Öffne LMS → Kurse in der Seitenleiste. Bestätige eine offene Unternehmenseinladung mit dem Konto, an das sie gerichtet ist.",
        "Unter Kurse findest du deine Einschreibungen. In der Kursübersicht siehst du die Begrüßung, Termine und einen freigegebenen Meetinglink. Unter Lernprogramme findest du die Programme, denen du zugeordnet bist.",
        "Lade unter Kursmaterialien die freigegebene Fassung herunter. Nutze den Kurschat für Nachrichten und Anhänge.",
        "Unter Kursinhalte findest du veröffentlichte Module und Lektionen. Öffne Klausuren für Freitextprüfungen, PDF-Aufgabenblätter und freigegebene Ergebnisse. Übungen und Mini-Quiz findest du unter Lernaktivitäten.",
      ],
      en: [
        "Open LMS → Courses in the sidebar. Accept a pending company invitation with the account it was addressed to.",
        "Courses lists your enrolments. The course overview shows the welcome, sessions and a published meeting link. Learning programmes lists programmes assigned to you.",
        "Download the shared version in Course materials. Use Course chat for messages and attachments.",
        "Find published modules and lessons under Course content. Open Exams for text exams, PDF papers and released results. Find practice tasks and mini quizzes in Learning activities.",
      ],
    },
    problem: {
      de: "Mein Kurs oder meine Datei fehlt.",
      en: "My course or file is missing.",
    },
    resolution: {
      de: [
        "Bitte die Kurskoordination, die Einschreibung für genau diesen Kurs zu prüfen. Die Einladung zum Unternehmen allein meldet dich noch nicht für einen Kurs an.",
        "Bitte die Lehrperson bei fehlenden Dateien, die Freigabe für Teilnehmende und den Validierungsstatus der Datei zu kontrollieren.",
      ],
      en: [
        "Ask the course coordinator to check your enrolment for that course. A company invitation alone does not enrol you in a course.",
        "For missing files, ask the instructor to check learner visibility and the file's validation status. Malware scanning also applies if enabled for this installation.",
      ],
    },
    keywords: [
      "LMS",
      "learner",
      "enrolment",
      "Einschreibung",
      "Meetinglink",
      "Kurschat",
    ],
  },
  {
    id: "lms-teaching",
    path: "/lms",
    area: "courses",
    title: {
      de: "Unterricht im Kursraum vorbereiten",
      en: "Prepare a course as an instructor",
    },
    summary: {
      de: "Veröffentliche Kursinformationen und Materialien und erfasse die Anwesenheit je Termin.",
      en: "Publish course details and materials, then record attendance by session.",
    },
    steps: {
      de: [
        "Wähle unter LMS → Kurse den dir zugewiesenen Kurs. Prüfe die Termine, veröffentliche die Begrüßung und hinterlege bei Bedarf den Meetinglink.",
        "Lade die Unterlagen hoch. Nach der Format- und Inhaltsprüfung gib die richtige Fassung für die gewünschte Gruppe frei. Bei aktiviertem Malware-Schutz erfolgt eine zusätzliche Prüfung vor der Freigabe.",
        "Öffne im ausgewählten Kurs Aufgaben & Bewertungen für Übungen, Klausuren und Korrekturen. Unter Kurs & Unterricht findest du das Klassenbuch und bei einem Premiumkurs den Gruppenchat.",
        "Öffne im Kurs die Anwesenheitsliste und wähle den Termin, um Einträge zu erfassen. Teilnehmende sehen dort ihre eigene Anwesenheit. Die Liste ist auch in Standardkursen verfügbar.",
      ],
      en: [
        "Choose your assigned course under LMS → Courses. Check the sessions, publish a welcome and add a meeting link if needed.",
        "Upload your materials. After format and content validation, share the correct version with the intended group. Malware scanning also applies if enabled for this installation.",
        "In the selected course, open Assignments & assessments for practice, exams and grading. Find the class log and Premium group chat under Course & teaching.",
        "Open Attendance in the course and select the session to record attendance. Learners see their own record there. Attendance is available in Standard courses too.",
      ],
    },
    problem: {
      de: "Eine Freigabe oder Änderung fehlt.",
      en: "A release or change is missing.",
    },
    resolution: {
      de: [
        "Prüfe, ob du aktuell dem Kurs zugewiesen bist und ob die Änderung vom Portal bestätigt wurde.",
        "Lade bei einer Versionsmeldung zunächst den aktuellen Stand. Prüfe beim Probedownload die Sichtbarkeit und die ausgewählte Fassung.",
      ],
      en: [
        "Check that you are currently assigned to the course and that the portal confirmed the change.",
        "After a version conflict, reload the current state. When verifying a download, check the audience and selected version.",
      ],
    },
    keywords: [
      "LMS",
      "Dozent",
      "instructor",
      "Unterricht",
      "attendance",
      "Anwesenheit",
      "Klausur",
      "Quiz",
    ],
  },
  {
    id: "lms-enrolment",
    path: "/lms",
    area: "courses",
    title: {
      de: "Teilnehmende einladen und einschreiben",
      en: "Invite and enrol participants",
    },
    summary: {
      de: "Ordne Personen deinem Unternehmen und den passenden geplanten Kursen zu.",
      en: "Associate people with your company and enrol them in the right upcoming courses.",
    },
    steps: {
      de: [
        "Öffne LMS → Teilnehmende. Das Portal wählt das Unternehmen für dein Firmenkonto automatisch. Lade eine Person per E-Mail ein oder frage die Verknüpfung per User-ID an.",
        "Schulklassen, Lernprogramme, Lernanalysen und Dozierendenbewertungen öffnen sich für dasselbe Unternehmen.",
        "Warte auf die Annahme. Öffne anschließend den Personeneintrag und wähle die vorgesehenen veröffentlichten Kurse.",
        "Bestätige die Einschreibung und prüfe die Kursliste und den Verlauf im Personeneintrag.",
      ],
      en: [
        "Open LMS → Participants. The portal selects the company for your company account automatically. Invite someone by email or request an association using their user ID.",
        "Classes, learning programmes, learning analytics, and instructor ratings use the same company.",
        "Wait for them to accept. Then open their participant record and choose the intended published courses.",
        "Confirm enrolment and verify the resulting course list and history in the participant record.",
      ],
    },
    problem: {
      de: "Eine Person oder ein Kurs lässt sich nicht auswählen.",
      en: "A person or course cannot be selected.",
    },
    resolution: {
      de: [
        "Wenn dein Firmenkonto nicht eindeutig einem Unternehmen zugeordnet ist, bitte die Verwaltung, die Zuordnung zu prüfen.",
        "Prüfe, ob die Person die Verknüpfung zu diesem Unternehmen bestätigt hat.",
        "Kontrolliere die Kursfreigabe und die Gruppengröße. Aktualisiere bei einem Konflikt die Auswahl und bestätige erneut.",
      ],
      en: [
        "If your company account has no unique company assignment, ask administration to check the assignment.",
        "Check whether the person has accepted the association with this company.",
        "Check that the course is published and has room. After a conflict, refresh the selection and confirm again.",
      ],
    },
    keywords: [
      "LMS",
      "Einladung",
      "participant",
      "enrolment",
      "Einschreibung",
      "Kapazität",
      "User-ID",
    ],
  },
  {
    id: "premium-lms",
    path: "/admin/clients",
    area: "administration",
    title: {
      de: "Premium LMS für ein Unternehmen aktivieren",
      en: "Enable Premium LMS for a company",
    },
    summary: {
      de: "Admins erteilen die Premium-Berechtigung. Management und Admins können dem Unternehmen die Bedienung überlassen.",
      en: "Administrators grant Premium access. Administrators and management can let the company control its own activation.",
    },
    steps: {
      de: [
        "Öffne als Admin Verwaltung → Unternehmen und wähle das aktive Unternehmen.",
        "Erteile die Berechtigung unter Premium LMS und bestätige den Wechsel. Erlaube bei Bedarf unter LMS für dieses Unternehmen die Selbstverwaltung.",
        "Ein berechtigtes Firmenkonto kann danach im Unternehmensportal die Premium-Funktionen aktivieren oder pausieren. Verwende für jede Person ein eigenes Konto unter Mitarbeitendenkonten in der Verwaltung.",
      ],
      en: [
        "As an admin, open Administration → Companies and select the active company.",
        "Grant the entitlement under Premium LMS and confirm it. To delegate control, enable self-service in LMS for the selected company.",
        "An authorised company account can then activate or pause Premium in the company portal. Use a separate account for each employee under Employee accounts in Administration.",
      ],
    },
    problem: {
      de: "Der Schalter oder der Lernbereich ist nicht verfügbar.",
      en: "The switch or learning workspace is unavailable.",
    },
    resolution: {
      de: [
        "Prüfe die Rolle Admin und ob das Unternehmen aktiv ist. Bei einem Konflikt lade den aktuellen Status, bevor du erneut bestätigst.",
        "Beim Pausieren bleiben Standard-Materialien, Klassen und Teilnehmende verfügbar. Die Verwaltung kann die gespeicherten Premium-Inhalte prüfen.",
      ],
      en: [
        "Check the admin role and whether the company is active. After a conflict, reload the current setting before confirming again.",
        "Pausing Premium keeps Standard materials, classes and participants available. Administration can review the company's retained Premium data.",
      ],
    },
    keywords: [
      "Lizenz",
      "Premium LMS",
      "entitlement",
      "toggle",
      "Schalter",
      "Freischaltung",
      "Org",
    ],
  },
  {
    id: "course-integrations",
    path: "/admin/clients",
    area: "integrations",
    title: {
      de: "API-Schlüssel und Kurs-Webhooks einrichten",
      en: "Set up API keys and course webhooks",
    },
    summary: {
      de: "Verbinde ein Unternehmen mit einem Dienst für Kursabfragen und signierte Ereignisse.",
      en: "Connect a company to a service for course queries and signed events.",
    },
    steps: {
      de: [
        "Öffne mit einem Admin- oder Owner-Konto das Unternehmen unter Verwaltung → Unternehmen. Erstelle unter API-Integrationen einen benannten Schlüssel mit Ablaufdatum.",
        "Wähle genau eine Berechtigung für den Kurskatalog, die Einschreibung bestätigter Teilnehmender oder zusammengefasste Kurszahlen. Einschreibung und Bericht setzen aktives Premium LMS für das Unternehmen voraus.",
        "Kopiere den einmal angezeigten Schlüssel in den Geheimnisspeicher des empfangenden Servers. Entnimm dem OpenAPI-Dokument die Basis-URL und den zur Berechtigung passenden Aufruf.",
        "Richte mit dem Betreiber zuerst den HTTPS-Empfänger und seinen Alias ein. Wähle unter Unternehmens-Webhooks den aktiven Integrationsschlüssel und Kursereignisse aus, lege das Abonnement an und hinterlege den Signaturschlüssel sicher beim Empfänger.",
        "Prüfe im Zustellverlauf einen bestätigten Test. Empfänger prüfen Signatur und Zeitstempel und verarbeiten bereits bekannte Ereignis-IDs nur einmal.",
      ],
      en: [
        "With an admin or owner account, open the company under Administration → Companies. Create a named, expiring key under API integrations.",
        "Choose one permission for the course index, enrolment of confirmed participants or aggregate course counts. Enrolment and reporting require Premium LMS for the company.",
        "Copy the one-time credential into the consuming server's secret store. Use the base URL and operation from the OpenAPI document for the selected permission.",
        "Have the operator configure the HTTPS receiver and its alias first. Under Company webhooks, select the active integration key and course events, add a subscription and store its signing key securely on the receiver.",
        "Verify a confirmed test in delivery history. Receivers verify the signature and timestamp and process each event ID once.",
      ],
    },
    problem: {
      de: "Ein Abruf oder eine Zustellung schlägt fehl.",
      en: "A request or delivery fails.",
    },
    resolution: {
      de: [
        "Prüfe Unternehmensauswahl, aktiven Schlüssel und Ablaufdatum. Nach einem Schlüsselwechsel muss der empfangende Dienst den neuen Wert verwenden.",
        "Prüfe beim Webhook den Zustellverlauf und lass Alias, HTTPS-Adresse und Signaturkonfiguration beim Empfänger abgleichen. Verwende für Kursabfragen den API-Schlüssel und für die Signaturprüfung das Webhook-Geheimnis.",
      ],
      en: [
        "Check the selected company, active key and expiration date. After rotating the key, update the consuming server.",
        "For webhooks, check delivery history and ask the operator to verify the receiver alias, HTTPS address and signature configuration. Use the API key for course lookups and the webhook secret for signature verification.",
      ],
    },
    keywords: [
      "API",
      "OpenAPI",
      "Swagger",
      "Webhook",
      "receiver",
      "Empfänger",
      "HMAC",
      "JSON",
      "Integrationsschlüssel",
    ],
  },
];

export default lmsHelpGuides;
