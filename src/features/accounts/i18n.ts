/**
 * DE/EN UI resources for the accounts namespace. Module import registers these strings with
 * i18next; authored business content is not translated.
 */
import i18n, { accountIdentifierLabels } from "../../lib/i18n";
// Static UI resources use the namespace's shared interpolation and pluralization contract.
// Authored content is separate from these i18next interface strings.
const de = {
  conversionOrganisation:
    "Wähle die Organisation für das Unternehmenskonto. Rollen und Organisationszugriff werden gemeinsam gespeichert.",
  createTitle: "Benutzerkonto erstellen",
  creating: "Konto wird erstellt …",
  createHint:
    "Lege einen eigenen Zugang mit Rolle und Startpasswort an. Das Passwort benötigt mindestens 8 Zeichen, Groß- und Kleinbuchstaben, eine Zahl und ein Sonderzeichen. Wenn der Mailversand eingerichtet ist, fordert das Portal eine Zugangsmail an. Teile das Startpasswort persönlich mit. Die Person kann es anschließend ändern.",
  initialPassword: "Startpasswort (mindestens 8 Zeichen)",
  createError:
    "Das Konto wurde nicht bestätigt. Prüfe Berechtigung, Organisation und ob diese E-Mail-Adresse bereits vergeben ist.",
  creationInProgress:
    "Diese Kontoerstellung wird noch abgeschlossen. Warte kurz und versuche es erneut; derselbe Schlüssel verhindert doppelte Konten.",
  creationUnconfirmed:
    "Die Kontoerstellung konnte nicht bestätigt werden. Lass die Angaben unverändert und versuche es erneut.",
  creationPermissionRequired:
    "Die gewählte Rolle oder Firmenzuordnung ist nicht freigegeben. Prüfe deine Berechtigung sowie das ausgewählte Unternehmen und gegebenenfalls die Klasse.",
  creationInvalid:
    "Die Kontodaten wurden nicht akzeptiert. Prüfe Anzeigename, E-Mail, Startpasswort und gegebenenfalls die Firmenzuordnung.",
  creationUnavailable:
    "Der Kontodienst ist derzeit nicht erreichbar. Lass die Angaben unverändert und versuche es später erneut.",
  created: "Benutzerkonto wurde erstellt.",
  accessEmailRequested: "Die Zugangsmail wurde zum Versand angefordert.",
  accessEmailFailed:
    "Die Zugangsmail konnte nicht angefordert werden. Das Konto wurde erstellt. Der Zugang kann über Passwort vergessen eingerichtet werden.",
  openCreated: "Benutzerkonto öffnen",
  publicProfileUnavailable:
    "Das öffentliche Profil ist derzeit nicht verfügbar. Die berechtigte Kontoverwaltung bleibt möglich.",
  profileLanguage: "Anzeigesprache",
  profileSaveFailed:
    "Profil konnte nicht gespeichert werden. Prüfe die Eingaben und versuche es erneut.",
  profileConflict:
    "Das Profil wurde zwischenzeitlich geändert. Lade den aktuellen Stand und prüfe deine Änderungen vor dem Speichern.",
  profileReload: "Aktuellen Profilstand laden",
  profileReloadFailed:
    "Der aktuelle Profilstand konnte nicht geladen werden. Deine Änderungen bleiben im Formular erhalten.",
  profileReloaded:
    "Aktueller Profilstand geladen. Deine Änderungen sind im Formular erhalten.",
  editProfile: "Profil bearbeiten",
  editAccess: "Rollen und Zugriffe bearbeiten",
  manageEvidence: "Qualifikationen und Nachweise",
  statusHint:
    "Die Änderung wird erst nach Serverbestätigung wirksam. Aufträge und vereinbarte Honorare bleiben erhalten.",
  statusChanged:
    "Der Kontostatus wurde inzwischen geändert. Schließe den Dialog und wähle die gewünschte Aktion erneut.",
  confirmStatus: "Kontostatus bestätigen",
  title: "Konten & Zugänge",
  invited:
    "Die Einladung wurde versandt und der Zugang mit der gewählten Rolle angelegt.",
  alreadyInvited:
    "Die Einladung wurde bereits versandt. Es wurde keine weitere E-Mail gesendet.",
  accountDetails: "Kontodetails",
  profileTab: "Profil",
  expertiseTab: "Person & Expertise",
  viewProfile: "Profil ansehen",
  manageContracts: "Verträge verwalten",
  manageCompany: "Unternehmen verwalten",
  participantProfileShared:
    "Das gemeinsame Kontoprofil wird von der Verwaltung gepflegt. Die Kurszuweisungen und die Firmenreferenz kannst du hier bearbeiten.",
  hint: "Eigene Konten, nachvollziehbare Rollen und klar zugeordnete Unternehmen.",
  search: "Konten suchen",
  searchHint: "Name, E-Mail oder vollständige Luminovia-ID",
  backToAccountSearch: "Zur Kontensuche",
  searchEmpty: "Keine passenden Konten gefunden.",
  roles: "Rollen bearbeiten",
  rolesConflict:
    "Die Rollen wurden inzwischen geändert. Lade den aktuellen Stand, bevor du speicherst.",
  rolesReload: "Aktuelle Rollen laden",
  rolesReloaded:
    "Aktuelle Rollen geladen. Prüfe deine Auswahl vor dem Speichern.",
  rolesReloadFailed: "Die aktuellen Rollen konnten nicht geladen werden.",
  ownRoles: "Meine Rollen",
  ownRoleHint:
    "Du kannst mehrere Rollen für dein Konto kombinieren. Wähle für die Unternehmensrolle ein Unternehmen aus.",
  relinquishAdmin:
    "Wenn du deine Administrationsrolle entfernst, enden ihre Berechtigungen sofort. Ein anderes Konto mit Administrationsrechten oder Plattformleitung kann sie dir wieder zuweisen.",
  lastAdminProtected:
    "Mindestens ein anderes aktives Konto mit Administrationsrechten oder Plattformleitung muss bestehen, bevor du deine Administrationsrolle entfernen kannst.",
  activeTeachingProtected:
    "Schließe deine aktiven Lehraufträge ab oder übergib sie, bevor du deine letzte Dozierendenrolle entfernst.",
  ownProfileExpertise: "Mein Profil und meine Expertise",
  ownContracts: "Meine Verträge",
  save: "Rollen speichern",
  confirm: "Rollen für {{name}} ändern?",
  confirmHint:
    "Die Änderungen gelten sofort für neue API-Anfragen. Bestehende Aufträge und Honorare bleiben erhalten.",
  saved: "Rollen wurden gespeichert.",
  denied:
    "Für die Kontoverwaltung sind aktuelle Verwaltungsrechte erforderlich.",
  error:
    "Die Änderung konnte nicht bestätigt werden. Bitte Berechtigungen und Verbindung prüfen.",
  self: "Eigener Zugang",
  owner: "Plattformleitung",
  admin: "Administration",
  management: "Plattformmanagement",
  senior_lecturer: "Senior-Dozent:in",
  lecturer: "Dozent:in",
  client: "Unternehmen",
  participant: "Kursteilnehmer:in",
  guest: "Gast",
  role: "Kontorolle",
  chooseRole: "Rolle auswählen",
  roleScope: {
    owner: "Plattform verwalten und berechtigte Konten administrieren.",
    admin: "Konten und Portal verwalten und freigegebene Vorgänge prüfen.",
    management:
      "Kurse und Aufträge organisieren und berechtigte Vorgänge bearbeiten.",
    lecturer:
      "Berechtigte Lehraufträge übernehmen, eigene Kurse betreuen und eigene Rechnungen einreichen.",
    senior_lecturer:
      "Lehraufträge und eigene Rechnungen verwalten sowie freigegebene Aufgaben für Senior-Dozierende übernehmen.",
    client:
      "Kursanfragen und Teilnehmende der zugeordneten Organisation verwalten.",
    participant:
      "An eingeschriebenen Kursen teilnehmen und die eigenen Lerninhalte nutzen.",
    guest: "Das eigene Profil und persönliche Einstellungen öffnen.",
  },
  organisation: "Zugeordnetes Unternehmen",
  organisationHint:
    "Die Unternehmensrolle gilt für die zugeordneten Organisationen.",
  organisationAdmin:
    "Für die Zuordnung eines Unternehmens sind aktuelle Verwaltungsrechte erforderlich.",
  searchOrganisations: "Organisationen suchen",
  noOrganisationMemberships:
    "Dieses Konto ist noch keiner Organisation zugeordnet.",
  choose: "Organisation wählen",
  organisationSelectionLoading: "Die verfügbaren Unternehmen werden geprüft.",
  organisationSelectionUnavailable:
    "Das ausgewählte Unternehmen ist nicht mehr verfügbar. Bitte wähle eine Organisation.",
  newOrganisation: "Neue Organisation anlegen",
  newOrganisationName: "Name der Organisation",
  newOrganisationSaved: "Unternehmensprofil „{{name}}“ gespeichert.",
  newOrganisationHint:
    "Das Unternehmensprofil wird vor dem Konto angelegt und automatisch zugeordnet. Bei einem Fehler kannst du denselben Vorgang erneut versuchen.",
  newOrganisationError:
    "Das Unternehmensprofil konnte nicht angelegt werden. Prüfe deine Berechtigung und versuche es erneut.",
  newOrganisationWithAccount: "Unternehmen mit Zugang anlegen",
  addOrganisationAccount: "Unternehmenskonto hinzufügen",
  clientLink: "Organisation zuordnen",
  clientUnlink: "Organisationszugriff entziehen",
  clientLinked: "Organisationszugriff wurde aktualisiert.",
  invite: "Konto einladen",
  inviteHint:
    "Jede Person erhält einen eigenen Zugang und setzt ihr eigenes Passwort. Einladungen werden nur nach Serverbestätigung als gesendet angezeigt.",
  previous: "Zurück",
  next: "Weiter",
  count: "{{count}} Konten",
  roleHint:
    "Wähle alle Rollen aus, die dieses Konto benötigt. Organisationszugriff und Kurseinschreibungen werden separat vergeben.",
  protected:
    "Dieser Zugang ist vor Rollenänderungen durch dein Konto geschützt.",
  api: "API-Referenz",
  apiHint:
    "Anmeldung erfolgt über Supabase Auth. Konten, Rollen und Einladungen sind über die versionierte Account-API nutzbar; weitere Fachfunktionen über die dokumentierten Datenbank-RPCs.",
  active: "Aktiv",
  userId: accountIdentifierLabels[0],
  inactive: "Gesperrt",
};
const en: typeof de = {
  conversionOrganisation:
    "Choose this company account’s organisation. Its role and organisation access are saved together.",
  createTitle: "Create user account",
  creating: "Creating account …",
  createHint:
    "Create an individual login with a role and initial password. Passwords need at least 8 characters, uppercase and lowercase letters, a number, and a symbol. When email is configured, the portal requests an access email. Share the initial password personally. The person can change it afterwards.",
  initialPassword: "Initial password (at least 8 characters)",
  createError:
    "Account creation was not confirmed. Check your permission, organisation and whether this email address is already registered.",
  creationInProgress:
    "This account request is still being finalized. Wait a moment and retry; the same request key prevents duplicate accounts.",
  creationUnconfirmed:
    "Account creation could not be confirmed. Keep the details unchanged and try again.",
  creationPermissionRequired:
    "The selected role or company placement is not authorised. Check your permissions and the selected company and class, if applicable.",
  creationInvalid:
    "The account details were not accepted. Check the display name, email, initial password and any company placement.",
  creationUnavailable:
    "The account service is currently unavailable. Keep the details unchanged and try again later.",
  created: "User account created.",
  accessEmailRequested: "The access email was requested.",
  accessEmailFailed:
    "The access email could not be requested. The account was created. Use Forgot password to set up access.",
  openCreated: "Open user account",
  publicProfileUnavailable:
    "The public profile is currently unavailable. Authorized account management remains available.",
  profileLanguage: "Display language",
  profileSaveFailed:
    "The profile could not be saved. Check the entries and try again.",
  profileConflict:
    "The profile changed while you were editing. Load the current version and review your changes before saving.",
  profileReload: "Load current profile",
  profileReloadFailed:
    "The current profile could not be loaded. Your changes remain in the form.",
  profileReloaded:
    "The current profile is loaded. Your edits remain in the form.",
  editProfile: "Edit profile",
  editAccess: "Edit roles and access",
  manageEvidence: "Qualifications and evidence",
  statusHint:
    "The change takes effect only after server confirmation. Assignments and agreed fees are retained.",
  statusChanged:
    "The account status changed. Close this dialog and choose the action again.",
  confirmStatus: "Confirm account status",
  title: "Accounts & access",
  invited:
    "The invitation was sent and access was created with the selected role.",
  alreadyInvited:
    "The invitation was already sent. No additional email was sent.",
  accountDetails: "Account details",
  profileTab: "Profile",
  expertiseTab: "Person & expertise",
  viewProfile: "View profile",
  manageContracts: "Manage contracts",
  manageCompany: "Manage companies",
  participantProfileShared:
    "Staff manage the shared account profile. You can edit course assignments and the company reference here.",
  hint: "Individual accounts, audited roles and clearly assigned companies.",
  search: "Search accounts",
  searchHint: "Name, email or full Luminovia ID",
  backToAccountSearch: "Back to account search",
  searchEmpty: "No matching accounts found.",
  roles: "Edit roles",
  rolesConflict: "The roles changed. Load the current role set before saving.",
  rolesReload: "Load current roles",
  rolesReloaded: "Current roles loaded. Review your selection before saving.",
  rolesReloadFailed: "The current roles could not be loaded.",
  ownRoles: "My roles",
  ownRoleHint:
    "You can combine multiple roles on your account. Choose a company when adding the company role.",
  relinquishAdmin:
    "Removing your administrator role ends its permissions immediately. Another administrator or owner can assign it to you again.",
  lastAdminProtected:
    "At least one other active administrator or owner must remain before you can remove your administrator role.",
  activeTeachingProtected:
    "Complete or transfer active teaching assignments before removing your last teaching role.",
  ownProfileExpertise: "My profile and expertise",
  ownContracts: "My contracts",
  save: "Save roles",
  confirm: "Change roles for {{name}}?",
  confirmHint:
    "Changes apply immediately to new API requests. Existing assignments and agreed fees remain intact.",
  saved: "Roles saved.",
  denied: "Account administration requires current management capability.",
  error:
    "The change could not be confirmed. Check your permissions and connection.",
  self: "Your account",
  owner: "Platform leadership",
  admin: "Administration",
  management: "Platform management",
  senior_lecturer: "Senior lecturer",
  lecturer: "Lecturer",
  client: "Company",
  participant: "Course participant",
  guest: "Guest",
  role: "Account role",
  chooseRole: "Select a role",
  roleScope: {
    owner: "Manage the platform and administer eligible accounts.",
    admin: "Manage accounts and the portal, and review authorized work.",
    management: "Organize courses and assignments, and handle authorized work.",
    lecturer:
      "Accept eligible teaching assignments, run your own courses and submit your own invoices.",
    senior_lecturer:
      "Manage teaching assignments and your own invoices, and carry out authorized senior lecturer duties.",
    client: "Manage course requests and participants for linked organisations.",
    participant:
      "Take part in courses you are enrolled in and use your own learning materials.",
    guest: "Open your own profile and personal settings.",
  },
  organisation: "Linked company",
  organisationHint: "The company role applies to linked organisations.",
  organisationAdmin:
    "Linking a company requires current management permission.",
  searchOrganisations: "Search organisations",
  noOrganisationMemberships:
    "This account has no organisation assignments yet.",
  choose: "Choose organisation",
  organisationSelectionLoading: "Checking which companies are available.",
  organisationSelectionUnavailable:
    "The selected company is no longer available. Choose an organisation.",
  newOrganisation: "Create new organisation",
  newOrganisationName: "Organisation name",
  newOrganisationSaved: "Company profile “{{name}}” saved.",
  newOrganisationHint:
    "The company profile is created first and linked automatically. If an error occurs, you can retry the same request.",
  newOrganisationError:
    "The company profile could not be created. Check your access and try again.",
  newOrganisationWithAccount: "Create company with an account",
  addOrganisationAccount: "Add company account",
  clientLink: "Assign organisation",
  clientUnlink: "Revoke organisation access",
  clientLinked: "Organisation access updated.",
  invite: "Invite account",
  inviteHint:
    "Each person receives an individual account and sets their own password. An invitation is shown as sent only after server confirmation.",
  previous: "Previous",
  next: "Next",
  count: "{{count}} accounts",
  roleHint:
    "Select each role this account needs. Organisation access and course enrolment are granted separately.",
  protected: "This account is protected from role changes by your account.",
  api: "API reference",
  apiHint:
    "Sign in through Supabase Auth. Accounts, roles and invitations are available through the versioned Account API; other domain features use the documented database RPCs.",
  active: "Active",
  userId: accountIdentifierLabels[1],
  inactive: "Suspended",
};
i18n.addResourceBundle("de", "accounts", de);
i18n.addResourceBundle("en", "accounts", en);
