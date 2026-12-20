/**
 * Shared DE/EN dictionary and active-language initialization. Translation keys affect UI text
 * only; authored business content keeps its original language.
 */
import { installationBrand, portalInternalEdition } from "./installation-brand";
import i18n from "i18next";
import { initReactI18next } from "react-i18next";
import { readPreference, writePreference } from "./preferences";
import { isAccountLanguage } from "./account-languages";

export const accountIdentifierLabels: [string, string] = portalInternalEdition
  ? ["Luminovia User ID", "Luminovia User ID"]
  : ["Benutzer-ID", "User ID"];

const pairs: Record<string, [string, string]> = {
  appInstallation: ["App-Installation", "App installation"],
  installApp: ["App installieren", "Install app"],
  appleInstallGuide: [
    "Auf iPhone oder iPad installieren",
    "Install on iPhone or iPad",
  ],
  appleInstallInstructions: [
    "Öffne das Portal in Safari. Wähle „Teilen“ → „Zu Home-Bildschirm hinzufügen“. Aktiviere „Als Web-App öffnen“, falls die Option angezeigt wird, und tippe auf „Hinzufügen“.",
    "Open the portal in Safari. Tap Share → Add to Home Screen. Enable Open as Web App if offered, then tap Add.",
  ],
  portalVersion: ["Version", "Version"],
  portalBuild: ["Build", "Build"],
  assignmentChanges: ["Auftragsänderungen", "Assignment changes"],
  courseReadiness: ["Kursbereitschaft", "Course readiness"],
  helpSupport: ["Hilfe & Support", "Help & support"],
  teachingDelivery: ["Klassenbuch", "Class log"],
  announcements: ["Ankündigungen", "Announcements"],
  helpGuides: ["Hilfe & Anleitungen", "Help & guides"],
  errorHelp: [
    "Problem verstehen und nächste Schritte finden",
    "Understand the problem and find next steps",
  ],
  auditLog: ["Verwaltungslog", "Activity log"],
  availability: ["Verfügbarkeit", "Availability"],
  topics: ["Themen & Tools", "Topics & tools"],
  requestCourses: ["Kurse beauftragen", "Commission courses"],
  myCourses: ["Meine Kurse", "My courses"],
  participantCoursesDescription: [
    "Öffne deine Kurse und Lernmaterialien.",
    "Open your courses and learning materials.",
  ],
  lms: ["LMS", "LMS"],
  examTimeRemaining: ["Noch {{duration}}", "{{duration}} remaining"],
  accounts: ["Konten", "Accounts"],
  staffDirectory: ["Dozierende", "Lecturers"],
  courses: ["Kurse", "Courses"],
  coursesManage: ["Kurse & Durchführung", "Courses & delivery"],
  clientCourses: ["Kurse des Unternehmens", "Company courses"],
  companies: ["Unternehmen", "Companies"],
  contracts: ["Verträge", "Contracts"],
  finance: ["Finanzen", "Finance"],
  controlCenter: ["Leitstand", "Control Center"],
  financeScope: ["Finanzbereich", "Finance workspace"],
  financePersonalFees: ["Eigene Honorare", "Personal fees"],
  myFinance: ["Meine Finanzen", "My finances"],
  financeAccounting: ["Buchhaltung", "Accounting"],
  financeIncomingInvoices: ["Rechnungseingang", "Incoming invoices"],
  financeExports: ["Exporte", "Exports"],
  companyFinance: ["Unternehmensfinanzen", "Company finances"],
  financePlatformLearning: [
    "LMS-Analysen der Plattform",
    "Platform LMS analytics",
  ],
  platformFinance: ["Plattformfinanzen", "Platform finances"],
  platformFinanceDescription: [
    "Finanzübersicht, Buchhaltung, Exporte und Analysen der Plattform",
    "Platform finance overview, accounting, exports and analytics",
  ],
  financeOverview: ["Finanzübersicht", "Finance overview"],
  analytics: ["Analysen", "Analytics"],
  submitInvoice: ["Rechnung einreichen", "Submit invoice"],
  portalSearch: ["Im Portal suchen", "Search the portal"],
  portalSearchSubmit: ["Suche starten", "Run search"],
  searchAction: ["Suchen", "Search"],
  searchHint: [
    "Durchsuche die für dich freigegebenen Aufträge, Dateien, Nachrichten und Wissensbeiträge. Mindestens zwei Zeichen.",
    "Search jobs, files, messages and knowledge you are permitted to access. At least two characters.",
  ],
  searchEmpty: [
    "Keine freigegebenen Treffer gefunden.",
    "No permitted results found.",
  ],
  chats: ["Chat", "Chat"],
  myFiles: ["Meine Dateien", "My files"],
  more: ["Mehr", "More"],
  moreActions: ["Weitere Aktionen", "More actions"],
  wiki: ["Wiki", "Wiki"],
  forum: ["Forum", "Forum"],
  sessionCount_one: ["{{count}} Termin", "{{count}} session"],
  sessionCount_other: ["{{count}} Termine", "{{count}} sessions"],
  peopleNoResults: [
    "Keine Personen zu dieser Suche gefunden.",
    "No people match this search.",
  ],
  peopleUnnamed: ["Person ohne Anzeigenamen", "Person without a display name"],
  peopleActive: ["Aktiv", "Active"],
  peopleInactive: ["Gesperrt", "Suspended"],
  peopleDeactivate: ["Zugang sperren", "Suspend access"],
  peopleActivate: ["Zugang aktivieren", "Activate access"],
  peopleDeactivateConfirm: ["Portalzugriff sperren?", "Suspend portal access?"],
  peopleActivateConfirm: [
    "Portalzugriff aktivieren?",
    "Activate portal access?",
  ],
  peopleDeactivateDescription: [
    "Der Portalzugriff für {{name}} wird gesperrt. Bestehende Aufträge und die Historie bleiben erhalten.",
    "Portal access for {{name}} will be suspended. Existing assignments and history are retained.",
  ],
  peopleActivateDescription: [
    "Der Portalzugriff für {{name}} wird erneut aktiviert.",
    "Portal access for {{name}} will be activated again.",
  ],
  peopleActivated: [
    "Der Zugang für {{name}} wurde aktiviert.",
    "Access for {{name}} was activated.",
  ],
  peopleDeactivated: [
    "Der Zugang für {{name}} wurde gesperrt.",
    "Access for {{name}} was suspended.",
  ],
  peopleSelfProtected: [
    "Dein eigenes Konto kann hier nicht gesperrt werden.",
    "Your own account cannot be suspended here.",
  ],
  peopleStatusFailed: [
    "Der Kontostatus konnte nicht geändert werden. Prüfe deine Berechtigungen und ob ein weiteres aktives Administratorkonto vorhanden ist.",
    "The account status could not be changed. Check your permissions and whether another active administrator account is available.",
  ],
  peopleExpertiseTitle: [
    "Expertise und Qualifikationen verwalten",
    "Manage expertise and qualifications",
  ],
  peopleDelegatedEvidence: [
    "Dateien werden im Profil dieser Person gespeichert. Hier siehst du die Qualifikationsdateien, die du für sie hochgeladen hast. Freigegebene Nachweise findest du beim jeweiligen Thema.",
    "Files are saved to this person's profile. You can see the qualification files you uploaded for them here. Shared evidence appears under the relevant topic.",
  ],
  peopleExpertiseTopic: ["Thema für diese Person", "Topic for this lecturer"],
  peopleExpertiseAdd: ["Expertise hinzufügen", "Add expertise"],
  peopleExpertiseRemove: ["Expertise entfernen", "Remove expertise"],
  peopleExpertiseRevokeFirst: [
    "Hebe zuerst die Qualifikationsbestätigung für dieses Thema auf.",
    "Revoke the qualification verification for this topic first.",
  ],
  peopleExpertiseSaveFailed: [
    "Die Expertise konnte nicht gespeichert werden.",
    "Could not save the expertise.",
  ],
  peopleExpertiseSaved: ["Expertise gespeichert.", "Expertise saved."],
  peopleNoExpertise: [
    "Für dieses Konto sind noch keine Themen hinterlegt.",
    "No expertise topics are assigned to this account yet.",
  ],
  peopleReviewTopic: [
    "Expertise prüfen: {{topic}}",
    "Review expertise: {{topic}}",
  ],
  peopleValidUntil: ["Gültig bis (UTC)", "Valid until (UTC)"],
  peopleCurrentExpiry: ["Aktuelles Ablaufdatum", "Current expiry"],
  peopleExpiryHint: [
    "Leer lassen, wenn die geprüfte Qualifikation kein Ablaufdatum hat. Alle Eingaben erfolgen in UTC.",
    "Leave empty if the reviewed qualification does not expire. All input times use UTC.",
  ],
  peopleExpiryInvalid: [
    "Wähle einen gültigen zukünftigen Zeitpunkt in UTC oder lasse das Ablaufdatum leer.",
    "Choose a valid future time in UTC, or leave the expiry empty.",
  ],
  peopleExpired: ["Abgelaufen", "Expired"],
  peopleVerify: ["Expertise verifizieren", "Verify expertise"],
  peopleUpdateVerification: ["Verifizierung speichern", "Save verification"],
  peopleRevokeVerification: ["Verifizierung aufheben", "Revoke verification"],
  peopleVerificationSaved: [
    "Die Verifizierung wurde gespeichert.",
    "The verification was saved.",
  ],
  peopleVerificationFailed: [
    "Die Verifizierung konnte nicht gespeichert werden. Prüfe, ob die Person aktiv ist, die Expertise noch angegeben ist und das Ablaufdatum gültig ist.",
    "The verification could not be saved. Check that the person is active, the expertise is still declared and the expiry is valid.",
  ],
  peopleActivateBeforeReview: [
    "Aktiviere den Zugang, bevor du die Expertise prüfst.",
    "Activate access before reviewing expertise.",
  ],
  acceptInvite: ["Einladung annehmen", "Accept invitation"],
  setupWelcome: [
    "Dein Zugang zu {{name}} wurde eingerichtet. Lege jetzt dein persönliches Passwort fest.",
    "Your access to {{name}} is ready. Set your personal password now.",
  ],
  inviteWelcome: [
    "Willkommen bei {{name}}. Bestätige deine Einladung und lege anschließend dein Passwort fest.",
    "Welcome to {{name}}. Accept your invitation, then set your password.",
  ],
  inviteInvalid: [
    "Dieser Link ist ungültig oder abgelaufen. Bitte kontaktiere die Verwaltung.",
    "This link is invalid or has expired. Please contact management.",
  ],
  inviteNameHint: [
    "Optional; der Name kann später im Profil geändert werden.",
    "Optional; the name can be changed in the profile later.",
  ],
  inviteSend: ["Einladung senden", "Send invitation"],
  inviteSending: ["Einladung wird gesendet …", "Sending invitation …"],
  invite_in_progress: [
    "Für diese Adresse besteht bereits eine Anfrage. Der Versand ist noch nicht bestätigt. Bitte prüfe den Einladungsstatus, bevor du einen erneuten Versand veranlasst.",
    "A request already exists for this address. Sending has not been confirmed. Check the invitation status before arranging another send.",
  ],
  invite_throttled: [
    "Das Einladungslimit ist erreicht: höchstens fünf neue Adressen in 15 Minuten. Bitte später erneut versuchen.",
    "The invitation limit has been reached: at most five new addresses in 15 minutes. Try again later.",
  ],
  invite_idempotency_conflict: [
    "Diese Anfrage gehört zu anderen Einladungsdaten. Bitte prüfe die Adresse und starte eine neue Anfrage.",
    "This request belongs to different invitation details. Check the address and start a new request.",
  ],
  invite_failed: [
    "Der Versand konnte nicht bestätigt werden. Die Anfrage wurde zur Prüfung gespeichert. Bitte den Versand prüfen; automatische Wiederholungen sind gesperrt.",
    "Sending could not be confirmed. The request was saved for investigation. Check delivery; automatic retries are blocked.",
  ],
  invite_permission_required: [
    "Für Einladungen sind Verwaltungsrechte und eine aktuelle Zwei-Faktor-Bestätigung erforderlich.",
    "Invitations require current administrative permission.",
  ],
  invite_disabled: [
    "Der Einladungsversand ist für diese Installation noch nicht freigeschaltet.",
    "Invitation sending has not been enabled for this installation yet.",
  ],
  invite_origin_denied: [
    "Diese Portaladresse ist für den Einladungsversand nicht freigegeben.",
    "This portal address has not been approved for invitation sending.",
  ],
  invite_unavailable: [
    "Der Einladungsstatus konnte nicht bestätigt werden. Bitte dieselbe Anfrage erneut prüfen; ein Versand wird erst nach Serverbestätigung angezeigt.",
    "The invitation status could not be confirmed. Retry the same request; sending is only shown after server confirmation.",
  ],

  workspace: ["Arbeitsbereich", "Workspace"],
  connect: ["LERNEN. VERBINDEN. WACHSEN.", "LEARN. CONNECT. GROW."],
  portal: ["Dein Raum für gute Lehre.", "Your space for great teaching."],
  tagline: [
    "Wissen teilen. Gemeinsam wachsen.",
    "Share knowledge. Grow together.",
  ],
  home: ["Übersicht", "Overview"],
  goToDashboard: ["Zur Übersicht", "Go to dashboard"],
  jobs: ["Stellenbörse", "Jobs"],
  calendar: ["Kalender", "Calendar"],
  calendarDisplayZone: ["Kalenderanzeige in", "Show calendar in"],
  calendarProfileZone: [
    "Profilzeitzone ({{zone}})",
    "Profile time zone ({{zone}})",
  ],
  calendarDisplayedTime: [
    "Zeit in der Kalenderansicht",
    "Time in the calendar view",
  ],
  profile: ["Mein Profil", "My profile"],
  guestAccountAccess: ["Gastzugang", "Guest access"],
  guestAccountAccessHelp: [
    "Hier kannst du dein Profil pflegen, Sprache und Darstellung einstellen und die Hilfe nutzen. Für Aufträge, Kurse oder Unternehmensbereiche kann dir die Verwaltung die passende Rolle zuweisen.",
    "You can update your profile, choose your language and appearance, and use the help centre. An administrator can assign the appropriate role for assignments, courses or company work.",
  ],
  editProfile: ["Profil bearbeiten", "Edit profile"],
  admin: ["Verwaltung", "Administration"],
  adminCoursesAssignments: ["Kurse & Aufträge", "Courses & assignments"],
  adminCourseEnquiries: ["Kursanfragen", "Course enquiries"],
  adminDestination_courseEnquiries: [
    "Kursanfragen prüfen, zuordnen und in die Planung übernehmen.",
    "Review and assign course enquiries and take them into planning.",
  ],
  adminCloseoutFollowups: [
    "Kursabschluss-Nachbereitung",
    "Course closeout follow-up",
  ],
  adminDestination_closeoutFollowups: [
    "Offene Aufgaben zum Kursabschluss prüfen und bearbeiten.",
    "Review and manage outstanding course closeout tasks.",
  ],
  adminDeletionOperations: ["Löschverwaltung", "Deletion management"],
  adminDestination_deletionOperations: [
    "Geprüfte Löschvorgänge verfolgen und ihren Umfang einsehen.",
    "Track reviewed deletion operations and inspect their scope.",
  ],
  adminOverview: ["Übersicht", "Overview"],
  adminOverviewDescription: [
    "Alle verfügbaren Verwaltungsaufgaben auf einen Blick.",
    "All available administration tasks at a glance.",
  ],
  adminDestination_adminCoursesAssignments: [
    "Kursdurchführungen planen, Ausschreibungen erstellen und Dozierende zuweisen.",
    "Schedule course runs, publish assignments and allocate lecturers.",
  ],
  adminDestination_controlCenter: [
    "Offene Besetzungen, fehlende Unterlagen und Aufgaben vor Kursbeginn im Blick behalten.",
    "Track unfilled assignments, missing documents and tasks due before courses start.",
  ],
  adminDestination_topics: [
    "Themen, Werkzeuge und Sprachen für Kurse und Dozierendenprofile pflegen.",
    "Manage topics, tools and languages used in courses and lecturer profiles.",
  ],
  adminDestination_assignmentChanges: [
    "Änderungen an bestätigten Aufträgen prüfen und Entscheidungen festhalten.",
    "Review changes to confirmed assignments and record decisions.",
  ],
  adminDestination_contracts: [
    "Vertragsdokumente zuordnen und Bestätigungen nachverfolgen.",
    "Manage contract documents and track acknowledgements.",
  ],
  adminDestination_companies: [
    "Unternehmen, Ansprechpersonen, Klassen und interne Dozierende verwalten.",
    "Manage companies, contacts, classes and internal lecturers.",
  ],
  adminDestination_staffDirectory: [
    "Dozierendenprofile und fachliche Schwerpunkte einsehen.",
    "Browse lecturer profiles and areas of expertise.",
  ],
  adminDestination_adminAccounts: [
    "Konten einladen, Rollen zuweisen und Zugänge verwalten.",
    "Invite users, assign roles and manage account access.",
  ],
  adminDestination_platformFinance: [
    "Einnahmen, Rechnungen, Abrechnungsexporte und Kennzahlen der Plattform einsehen.",
    "Review platform revenue, invoices, accounting exports and analytics.",
  ],
  adminDestination_announcements: [
    "Portalweite Mitteilungen verfassen und veröffentlichen.",
    "Write and publish announcements for the portal.",
  ],
  assignmentExportMenu: ["Export und Planung", "Export and planning"],
  exportAssignmentView: [
    "Auftragsansicht exportieren",
    "Export assignment view",
  ],
  exportAssignmentViewHint: [
    "JSON-Kopie der sichtbaren Daten zum Nachlesen. Kein Importpaket.",
    "A JSON copy of the visible details for reference. It cannot be imported.",
  ],
  exportAssignmentPreparing: [
    "Die Auftragsansicht wird vorbereitet …",
    "Preparing the assignment view…",
  ],
  exportAssignmentReady: [
    "Die Auftragsansicht wurde zum Download bereitgestellt.",
    "The assignment view is ready to download.",
  ],
  exportAssignmentViewError: [
    "Die aktuelle Auftragsansicht konnte nicht exportiert werden.",
    "The current assignment view could not be exported.",
  ],
  adminPlatformJson: ["JSON-Import und -Export", "JSON import and export"],
  adminPlatformBranding: ["Plattformname & Logo", "Platform name & logo"],
  adminDestination_platformBranding: [
    "Plattformnamen, Kurzname, Akzentfarbe und Logo für das gesamte Portal ändern",
    "Change the platform name, short name, accent colour and logo across the portal",
  ],
  adminPlatformLms: ["LMS-Verfügbarkeit", "LMS availability"],
  adminDestination_platformLms: [
    "LMS-Funktionen für diese Plattform ein- oder ausschalten.",
    "Turn LMS features on or off for this platform.",
  ],
  adminPlatformJsonDescription: [
    "Datensätze und Vorlagen herunterladen, importieren und Änderungen prüfen.",
    "Download records and templates, import JSON and review planned changes.",
  ],
  adminSupportTickets: ["Supporttickets", "Support tickets"],
  adminDestination_supportTickets: [
    "Supportanfragen zuweisen und beantworten.",
    "Assign and respond to support requests.",
  ],
  adminFiles: ["Dateien", "Files"],
  adminDestination_files: [
    "Auftragsdateien und andere für dein Konto freigegebene Dokumente durchsuchen.",
    "Search job attachments and other documents available to your account.",
  ],
  adminDangerZone: ["Danger Zone", "Danger zone"],
  adminDestination_auditLog: [
    "Administrative Aktionen und Änderungen nachvollziehen.",
    "Review administrative actions and changes.",
  ],
  adminDestination_mailSettings: [
    "Mailversand konfigurieren und Zustellprobleme bearbeiten.",
    "Configure outgoing mail and resolve delivery failures.",
  ],
  assignmentCustomerSettings: [
    "Unternehmenssichtbarkeit",
    "Customer visibility",
  ],
  adminDestination_assignmentCustomerSettings: [
    "Freigabe von Unternehmen und Ansprechpersonen für Dozierende einstellen.",
    "Set when lecturers see the company and its contact details.",
  ],
  adminDestination_whiteLabel: [
    "Edition, Lizenz und Darstellung der Kundeninstallation verwalten.",
    "Manage the edition, licence and branding of a customer installation.",
  ],
  adminDestination_fullPlatformReset: [
    "Die gesamte Installation über den bestätigten Reset-Ablauf zurücksetzen.",
    "Reset the entire installation through the confirmed reset workflow.",
  ],
  adminOperations: ["Kursbetrieb", "Course operations"],
  adminOperationsDescription: [
    "Änderungsanträge, Themen und Tools",
    "Change requests, topics and tools",
  ],
  adminDirectory: ["Unternehmen & Personen", "Companies & people"],
  adminDirectoryDescription: [
    "Unternehmen, Dozierende und Benutzerkonten",
    "Companies, lecturers and user accounts",
  ],
  adminPlatform: ["Plattformbetrieb", "Platform operations"],
  adminPlatformDescription: [
    "Leitstand, Supporttickets, Ankündigungen und Systemeinstellungen",
    "Control Center, support tickets, announcements and system settings",
  ],
  adminAccounts: ["Benutzerkonten", "User accounts"],
  whiteLabel: ["White Label", "White Label"],
  mailSettings: ["E-Mail-Transport", "Mail transport"],
  settings: ["Einstellungen", "Settings"],
  personalSettings: ["Persönliche Einstellungen", "Personal settings"],
  login: ["Anmelden", "Sign in"],
  logout: ["Abmelden", "Sign out"],
  signOutFailed: [
    "Abmelden fehlgeschlagen. Versuche es erneut.",
    "Sign-out failed. Try again.",
  ],
  academyAdministration: ["Akademie verwalten", "Academy administration"],
  academySettings: ["Kontoeinstellungen", "Account settings"],
  email: ["E-Mail", "Email"],
  username: ["Benutzername", "Username"],
  password: ["Passwort", "Password"],
  authenticatorSettings: ["Authenticator-App", "Authenticator app"],
  authenticatorSetup: [
    "Authenticator-App einrichten",
    "Set up authenticator app",
  ],
  authenticatorVerifySignIn: ["Anmeldung bestätigen", "Verify sign-in"],
  authenticatorVerifyHint: [
    "Gib den aktuellen Code deiner Authenticator-App ein.",
    "Enter the current code from your authenticator app.",
  ],
  authenticatorConnect: [
    "Authenticator-App verbinden",
    "Connect authenticator app",
  ],
  authenticatorSetupHint: [
    "Verbinde eine Authenticator-App mit deinem Konto. Sie erzeugt nach der Passwortanmeldung den sechsstelligen Bestätigungscode.",
    "Connect an authenticator app to your account. It generates the six-digit code you need after signing in with your password.",
  ],
  authenticatorScan: [
    "Scanne den QR-Code mit deiner Authenticator-App und gib den angezeigten Code ein.",
    "Scan the QR code with your authenticator app and enter the code it displays.",
  ],
  authenticatorQr: [
    "QR-Code zum Verbinden der Authenticator-App",
    "QR code for connecting the authenticator app",
  ],
  authenticatorManualKey: ["Schlüssel manuell eingeben", "Enter key manually"],
  authenticatorDevice: ["Authenticator", "Authenticator"],
  authenticatorDeviceName: ["Portal-Authenticator", "Portal authenticator"],
  authenticatorDeviceNumber: [
    "Authenticator {{count}}",
    "Authenticator {{count}}",
  ],
  authenticatorCode: ["6-stelliger Code", "6-digit code"],
  authenticatorConfirm: ["Bestätigen", "Verify"],
  authenticatorConnected: [
    "Deine Authenticator-App ist verbunden.",
    "Your authenticator app is connected.",
  ],
  authenticatorOnline: [
    "Verbinde dich mit dem Internet, um deine Anmeldung zu bestätigen.",
    "Connect to the internet to verify your sign-in.",
  ],
  authenticatorSetupFailed: [
    "Die Authenticator-App konnte nicht verbunden werden. Versuche es erneut oder wende dich an die Administration.",
    "Could not connect the authenticator app. Try again or contact your administrator.",
  ],
  authenticatorCodeFailed: [
    "Der Code konnte nicht bestätigt werden. Gib den aktuellen Code deiner Authenticator-App ein.",
    "Could not verify the code. Enter the current code from your authenticator app.",
  ],
  forgot: ["Passwort vergessen?", "Forgot password?"],
  recover: ["Link anfordern", "Request reset link"],
  recoverSent: [
    "Wenn ein Konto existiert, erhältst du einen einmaligen Link zur Wiederherstellung. Er ist 24 Stunden gültig. Öffne ihn in diesem Browser.",
    "If an account exists, you will receive a single-use recovery link valid for 24 hours. Open it in this browser.",
  ],
  invitationOnly: [
    "Willkommen bei {{academy}}. Melde dich mit deinem eingeladenen Konto an.",
    "Welcome to {{academy}}. Sign in with your invited account.",
  ],
  invitationNote: [
    "Der Zugang erfolgt ausschließlich per Einladung.",
    "Access is by invitation only.",
  ],
  loginFailed: [
    "Anmeldung nicht möglich. Bitte prüfe deine Zugangsdaten.",
    "Unable to sign in. Check your credentials.",
  ],
  loginRateLimited: [
    "Zu viele Anmeldeversuche. Bitte warte einige Minuten und versuche es erneut.",
    "Too many sign-in attempts. Wait a few minutes before trying again.",
  ],
  loginUnavailable: [
    "Die Anmeldung ist vorübergehend nicht verfügbar. Bitte versuche es erneut.",
    "Sign-in is temporarily unavailable. Please try again.",
  ],
  save: ["Speichern", "Save"],
  saving: ["Wird gespeichert …", "Saving …"],
  saved: ["Gespeichert.", "Saved."],
  cancel: ["Abbrechen", "Cancel"],
  close: ["Schließen", "Close"],
  back: ["Zurück", "Back"],
  loading: ["Wird geladen …", "Loading …"],
  error: [
    "Die Anfrage konnte nicht abgeschlossen werden. Bitte erneut versuchen.",
    "The request could not be completed. Please try again.",
  ],
  readRequestNumber: ["Anfrage-Nr. {{id}}", "Request ID {{id}}"],
  readForbidden: [
    "Zugriff abgelehnt ({{code}}). Prüfe dein Konto und die Freigabe. Melde den Fehler dem Support, wenn du Zugriff haben solltest.",
    "Access denied ({{code}}). Check your account and permissions. Contact support if you should have access.",
  ],
  readSession: [
    "Anmeldung nicht mehr gültig ({{code}}). Melde dich erneut an.",
    "Your session has expired ({{code}}). Sign in again.",
  ],
  readBusy: [
    "Zu viele Anfragen ({{code}}). Warte kurz, bevor du es erneut versuchst.",
    "Too many requests ({{code}}). Wait before trying again.",
  ],
  readTimeout: [
    "Zeitüberschreitung beim Laden ({{code}}). Prüfe die Verbindung und lade erneut.",
    "Loading timed out ({{code}}). Check your connection and retry.",
  ],
  readService: [
    "Dienst vorübergehend nicht erreichbar ({{code}}). Lade die Ansicht erneut. Bereits hochgeladene Dateien nicht erneut senden.",
    "Service temporarily unavailable ({{code}}). Reload the view. Do not resubmit uploaded files.",
  ],
  nextPageUnavailable: [
    "Weitere Ergebnisse konnten gerade nicht geladen werden.",
    "More results could not be loaded right now.",
  ],
  retryNextPage: [
    "Weitere Ergebnisse erneut laden",
    "Retry loading more results",
  ],
  retry: ["Erneut versuchen", "Try again"],
  routeLoadFailed: [
    "Seite konnte nicht geladen werden",
    "This page could not load",
  ],
  routeLoadRetryHint: [
    "Lade neu oder öffne die Übersicht.",
    "Reload or open the overview.",
  ],
  routeLoadHome: ["Zur Übersicht", "Back to overview"],
  offline: [
    "Du bist offline. Für aktuelle Daten und Änderungen ist eine Verbindung erforderlich.",
    "You are offline. A connection is required for current data and changes.",
  ],
  notConfigured: [
    "Die Verbindung zum Portal ist noch nicht eingerichtet.",
    "The portal connection has not been configured yet.",
  ],
  setupHint: [
    "Für diese Installation fehlen die öffentlichen Supabase-Verbindungsdaten. Die Einrichtung ist im README beschrieben.",
    "This installation needs public Supabase connection settings. See the README for setup.",
  ],
  theme: ["Farbschema", "Theme"],
  light: ["Hell", "Light"],
  dark: ["Dunkel", "Dark"],
  system: ["System", "System"],
  language: ["Sprache", "Language"],
  search: ["Stellen durchsuchen", "Search jobs"],
  all: ["Alle", "All"],
  online: ["Online", "Online"],
  onsite: ["Vor Ort", "On site"],
  hybrid: ["Hybrid", "Hybrid"],
  mixed: ["Gemischte Durchführung", "Mixed delivery"],
  published: ["Offen", "Open"],
  filled: ["Vergeben", "Filled"],
  draft: ["Entwurf", "Draft"],
  archived: ["Archiviert", "Archived"],
  noJobs: [
    "Hier ist Raum für neue Möglichkeiten.",
    "Room for new opportunities.",
  ],
  noJobsHint: [
    "Aktuell passen keine Stellen zu deinen Filtern. Passe deine Suche an oder schau später wieder vorbei.",
    "No jobs match your filters. Adjust your search or check back later.",
  ],
  details: ["Details ansehen", "View details"],
  claim: ["Auftrag übernehmen", "Claim now"],
  claiming: ["Wird verbindlich geprüft …", "Confirming your claim …"],
  confirmed: [
    "Dein Auftrag ist bestätigt. Alle Termine sind reserviert.",
    "Your assignment is confirmed. All sessions are reserved.",
  ],
  claim_filled: [
    "Dieser Auftrag wurde bereits vergeben.",
    "This job has already been filled.",
  ],
  claim_conflict: [
    "Mindestens ein Termin überschneidet sich mit deinem Kalender.",
    "At least one session overlaps with your calendar.",
  ],
  claimAvailabilityUnavailable: [
    "Die Verfügbarkeit für diesen Auftrag konnte nicht geprüft werden.",
    "Availability for this job could not be checked.",
  ],
  retryClaimAvailability: [
    "Verfügbarkeit erneut prüfen",
    "Check availability again",
  ],
  claim_not_eligible: [
    "Dieser Auftrag steht deinem Konto nicht zur Übernahme zur Verfügung.",
    "This offer is not available for your account to claim.",
  ],
  claim_prerequisite_missing: [
    "Für diese Unterrichtstermine fehlt ein gültiger persönlicher Vertrag oder ein freigegebener Lebenslauf.",
    "A personal agreement covering these sessions or an approved CV is missing.",
  ],
  claim_quote_unavailable: [
    "Für dein Konto konnte kein Honorar ermittelt werden.",
    "Compensation could not be calculated for your account.",
  ],
  claim_terms_changed: [
    "Die Konditionen wurden geändert. Lade die Stelle neu und prüfe sie erneut.",
    "The terms have changed. Reload this job and review it again.",
  ],
  claim_unavailable: [
    "Dieser Auftrag ist derzeit nicht verfügbar.",
    "This job is currently unavailable.",
  ],
  terms: ["Konditionen", "Terms"],
  acceptTerms: ["Konditionen akzeptieren", "Accept the terms"],
  claimHelp: [
    "Der Server prüft Vertrag und Termine. Die Bestätigung reserviert den gesamten Block.",
    "The server checks the agreement and dates. Confirmation reserves the entire block.",
  ],
  sessions: ["Termine", "Sessions"],
  assignedSessions: ["Meine zugewiesenen Termine", "My assigned sessions"],
  customer: ["Unternehmen", "Company"],
  rate: ["Honorar", "Fee"],
  total: ["Gesamtvergütung", "Total compensation"],
  per_day: ["pro Tag", "per day"],
  per_hour: ["pro Stunde", "per hour"],
  per_teaching_unit: ["pro Unterrichtseinheit", "per teaching unit"],
  fixed_total: ["pauschal", "fixed total"],
  timezone: ["Zeitzone", "Time zone"],
  commonTimeZones: ["Häufige Zeitzonen", "Common time zones"],
  otherTimeZones: ["Weitere Zeitzonen", "Other time zones"],
  chooseTimeZone: ["Zeitzone auswählen", "Choose a time zone"],
  profileTimeZoneHint: [
    "Standard für deinen Kalender, die Terminübersicht und Benachrichtigungszeiten.",
    "Default for your calendar, schedule preview and notification timestamps.",
  ],
  delivery: ["Durchführung", "Delivery"],
  expertise: ["Expertise", "Expertise"],
  requirements: ["Themen des Auftrags", "Assignment topics"],
  noRequirements: [
    "Für diesen Auftrag sind keine Themen hinterlegt.",
    "No topics have been recorded for this assignment.",
  ],
  myAssignments: ["Meine Aufträge", "My assignments"],
  openJobs: ["Offene Stellen", "Open jobs"],
  nextSessions: ["Deine nächsten Termine", "Your next sessions"],
  noSessions: ["Noch keine bestätigten Termine.", "No confirmed sessions yet."],
  greeting: ["Schön, dass du da bist, {{name}}.", "Good to see you, {{name}}."],
  today: ["Heute", "Today"],
  displayName: ["Anzeigename", "Display name"],
  accountSettings: ["Zugangsdaten", "Account credentials"],
  currentEmail: ["Aktuelle E-Mail-Adresse", "Current email address"],
  newEmail: ["Neue E-Mail-Adresse", "New email address"],
  changeEmail: ["E-Mail-Adresse ändern", "Change email address"],
  emailChangeInvalid: [
    "Gib eine gültige neue E-Mail-Adresse ein.",
    "Enter a valid new email address.",
  ],
  emailChangePending: [
    "Die Änderung wurde angefordert. Bitte bestätige sie über die E-Mails an deine bisherige und neue Adresse. Bis dahin gilt deine bisherige Adresse.",
    "The change was requested. Confirm it using the emails sent to your current and new addresses. Your current address remains active until then.",
  ],
  emailChangeSaved: [
    "Deine E-Mail-Adresse wurde geändert.",
    "Your email address was changed.",
  ],
  accountNameHelp: [
    "Deinen Anzeigenamen änderst du im Profil. Die Anmeldung erfolgt mit deiner E-Mail-Adresse.",
    "Change your display name in your profile. Sign in with your email address.",
  ],
  manageExpertise: [
    "Expertise-Labels hinzufügen und verwalten",
    "Add and manage expertise labels",
  ],
  biography: ["Über mich", "About me"],
  phone: ["Telefon", "Phone"],
  saveProfile: ["Profil speichern", "Save profile"],
  expertiseHelp: [
    "Wähle IT und Informatik, Business und Wirtschaft oder Sonstige Themen. Ein passender Themenbereich genügt für die Übernahme. Einzelne Fachthemen kannst du zusätzlich angeben.",
    "Choose IT and Computing, Business and Economics or Other Subjects. One matching subject area is enough to claim a job. You can also list individual topics.",
  ],
  selfDeclaredExpertise: ["Als Expertise angegeben", "Declared expertise"],
  verified: ["Verifiziert", "Verified"],
  unverified: ["Noch nicht verifiziert", "Not verified yet"],
  profileMissing: [
    "Dein Profil ist noch nicht freigeschaltet. Bitte kontaktiere die Verwaltung.",
    "Your profile is not active yet. Please contact management.",
  ],
  calendarTools: ["Kalenderfunktionen", "Calendar tools"],
  privateNote: [
    "Private Termine sind nur für dich sichtbar. Bestätigte Aufträge werden automatisch eingetragen.",
    "Private appointments are visible only to you. Confirmed assignments appear automatically.",
  ],
  addEvent: ["Privaten Termin hinzufügen", "Add private appointment"],
  title: ["Titel", "Title"],
  start: ["Beginn", "Start"],
  end: ["Ende", "End"],
  saveEvent: ["Termin speichern", "Save appointment"],
  deleteEvent: ["Privaten Termin löschen", "Delete private appointment"],
  eventSaved: ["Termin gespeichert.", "Appointment saved."],
  eventDeleted: ["Termin gelöscht.", "Appointment deleted."],
  eventHelp: [
    "Dieser Termin blockiert deine Verfügbarkeit für neue Aufträge.",
    "This appointment blocks your availability for new assignments.",
  ],
  invalidTime: [
    "Bitte wähle einen eindeutigen Beginn und ein späteres Ende. Prüfe Zeitzone und Zeitumstellung.",
    "Choose an unambiguous start and a later end. Check the time zone and daylight saving transition.",
  ],
  createJob: ["Auftrag anlegen", "Create assignment"],
  adminIntro: [
    "Veröffentliche vollständige Lehrblöcke mit klaren Terminen und Konditionen.",
    "Publish complete teaching blocks with clear sessions and terms.",
  ],
  description: ["Beschreibung", "Description"],
  expandDescription: ["Gesamte Beschreibung anzeigen", "Show full description"],
  collapseDescription: ["Beschreibung einklappen", "Collapse description"],
  currency: ["Währung", "Currency"],
  unit: ["Einheit", "Rate unit"],
  newSession: ["Termin ergänzen", "Add session"],
  remove: ["Entfernen", "Remove"],
  publish: ["Sofort veröffentlichen", "Publish immediately"],
  amount: ["Honorar", "Fee"],
  status: ["Status", "Status"],
  luminoviaUserId: accountIdentifierLabels,
  noAccess: [
    "Für diesen Bereich fehlt dir die Berechtigung.",
    "You do not have permission to access this area.",
  ],
  newPassword: ["Neues Passwort", "New password"],
  setPassword: ["Passwort festlegen", "Set password"],
  passwordHint: [
    "Mindestens 8 Zeichen mit Groß- und Kleinbuchstaben, einer Zahl und einem Sonderzeichen.",
    "At least 8 characters with upper and lower case letters, a number, and a symbol.",
  ],
  passwordSaved: [
    "Dein Passwort wurde gespeichert.",
    "Your password was saved.",
  ],
  initialPasswordHint: [
    "Lege ein eigenes Passwort fest, bevor du Kurse und weitere Portalbereiche öffnest. Verwende mindestens 8 Zeichen mit Groß- und Kleinbuchstaben, einer Zahl und einem Sonderzeichen.",
    "Choose your own password before opening courses or other portal areas. Use at least 8 characters with upper and lower case letters, a number and a symbol.",
  ],
  notifications: ["Benachrichtigungen", "Notifications"],
  markRead: ["Als gelesen markieren", "Mark as read"],
  menu: ["Menü", "Menu"],
  skip: ["Zum Inhalt springen", "Skip to content"],
  viewCalendar: ["Zum Kalender", "Open calendar"],
  invalidForm: [
    "Bitte prüfe die markierten Felder.",
    "Please check the highlighted fields.",
  ],
  required: ["Dieses Feld wird benötigt.", "This field is required."],
  updatedApp: [
    "Eine neue Version ist verfügbar.",
    "A new version is available.",
  ],
  updateReadyToReload: [
    "Die neue Version ist bereit. Speichere deine Änderungen, bevor du diese Seite neu lädst.",
    "The new version is ready. Save your changes before reloading this page.",
  ],
  updatingApp: [
    "Die neue Version wird aktiviert …",
    "Activating the new version …",
  ],
  updateAppFailed: [
    "Die Aktualisierung konnte nicht abgeschlossen werden. Bitte versuche es erneut.",
    "The update could not be completed. Please try again.",
  ],
  update: ["Jetzt aktualisieren", "Update now"],
  later: ["Später", "Later"],
  notFound: [
    "Diese Seite wurde nicht gefunden.",
    "This page could not be found.",
  ],
  notFoundDescription: [
    "Der Link ist möglicherweise veraltet oder die Seite ist für dein Konto nicht verfügbar. Öffne die Übersicht oder nutze die Hilfe.",
    "The link may be out of date or the page may not be available to your account. Open the overview or use the help guide.",
  ],
  notFoundHelp: ["Hilfe öffnen", "Open help"],
  goHome: ["Zur Übersicht", "Go to overview"],
  fullPlatformReset: ["Vollreset", "Full reset"],
  resetFilters: ["Filter zurücksetzen", "Reset filters"],
  minRate: ["Mindesthonorar", "Minimum fee"],
  dateFrom: ["Ab Datum", "From date"],
  dateTo: ["Bis Datum", "To date"],
  minTotal: ["Mindestgesamtvergütung", "Minimum total"],
  topic: ["Thema / Tool / Sprache", "Topic / tool / language"],
  claimDeadline: ["Übernahme möglich bis", "Claim deadline"],
  termsVersion: ["Konditionsversion", "Terms version"],
  termsSnapshot: ["Akzeptierte Konditionen", "Accepted terms"],
  totalHint: [
    "Originalwährung; keine Umrechnung. Der Gesamtbetrag ist das verbindliche Angebot für den Block.",
    "Original currency; no conversion. The total is the binding offer for this block.",
  ],
  courseTakeoverRequirements: [
    "Für die Übernahme brauchst du einen gültigen persönlichen Vertrag, einen freigegebenen Lebenslauf und freie Kurstermine.",
    "To claim, you need a valid personal agreement, an approved CV and no schedule conflicts.",
  ],
  safeLogin: ["Ein Konto. Dein Lehralltag.", "One account. Your teaching day."],
  loginStory: [
    "Aufträge entdecken, Wissen einbringen und gemeinsam etwas bewegen.",
    "Discover opportunities, contribute your expertise and make a difference together.",
  ],
  validation: ["Bitte prüfe deine Eingaben.", "Please check your input."],
  assignment: ["Auftrag", "Assignment"],
  privateEvent: ["Privater Termin", "Private appointment"],
  copyright: ["Training & Consulting", "Training & Consulting"],
  collapse: ["Navigation einklappen", "Collapse navigation"],
  expand: ["Navigation ausklappen", "Expand navigation"],
  uiPreferenceNotSaved: [
    "Oberflächeneinstellung nicht im Konto gespeichert.",
    "Interface setting was not saved to your account.",
  ],
  accountLanguage: ["Standardsprache", "Default language"],
  accountLanguageHelp: [
    "Diese Sprache gilt für dein Konto, auch wenn du dich auf einem anderen Gerät anmeldest.",
    "Your account uses this language, including when you sign in on another device.",
  ],
  accountLanguageSave: ["Sprache speichern", "Save language"],
  accountLanguageSaved: [
    "Standardsprache im Konto gespeichert.",
    "Default language saved to your account.",
  ],
};
// Static UI resources use the namespace's shared interpolation and pluralization contract.
// Authored content is separate from these i18next interface strings.
const de = Object.fromEntries(Object.entries(pairs).map(([k, v]) => [k, v[0]]));
const en = Object.fromEntries(Object.entries(pairs).map(([k, v]) => [k, v[1]]));
const saved = readPreference("language");
const language = isAccountLanguage(saved)
  ? saved
  : saved === "de-CH"
    ? "de"
    : installationBrand.defaultLanguage;
if (saved === "de-CH") writePreference("language", language);

document.documentElement.lang = language;
void i18n.use(initReactI18next).init({
  resources: {
    de: { translation: de },
    en: { translation: en },
  },
  lng: language,
  fallbackLng: "en",
  interpolation: {
    escapeValue: false,
    defaultVariables: { academy: installationBrand.name },
  },
});
i18n.on("languageChanged", (language) => {
  writePreference("language", language);
  document.documentElement.lang = language;
});

/** Synchronize i18next default interpolation variables with the active platform brand name. */
export function setI18nBrandName(name: string) {
  const value = name.trim() || installationBrand.name;
  if (i18n.options.interpolation) {
    i18n.options.interpolation.defaultVariables = {
      ...i18n.options.interpolation.defaultVariables,
      academy: value,
    };
  }
  const interpolatorOptions = (
    i18n.services?.interpolator as
      { options?: { defaultVariables?: Record<string, unknown> } } | undefined
  )?.options;
  if (interpolatorOptions) {
    interpolatorOptions.defaultVariables = {
      ...interpolatorOptions.defaultVariables,
      academy: value,
    };
  }
}

export default i18n;
