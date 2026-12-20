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
  accountControls: "Konto verwalten",
  closeEvidence: "Nachweise schließen",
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
  apiAccessTab: "API-Zugriff",
  apiOwnAccess: "Mein API-Zugriff",
  apiIntro:
    "Verwalte befristete API-Tokens für die Kurs- und Auftragsplanung dieses Kontos.",
  apiConnection: "Verbindung und API-Dokumentation",
  apiConnectionHint:
    "Sende das Token vom Server aus im Authorization-Header als Bearer-Token.",
  apiOpenApi: "OpenAPI-Definition öffnen",
  apiGrantTitle: "API-Berechtigungen",
  apiGrantHint:
    "Neue Tokens erhalten ausgewählte Rechte aus dieser Liste. Wenn du Rechte entfernst, werden Tokens mit diesen Rechten widerrufen.",
  apiGrantLegend: "Für das Konto freigegebene Rechte",
  apiPlanningRead: "Kurse, Kursvorlagen und Aufträge lesen",
  apiPlanningWrite:
    "Änderungen an Kursen, Kursvorlagen und Aufträgen prüfen und anwenden",
  apiSaveGrant: "API-Rechte speichern",
  apiClearGrant: "API-Rechte entfernen und Tokens widerrufen",
  apiGrantSaved: "API-Rechte gespeichert.",
  apiGrantChanged:
    "Die API-Rechte wurden zwischenzeitlich geändert. Übernimm den aktuellen Stand und prüfe deine Auswahl erneut.",
  apiResetGrantDraft: "Aktuelle API-Rechte übernehmen",
  apiIssueTitle: "Neues API-Token",
  apiLabel: "Token-Name",
  apiLabelHint: "Bis zu 120 Zeichen",
  apiValidity: "Gültigkeit in Tagen",
  apiValidityHint: "1 bis 90 Tage",
  apiTokenScopes: "Rechte des neuen Tokens",
  apiIssueToken: "Token erstellen",
  apiCredential: "API-Token kopieren",
  apiCredentialHint:
    "Speichere das Token jetzt in deinem Passwort- oder Secret-Manager. Nach dem Schließen ist es nicht mehr sichtbar.",
  apiCopy: "Token kopieren",
  apiDismiss: "Token ausblenden",
  apiCopied: "Token kopiert.",
  apiCopyFailed:
    "Die Zwischenablage ist nicht verfügbar. Markiere und kopiere das Token manuell.",
  apiIneligible:
    "Dieses Konto kann aktuell keine neuen API-Tokens erhalten. API-Tokens erfordern ein aktives, bestätigtes Konto mit Planungsrechten in Administration oder Management. Für Konten mit verpflichtender MFA ist die reguläre Anmeldung erforderlich.",
  apiTokensTitle: "Ausgestellte API-Tokens",
  apiNoTokens: "Keine API-Tokens ausgestellt.",
  apiRevoked: "Widerrufen",
  apiExpired: "Abgelaufen",
  apiActive: "Aktiv",
  apiBlocked: "Gesperrt",
  apiRevokedAt: "Widerrufen am",
  apiCreatedAt: "Erstellt",
  apiExpiresAt: "Gültig bis",
  apiLastUsedAt: "Zuletzt verwendet",
  apiNeverUsed: "Noch nicht verwendet",
  apiRevoke: "Token widerrufen",
  apiRevokeHint:
    "Wenn du „{{label}}“ widerrufst, lehnt die API alle neuen Anfragen mit diesem Token ab.",
  apiConfirmRevoke: "Widerruf bestätigen",
  apiCancelRevoke: "Abbrechen",
  apiTokenRevoked: "Token widerrufen.",
  apiUpdating: "API-Zugriff wird aktualisiert …",
  apiOffline:
    "Für die API-Verwaltung ist eine Internetverbindung erforderlich.",
  apiPermissionChanged:
    "Der Server hat die Änderung abgelehnt. Prüfe den Kontostatus und die freigegebenen API-Rechte.",
  apiInputInvalid: "Prüfe Token-Name, Gültigkeit und ausgewählte Rechte.",
  apiTokenLimit:
    "Das Konto hat die Höchstzahl aktiver Tokens erreicht. Widerrufe ein vorhandenes Token.",
  apiActionUnconfirmed:
    "Die Änderung konnte nicht bestätigt werden. Prüfe vor einem erneuten Versuch die aktuellen Rechte und die Token-Liste.",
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
    "Wenn du deine Administrationsrolle entfernst, enden ihre Berechtigungen sofort. Ein anderes Administrationskonto kann dir die Rolle wieder zuweisen.",
  lastAdminProtected:
    "Mindestens ein anderes aktives Administrationskonto muss bestehen, bevor du deine Administrationsrolle entfernen kannst.",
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
  admin: "Administration",
  management: "Plattformmanagement",
  senior_lecturer: "Senior-Dozent:in",
  lecturer: "Dozent:in",
  client: "Unternehmen",
  participant: "Kursteilnehmer:in",
  guest: "Gast",
  role: "Kontorolle",
  chooseRole: "Rolle auswählen",
  fixedRoles: "Weitere Rollen auf diesem Konto: {{roles}}",
  roleScope: {
    admin:
      "Konten und Rollen verwalten, auch für andere Administratoren. Unternehmen, Lizenzen und Kurse verwalten.",
    management:
      "Kurse und Aufträge organisieren, Unternehmen und Lizenzen verwalten.",
    lecturer:
      "Berechtigte Lehraufträge übernehmen, eigene Kurse betreuen und eigene Rechnungen einreichen.",
    senior_lecturer:
      "Lehraufträge und eigene Rechnungen verwalten sowie freigegebene Aufgaben für Senior-Dozierende übernehmen.",
    client:
      "Kursanfragen und Teilnehmende der zugeordneten Organisation verwalten.",
    participant:
      "An eingeschriebenen Kursen teilnehmen und die eigenen Lerninhalte nutzen.",
    guest:
      "Eigenes Profil und Einstellungen bearbeiten, Wissen & Hilfe lesen. Für Kurse und Aufträge ist eine weitere Rolle nötig.",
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
  retryInvitations: "Fehlgeschlagene Einladungen",
  invite: "Konto einladen",
  inviteHint:
    "Wähle die Rolle für das neue Konto. Die Person erhält eine Einladung per E-Mail und setzt ihr Passwort selbst.",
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
  accountControls: "Manage account",
  closeEvidence: "Close evidence",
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
  apiAccessTab: "API access",
  apiOwnAccess: "My API access",
  apiIntro:
    "Manage expiring API tokens for course and assignment planning under this account.",
  apiConnection: "Connection and API documentation",
  apiConnectionHint:
    "Send the token from your server in the Authorization header as a bearer token.",
  apiOpenApi: "Open OpenAPI definition",
  apiGrantTitle: "API permissions",
  apiGrantHint:
    "Choose which permissions new tokens may receive. Removing a permission revokes tokens that have it.",
  apiGrantLegend: "Permissions granted to this account",
  apiPlanningRead: "Read courses, course templates and assignments",
  apiPlanningWrite:
    "Preview and apply changes to courses, course templates and assignments",
  apiSaveGrant: "Save API permissions",
  apiClearGrant: "Remove API permissions and revoke tokens",
  apiGrantSaved: "API permissions saved.",
  apiGrantChanged:
    "The API permissions changed. Load the current permissions and review your selection again.",
  apiResetGrantDraft: "Load current API permissions",
  apiIssueTitle: "New API token",
  apiLabel: "Token name",
  apiLabelHint: "Up to 120 characters",
  apiValidity: "Validity in days",
  apiValidityHint: "1 to 90 days",
  apiTokenScopes: "Permissions for the new token",
  apiIssueToken: "Create token",
  apiCredential: "Copy the API token",
  apiCredentialHint:
    "Save the token in your password or secret manager now. It is hidden when you close this view.",
  apiCopy: "Copy token",
  apiDismiss: "Hide token",
  apiCopied: "Token copied.",
  apiCopyFailed:
    "The clipboard is unavailable. Select and copy the token manually.",
  apiIneligible:
    "This account cannot receive new API tokens. API tokens require a confirmed, active administrator or management account with planning permissions. Accounts subject to mandatory MFA use their regular sign-in.",
  apiTokensTitle: "Issued API tokens",
  apiNoTokens: "No API tokens issued.",
  apiRevoked: "Revoked",
  apiExpired: "Expired",
  apiActive: "Active",
  apiBlocked: "Blocked",
  apiRevokedAt: "Revoked at",
  apiCreatedAt: "Created",
  apiExpiresAt: "Expires",
  apiLastUsedAt: "Last used",
  apiNeverUsed: "Never used",
  apiRevoke: "Revoke token",
  apiRevokeHint:
    "When you revoke ‘{{label}}’, new API requests using this token will fail.",
  apiConfirmRevoke: "Confirm revocation",
  apiCancelRevoke: "Cancel",
  apiTokenRevoked: "Token revoked.",
  apiUpdating: "Updating API access …",
  apiOffline: "An internet connection is required to manage API access.",
  apiPermissionChanged:
    "The server declined this change. Check the account status and the granted API permissions.",
  apiInputInvalid: "Check the token name, validity and selected permissions.",
  apiTokenLimit:
    "This account has reached the active token limit. Revoke an existing token.",
  apiActionUnconfirmed:
    "The change could not be confirmed. Check the current permissions and token list before trying again.",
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
    "Removing your administrator role ends its permissions immediately. Another administrator can assign it to you again.",
  lastAdminProtected:
    "At least one other active administrator must remain before you can remove your administrator role.",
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
  admin: "Administration",
  management: "Platform management",
  senior_lecturer: "Senior lecturer",
  lecturer: "Lecturer",
  client: "Company",
  participant: "Course participant",
  guest: "Guest",
  role: "Account role",
  chooseRole: "Select a role",
  fixedRoles: "Other roles on this account: {{roles}}",
  roleScope: {
    admin:
      "Manage accounts and roles, including other administrators. Manage companies, licences and courses.",
    management:
      "Organise courses and assignments and manage companies and licences.",
    lecturer:
      "Accept eligible teaching assignments, run your own courses and submit your own invoices.",
    senior_lecturer:
      "Manage teaching assignments and your own invoices, and carry out authorized senior lecturer duties.",
    client: "Manage course requests and participants for linked organisations.",
    participant:
      "Take part in courses you are enrolled in and use your own learning materials.",
    guest:
      "Edit your profile and settings and read Knowledge & Help. Courses and assignments require another role.",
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
  retryInvitations: "Failed invitations",
  invite: "Invite account",
  inviteHint:
    "Choose a role for the new account. The recipient gets an email invitation and sets their own password.",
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
