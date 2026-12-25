# Latest workspace controls

## JSON transfers

Start with the template in the destination dialog. Each area validates its own format. Selecting a file prepares a review. Check the destination and the list of changes before confirming a write.

| Area | Download and reuse |
| --- | --- |
| Table imports | Under **Importvorlagen / Import templates**, choose JSON. Use a UTF-8 array with 1 to 200 objects and at most 1 MiB. Keep every template column and use strings even for numbers. The review can export pending rows, including local corrections. |
| Companies, contacts, topics and course templates | The exports use the table columns. Company records may contain internal notes. Import creates new records. Only import fields are portable, so retain the original records and relationships. |
| Courses | The versioned course package is separate from the table template for single-session drafts. For a rejected item, check the operation, error code, material number and request reference when shown. |
| Calendar | Download the calendar preview to preserve event identifiers when importing again. This file may contain private descriptions. Calendar planning snapshots and editable commands serve different purposes. |
| Chat | Download reviewed drafts to reuse text. History and archive files are separate from drafts. Importing history does not send new messages. |
| Attendance and grading | Choose current values or the reviewed preview. Review the selected course, session, participants and changes again before applying the file. |
| Enrolments | The saved roster is a report. A new enrolment requires the Luminovia ID in the import template. |
| Training blocks, SCORM and H5P | Keep the original package. A manifest, inspection report or extracted question list does not contain all original assets. |

If a write is unconfirmed, retry it in the same review to keep its original request key. Do not start a second import to resolve an uncertain response. The table export excludes both confirmed and uncertain rows. Correct JSON syntax at the reported location when available. Schema errors identify affected fields. When requesting support, share the operation, code and request reference without attaching confidential source data or access tokens.

## Lecturer access and course planning

In the lecturer directory, administrators, owners and management with both account management and contract read access can see the status of visible active lecturers. An invitation record shows dispatch. Mail confirmation after dispatch is evidence of confirmation, never proof that someone clicked a particular link. Account setup also requires completion of any pending password setup. The booking indicator checks today's CV and contract requirements including exemptions. The portal still checks the dates and conditions of each specific assignment. Check disabled accounts separately in account administration.

Open **Konto verwalten / Manage account** on a person’s profile for access changes. To record a signed contract, upload a PDF or switch to an existing PDF. Check the selected file and validity period before activation. In their own profiles, lecturers can jump to contracts, expertise and evidence. Company administration offers section filters while preserving edits when switching sections.

Automatic lecturer chat creation requires the internal LMS to be enabled. For assignments linked to a course, the company must also have enabled and activated LMS access. Disabling access preserves existing chats.

## Sign-in and workspace navigation

The sign-in page starts in English on a fresh browser. Use the language switcher to choose German. New accounts default to English, and notification mail follows the saved account language. Auth invitations and recovery emails include both languages, with English first.

Open **Kurse / Courses** to plan a course, add its company and dates, and manage its teaching assignment. Management can confirm staff in a private draft and publish the offer separately if it should appear in the marketplace. The assignment shows the price and split permitted for your role. Use **Auftragsänderungen / Assignment changes** for requests, cancellations, sick notifications and handovers.

In **Verwaltung → Konten & Zugänge / Administration → Accounts & access**, open **Benutzerkonto erstellen / Create user account**, enter the recipient’s email address and choose a role. The recipient sets their password from the email invitation. For the company role, select an existing organisation or create one in the same form if authorised. **Rollen bearbeiten / Edit roles** describes the access each role grants. Guest accounts have access to their own profile, settings and help. Administration can set distinct regular/senior lecturer percentage defaults and optional per-person percentage or daily-rate overrides. An uncustomized profile inherits the matching offer
role percentage; the individual EUR 200/day fallback is not a universal lecturer percentage. New offers capture the applicable role/override snapshot, and confirmed historical compensation remains unchanged. Legacy offers without a private gross amount retain their original net fee.

To invite a course participant and place them in a class in one step, use **LMS → Schulklassen / Classes**. Select the company, open **Klassenliste öffnen / Open class roster**, then choose **Neue Person in diese Klasse einladen / Invite someone new to this class**. This option requires an active LMS and participant management access for the company. For an existing account, use the class roster to manage its placement.

In **Accounts & access**, select **Resend setup link** beside an eligible account or in its details. Administrators and managers with account and role permissions can request a new email for a lower-ranked active account that still needs initial setup, including a company account. The email goes to the address already on file. The recipient chooses the password. A request acknowledgement does not guarantee delivery. Disabled profiles require a separate activation decision.

In **Verwaltung → Unternehmen → Mitarbeitendenkonten / Administration → Companies → Employee accounts**, authorised staff can create separate sign-ins for employees of the selected company. **Mitarbeitendenkonto anlegen / Create employee account** opens the email invitation form with that company selected. **Kontoeinstellungen / Account settings** opens the selected person's existing account administration. **Unternehmenszugang entfernen / Remove company access** revokes only the selected company's membership after confirmation. A disabled account with a retained company membership is labelled separately.

For a commissioned assignment, enter a course-specific **Plattformanteil / Platform share** when creating or editing the offer. The preview shows what the lecturer will see and the platform's share of the assignment budget. A course-specific percentage takes precedence over individual lecturer rates for that offer. Accepted assignments keep their confirmed terms. The assignment view shows the authorised offer price and the confirmed fee for each lecturer position. When all amounts in a currency are known, finance staff can also see the confirmed total for that currency. Older net-only fees show the recorded lecturer amount.

In **Preisaufteilung bearbeiten / Edit fee split**, enter a fixed price once in the offer's currency. The fixed price covers one lecturer for the entire schedule. Offers based on a unit rate still display both the rate and the total.

In **LMS → Schulklassen / Classes**, select your company and choose **Klassenliste öffnen / Open class roster** on a class card. Search the company's current participants by name, User ID, reference or existing class, and use **Der Klasse zuordnen / Assign to class**. When moving a person, the form shows both classes. **Aus Klasse entfernen / Remove from class** clears their class placement and preserves company membership. The roster links to that class's participant list and directly to its email invitation form. The participant directory combines name search with a class filter, including **Ohne Klasse / Unassigned**. Use **Kurse zuweisen / Assign courses** beside a participant to enrol them. Changing the list filter preserves the class already chosen for a started invitation.

In **Verwaltung → Unternehmen / Administration → Companies**, administrators and management can grant Premium LMS when creating a company. For an existing company, use the Premium switch in its detail view and confirm the change. Switching Premium off retains existing records. Company participants, course enrolment, curriculum and basic programme progress remain available to the appropriate roles. In **Teilnehmende / Participants**, filter the selected company's roster by name, User ID, company reference or class. See the [LMS package matrix](#lms-packages) for integration boundaries and remaining work.

In **Verwaltung → Plattformbetrieb → Danger Zone → White Label / Administration → Platform operations → Danger Zone → White Label**, select the company and save its account email, brand, domain and licence parameters. The settings are restored when you reopen the company. A verified portal address links directly to the customer administration. Follow [Dedicated Academy installation](../deploy/academy/README.md) to review and sign the handoff and bootstrap the initial administrator on the customer's own system.

On an already active customer installation, open **Verwaltung → Kundeninstallation → White-Label-Einrichtung öffnen / Administration → Customer installation → Open White Label setup**. Edit the academy name, short name, accent colour and public links, then choose **Einstellungen übernehmen / Apply settings**. The active installation uses the saved settings directly. Logos and app icons remain available in the same dialog. The current address and connection protocol are shown in the form. The operator configures the actual domain, TLS and data location at the hosting layer.

Knowledge & Help includes Support. The header bell shows recent activity by category, including real invoice/payment updates; the full inbox lets you load more history. The category filter applies to the recent/loaded items indicated on screen.

Calendar **Import ICS file** opens a review before saving private appointments. Choose a recurrence window, select the file and confirm the preview. Reimporting the same UID/start identities skips duplicates. Recurrences become individual appointments; there is no continuing subscription. Floating dates use your chosen calendar time zone; IANA and UTC zones are supported, unknown zones require re-export. An invalid batch or confirmed-assignment conflict rejects the batch atomically. After a lost
connection, retry safely to distinguish existing imports from new ones.

# Guide

## Current calendar, job discovery and deletion behaviour

The latest user direction supersedes older verification/subscription instructions retained later in this consolidated guide.

- The calendar starts with its date and view controls. Open **Kalenderfunktionen / Calendar tools** below them for **Anzeige / Display**, subscriptions, ICS import and export, the offline schedule, and the course calendar. Display includes the time zone and private color preferences. Appointments, confirmed assignments and course sessions start in light blue. Previously saved light-color choices continue to apply to their event category.
- **Kalenderfilter / Calendar filters** groups company, topic, title and event type in a separate disclosure. It starts collapsed and shows the number of applied filters. Collapsing it keeps the filters active. Select a topic and choose **Hinzufügen / Add** to apply it. Removing a selected topic returns focus to the topic selector. Customer and topic filters use only currently authorised course/confirmed-assignment metadata. Multiple selected topic tags match any selected topic; customer, title and event-type filters combine for events overlapping the visible period. Title search ignores case using the current interface language. Choose another period to find older or later appointments. Existing date instants and IANA display zones are preserved.
- Search teaching offers from the field above the results. Open **Filter & Ansichten / Filters & views** to change optional criteria or load, save, rename or remove a personal view. Applied criteria are shown next to the results and can be removed separately. Click or tap outside a filter panel to close it and keep your entries until you leave the view. This does not submit a search. Escape closes the open panel and returns focus to its control. Subject checkboxes match any selected subject (OR). Customer, dates, delivery and price filters combine with that selection. Past, expired and filled offers require opting into history. Offer cards show a description excerpt and schedule summary. Open an offer for the full details, terms and appointments. After loading more results, the list refreshes when the window regains focus or a search is submitted.
- Declared topics, teaching languages and qualification evidence help match lecturers to offers. Acceptance and manual assignment check current access, the applicable agreement, current terms, capacity, full-block allocation and schedule conflicts.
- An organisation's Edit dialog offers the existing confirmed permanent-deletion action. Its preview expands directly owned course/job/session/commercial/document dependencies; reusable templates, unrelated organisations and other people's shared roots are not silently deleted.
- Lecturer deletion removes owned personal records, contracts/documents and assignment reservations in the reviewed scope. Shared jobs survive, their capacity/status is recalculated and available places reopen. Remaining members retain their shared course room; ownership transfers where appropriate. The same current-authority, fingerprinted scope, explicit impact acknowledgement and resumable exact-file cleanup protect these cascades.
- If a dependency also belongs to an unrelated root outside the reviewed scope, the dialog continues to identify that shared dependency explicitly. A stale impact plan must be refreshed before confirmation. Merely applying the software migration deletes no business records.

Consolidated reference. Source and tests remain authoritative for current behavior.

**Current authentication:** accounts use passwords. Protected actions check the active account, current database role, resource scope and RLS. Installations can require a current TOTP authenticator for privileged accounts. Hosted policy and recovery settings must be verified separately from source behavior.

<a id="section-user-guide"></a>

<a id="section-user-guide-luminovia-portal--user-guide"></a>

# Luminovia Portal — user guide

<a id="section-user-guide-new-operational-workflows"></a>

## New operational workflows

At `/enquiries`, authorised organisation management can review private training requests, assign responsibility, link or create the configured customer and convert reviewed dates into a course run. Requests are preferences until management confirms a plan; no commercial quote is invented. The trusted-server endpoint is disabled by default and the public marketing site is unchanged. See [website enquiries](GUIDE.md#section-website-enquiries) for configuration and remaining activation
requirements.

In **Kurse & Durchführungen / Courses & delivery**, open **Kursbereitschaft / Readiness** or select the progress ring on a course card to see **Schritte vor dem Kursstart / Steps before the course starts**. Lecturers and course managers also have this checklist in **LMS → Kursbereitschaft / Course readiness**. Lecturers see their confirmed assignments. Management can review the courses it manages and filter to its own teaching assignments. Opening a course from the LMS checklist and returning keeps the current LMS view and filters. Each ring shows the current course score from the server. Each open check identifies what is missing and who can complete it. Use **Alle / All**, **Offen / Open** or **Erledigt / Completed** to switch between checklist views. Earlier course preparation links still open the detailed readiness view. Urgent teaching cover appears at the top of the normal assignment list. Old replacement links open that list. Support lives in Knowledge & Help. See [course readiness](GUIDE.md#section-course-readiness), [urgent teaching cover](GUIDE.md#section-replacement-marketplace) and [support](GUIDE.md#section-support-desk).

In **Verwaltung → Plattformbetrieb → LMS-Verfügbarkeit / Administration → Platform operations → LMS availability**, installation administrators can turn the internal LMS off or on. Availability starts on. Switching it off pauses learning tools, course material collaboration and LMS analysis across companies, including native API access. Core course and assignment planning, finance and previously saved company settings remain available. The shared JSON editor and API continue to work for operations such as preparing courses and maintaining company contacts. LMS screens wait for the installation setting before loading course materials and learning analytics. The pause also applies to JSON actions for classes, company LMS settings, learning programmes, exams, quiz drafts and curriculum drafts. On reactivation, each company still has the features its existing entitlement allows. **Kursmaterial und Zusammenarbeit / Course materials and collaboration** appears in a course only when that course is entitled and the LMS is available.

**Course packages while learning is paused**

An administrator or manager with course management access can save an imported course as a draft with scanned files. Enter the meeting details in the portal before publishing an online course. A portable JSON package deliberately omits private meeting links. An identical retry with the same import ID reuses the saved receipt. Use a new import ID only for a deliberate new operation.

When exporting with materials, a staff member can retrieve their own current, clean upload from a course they previously imported. The gateway checks the exact document and version. Job attachments also require job access. Other users' learning materials, exams, attendance evidence and restricted documents stay unavailable. The browser checks the size and SHA-256 of every returned file before writing the JSON and removes all internal file identifiers. The full learning workspace and course chat remain subject to the LMS setting.

This guide describes current source and dated feature history, including course workspaces, request briefs, personal teaching context, finance facts, urgent teaching cover, calendar connections, Push settings and own qualification-passport export. Participant-only accounts use their own course list, notifications and account settings. Company membership and course enrolment govern Standard learning access. Premium enables assessments and formal evidence within those existing access scopes. Your current role and resource access determine which controls appear. Source availability does not prove that an installed hosted release includes each
feature or that native/device/hosting acceptance has passed.

Local development uses fictional accounts and records. `./portal start` prints the local address/account instructions; `./portal status` reports service state and `./portal stop` retains application data. `./portal test` creates an isolated complete test stack without using development records. `./portal github` and `./portal github test` operate the separate latest-main preview described in [GITHUB_LOCAL_PREVIEW](CONTRIBUTING.md). A fixture result or captured local
mail is not a real invitation, external delivery, live timer or production approval. Current product requirements are recorded in the [product specification](PRODUCT.md#section-product-spec) and the [smart operations specification](PRODUCT.md#section-smart-operations-spec).

In the internal portal, use **Konten → Rollen bearbeiten / Accounts → Edit roles** to grant several roles to one account. Select the organisation when you add the company role. Use the course workspace to enrol a participant or assign a lecturer. In either dedicated academy, open **Akademie verwalten / Academy administration** to grant the local roles and company scope.

On desktop, use the navigation control to expand or collapse the workspace rail; this visual preference is stored in the current browser. Use the header for search, notifications and your account menu. Open the account menu for your profile, language and theme. On mobile, the More menu contains currently permitted destinations and sign-out in its footer.

Use `./portal check` for fast local source/coverage/build validation and `./portal test` for complete isolated acceptance. [PR preview packages](CONTRIBUTING.md) are downloadable local runtimes after the required checks; they are not continuously hosted public PR instances.

<a id="section-user-guide-tour-and-help"></a>

## Help and guides

At sign-in choose **Hilfe & Anleitungen / Help & guides** for searchable bilingual instructions and troubleshooting. [Usage and verification](GUIDE.md#section-tour-and-help).

Unknown URLs and unavailable administration, company or forum pages show the same **Seite nicht gefunden / Page not found** screen. It does not reveal whether the requested page exists or why it is unavailable. It keeps the address and offers links to the overview and public troubleshooting help. Temporary service errors retain their separate retry state. The database independently checks each request; an operational management role does not grant platform administration such as SMTP configuration.

In a long form dialog, scroll the fields below the heading. The heading and close button stay visible. During saves that disable the close button, the dialog stays open until the request returns.

<a id="section-user-guide-sign-in-and-account-security"></a>

## Sign in and account security

Open the local URL printed by the development server. Use an account created for that local Supabase environment. Public self-registration is disabled. Sign in at `/login` with the account’s verified email and password. Enter the account email in the recovery form and open the recovery link in the same browser. Existing passwords are not rewritten or constrained by the new-password minimum. Invitation/recovery links target `/auth/callback` (with `/auth/password` also available for password setup). The invitation asks for explicit acceptance, then password setup. New passwords need at least
eight characters, including uppercase and lowercase letters, a number and a symbol, matching the configured Supabase Auth policy. The isolated acceptance case covers native recovery email delivery and exchange of the returned code. Hosted email delivery is a separate gate.

Creating a login account with a temporary password requests a one-time setup email through the installation’s configured SMTP sender. The message contains the portal address and the sign-in email. Account creation is confirmed when the server returns the exact account and creation identifiers. If the result is unclear, keep the entered details and retry the same request. If mail cannot be requested, the created account remains available and can use password recovery. Editing an existing profile leaves its access unchanged.

The login throttle uses a ten-minute attempt window. A scheduled database job removes old identifier digests in bounded batches once they are at least one hour old.

Open a portal notification link or a link to a specific assignment, course, company receipt or supported review. If prompted, sign in and complete any required first-password step. The requested page opens with the permissions of the account you used.

The same account can stay signed in on multiple devices. Signing out ends the current browser session only. Account invitations and recovery rely on Supabase Auth. A local captured test email is not a message sent to a real lecturer. If sign-in or account setup fails, use the visible error and contact the responsible administrator; do not reuse test credentials outside local development.

On a phone, including the installed PWA, open the **Mehr / More** navigation menu and choose **Abmelden / Sign out** in its footer. On a desktop, use the sign-out action at the bottom of the sidebar.

The installed web app checks for a new version when it returns to the foreground or reconnects while visible. Save your work before selecting **Jetzt aktualisieren / Update now**. The tab you update reloads. Other open tabs keep their forms and offer the update when you are ready for a reload. A waiting update can be offered again when you return to the app.

If a page fails to load and a version is ready to install, the recovery screen also offers **Jetzt aktualisieren / Update now**. The update control reports progress while the browser switches versions. If the switch stalls, the regular update banner offers a retry and the recovery screen lets you reload or return to the overview.

Account security uses password and recovery controls. Management operations require current database permissions and resource scope. A role label alone does not grant access and a screen cannot override backend denial. Sign out after using a shared device. If the portal reports a sign-out failure, the current session remains open so you can retry before leaving the device.

### Mail transport administration

Accounts with the `mail.settings.manage` capability can configure SMTP and optional IMAP under Administration > Mail transport. SMTP serves Auth messages and the notification worker through the private relay; choose a public DNS hostname, a supported port/TLS pair, and a sender address accepted by the provider. The server validates DNS destinations and TLS, stores credentials encrypted, and never returns usernames or passwords to the form after saving. Leave both credential fields blank to
retain the encrypted values; replace username and password together to rotate them.

Use **Send me a test email** to send a message through the saved SMTP transport to your confirmed portal account address. Check the inbox and spam folder after the provider accepts the message. The SMTP and IMAP connection checks only test TLS, authentication and `NOOP`. SMTP and IMAP settings are audited and versioned; a stale save must be reloaded. Local Auth messages and isolated candidate emails remain in Mailpit. The Admin connection test is unavailable when the private relay is not running, and no real-recipient delivery or production activation is implied by a successful check.

<a id="section-user-guide-language-theme-and-profile"></a>

## Language, theme and profile

Use the language control to switch German/English without translating authored course/profile text. Choose light, dark or system appearance. Both themes use section colours to distinguish shortcuts and navigation. Labels, selected states and status text remain visible independently of colour. These non-sensitive preferences may be stored locally.

At `/profile`, edit your permitted self-service fields, display zone and declared expertise, then save and wait for confirmation. You can edit the German and English biographies independently. Shared profiles and directory cards use the reader’s language when that biography is available. The separate **Öffentliche Profilangaben / Public profile details** form records country, spoken languages, teaching experience and your own comma-separated labels. These details are visible only to authorised portal members. A save error means the server has not confirmed the change. Labels describe you; they do not grant roles, verify
qualifications or set commercial prices. Expertise verification, account roles and contract status are controlled separately by authorised management.

An active lecturer can explicitly choose **Qualifikationspass als PDF herunterladen / Download qualification passport as PDF** on their own profile and select German or English. The protected PDF separates selected expertise, recorded verification/expiry, current shared-certificate availability and known attestation history. Self-declared profile fields stay labelled as such. Unknown historical provenance is not invented. The PDF contains no certificate files, contacts, CV, contracts or fees and
is not a new verification, public profile link or legal signature. You decide whether to share the downloaded copy. Offline/unavailable access or unsupported font characters produce an error; no silent character substitution or background export is performed. See [Qualification passport](GUIDE.md#section-qualification-passport).

<a id="section-user-guide-individual-accounts-roles-and-organisation-access"></a>

## Individual accounts, roles and organisation access

Each person has an individual account, created directly by authorised administration or by invitation, and chooses their own password. The available roles are **Administration**, **Plattformmanagement / Platform management**, **Senior-Dozent:in / Senior lecturer**, **Dozent:in / Lecturer**, **Unternehmen / Company**, **Kursteilnehmer:in / Course participant** and **Gast / Guest**. An account may hold several roles. Company workflows require an organisation association. Participant workflows require enrolment in the relevant course. A lecturer or senior lecturer can accept an eligible offer and submit their own invoice. Administration has the existing internal teaching access and still has to meet the applicable eligibility checks. The server checks permissions for protected operations, private chat membership and personal calendar ownership.

Hiding a navigation link is not the access check: protected pages and database/API operations enforce their own role and permission boundary, including when opened by a copied URL. A company account is limited to its currently associated organisation and its own organisation records; management views require their specific management permission, while platform administration retains its administrative scope. A company account does not gain access to another company's records or administrative functions just because it can open a shared route.

Signed-in portal workspaces follow the permissions of the current account. **Verwaltung / Administration** includes five areas. **Unternehmen & Personen / Companies & people** links to companies, lecturers, accounts and contracts. Open **Kursbetrieb / Course operations** for courses and assignments, course enquiries, closeout follow-ups, topics, tools and assignment changes. **Plattformfinanzen / Platform finances** contains the staff finance views. **Plattformbetrieb / Platform operations** contains the Control Center, support tickets, announcements, audit and mail settings. **Dateien / Files** opens the administration document workspace. Administrators can find deletion management, White Label and Full Reset in the **Danger Zone** under platform operations. Use **Persönliche Einstellungen / Personal settings** for language, appearance and notifications. Open conversations and the forum from **Chat**.
On narrow screens, the administration links use short labels above the current page. The administration overview provides the full area descriptions.

Open **Verwaltung → Unternehmen / Administration → Companies**, select the company and edit its visibility rules if you have company and job-management permissions. The company can inherit the installation default, set its own disclosure window, share details as soon as the assignment is confirmed, or restrict disclosure to management. The standard installation rule shares the company name, contact and full delivery details 168 hours before the first assigned session. The installation default is still available at `/admin/assignment-customer`. Enter company and contact names in their dedicated fields so the disclosure rules can apply.

Under **Kurse / Courses**, switch between **Durchführungen / Runs** and **Vorlagen / Templates**. Search is always available. Open **Filter / Filters** for the period, company, lecturer or planning status where permitted. **Kursmaterialien / Course materials** opens the library directly from the catalogue. Open **Planung und Import / Planning and import** for imports and series planning. Company accounts see **Kursplanung / Course planning**. On a course card, open **Weitere Aktionen / More actions** to find secondary actions such as copying, archiving and deletion.

For both lecturer roles, a personal contract upload awaits staff review. Under **Verträge verwalten → Ausgeführten Vertrag hinterlegen**, select the pending file and use **PDF zur Prüfung herunterladen**. Check signatures and dates, then choose **Vertrag prüfen und freischalten**. Staff can also upload a signed PDF here and activate it in the same form. Approval removes the PDF from the review list. Previously registered agreements retain their dates and status. An acknowledgement is optional for booking. A clean personal CV and an active agreement covering all dates allow ordinary assignments subject to available capacity, audience and scheduling checks.

In **Verwaltung → Konten & Zugänge / Administration → Accounts & access**, use **Profil bearbeiten / Edit profile** to change the display name, language and time zone of a managed account. For a lecturer or an administrator, **Verträge verwalten / Manage contracts** opens the person’s contract records and preselects them on registration. **Expertise und Qualifikationen verwalten / Manage expertise and qualifications** lets staff assign topics and review or revoke qualification verification. The lecturer's **Qualifikationen und Nachweise / Qualifications and evidence** action also opens the delegated CV and scanned-evidence controls when the required permissions are current; MFA is additionally required when the installation's privileged-authenticator policy says so. To remove a verified topic, revoke verification first. In **Unternehmen / Companies**, staff can edit the organisation and its contacts.

In the standard LMS, open a participant from your company's **Teilnehmende / Participants** list to assign them to courses, view course activity and edit the company reference. **Profil bearbeiten / Edit profile** changes the participant's display name, language and time zone. A company can edit these fields when the account has only the participant role and is associated only with that company. Authorised staff manage shared account profiles. Credentials and recovery use the usual account security controls.

Authorised administrators open `/admin/accounts` (**Konten & Zugänge / Accounts & access**) to search by name, email or the full Luminovia User ID, create a password account without email or invite a person, and edit roles through a named confirmation. An invitation is reported as sent only after server confirmation; direct account creation sends no invitation. If creation reports that the same request is still being finalized, wait briefly and retry the unchanged form; the client reuses its request identity to avoid creating a duplicate account. An administrator with the required gross-finance permission can choose a company account's existing organisation and save **Organisation zuordnen / Assign organisation**.
From a lecturer profile, **Rollen und Zugriffe bearbeiten / Edit roles and access** opens the exact account. Authorised staff can then choose **Rollen bearbeiten / Edit roles** in its details. If another administrator changed the roles while the editor was open, choose **Aktuelle Rollen laden / Load current roles**, review the combined selection and confirm the change again. If a profile changed in another session, choose **Aktuellen Profilstand laden / Load current profile**. Review your edits together with any newer values in fields you left untouched and save again.
For a company account or invitation, select an existing organisation or choose **Neue Organisation anlegen / Create new organisation** and enter the company name. On submission the portal saves the organisation profile, then assigns the account or invitation to it. If account creation or delivery fails after the profile is saved, retry the same form or select that existing organisation on a later visit. In **Unternehmen / Companies**, **Unternehmen mit Zugang anlegen / Create company with an account** opens the same form for a new company. **Unternehmenskonto hinzufügen / Add company account** preselects the active company shown on screen. If that company is no longer available, select another company. Your account or invitation fields stay in the form.

**Organisationszugriff entziehen / Revoke organisation access** removes that association. A company role without an active association does not grant organisation-wide access.

Open **Meine Rollen / My roles** on your own account card as an internal administrator to combine Administration, Management, Lecturer, Course participant and Company. Select an active company when adding Company. Removing Administration relinquishes its permissions immediately and requires another active administrator. Existing Owner accounts move to Administration with the same account identity and their other roles. Administrators can manage another administrator’s profile, roles and company association. In the account details, **Zugang sperren / Suspend access** and **Zugang aktivieren / Activate access** require confirmation. Permanent deletion of another account still requires a deletion preview and explicit confirmation. Your own account and continuity of active administration are protected. Active teaching assignments protect your last teaching role. Management can assign company, participant and lecturer roles to subordinate accounts and attach the selected company together with the role. A participant role enables learner access; course enrolments remain separate.

## Assignment removal appeals

When another authorised account removes a lecturer from an assignment, the lecturer can read the reason and use **Einspruch einlegen / File an appeal** in the inbox. Reviewers receive an inbox link to **Verwaltung → Aufträge → Einsprüche prüfen / Administration → Assignments → Review appeals**. They record a decision and its reason there. The lecturer receives the decision in the original notice, which becomes unread again. A successful appeal can be followed by a new allocation through the usual scheduling and consent checks.

## Personal star ratings

In the internal portal, select **Person bewerten / Rate person** from an accessible profile, chat contact or chat member. Choose one to five stars and optionally leave a comment. You can give or update your rating at any time while you have access to that person. **Erhaltene Bewertungen / Ratings received** in your own profile shows your latest ratings and comments without the reviewers' names.

<a id="section-user-guide-permanent-deletion"></a>

## Permanent deletion

Open **Endgültig löschen / Delete permanently** from the permitted account, job, course or organisation detail with current required permissions. Archiving remains a separate action. A company account's own-job list contains only jobs linked consistently to its current organisations; names, old lecturer assignments or former membership do not grant access.

From a job's detail, an administrator can review and confirm **Auftrag endgültig löschen / Permanently delete job**. The preview includes the job's dates, assignments, dedicated lecturer chat, attachments and other records that belong to the job. This action is scoped to the job and its listed records. With finance management permission, the preview also includes an exclusively linked, unreviewed submitted invoice and its owned PDF. Reviewed, paid, or shared financial records can block the action, as can dependencies shared with other jobs or the course. Company members use the existing own-job action with a narrower scope.

For an unpublished internal course draft with unused dates and no linked assignment or teaching records, the preview includes the dates. Review the total scope, then confirm to remove the draft and dates together. Open **Zu den Kursterminen / Go to course sessions** when the dates block deletion. If an assignment owns the schedule, follow its link in the preview. A blocked template also links to the visible runs using it.

A course deletion includes its exam requirement, preparation confirmations, teaching outline and links to exam files and teaching materials. Learner acknowledgements and linked attendance records protect materials already used in teaching. The original files and their links from other courses are retained. The preview for an otherwise deletable course includes its unused weighted grading policies. A recorded exemption, grading review or release protects the course's grading history and blocks permanent deletion.

Under **Unternehmen / Companies**, open a company and choose **Löschen / Delete** beside an individual contact under **Ansprechpersonen / Contacts**. The preview shows how many course contact selections and company defaults point to the contact. When reassignment is offered, select an active replacement from the same company or explicitly clear the affected selections. Courses with a cleared selection use the normal company contact fallback. Clearing the company default removes that fallback. Apply your choice, then load a fresh deletion preview and confirm the removal when the preview reports that it can proceed.

Review the server-provided target. A blocked preview lists the specific dependencies before the planned impact. Choose **Neue Vorschau laden / Load a new preview** after resolving a dependency. If deletion is permitted, acknowledge the irreversible impact, enter `DELETE`, and confirm. There is no trash, restore or undo. A blocked preview removes nothing. Accepted/invoiced/shared dependencies can require separate resolution; administrator status does not reveal private message bodies, calendars or personal contracts.

Wait for **Die endgültige Löschung wurde vollständig bestätigt / Permanent deletion has been fully confirmed**. Pending cleanup is not success: it can be waiting for a running upload or unavailable Auth/Storage. Use **Vorgang erneut prüfen / fortsetzen / Check / resume operation**. Incomplete operations remain reachable after navigation/reload under current server permissions. A changed or expired preview requires a new unchecked review. Do not confuse suspension/archive with physical
account/file deletion. Previously downloaded copies and backup retention are outside this live application action.

After the server confirms completion, you can close the receipt while the affected lists refresh. A preview saved before the reviewed deletion scope changed requires a fresh review.

<a id="section-user-guide-people-course-history-and-participant-reviews"></a>

## People, course history and participant reviews

At `/people`, search the permitted directory by name/text, declared label or topic. Open `/people/<id>` for the member's allowed biography, experience, languages, topics and upcoming/current/past teaching history. A verified topic is distinguished from a self-declared one. Private phone/email, contracts and financial terms are not part of these directory cards. **Nachricht schreiben / Message** opens the permitted direct-message workflow. Course links open `/courses?run=<id>` only when the
current person may view that run.

A company with Premium can search and open full lecturer profiles connected to one of its own active organisations by a confirmed or cancelled job claim. Open job offers, an address-book entry or another company's assignment do not create this access. Lecturer/company chat discovery follows the same two-way relationship check; the company can contact only lecturers it has worked with, and a lecturer can find/contact only companies with a current or retained past assignment. Cancelling an assignment preserves that relationship history, but does not reveal unrelated profiles or chats.

Every signed-in company contact with a current organisation membership can open **Dozierende und Bewertungen / Lecturers and reviews**. Search for a lecturer by name, then open their current verified qualifications, confirmed teaching hours and individual scores from participants and companies. Names of authors, customer and course details, written comments and qualification files stay within their existing access scopes. Use **Profile bereits gebuchter Dozierender / Profiles of previously booked lecturers** to return to the existing booking-scoped directory.

Participants open their enrolled courses from the learning area and see their own course reviews under **Kursbewertungen / Course reviews**. An authorised company contact can invite a participant or request that an existing participant link their account from Company → Participants. The company can enrol the participant in an eligible course after the required association is active.

<a id="section-user-guide-personal-dashboard"></a>

## Personal dashboard

**Direkt weiter / Quick links** sits immediately below the dashboard metrics. In the account menu, open **Persönliche Einstellungen / Personal settings**. Under **Darstellung & Sprache / Appearance & language**, choose **Dashboard anpassen / Customize dashboard** to show or hide and reorder preview cards, then save online. Choices belong to your current account and persist across devices. A concurrent change requires loading the latest saved layout. Hiding a card changes presentation, not resource permissions. The visible layout options are Teaching Day and management follow-ups. Earlier saved layouts are accepted.

For teaching accounts, **Monatsausblick / Monthly outlook** is the fourth metric. It shows scheduled teaching hours within the current profile month and agreed fees for confirmed assignments whose first active session has yet to start in that month. Fees stay grouped by their original currencies. **Einnahmen diesen Monat / Income received this month** shows recorded payments separately. The outlook opens **Meine Finanzen / My finances**. **Mein Unterrichtstag / My teaching day** starts open above the longer assignment and finance lists and follows saved dashboard visibility settings.

When the workspace is narrow, **Monthly outlook** uses its own row for teaching hours and fees. **Quick links** use two columns so more of the teaching day stays within reach.

**Mein Unterrichtstag / My teaching day** lists your own current confirmed, unreleased sessions overlapping today in your saved profile zone. It offers the safe teaching link or venue, the effective contact of the course company and safe email and phone actions. An explicit course contact takes precedence over the company's current course contact.

For a linked active course, the same card shows shared preparation done/total, up to ten permitted exact agreed file versions and a link to the course details. A separate link opens the course materials when the LMS for the course is available. Additional resources are counted explicitly. Original assignment-file previews remain separate and link to the job when more files are available. Each assignment shows its files and private checklist once, even when it has several sessions on the same day. Course links/downloads check current access again; a later private replacement file does not silently replace an agreed version. Cancellation, transfer, lecturer-role withdrawal or
archival removes unavailable shared context on refresh.

The materials/link/contact checkbox list below is **your private preparation**, saved against the accepted assignment only after server confirmation. It does not complete a shared customer checklist or certify operational readiness. A zero-item shared checklist is shown as absent, not as 100% ready. Refresh after a date/zone or assignment change. See [Personal dashboard](GUIDE.md#section-personal-dashboard).

**Meine nächsten Einsätze / My next assignments** shows the next date of each displayed confirmed assignment and its current accepted fee, including confirmed corrections. Multiple dates for one course leave room for other assignments in the preview. Assignments paid outside the portal show **Keine Abrechnung im Portal / No billing in the portal**. Open an assignment for preparation or use the calendar for the full schedule. **Einnahmen diesen Monat / Income received this month** shows recorded personal invoice payments less repayments in the current profile month, in each original currency. Files, contracts and conversations remain in their corresponding portal areas. The notification bell is the general notification entry point and the dashboard still surfaces urgent assignment removals.

Management follow-ups identify draft offers, expired deadlines and soon-starting unfilled blocks. Job totals come from authorised server counts. Client-only and participant-only accounts receive suitable client or course links. See [Dashboard](GUIDE.md#section-dashboard).

## Review course drafts against independently confirmed bookings

A complete reconciliation needs an authorized portal inventory and a reviewed calendar period. Use the existing **Kurse und Aufträge / Courses and assignments** and **Unternehmen / Companies** views or equivalent authorized reads. Include existing booked records in the same scope as the drafts. Record only the company ID and name, record ID, title, observed state, linked course ID and scheduled intervals. Leave out contacts, personal calendar events, attendee lists, descriptions, credentials and payment details.

Prepare a private JSON file with four fields:

| Field | Format |
| --- | --- |
| `calendar_window` | `starts_at` and `ends_at` covering the reviewed calendar range, as ISO timestamps with offsets. |
| `organisations` | Objects with `id` and `name` for the companies in the authorized inventory. |
| `portal` | Objects with `id`, `kind` (`course` or `assignment`), `state` (`draft`, `booked` or `other`), `organisation_id`, `title`, `sessions` and `course_id`. Use `course_id` on assignments linked to a course and `null` otherwise. Use `null` for an unknown company. |
| `bookings` | Objects with `id`, `organisation_id`, `title`, `sessions` and `state` (`confirmed`, `unverified` or `cancelled`). Group each reviewed booking by its full set of sessions. Calendar invites can be unverified even when they are marked accepted. |

Each `sessions` item contains just `starts_at` and `ends_at` with explicit UTC offsets. Use the company ID from the portal for calendar bookings whose company you verified. Keep the same precise course title in both lists where it has been confirmed. A different or uncertain name, a partial block or a date outside the review window leaves the record for manual review.

The former offline `scripts/course-draft-inventory.mjs` helper script has been removed; compare the prepared private JSON fields directly (checking each input draft against exact candidate bookings and portal rows, plus confirmed bookings without an exact portal entry, treating linked course and assignment records as one group for duplicate detection). Confirm the underlying booking and all dependencies before any record changes. Keep private inventory and review files out of Git and public tickets.

## Portable course and assignment JSON

If a course import receives HTTP 401, the portal checks the original account and session, refreshes the token if needed and retries the same request once. The request ID and uploaded versions stay unchanged. A session change stops the batch. HTTP 403 does not trigger a retry. Check the stage shown in the import result before retrying a failed item.

- For access to internal imports, check the admin or management role, course management and, for offers, job management.
- For a course or run, check the destination company. For an offer with gross pricing, check gross amount access or the applicable permission to price your own courses.
- For materials, check LMS availability and whether the same account owns the current, clean upload. Keep the original file and retry only the failed item.

In the internal portal, management and administrators with the relevant course and assignment permissions can use versioned JSON to transfer planning between installations. Open **Planung und Import → JSON importieren / Planning and import → Import JSON** in the **Kurse / Courses** catalogue. The job board focuses on finding offers. A job’s **Auftragsdaten / Assignment data** section contains its export and, for eligible staff, its JSON planning and copy tools. Choose a JSON example or download the schema to check a package you prepare yourself. [Course with sessions and material](../scripts/examples/course-json/luminovia-kurs-beispiel.json) · [Course template with budget](../scripts/examples/course-json/luminovia-kursvorlage-beispiel.json) · [Standalone marketplace listing](../scripts/examples/course-json/luminovia-stellenanzeige-beispiel.json) · [Course assignment with a named lecturer](../scripts/examples/course-json/luminovia-auftrag-beispiel.json) · [Internal company assignment](../scripts/examples/course-json/luminovia-unternehmensauftrag-beispiel.json) · [On-site assignment with compensation components](../scripts/examples/course-json/luminovia-auftrag-verguetung-beispiel.json) · [JSON Schema](../scripts/examples/course-json/luminovia-kurs-v1.schema.json)

Select the JSON file and review the course, schedule, assignment terms, amounts and file visibility. A uniquely matching active company name can suggest a destination. Confirm the company in the destination installation. Assignments require an existing active company. For a course or template without an assignment, use **Ohne Unternehmen / Without a company** when available. The import creates fresh records and opens the new course, template or assignment from its receipt. A draft can be edited before publication. A new advertised assignment requires future sessions. Use the recorded internal assignment workflow below for a course that has already started. Set an optional claim deadline between the current time and the first session, or omit it for the default. Select **Auftrag beim Import veröffentlichen / Publish assignment on import** explicitly if it should be visible immediately. The publication state in the package is shown for reference. With immediate publication, you can separately opt in to assigning the named lecturer, subject to the portal's normal availability, eligibility and matching rules. If the result has not been confirmed, retry the same import from the open dialog.

When importing one file for an internal or recorded assignment, choose the lecturer from the platform’s active accounts or use the lecturer recorded in the file. For a priced offer, staff can also search the active lecturer directory. Confirm publication and direct assignment separately. A published offer without an applied lecturer stays open for applications.

Select one or more JSON files or a ZIP containing native course JSON, including files in nested folders. The portal reads ZIPs in the browser and skips supplementary reports and schemas. A selection supports up to 120 JSON files and 128 MiB of input and extracted JSON. The preview groups identical content and gives each package its own destination and receipt. Review exact matches by company, title and complete schedule for single files and batches. Open the existing record from the preview, or explicitly choose a new copy for a deliberate parallel course. The write checks the same identities again. In a staff batch with only named internal assignments, choose **Importieren und Dozierende zuweisen / Import and assign lecturers**. The assigned lecturer must be eligible for that company. A reviewed account can be assigned to that course without changing the company roster. Choose immediate publication for marketplace assignments. A complete marketplace offer without a named lecturer opens for applications. A named lecturer must match exactly one eligible active account and pass the current assignment checks. Review failures individually and keep the original request when retrying an uncertain response. Company batches create course drafts or requests for management review. A file containing only course details or a template can create the corresponding record without generating an assignment.

In an internal batch, use **Dateien für Dozentenzuweisung / Files for lecturer assignment** to choose which files to update. The group may be based on the original lecturer or a destination company. The account picker searches active lecturer accounts across the platform independently of the company field. The selected account stays selected when you change the destination company. Use **Dozentenkonto auswählen / Choose a lecturer account** on an individual file to override the group selection. When a staff import directly assigns a reviewed account ID, the staffing permission applies to that course only and leaves the company roster unchanged. The import checks current eligibility, agreements, schedule conflicts and company restrictions again when writing. After a rolled-back assignment error, correcting the account reopens only the affected rows.

When the selection itself contains separate parallel groups with identical matching details, review the listed files and confirm them together. The importer waits for the first delivery in each group to be confirmed before it creates another. For an identical file, choose **Als separaten Kurs prüfen / Review as a separate course** to include it in the review. The default skips identical files. Use **Alle Treffer überspringen / Skip all matches** to keep only new files or skip individual rows. A separate delivery still requires an available lecturer. A simultaneous second delivery cannot be assigned to someone already teaching at that time.

When creating or editing an eligible unaccepted paid offer, choose a platform percentage, a fixed platform amount per teaching day or a fixed amount for the entire offer. During creation, you can enter either side of the fixed split. The form calculates the other side from the customer price. A confirmed billable assignment uses its audited fee correction path. Choose a flat amount or a unit rate, calculate the total from the schedule if needed, and confirm the correction in its review.

In batch review, choose a destination company for unresolved rows or apply it explicitly to all remaining rows. Company contacts can use the destination picker within their own memberships. A company import saves a draft or sends a request for management review. The staff account picker applies the selected lecturer to the chosen group or to an individual file.

Ordinary course takeover uses the lecturer’s personal agreement for the full teaching period and a cleared CV. Subject and teaching language are recommendations. Availability and overlapping sessions are checked for each claim. A company change preserves the selected account. Direct assignment requires a personal agreement covering the scheduled work and a cleared CV. If the file is a duplicate, open the linked existing record. A duplicate detected during import is counted as skipped.

Administrators can allow a specific lecturer to claim and receive courses without the personal agreement or CV under **Verwaltung → Konten / Administration → Accounts**. The account-level setting still checks audience, active access and time conflicts. After correcting an account issue, use **Offene Importe erneut versuchen / Retry unfinished imports** to reuse the reviewed settings. Confirmed imports stay in the results. Temporary connection errors are retried once with the same request ID.

If a previous import succeeded and its course or assignment was later deleted, choose **Gelöschte Ziele neu importieren / Import deleted destinations again**. This creates a fresh request with the same reviewed selections and checks for existing records again. If one part of the original import is still present, open the existing record for review.

**Interne Aufträge mit Preis / Priced internal assignments**

Choose the ZIP under **Courses and delivery → Planning and import → Import JSON**. Check the company, lecturer account and total. Confirm the assignment and prices before importing. Keep each file’s proposed destination for a multi-company package. If names match several accounts, select the correct account for the group. A unique match can fill a missing price. A different existing price stays protected.

For confirmed internal work, include a numeric `offer.internal_customer_price` in EUR (0.01–1,000,000 with up to two decimal places). Use a linked company offer with an assignee, `published` for future sessions or `recorded` for existing work, and no separate lecturer pricing. The customer value goes entirely to the platform. Personal pay is zero. Staff need both finance management and gross-price access, plus normal course and assignment permissions. Confirm the named account and total before importing. Each assignment and its price commit together. For native batch calls set `p_publish=true` and normally `p_create_copy=false`. Matching uses company, course and job titles, the full schedule and confirmed lecturer. Choose **Vorhandenen Auftrag auswählen / Choose existing assignment** to resolve ambiguity or staff a matching vacant future internal assignment with a reviewed account. Send that local ID in `offer.existing_job_id` only in the reviewed staff RPC payload. Portable files cannot supply it. **Als eigene parallele Durchführung importieren / Import as a separate parallel course** creates a separate record with `p_create_copy=true`, no target ID and a fresh request ID. Keep the same request ID for retries. An import can fill its missing price without replacing existing course data. Conflicting prices, attachments on a backfill or ambiguous matches require review. Export including the lecturer to carry the price when authorised.

Use `offer.publication: "recorded"` for a linked internal staffing record that has already started. Include the exact lecturer name and the recorded terms text. Review and apply the assignment explicitly. The portal keeps the original session dates, creates a filled internal assignment and records the importing actor. It retains the current company, account and roster checks. Future sessions in an already started block also require current takeover eligibility and available times. Recorded staffing does not create an advertisement, commission or invoice. Put any historic terms in the terms field and use the internal customer price for the financial total. Export with the lecturer included to keep the recorded transfer state.

Company accounts use their own company in **JSON importieren / Import JSON**. The dialog offers company-specific examples for a template, a course with sessions, and a standalone request. Import a template or course for the selected company, or submit a standalone gross-priced assignment as a private request. Management reviews the proposed terms and budget before publication. In the company's request details, **Anfrage als JSON exportieren / Export request as JSON** downloads the company-visible request values. Once an assignment is active, use the normal company change request for alterations to the agreed dates, terms or price.

In the LMS or course detail, **Kursansicht als JSON herunterladen / Download course view as JSON** exports the current course description and schedule for the signed-in role. A company can also download its own reusable template from the template detail. Company-owned template and course package exports preserve the template's exam requirement and portable topic labels. Use **Exportproblem melden / Report an export issue** from a company export error to open a private support ticket. Company-owned unpublished drafts that satisfy the native dependency check can be revised, archived or permanently deleted after a reviewed preview.

In an owned course with 1–60 dated sessions, company accounts can open **Weitere Aktionen / More actions** and choose **Kurs für Import exportieren / Export course for import** under **Kursdaten (JSON) / Course data (JSON)**. The resulting package carries the course text, delivery type, teaching language, public on-site venue when available, and schedule. Import it under the destination company to create a new private draft. Configure online access and uploads in the destination course workspace.

For an account with access to a job detail page, **Auftragsdaten → Auftragsansicht exportieren / Assignment data → Export assignment view** downloads the fields visible in that view. It uses current job access and the signed-in lecturer's accepted schedule and terms where applicable. A company dispatch view uses the company-safe projection.

To transfer a template or course, open its detail view and select **Weitere Aktionen → JSON exportieren / More actions → Export JSON**. To transfer an assignment with its own pricing, terms and linked schedule, use the action in the assignment detail. The optional planning budget, shared file contents and current lecturer name are off initially. Included files are exact authorised versions and go through the destination's normal scanning and audience rules. Course packages include reusable planning content, schedule and optional ordinary course attachments. A linked on-site offer can carry a separate public assignment venue in `offer.location`. Eligible finance staff can transfer saved compensation components on gross-priced offers. Session-specific rates, breaks and physical delivery use exact start and end instants. Recheck those references when rescheduling. Linked net-priced offers retain the net basis without creating a commission ledger. Participant histories, grades, exams and submissions, attendance, account access, meeting links, documents for contracts, invoices and payment history belong to the source portal.

A package uses `format: "luminovia.course"` and `version: 1`. A `course` with no `run` creates a reusable template. Add `run` with an IANA time zone and every start/end pair to create a course. Add `offer` to create the full assignment. Marketplace offers include contractual terms, currency, rate basis and unit amount. For `fixed_total`, supply `offer.pricing.total_amount` equal to `amount`. For `per_day`, `per_hour` or `per_teaching_unit`, omit `total_amount` to calculate it from the schedule. The daily rate counts each distinct teaching date in `run.time_zone`, excluding the end instant of each session. Hourly rates use elapsed time. Teaching units use 45 minutes unless the included training configuration sets `unit_minutes`. Hourly and teaching-unit rates deduct matching unpaid breaks. Use up to six fractional digits in timestamps for calculated totals. The portal rounds the full total once to two decimal places. It keeps valid totals supplied in the file, and exports include the recorded total. With the appropriate commercial permission, gross pricing can include `offer.pricing.platform_percent` or `offer.pricing.platform_share_per_teaching_day`. The fixed amount is in the offer currency and applies to each distinct local teaching date in the destination schedule. The destination uses its current defaults for an omitted share. Scheduled slots require ISO timestamps with offsets. Structured delivery can refer to an existing active destination venue by exact name and override delivery per slot. Configure local contacts and any required online access in the destination. Historical assignments with split schedules or billed company-only staffing require separate review. New assignments use future dates and enter the current workflow.

Each package accepts up to 60 sessions and 10 ordinary attachments, up to 10 MiB per file and 24 MiB across all embedded files. The JSON file itself can be up to 34 MiB. Allowed attachments are PDF, TXT, PNG, JPEG, WebP and DOCX/XLSX/PPTX. The file's declared length, SHA-256 and audience are checked. Store downloads with budgets, names or shared files in an appropriately restricted location.

For native clients, `course_json_export` returns a metadata manifest. Fetch the listed versions through the authenticated file gateway to produce the portable JSON. `import_course_json` accepts exact scanned destination version IDs instead of Base64. Stage ordinary material as personal files owned by the importing account. For `job_before` or `job_after`, use a fresh personal upload with a request-bound `client_id`. Hash the UTF-8 fields `course-json-material-v1`, import request UUID in lowercase, audience, NFC-normalized and trimmed original filename, validated MIME and lowercase SHA-256, joined by single NUL bytes. For a subsequent identical attachment, use `course-json-material-v2` as the first field and append the 1-based position in the complete materials array as a decimal field. Use the first 16 digest bytes with UUID version bits set to 8 and variant bits set to `10`. Use the same reviewed payload and request ID on a retry. The browser handles this staging automatically. [API reference](API_REFERENCE.md)

## Edit existing planning by ID

Open the relevant assignment, company, company LMS settings, lecturer profile, course template, or scheduled course. Choose **Planung per JSON / JSON planning** and download the editable version, a fictional example, the JSON Schema or a short guide. A change package has `format: "luminovia.record.change"`, `version: 1`, a `kind`, a `target` with its exact `id` and `revision`, and the fields to change under `changes`. The exported fields reflect your current permissions and the record state. Keep the target and revision. Omitted fields keep their values. A single fixed-total amount also supplies the matching total. If someone saved a newer revision, reload it and reapply the relevant changes there. Record IDs belong to the current installation. To create a new assignment, use the separate `luminovia.course` package under **JSON importieren / Import JSON**. The installation generates its ID when it saves the new course or assignment.

In course and template details, company profiles and lecturer profiles, find JSON planning under **Weitere Aktionen / More actions**. The same company menu contains **LMS-Einstellungen per JSON / LMS settings with JSON** for active companies when the platform LMS is available. In **Kursbereitschaft / Course readiness**, open **Weitere Aktionen → Vorbereitung per JSON bearbeiten / More actions → Edit preparation with JSON**.

For assigned jobs, **Auftrag bearbeiten / Edit assignment** opens the direct staff form from the assignment header or course detail. Future dates use the original course time zone. Before saving, review the permitted lecturer compensation and enter a reason. The portal stores the earlier agreement and the resulting change with the acting account, date and reason. Earned or invoiced work and coordinated staffing keep their existing controls. The original accepted customer charge stays on its ledger. Company users can request changes for eligible linked assignments from their course or from the assignment changes page. [Assignment changes](#assignment-change-requests)

In **Kalender / Calendar**, open **Kalenderfunktionen → Weitere Aktionen → Kalender per JSON bearbeiten / Calendar functions → More actions → Edit calendar with JSON** and choose a scope and date range. Export the calendar snapshot, download editable commands for current scheduled items, or get an example and schema. Use `luminovia.calendar.commands`, version `1`, and a scope of `personal`, `availability` or `global`. Creation generates an ID. Updates and deletions require the exported item ID and `expected_version`. Personal events and availability belong to the current account. Platform event creation and publication follow the existing management rights and support `publish`, `unpublish`, `archive` and `recover`. Updating a published platform event returns it to draft. Each command file applies atomically with up to 100 operations. Calendar snapshots can cover up to 93 days.

## Export the administration log

In **Verwaltung → Plattformbetrieb → Verwaltungslog / Administration → Platform operations → Administration log**, apply the date and action filters, then download the JSON export. The export uses the same operational retention and restricted event fields as the current log. If more than 1,000 entries match, use a smaller date window or a specific action. The existing permission for clearing retained operational activity is separate.

## Platform as JSON

In the internal portal, open **Verwaltung → Plattformbetrieb → JSON-Import und -Export / Administration → Platform operations → JSON import and export**. Download the JSON Schema, the action catalogue with a template for each supported action, or an example for the record you need. Use the target search to find the ID of an existing record for the available resource types. Use the resulting ID for the course and company tools that operate on that same record. Load a plan and run a rehearsal to check the proposed changes with your current permissions. Review the result before explicitly applying the plan. For an eligible read, download the editable plan from the result and change only the fields you need. The browser route is `/admin/platform/json`. Links lead to course imports, calendar functions, finance exports, the administration log and chats where the current account has the corresponding access.

A version 1 `luminovia.platform.plan` contains 1–25 operations. A plan can combine companies, contacts, courses, assignments, lecturer profiles, classes, learning programmes, calendar entries and supported platform settings. Available actions and fields follow the selected resource and your normal Portal permissions. Keep credentials and hosting configuration outside plan files. The in-portal OpenAPI reference is at `/api/docs`. Select an operation and open **JSON-Schema und Anfragevorlage / JSON schema and request template** to download its OpenAPI schema and a request template. Replace the marked inputs with your own values before sending the request.

Use a unique `key` for each operation. To update or archive an existing record, obtain its current `id` and `revision` from a read. Settings that already identify the current account or installation can omit `id` where the schema permits. Each create gets a new ID. To use it in a later operation, place `{"$ref":"earlier_key"}` in the relevant field under `values`. For example, a plan can create a company, then its course template and a course draft. Rehearsal results show provisional values. Apply uses a single transaction and checks the current revisions and permissions again. [Linked example](../scripts/examples/platform-json/create-course-draft.example.json)

Use the **Beispiel für einen veröffentlichten Auftrag / Example for publishing an assignment** download for a complete offer with dates, terms and pricing. Set the destination company and adjust the example terms before rehearsing. To assign it directly, add the current lecturer’s exact display name under the package’s `offer.assignee.display_name`. A successful apply publishes an eligible offer without an assignee for the marketplace, or creates its confirmed allocation when an eligible assignee was specified. [Publication example](../scripts/examples/platform-json/publish-assignment.example.json)

For an existing unaccepted assignment, read the current job ID, revision and editable fields before changing its price. If `platform_share_per_teaching_day` is editable, put the desired amount in the job update's `values`. Supply the reason for the assignment history. The same field is available in the assignment's **Planung per JSON / JSON planning** download when your current role can edit it. [Daily platform share example](../scripts/examples/platform-json/change-platform-day-rate.example.json)

The course tools can read and update preparation requirements, exam configuration, eligible quiz drafts and structured curriculum drafts. Curriculum reviews and cross-course publication stay in the native curriculum workspace. A teaching-outline update uses the current lecturer's own clean file version and confirmed allocation. Quiz configuration uses the unpublished draft and requires the course's usual LMS access. Use the existing exam interface or its native API for submissions, grading and publication. [Course tools example](../scripts/examples/platform-json/read-course-tools.example.json)

The operations plans cover venues, structured delivery, company contact settings for dispatch, preparation templates and operational presets. Use the exact company or course-run ID where required. A venue, work template or operational preset can be archived through its own supported command and current revision. Account preferences use your current account as their target. A read can show your theme, notifications, calendar colours and other supported preferences, which you can update in a separate plan. [Training operations example](../scripts/examples/platform-json/create-training-operations.example.json) · [Personal preferences example](../scripts/examples/platform-json/read-personal-preferences.example.json)

To delete a record permanently, rehearse a plan containing only one `delete` operation. Check the dependencies, blockers and `can_confirm` in the result. Put the returned fingerprint in that operation's `revision` and confirm with `values: {"confirmation":"DELETE"}` when you apply. A confirmed plan queues the existing deletion operation. Follow its status in the Portal and resume any remaining cleanup through the existing Accounts deletion gateway. A deletion is complete when its native status is `completed`.

Use `POST /rest/v1/rpc/platform_json_targets` to look up IDs for supported record types. Searches are literal and match the visible label or UUID. The reply contains those records as `items` with `id` and `label`. To fetch another page, reuse the same kind and search text with the last reply's `next_cursor` as `p_after_id`. The Terminal example supports `--list`, `--query`, `--after-id` and `--limit`. Read the chosen record through the plan to obtain its current revision. [Lookup example](../scripts/examples/platform-json/README.md#find-record-ids)

Native clients call `POST /rest/v1/rpc/platform_json_plan` with `p_document`, a UUID in `p_request_id`, and `p_apply`. Use the existing OpenAPI server URL with the publishable key and current account token. The result uses `luminovia.platform.result`, version 1. Keep the same request ID and unchanged plan if a confirmation is uncertain. Start a new request ID when the plan changes. [Command-line example and instructions](../scripts/examples/platform-json/README.md)

### Direct API workflows

Use these documented endpoints for actions that have their own Portal workflow. Each uses the current actor, resource scope and operation-specific request schema. [API reference](API_REFERENCE.md)

| Task | API operations |
| --- | --- |
| Transfer a portable course or assignment | `POST /rest/v1/rpc/course_json_export`, `POST /rest/v1/rpc/import_course_json` |
| Upload, check or retrieve an authorised document version | `POST /functions/v1/files` |
| Invite a portal account and manage its roles | `POST /functions/v1/accounts/v1/invitations`, `PUT /functions/v1/accounts/v1/users/{id}/roles` |
| Submit or grade a text exam | `POST /rest/v1/rpc/course_text_exam_action` |
| Submit or review a support ticket | `POST /rest/v1/rpc/create_support_ticket`, `POST /rest/v1/rpc/update_support_ticket` |
| Resume a confirmed permanent deletion | `POST /functions/v1/accounts/v1/deletions/operations/{id}` |


## Import and review external teaching blocks

In **Kurse und Aufträge / Courses and assignments**, open the training-block import and select the existing company. Choose the v2 JSON or the ZIP containing its JSON and verified PDFs. A JSON-only preview can be paired with the matching local PDF files. The browser checks the archive path, filename, length and SHA-256. The private document gateway still verifies and scans any files explicitly uploaded later.

Review the preview before importing. New external rows create separate drafts with their actual session intervals. An exact native match stays in the review list. Shared session times with a different title can represent parallel courses and appear as a warning. A repeated import preserves edited fields and confirmed assignments. The separate internal schedule is visible in the management workflow and creates no additional offers. Scheduled session-window minutes describe the calendar intervals. The billing basis and teaching-unit counts come from approved terms.

Review each draft's title and code, description, session schedule, delivery, course status and exact EUR-cent offer. Keep the company-side plan values private. Confirm the archive's current edition and distribution rights before linking and releasing a document to a lecturer. An explicit, reasoned review is required to remove a planning condition or withdraw an offer. First teaching blocks can be reserved by module-qualified lecturers and need management confirmation. Documenting a completed first assignment permits later eligible claims of the same module. The ordinary assignment receipt retains its agreed terms.

For local or authorised staging acceptance, start an isolated test stack with fictional accounts, enable no real outbound provider, then run the migration and the training-block SQL workflow test. In the UI, preview and confirm the same fictional package twice. Check the management and lecturer views independently, including direct authenticated/anonymous requests. Publish and withdraw only fictional offers. If the feature needs to be rolled back, withdraw open offers through the audited workflow and retain confirmed assignments, recorded terms and migration history. Import and publication of real planning records require a separate release decision.

<a id="section-user-guide-find-and-claim-teaching-jobs"></a>

## Find and claim teaching jobs

Use `/jobs` for authorised teaching opportunities. Open **Filter & Ansichten / Filters & views** beside the results to refine the text, company, subjects, delivery, dates, fees or sort order. Choose **Filter anwenden / Apply filters** to run the search. Money bounds and sorting require one original currency. Rate comparisons also require one fee unit. Calendar matching checks your appointments, assignments and unavailable windows. **Weitere Aufträge laden / Load more offers** loads one more page and updates the result count.

**Angewendete Filter speichern / Save applied filters** stores the current applied search under your own name, at most 20 per account. Choose, rename or remove your private views across sessions; another account or ordinary administrator cannot open them. A version conflict requires loading/reviewing the current view. Copy the search URL for a deep link. Network failure preserves a draft; an authoritative permission denial hides private view content. Open `/jobs/<id>` for exact sessions, zone,
original currency, rate unit, compensation per position, requirements and current terms, independently of list paging. See [Job discovery](GUIDE.md#section-job-discovery).

Choose **Auftrag übernehmen / Claim assignment** while online after reviewing every session and accepting the displayed terms. The first eligible committed transaction for each available position wins; there is no routine administrator approval queue. Success appears only after the database confirms every session together. Filled/conflict/eligibility/prerequisite/stale-terms errors mean no new allocation was confirmed. A card movement or an availability hint does not establish acceptance.
Retry-safe requests prevent duplicate assignments.

After confirmation, the full block appears in your assigned calendar. Your accepted compensation, currency, terms, applicable contract reference and session instants remain preserved. Each new offer has one lecturer for all sessions. Earlier confirmed bookings retain their original price and schedule.

Open your confirmed assignment for your current assigned dates, agreed fee and terms, and links to the calendar and billing. If **Meine Auftragsdaten / My assignment details** reports a loading error, choose **Erneut versuchen / Try again** to reload your allocation.

To cancel your own future, uninvoiced complete assignment, open **Zuweisung stornieren / Cancel assignment**, enter a reason of 5–1000 characters and confirm. Wait for the server result. Started work or any invoice history requires separate management/financial review. A cancellation releases future calendar intervals and course-chat membership, retains accepted history, and moves the remaining vacancy to draft. Other confirmed lecturers remain confirmed. This records no payment or refund.

Management can explicitly reopen remaining future positions with a reason and an open deadline. An eligible replacement must then claim the complete block online. The same lecturer may submit a new claim after reopening; an old retry key still refers to its original cancelled history. Replacement is this audited workflow, not automatic substitute selection. See [Job lifecycle and capacity](GUIDE.md#section-job-lifecycle).

<a id="section-user-guide-waitlists-and-explicit-substitutes"></a>

## Urgent teaching cover

After management reopens a vacancy, eligible lecturers can claim it from the usual assignment list.

For an assigned teaching day affected by illness, report the day directly in the assignment. The dialog checks which sessions are still upcoming when you open it and again before confirming. **Meine zugewiesenen Termine / My assigned sessions** shows the remaining sessions after a partial release. Other lecturers find [urgent teaching cover](GUIDE.md#section-replacement-marketplace) in the regular assignment list.

<a id="section-user-guide-calendar-and-availability"></a>

## Calendar and availability

Open **Kalenderdatei exportieren / Export calendar file**, select a month and download an ICS snapshot of your current confirmed teaching sessions. For a busy month, choose **Zeitraum eingrenzen / Limit date range** and enter the first and last included date. The boundaries use the displayed calendar time zone. Private appointments are excluded until you explicitly choose to include them. Importing the file shares its titles/times with your selected calendar provider. Later changes/cancellations do not update an imported snapshot. Export reads the current server. If the selection exceeds 500 events, choose fewer dates and export again.
See [Calendar export](GUIDE.md#section-calendar-export).

At `/calendar`, choose month, week, day or agenda, navigate dates, and check the profile display time zone. Your private view contains your own editable events and confirmed assignments. Open a private event to edit/remove it, or use **Termin hinzufügen / Add event** to record precise start/end instants. Private appointments stay private and block overlapping new claims. A global calendar view contains explicitly published course sessions and global events, never other people's private
appointments. Confirmed teaching sessions open the assignment directly. A published course opens its single accessible assignment when available. Courses with multiple accessible assignments or without an offer retain the course operations view. A course session appears when it overlaps the displayed period. Sessions that end exactly at the start of the period or begin exactly at its end belong to the adjacent period. Course and company details appear according to your current access. Open a published global event for its plain text description, original event zone and optional HTTPS link. **Weitere Termine laden / Load more events** adds another server page for the visible calendar window (maximum 93 days). Loaded event counts exclude the separately displayed published course sessions.

Editing a private event saves the fields you changed. If another tab has already moved the appointment, reopen it and review its current dates and time zone before rescheduling it.

To add a private series, enter the first appointment and its time zone. Choose **Wiederholung / Repeat** and set a daily, weekly, monthly or yearly interval. Select weekdays for a weekly schedule or a calendar day or weekday position for a monthly schedule. End the series after a number of appointments or on an inclusive last date. Preview the dates, review them and then save them together. A series can contain up to 52 appointments. Individual appointments can be edited or deleted later. Use **Künftige Serientermine löschen / Delete future appointments in this series** to remove future appointments while retaining past and already started ones. The schedule uses local wall time. If any generated time is ambiguous or missing because of a clock change, adjust the rule before saving.

With current `courses.manage`, open **Kalenderfunktionen → Kurskalender / Calendar tools → Course calendar**, then **Globale Termine verwalten / Manage global events** for the selected period. **Globalen Termin erstellen / Create global event** records title, description, start/end, IANA zone and optional HTTPS link. **Als Entwurf speichern / Save as draft** keeps the event private. The editor stays open with its fields locked until saving finishes. Editing a published event withdraws its publication. Review the saved draft and explicitly **Veröffentlichen / Publish**. You can unpublish, archive or **Als Entwurf wiederherstellen /
Recover as draft**; recovery never publishes automatically. If an event is moved outside the displayed period, navigate to its new period. Search is literal and pages load explicitly. Concurrent edits preserve your draft; review/reload before another attempt. A lost-response retry uses the same operation identity. Private calendars remain private; this management screen grants no appointment access. See [event invitations](GUIDE.md#section-calendar-invitations) for recipient management and replies.

The `/availability` address now redirects to `/calendar`. The standalone availability-window editor is not part of the current interface. Existing unavailable windows still block overlapping new claims through the database, and the `my_availability`/`save_lecturer_availability` RPCs remain available to authorised clients. At `/calendar`, edit your own private appointments; they are separate from availability windows and never grant access to another person’s calendar.

The historical availability-window controls and their 93-day planning limit are described in the dated section below; this is not a current UI editing flow. Removing an availability window through an authorised API does not cancel an accepted job.

Under **Kalenderfunktionen / Calendar tools**, use **Kalenderanzeige in / Show calendar in** in **Anzeige / Display** to choose **Australia/Brisbane** or another display time zone. Berlin and Brisbane have different date and offset boundaries. Check the displayed zone when booking. An ambiguous or nonexistent Berlin daylight-saving local time must be resolved explicitly rather than guessed. Calendar display does not change the offer's intended zone or accepted instants.

The calendar also offers an explicit fresh personal ICS download and revocable read-only subscriptions. Choose whether to include your own private appointments; that option does not grant access to anyone else's calendar. A subscription URL is a private capability: give it only to your chosen calendar application, and revoke/rotate it if shared accidentally. Its expiry and current account access still apply. The renewal dialog stays open while the server confirms the new address. Revoking another subscription keeps the displayed address available. Google/Outlook/installed-device subscription behaviour requires actual platform
acceptance; creating a URL alone does not prove synchronisation. The separate offline snapshot option is described below. See [Calendar connections](GUIDE.md#section-calendar-connections).

<a id="section-user-guide-management-job-creation-and-board"></a>

## Management job creation and board

Authorised management uses `/admin` with current database permissions. Specify all sessions and their IANA zone, currency/rate unit, terms, requirements, optional claim deadline and draft/publication choice. The deadline must be finite, future and no later than the first session; blank means no deadline. Scheduled publication is not yet available. Under gross-finance permission, Administration configures distinct regular-lecturer and senior-lecturer percentage defaults, plus optional individual
percentage or daily-rate overrides. Without a personal override, each new role-split offer captures the matching role percentage; 50 percent is only the fallback when no policy has been configured. An individual setting overrides that person's future quotes; the editor marks whether the shown value is inherited or customized. The EUR 200/day value is a fixed-rate fallback or explicit individual choice. Select the customer organisation and enter its full fee per unit and in total. Management
without gross-finance access cannot inspect or change these private compensation settings. A fixed-total rate and total stay synchronized. Later settings changes affect future quotes; accepted compensation remains unchanged.

Each new offer assigns one lecturer to the entire teaching block. Enter each date's start and end. The assistant shows the applicable rate and role-based fee preview, then lets you save a private draft or publish the reviewed offer. Earlier accepted bookings and agreed fees remain available in the history.

The **Auftragsboard / Offer board** lists the latest 500 offers in draft, published, filled and archived columns. The search covers all loaded offers. Each column initially displays up to 24 cards and offers **Weitere anzeigen / Show more** for the next group. For never-accepted offers, use the status selector or the separate drag handle (pointer, or Space/arrow keys/Space; Escape cancels). Moving an offer to Published opens a review showing the exact offer. Confirm publishing separately. A board move never assigns a lecturer. Filled and accepted-history cards have no drag/status shortcut. Open the detail view for history, safe duplication, metadata and deadline editing, cancellation and reasoned reopening. New copies are unpublished and do not copy people, contracts, invoices, documents or chat membership. Dates of past work require a new course plan. Accepted fees/terms/dates cannot be silently edited.

Use fictional customers and documents locally. [Job lifecycle](GUIDE.md#section-job-lifecycle) details the safety boundaries; [course-building-block templates](GUIDE.md#section-course-building-blocks) explains source-linked course offers. The complete target remains in the persistent plan.

<a id="section-user-guide-client-portal-and-full-fee-visibility"></a>

## Client portal and full-fee visibility

In **Unternehmen → Ansprechpersonen / Companies → Contacts**, open **Standardkontakt und Klassen / Default contact and classes** to choose a default contact and manage company classes and meeting rooms. This is available with Premium off. A course-specific contact overrides the company default. Existing and new courses with no usable selection inherit the current standard contact automatically. If the company has never saved a setting, a single reachable active contact can be used. Choose a standard contact when several are available. An explicitly cleared company setting leaves that course fallback empty. Directly saved course contacts keep their assignments. Open an own job from the company portal and choose **Klasse bearbeiten / Edit class**. Management and administrators choose the company in the offer editor where a company move is permitted and then choose an available class. Saving the selection stores the current class room on the job. An explicit reapply copies revised room defaults. The organisation and its contact become visible to the assigned lecturer according to the disclosure rule in administration.

In company course readiness, **Kurskontakt bearbeiten / Edit course contact** opens the default contact editor for that course’s company.

The offer editor always shows the job's company. Management and administrators can move a draft or unaccepted open job attached to its own unpublished course run, including older offers. Company requests, existing assignments, financial records and dependent course activity keep their original organisation. Company accounts open their current organisation's jobs in the company portal.

Open **Klassenfeedback / Class feedback** beside a company class to see stars and comments and add a class comment. Assigned lecturers can open the same section on their job and submit or revise a rating after their last confirmed session. If the same class is linked to the Premium course workspace, both entry points use the same rating.

For a learner account, management can choose **Kursteilnehmer:in / Participant** in **Konten & Zugänge / Accounts & access**. Search for an active company. Then search and choose one of that company's classes. This also works when assigning the participant role to an existing subordinate account. In the company portal, open the matching company's **Teilnehmende / Participants** to select a class when inviting someone or to change an active participant's class in their details. The participant accepts a new company link before it becomes active. Course enrolment is a separate action.

`/client` is the **Kundenportal / Client portal** for an associated client account and authorised platform management. It differs from `/clients`, the internal customer/contact directory. A client sees only its active associated organisations, their course requests and full client fees, confirmed assignment sums and assigned teachers. EUR, AUD, USD and CHF remain separate. The request volume and confirmed assignment sum are agreement values, not proof of a bank payment.

Find **Kursanfragen / Course requests** immediately below the company shortcuts. Search by request title, company or assigned lecturer. Open **Filter / Filters** beside the search to choose a company, period or status. A selected company is carried into a new request and can be reviewed in its form.

In **Unternehmen / Companies**, management can assign existing lecturer accounts to a company or RTO. Company contacts can remove links for their own company under **Eigene Dozierende / Company lecturers**. The lecturer's portal account and existing confirmed assignments remain available. Removing a link revokes eligibility for new company-only assignments.

When the selected company has active assigned lecturers, its course request offers **Nur für eigene Dozierende ausschreiben / List for company lecturers only**. The reviewed publication retains that choice. Other lecturers cannot discover or claim the offer. Company users and authorised staff retain their scoped access. New internal requests skip the pricing fields and the commission controls at publication. Confirmed internal assignments do not become earnings or invoices in the portal.

Course and job managers can also choose **Auftrag erstellen / Create assignment** from the saved course run. Choose the company-only audience for an internal assignment, then save and open the publication review. The review reports billing and whether at least one currently eligible lecturer is available for the complete block. It does not reserve a lecturer or expose private calendar data. Saving an internal offer for one run does not restrict other independently billed offers on that run. The course list distinguishes internal publication, marketplace publication and filled positions.

Open **Auftrag ansehen / View assignment** from the course run to see the current status, company and, where your account can view the allocations, all currently confirmed lecturers at the top of the assignment. Cancelled allocations do not appear there. Company accounts can open the linked assignments for their own courses. When an assignment allows changes, **Änderung beantragen / Request a change** opens the request for that assignment. Management reviews the submitted request before it can change the confirmed order.

When a complete course offer is first published, active lecturers who can see it and have enabled job updates receive a portal notice. A generic push is queued for each enabled device even if email is off. Lecturers with email enabled and a confirmed sign-in address also receive the existing email with the title, description, personal fee in the original currency where available, and a direct assignment link. Calendar availability and contract status do not narrow that audience. Company-only offers go only to the company's active lecturer roster. Drafts, existing publications and later edits do not trigger a new announcement. External delivery requires the corresponding enabled worker and transport. Quiet hours, preferences and current access are checked again before sending.

Choose **Kurs anfragen / Request a course** and enter the title, topics, delivery and sessions in the intended time zone. The selected company filter supplies the organisation. If the view includes several companies, choose which company is making the request. Add whole required teaching units and choose 45 or 60 minutes per unit. Required teaching minutes must fit the actual session time. List required documents one per line and enter preparation instructions.

For an external request, choose the pricing basis and currency, then enter the agreed maximum amount. The amount starts empty. The budget preview displays the entered rate and applicable quantity. It uses the number of required teaching units for a unit rate, the distinct local teaching dates for a day rate, or the entered amount for a fixed assignment price. Saving records the total for review. Only authorised management sees and sets the compensation split during publication. A saved request awaits review before a lecturer can be assigned. The portal keeps the selected time zone and the exact start and end instants. After an interrupted response, retry with the same request values to recover the saved request.

After saving, the portal opens the confirmed request. Choose **Alle Anfragen anzeigen / Show all requests** to return to the overview with your filters.

Submitting a course request queues a receipt for the submitting company account. When a lecturer takes over the assignment, the company receives a second message with a link to the company portal, where it can review and confirm the assignment. The existing 72-hour automatic confirmation applies to undecided assignments. If the requester is unavailable or staff created the order, delivery uses the standard contact when its address belongs to a verified company account, or the earliest eligible company account. Both messages require active company membership and a verified sign-in address. They run through the configured transactional mail worker, respect quiet hours and are independent of optional email updates.

When a receipt refers to a course request, its email and portal inbox links open that request after sign-in. A receipt for an assignment without a linked request opens the company portal.

If the linked request is unavailable, choose **Alle Anfragen anzeigen / Show all requests** to return to the overview. The company filter also applies to **Weitere Aufträge / Other assignments**, which lists assignments created separately from course requests.

Open **Unterrichtsbedarf und Unterlagen / Teaching brief and documents** on the request card to review or revise this brief. Before publication, changes use the original observed revision; a conflict retains your draft until you explicitly reload/review current state. Upload/share only your own supported materials or reports for this organisation. Contracts, CVs, qualification evidence and invoices are excluded. The share fixes a specific format-validated version and can be removed before publication; later
private replacements are not automatically shared. The paged request history retains earlier briefs and publication/cancellation events. A temporary connection or gateway failure on the next page keeps confirmed versions visible while you retry that page. Other errors, including access denial or an expired session, hide the history until it loads successfully again. Published/cancelled requests are read-only. Cancellation of converted work follows the job lifecycle, not a request shortcut. See [Request briefs](GUIDE.md#section-client-request-briefs).

No public default percentage or freely editable per-request percentage is supplied.

Administration reviews the request and chooses **Als Lehrauftrag veröffentlichen / Publish teaching assignment**, reviews the configured confidential compensation policy and lecturer terms, then publishes. The eligible lecturer marketplace uses the existing first-committed whole-job claim; there is no routine lecturer approval queue. Once claimed, the client sees the assigned teacher(s) and the agreed full assignment sum. For explicit multi-position administrative
offers, the portal lists all current lecturers, counts the course once, and sums current accepted full-fee positions. Cancelled historical positions remain preserved without doubling current spend. Client-originated course requests themselves keep their original single-position total. The client view does not disclose the lecturer's compensation or the platform's share.

A lecturer sees only their currently authorised **Dozierendenhonorar / Lecturer compensation** in offer cards/detail, accepted terms, earnings and invoice preparation. Prospective role-priced compensation uses the offer's captured confidential policy and the current eligible role. Search bounds/order and dashboard suggestions use that same quote. A restricted/unavailable amount is labelled **Honorar geschützt / Compensation restricted**, rather than zero, and cannot be claimed as a fabricated
zero-price offer. Actual zero compensation, when explicitly returned by the server, remains a distinct value. Role/policy changes can invalidate an old result page; refresh and review the current quote. Consent binds the displayed amount/currency/unit/terms as well as its version.

Accepted full/net/platform snapshots cannot be repriced by a later policy/role change. Legacy deals retain their original compensation; missing historical full-price/platform data remain unknown. No public default split, tax, payroll or currency conversion is assumed.

<a id="section-user-guide-course-workspaces-customers-and-participants"></a>

## Course workspaces, customers and participants

The internal course and assignment list opens one record per scheduled course.
Recorded staffing and visibility are shown independently. A manager can save the
course details first, then use the assignment overview to review its teaching
offer and explicitly publish it to the intended audience. The overview includes
the current authorized price split and the lecturer's own accepted compensation.
Open the same course overview from the course list or calendar. A direct course
link loads that course before the full catalogue. The upper action row shows the
available editing options. The template preview keeps its actions above the
expandable description, syllabus and prerequisites. On an eligible confirmed single-position
assignment, **Termine oder Honorar korrigieren / Correct dates or compensation**
opens the direct staff editor. **Kursdaten bearbeiten / Edit course details**
opens the course run settings. The full course and assignment descriptions expand
in place while the action row stays together. Company contacts can open **Auftrag
ansehen / View assignment** or submit **Änderung für … beantragen / Request a
change to …** from their own company's course. Staff open the linked job through
**Ausschreibung und Verlauf / Offer details and history**.
The **Kursmaterial und Zusammenarbeit / Course materials and collaboration**
shortcut appears when the platform and the selected course both have active LMS access.

The contact backfill assigns a reachable company contact to existing courses
with an ongoing or future session and no prior contact selection. It uses the
company's saved default or the sole reachable contact when the company has no
saved choice. Courses with ambiguous contacts or a deliberately cleared contact
still need a manual selection where that control is available.

A reusable template can include an optional planning total and currency. Finance
editors opening a new course offer can use that value as an editable fixed-total
starting point. Template amounts are private to authorized staff and the owning
company. Saving a new default never reprices an existing or accepted commitment.

Open **Planung und Import / Planning and import** to start the course and assignment creator. Resume saved work from **Kurs- und Auftragsentwürfe / Course and assignment drafts** in the same section. The creator saves your progress automatically as an actor-owned server revision. A stale revision requires a reload before continuing. If the reload fails, your open form keeps its current input. Use the draft library to copy a draft or delete it after confirmation. In an active Academy, open the same course editor from **Lernen / Learning**. After a connection interruption, the same window offers to restore unsaved edits once Academy access is confirmed again. Review those edits before saving them. If the connection drops while the editor is open, keep that window open and save again when online. The portal asks before closing the course creator while edits are still awaiting a confirmed save. This includes an edit you undo while the previous version is still saving. After creation, resume the saved run from its course workspace. In the portal, where your role permits it, choose the separate teaching offer review after saving the course draft.

In the course workspace, select **Kurstermine / Course dates**, then open **Durchführung und Lernorte / Delivery and venues**. Set course defaults, then enable **Individuelle Termineinstellungen ermöglichen / Allow individual session settings** to change selected sessions, including their teaching instructions. The editor holds these fields until the server confirms a save. Hybrid supplies both a physical venue and a joining link. Mixed describes a course with different modes on separate dates. Turning off the individual settings keeps them available. **Auf Kursstandard zurücksetzen / Reset to course default** removes a session override. Use **Lernorte der Organisation / Organisation venues** to create, revise, archive or choose a default venue. A directory change does not move a previously configured course.

Direct course links open the requested run after loading. If the run is unavailable for your account, dismiss the notice to continue from the current tab.

From a saved course, **Auftrag erstellen / Create assignment** opens the offer wizard. Enter the listing details, review the price and fee, then save an unpublished offer or continue to its publication review. A fixed price uses one field for the whole assignment. A saved template budget can prefill the price, currency and rate basis. For daily, hourly or 45-minute teaching-unit prices, the assistant calculates a suggested total from the saved schedule. Review the total before proceeding. Company staff enter the amount they pay. Authorised platform management and administrators can review and set the platform share. New offers use 50% when the installation has no configured compensation policy. Lecturers see their own fee.

Standalone assignments in administration use the same three steps. Enter the company, listing and dates, then set the fee and review. When a date is incomplete or invalid, the wizard takes you to the relevant field. For overlapping dates it takes you to the schedule. The portal autosaves private working edits. **Auftragsentwurf speichern / Save assignment draft** creates a finished private offer. **Veröffentlichung prüfen / Review publication** creates that offer and opens the confirmation. The listing appears to eligible lecturers after the separate publish action succeeds.

Use **Kurs kopieren / Copy course** to review an independent draft from an existing course. Choose whether to reuse its template, copy its content or start with a blank template. Dates can be retained, shifted in the original time zone or omitted. Review selected existing venues, contacts, open preparation tasks and eligible material versions before saving.

For a current teaching offer, add qualification and teaching-language preferences in the offer's management area. The allocation review lists availability and applicable agreements, then shows matching preferences. **Freigabeoptionen / Publication options** lets you configure a timed release or an invitation window when you need one. An existing plan and invitations appear in the assignment history. Pending invitations can be withdrawn. A changed offer or lost permission prevents its scheduled publication.

In the protected teaching offer pricing panel, **Zuschläge und Zusatzhonorare / Allowances and additional fees** lets authorised staff configure individual amounts and applicable on-site allowances. A selected **Kundenvorlage / Customer preset** copies the reviewed commercial values into a new offer. An already accepted outcome retains the recorded terms and currency.

Use **Beträge prüfen / Review amounts** after changing an allowance or unpaid break. When a verified quote is available, the browser can recalculate the preview from its base amounts, teaching days and sessions. The editor labels these local estimates. The server verifies the terms and recalculates the agreement when you save. Reload the offer if another person has changed it.

If an offer draft save loses its connection, keep the editor open until you are online. Use the retry action if the automatic save reports an error. The editor checks the unconfirmed save before submitting newer edits. If another window has saved a change, choose **Gespeicherten Stand laden / Load saved revision**. If loading fails, the open form keeps your input so you can try again or copy it. When you navigate away with an autosave pending, the editor stays open until the save is confirmed or you choose to leave. Starting, reopening or copying a different draft asks for a decision when the current changes are still unsaved.

With course-management permission, choose **Kurs planen / Plan course** in the calendar header. Choose a teaching day in the form or select a free date or time slot in the calendar. An all-day selection starts the draft on its first day at 09:00–17:00. A timed selection supplies its local start and end in the calendar's display time zone. The new course form opens with editable times. It saves only through the existing course action.

In the company course catalogue, choose **Kurs anlegen / Create course**, select the company and one of its active templates. If the company has no current template, create one and continue directly into the course draft. **Kursmaterial hochladen / Upload course material** opens the course’s scanned-file upload in Standard and Premium.

In the internal **Kurse & Durchführungen / Courses & delivery** editor, add one row per teaching session with **Termin ergänzen / Add session**. Enter the start and end in the course time zone. Existing dates remain editable individually. If you close an existing course with unsaved edits, you can keep editing or discard those changes and return to the course details. Archive and restore courses from the course list. Closing the assignment assistant returns to the list. If the autosave is still pending, the assistant keeps the existing warning before discarding unsaved edits.

In an editable Academy draft, enter the start and end of each teaching day in its own row. Use **Termin hinzufügen / Add session** for another day. Existing sessions keep their identifiers when edited.

In the Academy, the signed licence selects Standard or Premium. Standard includes course planning, invitations, materials, curricula and progress. Under **Durchführung und Lernorte / Delivery and learning locations**, enrolled participants can find configured meeting and venue details for their course. An existing licence with the LMS module keeps the previously licensed Premium access. A package change leaves saved records in place. During grace, continue using views supported by your package and role until the licence expires.

For separate drafts from the same template, open **Kursserie planen / Plan a course series**. Enter a first possible start date and use **Starttage wiederholen / Repeat start dates** to fill empty date slots and add more runs, up to 12. Each run keeps its own class, delivery mode and venue. Review the final teaching dates and room/class conflicts before saving the drafts.

Open a run from the saved series and choose **Serienmuster bearbeiten / Edit series pattern**. Select the future drafts that should change, adjust their teaching days and hours, and review the old and proposed appointments. Confirm the change after reviewing conflicts. For a legacy series, enter the pattern explicitly. The original time zone and unchanged appointments are retained. Published, past, archived or allocated runs and their data remain protected. If another person saves a change first, reload the series and review again. If the reload fails, your entries remain in the open editor. Authorised Academy managers can edit with an active licence, and can read existing patterns during grace.

### Archive or restore several courses

The internal course list exposes unfinished personal drafts above the filters. Filtered courses appear in separate sections with their own pagination. Drafts appear first, followed by current courses, upcoming courses with the nearest start first, undated entries and completed courses with the latest end first. A published or staffed assignment moves a planned run into its time section. Status and phase badges distinguish publication from teaching progress. The preparation ring uses red below 34%, amber below 67% and green thereafter, alongside its percentage. Opening the linked assignment keeps Courses selected in navigation. The assignment editor links to pricing and offers direct fee corrections when permitted. Once the dates and company are set, choose **Auftrag erstellen / Create assignment**. A scheduled course without an offer has **Auftrag erstellen / Create assignment** in its row. With one saved draft, **Veröffentlichung prüfen / Review publication** opens that exact draft for review from the same row. The course detail lists all drafts when there are several. The list confirms publication and shows the updated assignment state. **Veröffentlichte Aufträge / Published assignments** shows whether an offer is open, filled or closed. Use the assignment status and lecturer filters together. Select **Archivierte Durchführungen / Archived runs** in the status filter to find archived courses. If a run has several offers, any open position takes priority over a filled offer, and additional drafts are available under **Weitere Aktionen / More actions**.

When preparing a new priced assignment, enter the agreed total for a flat rate. For a day, hour or lesson-unit rate, enter the price per unit. **Berechneter Gesamtbetrag / Calculated total** shows how it multiplies by the scheduled quantity. Day rates count distinct local teaching dates. Hour and lesson rates use the duration of the planned sessions. A lesson is 45 minutes by default, or uses the duration in the applied customer preset. The form rounds the full amount to cents once before applying the platform share. For hourly and teaching-unit offers you can enter break minutes or up to 12 separate start and end times per session in the course time zone. Windows must fit entirely inside a session and may not overlap. For teaching units, an optional daily ceiling applies once to all sessions on the same local date, after breaks. Split overnight sessions at midnight to enter break windows or a time-based ceiling. For example, two three-hour sessions with one 45-minute break total seven 45-minute units. With a six-unit daily ceiling and a rate of €40, the quoted total for that day is €240. At a 25% platform share, €60 goes to the platform and €180 to the lecturer. An explicit net unit quantity overrides the duration calculation for that session. You can apply the first row to all sessions. The editor keeps these entries in an unfinished draft. At creation, an adjusted quote becomes an agreed fixed total and the session quantities and breaks appear in the terms. The final amount is not automatically repriced after later schedule changes.

For eligible company-priced offers, enter either side of the percentage split, a fixed platform amount per teaching day or a fixed allocation. Entering a daily lecturer fee under fixed allocation sets the lecturer total for the current number of distinct teaching days. The daily lecturer amount is retained in the draft and the split recalculates when teaching days or the price change. Check the preview after changing the schedule. Remove a conflicting preset before entering custom breaks or units. For a confirmed fixed fee, authorised direct correction can calculate a replacement total by day, 45-minute unit or percentage of a visible agreed budget. When editing an unaccepted offer, you can also set an exact platform amount for the whole offer. The preview shows the company price, platform share and lecturer fee before saving. Several sessions on the same local date count as one teaching day. Editing the split retains the saved customer price. Changing a unit price uses the saved billing quantity when available. The lecturer's authorised view shows their own fee. Accepted prices follow their stored agreement.

An authorised gross-finance operator can record a customer price on a confirmed internal course from its assignment. For their own internal assignments, the operator can also enter periods under **Meine Finanzen → Meine bestätigten Aufträge → Kundenpreise nach Zeitraum erfassen**. Use the date and amount fields or select **JSON einfügen / Paste JSON**. Switching preserves both drafts and only the visible input is applied. Paste a JSON array with `from`, `through` and `amount`. Only the selected period's internal courses are considered. For a single confirmed internal course choose fixed, daily, hourly or 45-minute teaching-unit pricing. Enter a standard break duration or choose the specific session for each break window. For teaching-unit pricing you may also enter a daily maximum or use explicit net units per day instead of break deductions. The server verifies the total and saves the basis with the price. The first course session in its local time zone selects the period. A batch leaves differing recorded prices protected. The platform forecast includes the recorded amount as customer revenue and platform margin while the internal assignment retains zero personal fees. This price does not create an invoice or payment. Confirmed internal courses and their dates also appear in personal finances.

In **Kurse und Durchführungen / Courses and runs**, start selection on a course to select all results matching the current filters, including courses below the visible page. A reviewed archive or deletion processes up to 50 courses in one operation. Its button shows which group is next. Remaining courses stay selected after a completed or partially completed operation. Review the removal scope and blockers before confirming permanent deletion.

Management can confirm a lecturer while the offer is a draft. The offer stays in **Entwürfe / Draft offers** until an authorised user reviews and publishes it. A published assignment with a confirmed lecturer appears as filled. The lecturer keeps the booked sessions and agreed fee. A published assignment with no confirmed lecturer is open to eligible lecturers.

A course run can have its own dates before it has a teaching offer. **Vorlagen / Templates** contains the reusable course content. Each template and course has its own card accent in the list. The labelled status badge shows whether the assignment is a draft, open, filled or closed. On the management course cards, use the checkboxes to start the selection or choose all courses in the current scope. Changing the filters preserves your current selection. Choosing all again replaces it with the displayed scope. In the Academy, open **Kursarchiv verwalten / Manage course archive** in the Learning hub and choose current or archived courses. Open **Archivierung prüfen / Review archive** or **Wiederherstellung prüfen / Review restore** and review the selected courses before confirming. The server rejects the whole change if a course is stale or locked. Publication, scheduled appointments and enrolments retain their recorded values. Academy course managers can read the archive in grace and make changes while the licence is active.

On the internal course list, **Auswahl löschen / Delete selected** opens a
permanent-deletion review for the next group of selected runs. Each course lists the
records covered by its deletion plan and any blockers. Confirm the reviewed group
once by entering `DELETE`. The portal executes the reviewed deletions in order. For more than ten courses, the initial checks run inline. Select **Löschprüfung öffnen / Open deletion review** to review results. After confirmation the progress runs inline too. Select the progress indicator to reopen the report. Smaller selections open the review dialog immediately. Keep the page and selection open until the report appears. Leaving interrupts further submissions. Large selections request up to ten previews per call. For a course with no pending uploads or stored objects, the service can verify and remove its owned relational data in a single transaction after confirmation. Files with exact version paths still require verified clean and quarantine bucket cleanup. Completed operations release review snapshots and selectors. Audit records, retry receipts, protected evidence, path fences and shared originals remain.
If a deletion stops or needs cleanup, completed courses stay deleted and the
remaining selection is available for review. Resume an interrupted operation
under **Unvollständige Löschvorgänge / Incomplete deletion operations**.

In the course detail or workspace, **Kurszeitleiste / Course timeline** lists teaching dates. Current staff also see committed planning and publication events on that course. A confirmed series change appears on each changed run. The timeline shows recorded archive and restoration events after restoration. Managers with assignment authority can see when a linked instructor assignment was confirmed or released.

For a customer with recurring training arrangements, maintain named operational presets in its company record. The course creator and series planner let you explicitly adopt the current preset revision. Review its time zone, suggested teaching times, contact, structured venue and instructions before saving. A series can retain its own delivery choices per run. Meeting credentials are entered in the course.

In the internal portal, **Kurse & Durchführungen / Courses & delivery** shows up to 24 matching runs or templates per page. Switch views above the filters. Search covers the whole accessible list. To import records, open the import dialog next to the create action in the selected view. Use the page controls to browse, or open a course directly from its existing link.

Lecturers open **Meine Kurse / My courses** in **Kurse & Durchführungen / Courses & delivery** to see their available course runs. Choose **Kursmaterialien / Course materials** in the course catalogue to open the library. Participants open their enrolled courses from **LMS** in the sidebar. The LMS shows the currently authorised courses on colour-accented cards, with available dates, the assigned lecturers and elapsed scheduled sessions. Search checks all currently visible courses, including courses outside the first page. **Weitere Kurse laden / Load more courses** shows the next page. Searching preserves the accents of courses you have already seen. This schedule count tracks time. Lecturers and course managers open **Kursbereitschaft / Course readiness** for their checklist. On a narrow screen, choose the LMS section and select **Öffnen / Open**. Shown sections depend on the account and selected course. The LMS checks current course permissions and displays links before loading the full workspace. Classes and participants may also provide a company directory to eligible company contacts and staff. In **LMS → Teilnehmende / Participants**, choose a course to open its roster. Course managers and authorised company contacts can open **Teilnehmende einschreiben / Enrol participants** for the selected course. Existing `/learning` course and material bookmarks, and direct class-log and review links, remain available. `/courses/:id/workspace` assembles different authorised views for current course management, confirmed assigned lecturers, enrolled/completed learners and linked customer organisations. A link is not an access grant; cancellation/removal/suspension can make a previously available page or download unavailable.

### LMS navigation and attendance

Open **LMS → Kurse / Courses** and choose a course from the list. Search by course title, company or assigned lecturer. Company accounts see the courses of their current company. Classes, participants, learning programmes, learning analyses and instructor ratings use the same company automatically. If a company account has more than one active company assignment, ask administration to check the assignment. Staff with cross-company permission can select an organisation. Participants see their own course enrolments and assigned programmes. The selected course stays open while you switch between teaching, assessment and organisation. **Schulklassen / Classes**, **Teilnehmende / Participants** and **Lernprogramme / Learning programmes** in the LMS header are company-wide tools. Course-specific class assignment and enrolment are inside the course. Authorised staff can open portfolio-wide analytics from **Lernanalysen / Learning analytics**.

The internal portal requires one active company assignment for company access to course catalogue entries, course dates, templates and course chat protection settings.

- In **Kurs & Unterricht / Course & teaching**, find dates, materials, attendance, the class log and any available course chat. The register opens the running or last started session. When none has started, it opens the first scheduled session. A session selected manually stays in the course URL. Management, assigned lecturers and authorised company contacts can use the register. Enrolled learners see their own statuses.
- In **Aufgaben & Bewertungen / Assignments & assessments**, authorised users can open practice activities, assignments, exams, quiz grades, weighted grades and evaluations. The available sections depend on the course package and the caller's role.
- In **Kursorganisation / Course organisation**, find the course's participants, class and readiness checklist where you have access. Previous course-tool bookmarks still resolve within your current course scope.

When a course tool asks you to choose a course, use **Kurse suchen / Search courses** to find courses outside the first page. **Weitere Kurse laden / Load more courses** adds options to the list. A direct link to an individual course opens its current tool actions as soon as the portal verifies access. **Kursbereitschaft / Course readiness** shows upcoming, ongoing and unscheduled courses. Select **Beendete Kurse anzeigen / Show ended courses** to include courses that ended in the last 30 days.

Company contacts and course management can open **Kursstatistik / Course statistics** within the course. Attendance counts are based on recorded present, absent and excused entries from completed sessions of that course. The rate uses present and absent marks, as in Learning analytics. Excused and open entries are shown separately. Filter the roster for missing marks, absences or excused absences. The filter applies before pagination and the totals continue to cover the course. The participant table and the per-session register link show who attended. Premium also shows each current instructor’s rating average and count after the last session.

Open **LMS → Dozierendenbewertungen / Instructor ratings** for the selected company’s completed Premium courses. Green starts at four stars, amber at three and red below three. An instructor without ratings has a neutral status. The report uses ratings from the selected company’s courses.

Course cards and details in the lecturer view are available while organisation names and topic labels load. Search uses the available course information and picks up organisation names when they arrive. If additional information fails to load, **Erneut versuchen / Try again** reloads it from the course list.

Choose a section in the course workspace, or use **Kursbereich / Course section** on a narrow screen. Each authorised section can also be opened from its direct link.

Editors can publish a numbered welcome revision with the course description, learning objectives and joining instructions. The same workspace shows course dates and authorised contacts, teachers and shared attachments. In the portal, choose **LMS-Kurse / LMS courses** in the course workspace or material library to return to the course list. Course materials and exam PDFs undergo bounded format and signature checks before publication. Anyone with current access to a published course file can download the exact validated version. Assigned lecturers can choose **Aus Kurs entfernen / Remove from course** beside shares of their own materials. In the internal edition, linked companies can remove any material or report shared with them in their courses and can also remove company-published materials and Premium reports shared with other audiences. The selected audience still controls access to the file. Participants can view and download files shared with their course role. Course managers and administrators can remove course material and report shares in their scope. Attendance evidence follows its own workflow. Removing a share keeps the source in Files. Its owner can then use the reviewed permanent deletion flow for an unused personal material, subject to other active references and acknowledgements. Answers and marking materials stay in the authorised exam staff view. Turning off the course exam hides the student exam area and denies subsequent download requests.

### Curriculum revisions and the materials library

In an internal Premium course or an active Academy, open **Kursinhalte / Course content** to edit modules and lessons or read the published material within your course role. Compare the open draft with its latest published revision. Archive or restore a module or lesson inside the draft, then save and publish. Learners pinned to the new revision see its active sections. Learners already pinned to older revisions keep them until a course manager explicitly migrates an active enrolment. Use **Kursmaterialien / Course materials** for shared files and **Lernaktivitäten / Learning activities** for native practice tasks and mini quizzes.

Open an active module in the destination draft and choose **Lektionsbibliothek / Lesson library**. Search by course, module or lesson title across courses you currently teach or manage in the same organisation. **Lektion übernehmen / Copy lesson** adds a separately editable lesson with a new ID to the destination draft. The source publication retains its content and version. The copy includes material links whose exact validated file versions are already shared with learners in the destination course. Save and publish the destination draft through its usual workflow.

Use **Freigabe anfragen / Request approval** to lock the exact saved draft for optional curriculum review. A course manager can approve it or return it for revision. An approved draft can be published manually or scheduled using the course time zone on installations with the PostgreSQL publication job. Cancelling the review unlocks the draft. The scheduled job rechecks the saved revision, course entitlement and manager's current authority before publishing.

In the lesson editor, choose a validated, learner-visible course material and attach it. The lesson references the exact shared version. A withdrawn share disappears from the learner's lesson and the download gateway checks current access again. In **Materialbibliothek / Materials library**, authorised staff can edit learning objectives and a review date. Use **Metadatenverlauf / Metadata history** to inspect earlier snapshots while you have course staff access to that share.

Use **In weiterem Kurs verwenden / Use in another course** on your own uploaded material to share that exact version with the same audience in another course in the same organisation. Only courses you currently teach or manage are offered. You can copy the current metadata when creating the new share. Later metadata edits and withdrawals are specific to each share.

### Quiz grades and release history

In the course workspace, open **Quiz-Notenbuch / Quiz gradebook**. Save a percentage scale or name two to ten grading bands with distinct thresholds, starting at zero. Staff review the best attempt on the current published quiz revision. Choose **Note freigeben / Publish grade** for the selected learner. A saved change to the grading scale or quiz leaves previously released grades in place.

Choose **Note korrigieren / Correct grade** to enter an adjusted mark and an internal reason. When the current preview has a new attempt or policy, **Mit aktueller Vorschau neu bewerten / Recalculate using current preview** lets staff explicitly release the recalculated grade with a reason. Open **Notenverlauf / Grade history** to see older published revisions with their date, quiz revision and grading scale version. Each learner can read their own history. Internal reasons stay with scoped course staff.

**Freigegebene Noten als CSV exportieren / Export published grades as CSV** produces one current snapshot for enrolled and completed learners, up to 5,000 published grades. The export covers the full course rather than the displayed roster page. Quiz pass and certificate eligibility continue to use their established assessment and completion rules. Academy grace supports read and export access for currently authorised users. Publication and correction require an active licence.

### Weighted course grades

Under **Lernen & Bewertung → Kursnoten / Learning & assessment → Course grades**, use **Bewertungsrichtlinie bearbeiten / Edit grading policy** to combine released quiz, exam, text exam and assignment results. Required and optional weights total 100%. Missing optional results and approved exemptions are omitted from the base weight. Missing required results can block release or count as zero. Bonus assessments add up to the final cap of 100%. The policy has its own passing threshold. A text exam result comes from the latest published sitting, and a team assignment uses the shared released assessment.

Select the learner and review the calculated result before choosing **Vorschau als geprüft speichern / Save reviewed preview**. If the selected enrolment is unavailable, you can retry it or select another participant without leaving the gradebook. The reviewed result records its source revisions. A new result or policy may require a fresh review. If the policy requires a second instructor, another authorised staff member chooses **Geprüfte Kursnote freigeben / Publish reviewed course grade**. A notification links the learner to their own released result and course grade history. The calculation preview and internal review reasons stay with authorised course staff.

In the course materials library, authorised owners can mark a format-validated version as a **Materialvorlage / Master material** and find it in the master filter. To reuse it, choose an eligible course and either share the existing version or create an independent copy. A copy starts at its own first version after a new upload and format validation and keeps the source audience. Copy ordinary metadata if needed. Linked reuse can also retain competency references that match the destination’s framework. **Archivierte Materialien / Archived materials** lets authorised staff restore a catalogue entry. The archive leaves existing links to the validated version available under their original course permissions.

Select multiple entries in the material library or in a course’s **Materialien / Materials** section. The available actions follow the course and material permissions. Downloadable shares can be bundled as a ZIP with their exact versions. The review lists entries for the chosen change and shows how many are outside its scope. Withdrawing a course share leaves the source document in place. Archiving and restoring in the library update the catalogue status. If a batch change only partly succeeds, check the result and retry the remaining entries after refreshing their current state.

### Private learning portfolio

Open **Mein Portfolio / My portfolio** from the learning area. Create a text entry and save. Expand **Lernreflexion ergänzen / Add learning reflection** to record a goal, outcome and next step. Each edit retains earlier versions, including their reflections and supporting-file links. **Mein Portfolio exportieren / Export my portfolio** downloads your own versions and share receipts as JSON.

Choose **Fassung teilen / Share revision**, select the course and instructor, and confirm the numbered revision. Only that named instructor can read the chosen snapshot under **Geteilte Portfolios / Shared portfolios** in the course workspace, while both actors retain the required course access. Edits stay private until you share a new revision. **Freigabe widerrufen / Revoke share** removes subsequent access to the old snapshot. Academy grace permits reads and personal exports.

Under **Nachweis verknüpfen / Link supporting file**, select a file and use **Datei prüfen und verknüpfen / Scan and link file**. Each revision supports five files of up to 10 MiB. Linking or unlinking creates a new private revision. A named instructor can download only the linked files of the shared revision while that share and both actors’ course access remain current. Revoke the earlier share to withdraw access to its linked files. The personal JSON export includes file names and references. Download the files themselves from the portfolio.

**Eintrag archivieren / Archive entry** keeps your revisions and revokes every active share. Open **Archivierte Einträge anzeigen / Show archived entries** to restore the entry privately or delete it by entering its exact title. Deletion removes every stored revision and share receipt from the portfolio. Copies exported earlier are outside the portfolio.

### Course group chat

Open a Premium course from **LMS** and choose **Kurschat / Course chat** under **Kurs & Unterricht / Course & teaching**. A course manager can use **Gruppenchat einrichten / Set up group chat** inside the course. The room follows current enrolments and confirmed assignments. Company contacts can read the group chat for courses at their own company. Posting requires current room membership. Use the same course view to see or change available chat protection settings. The live connection pauses while the browser tab is hidden. Returning to the tab checks current access and refreshes the conversation.

### Learning programme creation

In the internal portal, open **LMS → Lernprogramme / Learning programmes** to assemble an ordered programme from published courses belonging to the same company. Choose **Programm anlegen / Create programme**, select the organisation and add each course in order. **Kurs aus Vorlage anlegen / Create a course from a template** opens the company’s templates in another tab so that the programme stays open. Once the new course is published, add it to the programme. A programme needs 2–30 courses. Course search waits until you pause typing. Press Enter to add a single matching course. If another manager saves during editing, your draft stays visible while you choose whether to load the current version.

### Programme access prerequisites

When editing a learning programme, open **Kursaktionen / Course actions** beside a selected course to move or remove it. Clear any custom prerequisites and reset the published curriculum before changing the course order.

Before the first participant joins, open an existing **Lernprogramme / Learning programmes** entry and choose **Voraussetzungen für Kurszugang / Course access prerequisites**. Select a course, choose which earlier courses count and set the rule to require them all or at least one. Saving without selected prerequisites restores the programme's normal order for that course. Clear explicit rules before changing the course order.

Participants can see which course completions are still required for a locked step. Current, unrevoked completion receipts determine access through the programme.

Course managers can open **Ausnahmen für Kursvoraussetzungen / Course prerequisite exceptions** and record a reason for one active participant and locked programme step. The exception permits starting only that step. Managers can withdraw the exception, and certificate eligibility still depends on the required completion receipts.

### Programme curriculum and electives

After saving the course order and before enrolling participants, choose **Lehrplan bearbeiten / Edit curriculum**. Add programme learning objectives and objectives for each course. Mark courses as required or elective and choose how many electives count toward completion. The entry course is required. Add remediation guidance to a course so learners know what to do when a prerequisite locks the step. Publish the reviewed draft to create a new numbered curriculum revision.

The programme completion document requires valid receipts for all required courses and the selected number of electives. A programme without a published curriculum requires a receipt for every course. The roster locks the curriculum after the first enrolment. When a credited receipt is revoked, the programme recalculates eligibility from the remaining receipts.

### Released programme grades

Open a learning programme and expand **Meine freigegebenen Programmnoten / My released programme grades**. Each accessible course with a released weighted grade shows its current percentage, course result and release revision. The displayed average gives equal weight to the grades shown and uses their released percentages. The average does not determine programme completion.

Course managers can expand **Freigegebene Programmnoten / Released programme grades**, select an active learner from the programme roster and download their report as CSV. Use the existing roster search to find a learner. Only current course enrolments in the programme can appear, and the download checks current access again. An archived programme retains its grade report while the applicable course, enrolment and company access continue. Academy grace permits reports and downloads. **Kohortennoten / Cohort grades** shows the same released results for the current cohort, with search, pagination and CSV export of the selected page. Keep the report open in your current session until the browser starts the download.

### External LTI learning tools

A course manager can enter the client ID, login URL, registered return URL and resource URL from a manually exchanged LTI 1.3 registration. The three addresses require HTTPS. After saving, copy the displayed **LTI-Deployment-ID / LTI deployment ID** into the tool registration. In the internal course workspace, use **Lernwerkzeuge verwalten / Manage learning tools** under **Externe Lernwerkzeuge / External learning tools** to enable or disable the deployment. A current learner or assigned instructor can start an enabled resource from the tools list.

The launch returns to the same tab and passes the tool a course role, pseudonymous identifiers and resource placement. The tool validates the short-lived signed launch and its OIDC state. The activation and end-point exchange for a real external tool require an authorised installation operator.

Provision the worker's issuer and signing key through its private environment as `LTI_PLATFORM_ISSUER` and `LTI_PLATFORM_RSA_PRIVATE_JWK` with an explicit key ID. The worker publishes the public key at `/functions/v1/learning-lti/jwks`. Use the installation's public API base URL, which includes `/backend` on the supplied Selfhost and Academy ingress. Set `PORTAL_LTI_TOOL_ORIGINS` in the web environment to the space-separated, exact HTTPS origins of the authorised redirect endpoints. The form policy allows these origins only on `/lti/authorize`. Exchange the key-set URL, HTTPS issuer and portal `/lti/authorize` URL as one manual registration. The same tab receives the tool's GET authorization request and sends the ID token and state by form POST to the exact registered redirect. An installation without keys keeps the launch disabled. Real provider acceptance remains open. [LTI 1.3 Core](https://www.imsglobal.org/spec/lti/v1p3/) and [1EdTech Security Framework](https://www.imsglobal.org/spec/security/v1p0/).

The browser binds its pending handoff to the originating account and Supabase Auth session. It rechecks that session before consuming the one-time authorization and again before posting the signed response. The database independently requires the same live actor and session for both preparation and consumption.

Under **Werkzeugberechtigungen / Tool permissions**, configure the provider’s public RSA signing key and explicitly enable the services the course needs. The roster service (NRPS) supplies only pseudonymous participant identifiers and roles. The grading service (AGS) supports deployment-scoped line items, score submissions and result reads. External scores appear in the external-grade view and preserve their separate source.

Under **Inhalte auswählen / Select content**, open the registered Deep Linking picker. The selection must return to the active course and signed tool deployment. Review the proposed title, exact resource URL and optional grade column before publishing the link. Withdraw the published link to remove it from the course. For a provider that supports Dynamic Registration, a course manager can prepare a one-use registration for the reviewed issuer and signing-key endpoint and approve the proposed configuration before use.

Run the synthetic native browser fixture with `cargo run --quiet --locked --manifest-path backend/Cargo.toml --features finance-db --bin luminovia-ops -- --lti-browser-check`. It creates short-lived signing keys and uses a loopback tool that verifies the launch signature.

### Course completion status

In **Lernaktivitäten / Learning activities**, open **Mein Abschlussdokument / My completion document**. The status lists current requirements still open, including enrolment completion, course end, verified attendance, a published quiz or an attendance review after revocation. Use **Kurs aktualisieren / Refresh course** after the evidence changes. Once all requirements are met, choose **Voraussetzungen prüfen und Dokument ausstellen / Check eligibility and issue document**. The server checks the same requirements again before issuance.

Course staff can open **Abschlussstatus / Completion status** in the same workspace section and select a currently enrolled or completed participant. Choose **Abschlussstatus aktualisieren / Refresh completion status** after a learner issues a certificate. The displayed date and time use the course's time zone. Previously issued, unrevoked completion documents remain available to authorised learners.

Course managers can open **Abschlussregeln verwalten / Manage completion rules** to set the minimum attendance per session, require a released assignment assessment, select a competency and minimum level from the current framework, or require verification by course staff. The optional target date appears in the completion status and serves as planning guidance. New enrolments use the latest published version. To move an existing learner, select their enrolment under **Abschlussstatus / Completion status** and choose the latest version. A current certificate preserves its original basis.

Course staff can confirm or withdraw a required verification for the selected enrolment. A course manager can also record or withdraw an individual exception for the required assignment or competency. The learner sees whether the requirement was met or an exception was granted. The reason stays in the staff record. An exception applies to the selected enrolment and policy revision. Verified attendance, the current published quiz and any required staff verification still apply.

### xAPI learning activity exports

Course managers can open **Lernaktivitäten / Learning activities** and download an xAPI 1.0.3 archive for a bounded date range in the course time zone. Keep the course section open in your current session until the browser starts the download. The archive maps accepted quiz attempts, released text exams, released weighted course grades, and issued or revoked completion records to statements with stable IDs. Each learner uses an organisation-specific pseudonym. Completed SCORM lessons and H5P activities produce completion records without bookmarks or mutable scores. Accepted completion of a SCORM or H5P playback activity also creates a stable completion statement. Accepted answers to imported H5P questions produce separate interaction records with positional choice IDs from the exact published quiz or persisted question draw. The 2,000-statement limit requires a narrower date range when exceeded.

An operator with an authorised xAPI 1.0.3 Learning Record Store can submit an exported file with `luminovia-maintenance --xapi-deliver <archive.json>`. Configure `LMS_XAPI_LRS_ENDPOINT`, `LMS_XAPI_LRS_USERNAME` and `LMS_XAPI_LRS_PASSWORD` in the operator environment. A single archive upload needs only the LRS credentials. Use HTTPS for external destinations. Plain HTTP is limited to loopback. It reports confirmed writes, retries and pending statements. Repeating the same archive preserves statement IDs. This workflow uses the [ADL statement data model](https://github.com/adlnet/xAPI-Spec/blob/1.0.3/xAPI-Data.md) and [statement transport](https://github.com/adlnet/xAPI-Spec/blob/1.0.3/xAPI-Communication.md).

To schedule delivery, configure `LMS_XAPI_PORTAL_URL`, `LMS_XAPI_PORTAL_PUBLISHABLE_KEY`, `LMS_XAPI_PORTAL_EMAIL` and `LMS_XAPI_PORTAL_PASSWORD` in the operator's private service environment alongside the LRS credentials. Use a portal account with current management access to the selected courses. The portal URL is the installation's Supabase API base, including `/backend` on the supplied ingress. The private configuration lists each course ID and its earliest permitted export timestamp.

```json
{
  "courses": [
    {
      "id": "0af5df12-b77d-4ad4-bdea-7d53193756ab",
      "from": "2026-11-01T00:00:00Z"
    }
  ]
}
```

Run `luminovia-maintenance --xapi-dispatch <courses.json> <checkpoint.json>` as a recurring job with one process per checkpoint. On Linux, the scheduler can use `flock -n` with a private lock file. Use the HTTPS URL ending in `/backend` for the native portal. The dispatcher uses the signed-in operator’s permissions. The worker advances a course checkpoint after the LRS acknowledges its entire window, retries a partially delivered window with the original statement IDs, rechecks current management access and subdivides exports that exceed the statement limit. On `window_budget`, the next run continues the remaining ranges from the private checkpoint file. Each run reports confirmed writes, retries, the checkpoint and a failure code per course. The worker allows a short delay and a one-hour overlap for late commits. Older corrections may require an explicit bounded export. Keep the checkpoint on persistent storage accessible to the operator account. Set `LMS_XAPI_MONITOR=1` to show delivery state in the course manager’s xAPI view. The portal records the covered timestamp, submitted and retried counts, and a bounded failure code.

A checkpoint belongs to its portal, authenticated portal account, LRS endpoint and LRS account. A changed destination or account requires a separate checkpoint. To keep progress from a checkpoint created before this binding was added, verify the original portal and LRS settings, then run once with `LMS_XAPI_ADOPT_LEGACY_CHECKPOINT=1`. For a new destination, use a new checkpoint with the intended course start dates. Rotating a password for the same account keeps its progress.

### Publish and play a SCORM 1.2 package

For embedded SCORM and H5P lessons, switch **Große Lektionsansicht / Large lesson view** on or off to adjust the viewing height without restarting the current lesson.

In the internal portal, open **Kursmaterialien / Course materials** to launch a previously published SCORM package where one exists for the course. New package imports and publication use the licensed Academy workflow.

In an active Academy, authorised course staff can open **Materialien → SCORM-1.2-Paketprüfung / Materials → SCORM 1.2 package review**. Choose the ZIP produced by the authoring tool and review its file checksums, default organisation and local HTML entry points. Copy the displayed SHA-256 to record the exact ZIP you reviewed.

The preflight limits ZIPs to 10 MiB, 512 entries and 64 MiB declared unpacked size. It checks the root UTF-8 IMS/ADL manifest, local file references and resource dependencies. All checks run in the browser. Choose **SCORM-Paket veröffentlichen / Publish SCORM package** to upload the checked ZIP. The portal scans the file and binds publication to its exact SHA-256. Learners open a published lesson in the course materials and can resume their own saved progress. Academy course staff can withdraw the publication.

Each SCORM progress write uses the currently checked token from the lesson's originating Auth session. After switching accounts or sessions, reopen the lesson in the new session to continue recording progress.

The browser can display self-contained static lessons in a sandbox. Interactive SCOs require the isolated runtime under `deploy/lms-content/scorm/`. Set `NUXT_PUBLIC_SCORM_RUNTIME_DOMAIN` (compatibility fallback: `VITE_SCORM_RUNTIME_DOMAIN`) when building the portal and match it with `PORTAL_SCORM_RUNTIME_DOMAIN` on the HTTPS ingress. Run `cargo run --quiet --locked --manifest-path backend/Cargo.toml --features finance-db --bin luminovia-ops -- --scorm-host` on the runtime host with `SCORM_RUNTIME_DOMAIN` and the exact `SCORM_PORTAL_ORIGIN`. Use `deploy/lms-content/scorm/Caddyfile` with the wildcard certificate and key paths. The cookie-free runtime uses a separate site, a per-launch origin and the SCORM 1.2 API adapter. The runtime serves reviewed local documents, scripts, styles and media from the active launch in browser memory. It supports links, nested course frames and script-driven navigation between local package files. It blocks external resources. The Basic Run-Time Calls reference package passed checksum and manifest review, launch and navigation between two content pages in Chromium. [ADL SCORM 1.2 package requirements](https://lms.technology/for/scorm/1.2/standards/SCORM_1.2_ConformanceReq.pdf) · [ADL cross-domain runtime guidance](https://adlnet.gov/assets/uploads/ADL_CrossDomainScripting_1_0.pdf)

### Course assignments and feedback

Open **Dateiabgaben / File submissions** in a course workspace, then **Kursaufgaben / Course assignments**. Course staff and authorised contacts in an internal Premium company course can save a draft with instructions, an attempt limit, a deadline in the course’s time zone and an assessment rubric. Add at least two levels to each criterion, beginning at zero points, then publish the saved definition. Staff and authorised company contacts can grant a later deadline to an individual enrolled participant. Course staff review submissions and release feedback. A company contact enrolled in that course uses the learner view.

A publication notice opens the named assignment in **Abgaben / Submissions** when the participant still has course access. Company users see current participant work within the course's own company scope. Internal attendance correction history is available to course managers and teaching staff. The participant chooses a published assignment and submits a file. The file is accepted after format and content validation and the server confirms the attempt. The recorded attempt keeps the rubric and the exact file version from submission. To allow another attempt within the applicable deadline and limit, choose **Überarbeitung anfordern / Request revision** in the review form. The participant can find the feedback and submit a new version in the same assignment. Choose **Freigeben / Release feedback** to share the final evaluation. The private note stays in the staff review. Feedback notifications open the published assignment in **Abgaben / Submissions** for participants who still have access.

When editing feedback, the form starts with its current visibility. If another staff member saves a newer revision, copy any unsaved text you want to keep before choosing **Aktuelle Rückmeldung übernehmen / Use latest saved feedback**. Review the saved scores, feedback and visibility before submitting your changes again.

For group work, open **Abgabeteams / Assignment teams** on the selected assignment. Add the team name and current enrolled members. Use **Teamregeln / Team settings** to set a separate deadline, attempt limit or rubric. The first accepted submission fixes the roster. Later rubric changes apply to subsequent submissions and every accepted attempt retains its own rubric. Members share the attempt history, exact accepted file and released feedback. One current team member can submit each attempt, and another can submit a requested revision. Completion rules and weighted grades count the released shared attempt for current members.

In the assignment review, download the import template and fill the rubric points for the selected submissions. Upload a CSV or XLSX file, inspect the original and proposed points, and confirm any permitted replacements. The batch keeps the existing feedback and private notes. Review and release the resulting drafts through the ordinary assignment actions.

### Native text exams

In the text-exam review, the participant selector shows which submissions still need grading and which grades were released. **Nächste unbewertete Abgabe / Next ungraded submission** moves through ungraded work in the current selection. The review shows the provisional score and pass result as you enter points. Save before switching away from an edited review. If another reviewer saves a newer version, you can keep your points and feedback while adopting the new revision for an explicit retry.

In an internal Premium course, open **Klausur erstellen und planen → Freitextprüfung / Create and schedule exam → Text exam**. In an active Premium Academy, open **Freitextprüfung / Text exam** under **Lernaktivitäten / Learning activities**. A released text-exam notice opens the latest released sitting for your account, even when the course has since published another sitting. Course managers and, on the internal platform, the currently assigned lecturer can save and publish a draft with up to 20 open-text questions, a maximum point value for each question, a passing threshold, and opening and submission times in the course's time zone. Publish the saved draft when it is ready. For another sitting, save and publish a new draft with a separate assessment window. Each published version keeps its own questions, answers and reviews. Publishing the final PDF exam results closes the submission window. A participant who later returns to the course can see their released result under the existing rules.

Course managers can open **Zusatzzeit verwalten / Manage extra time** before a published sitting opens. Select one enrolled learner and enter their additional minutes. Set zero to restore the standard deadline for that sitting. The learner sees the effective deadline and can submit within it. Staff grading and grade imports open after the last applicable deadline.

Candidates see the questions and their remaining time when their sitting opens. Save a private draft to resume after reloading. The page flags unsaved answers, and the browser can warn before reloading or closing the tab. To finish, answer every question and select **Prüfung abgeben / Submit exam**. The server enforces the deadline, including any individual time allowance for that sitting.

After all effective deadlines, current course staff can select a submitted attempt, award points, save a review draft and release it. In the internal portal, open **Klausuren korrigieren / Mark exams** for this work. The candidate receives a notification and sees their own points, outcome and released feedback under **Klausurergebnisse / Exam results**. Opening that section refreshes the released result. To correct a released review, save the correction as a new draft and release it. Previous sittings and released results remain available through the exam version menu. In the Academy exam draft, course managers can require a second reviewer for release. After a candidate submits, staff can import per-question marks from CSV or XLSX on the current roster page. Review the draft changes before saving them. Use the grade CSV export for the selected exam version to retrieve released results. Dedicated Academy licences allow existing exam views and exports during grace.

### Timed exams and results

In an internal Premium course, open **Klausur erstellen und planen → PDF-Klausur / Create and schedule exam → PDF exam**. In an active Premium Academy, open **Klausur / Exam**. Choose **Klausur planen / Schedule exam** and save the title, announcement time, start, submission deadline and pass threshold. The times use the course's time zone. Start and deadline must be on course dates. After saving, upload and publish the scanned student PDF. Previously published papers without a timed schedule retain their existing access. Use the exam setting to mark a course exam-free. Saved exam links and results use current course permissions.

Company contacts can see published results for enrolled or completed learners who are currently linked to the course's company.

Before the exam starts, a course manager can select an active learner in **Individuelle Bearbeitungszeit / Individual exam time** and save up to 480 additional minutes. Enter zero to return that learner to the standard deadline. The learner receives their own deadline for the paper, scan and final submission. Staff grading opens after the last applicable deadline. The workflow records the allowance and avoids collecting the learner’s reasons.

Learners can see the announcement from its scheduled time. During the exam window, they can check the remaining time and download the paper after the course team publishes it. The workspace explains when release is still pending. Once the paper is available, learners can complete it, upload it to their account and choose **Verbindlich abgeben / Submit exam** after file validation succeeds. After confirmation they see the receipt. Only the confirmed version is available to the lecturer for grading.

After the last applicable deadline, assigned lecturers and course managers open **Klausuren korrigieren / Mark exams**. Enter whole percentages, then select **Bewertungen veröffentlichen / Publish grades** and review the confirmation. Publication requires at least one current participant's grade and a grade for every current submission. If someone saves or publishes a newer revision while you are working, reload the current grades before continuing. Reloading discards unsaved local edits.

Learners see their own released score and pass status for the current course under **Klausurergebnisse / Exam results**. Their learning hub also shows the mean across their published timed exams. A lecturer can open a participant's authorised results from the grading list. Company contacts see published PDF exam grades for participants in their own courses. Their view excludes unpublished drafts and submission files.

Open **Prüfungsnoten importieren / Import exam grades** in **Klausurbewertungen / Exam grades** to work from a spreadsheet. Download the current CSV or Excel template. Keep the course, exam version and participant identifiers as supplied. Enter whole percentages in the `score` column and leave other scores blank. Choose the edited file and review each previous and proposed value. Replacing existing drafts requires a separate confirmation. The import saves the reviewed batch as drafts, and the normal publication action releases them. If the exam, learner eligibility or a draft score changes before confirmation, download the current template and review the changes again.

Assigned lecturers can choose **Neue Kursdatei freigeben / Share a new course file** under **Materialien / Materials**. Choose the audience before submitting. If file validation finishes but sharing needs another attempt, **Freigabe erneut versuchen / Retry sharing** submits the same reviewed version and audience. Withdrawing a share removes course access to that copy and keeps the private source in the lecturer's files.

Accounts with a lecturer or senior lecturer role open their own fees, invoices, exports and analytics from **Meine Finanzen / My finances** in the sidebar. **Verwaltung → Plattformfinanzen / Administration → Platform finances** contains the platform overview, invoice reviews, accounting, exports and platform analytics for authorised management and administration. Company accounts open their scoped invoices and analytics through **Unternehmensfinanzen / Company finances**. Teaching administrators and managers with authorised platform finance access can switch between **Eigene Honorare / Personal fees** and **Plattformfinanzen / Platform finances**. Administrators and managers without a teaching role use the platform finance workspace. Participant-only accounts have no finance entry. The views keep personal earnings and platform revenue separate.

Under **Meine bestätigten Aufträge / My confirmed assignments**, choose all dates, the next 90 days, this calendar year or the next calendar year. The first active course date places each confirmed assignment in a period, and the full agreed fee is shown in its original currency. Internal courses are counted separately from personal fees. **Rechnungen und Zahlungen / Invoices and payments** covers the full permitted invoice history.

The finance summary distinguishes agreed fees, invoiced amounts, outstanding balances and recorded payments per original currency. Fees come from confirmed assignments. Invoice values come from the invoices themselves, including recorded partial payments. The platform outlook includes confirmed assignments by course start and shows the window and currency next to the figures. Its currency choices reflect confirmed work in the selected window, including confirmed amounts of zero. The Control Center uses the same applied period for its operational queues and its overview of confirmed assignment finances. Open **Auswertung filtern / Filter report** to change the scope or period. The current report shows its effective scope and date range beside the filter.

The platform revenue and accepted earnings lists scroll independently and reveal more rows in batches. Invoice cards load more cards in the main page as you scroll or select **Weitere Einträge laden / Load more entries**. Lecturer-invoice search and CSV include all authorised lecturer invoices that match the active filters, including cards outside the displayed batch. The portal retrieves lecturer invoice history in stable pages so the native response limit does not truncate the list.

In **Plattformfinanzen → Analysen / Platform finances → Analytics**, management and administration can search the company selector when the list is long, choose the year to date or last completed quarter, and focus the assignment chart on past work, upcoming work or open positions. The financial chart can show running totals and compare confirmed contract fees with lecturer compensation when both amounts are authorised. Personal and platform financial trends offer monthly and cumulative views. **Bestätigte Kursfinanzen / Confirmed course finances** shows the next 30, 60 or 90 days, the next calendar quarter or a complete selected calendar year. A course can have several lecturer allocations. Counts cover all original currencies and monetary totals use the selected currency. The monthly table lists known confirmed revenue, agreed lecturer costs and their known platform contribution. Recorded payments remain in the separate payments section.

Under **Analysen → LMS-Analysen / Analytics → LMS analytics**, choose a reporting period, course status and optional course or class search. The report shows its applied search alongside the scope and dates. Reset filters clears both the applied search and any unsent edits and returns to page one. Dedicated Academies open **LMS-Analysen / LMS analytics** from the learning area. Lecturers see their assigned courses, company contacts see their company's courses, and authorised course managers can compare companies. Use **Kennzahlen je Kurs / Metrics by course** for the per-course figures. Authorised contacts and course management can open **Kursstatistik / Course statistics** directly from a current course row. Assessment rows for authorised roles open its gradebook. Totals cover the complete filtered selection. Tables and exports show the selected page, and CSV and XLSX include the class and express scheduled time in minutes. If you change or leave the selected report while an export is being prepared, the download is discarded.

Use the bar chart for finished and planned courses, the line chart for enrolments and completions by course start, and the ring chart for recorded attendance. The totals include unique learners, enrolments, completions, valid completion records, scheduled hours and the share of enrolments completed. The date filter uses the first session in your profile time zone or the creation date for a course that has no scheduled sessions. Counts reflect the current enrolment and company membership. Attendance uses confirmed marks for finished sessions. The rate uses present and absent marks. Excused attendance is shown separately.

Course managers and current lecturers also see **Bewertungen und Abgaben je Kurs / Assessments and submissions by course**. Metric version 1 counts current eligible learners' quiz attempts, best quiz scores, latest published grades, assignment submissions and released reviews, and unique learner-competency decisions for the current course framework. Each measure requires at least three contributing learners in the course. A dash means the measure was withheld. Percentage-grade averages use the most recent published numeric grade per learner. The company report includes participation, attendance and completion figures.

Choose **CSV dieser Seite / CSV for this page**, **XLSX dieser Seite / XLSX for this page**, or **Diese Seite drucken / Print this page**. The export uses a fresh result for the selected authorised report page, reusing any refresh already running for the same filters. It includes the date filter and reporting time zone. Suppressed spreadsheet cells are blank.

Open **Kursbewertungen / Course evaluations** in the course workspace after the final session. Learners can rate their assigned instructors and course company. Company contacts can rate the instructors. Assigned instructors can rate the difficulty, company, linked class and an individual enrolled participant. Choose one to five stars. Course difficulty uses the same scale from very easy to very challenging. Company contacts can open individual scores and comments for their own course, organisation, enrolled participants and assigned lecturers. Participants can see evaluations addressed to them. Check the selected role and subject when one account has several roles. The results show scores for the caller's course scope, and current recipients can open **Einzelbewertungen / Individual evaluations**. Comments appear without author names. Enter experience and practical observations without personal details.

If the connection drops during a save, reconnect and submit the same evaluation again. The server confirms the exact current revision if the first request already saved it. If another edit has changed the evaluation, use **Aktuelle Bewertung laden / Reload current evaluation** to review that version before saving again.

Use **Dozentensperren / Lecturer restrictions** in the company portal, the Academy learning hub or company administration. Choose the organisation and confirm the restriction or its removal. Company contacts can find instructors with assignment history in their organisation. Organisation managers can also restrict an eligible instructor before a first assignment. A restriction takes effect on lecturer access and future assignments. It retains existing commitments and accounting records.

For an active online course, assigned lecturers and course managers can publish an HTTPS meeting link in the course's information section. Enrolled learners can open the link from that course workspace. Clearing a custom link restores the scheduled classroom link when the course has one. Under **Durchführung und Lernorte / Delivery and learning locations**, the schedule and venues stay readable to enrolled learners after the last session. Online joining credentials in that section are available while a session is upcoming or in progress.

In **Willkommen im Kurs / Welcome to the course**, edit the heading, welcome message, description, learning objectives, schedule, and contact and joining instructions. Select up to 12 materials already shared with learners, preview the draft and then publish it. Management and authorised company contacts can protect the schedule, contact and joining instructions from lecturer edits. Each publication adds a revision. A concurrent edit requires reopening the latest revision. Attachments continue to use the existing private file gateway and disappear when withdrawn or when the viewer loses access. If an attachment becomes unavailable while you edit or preview a draft, remove the unavailable attachments in the editor before publishing. Your text and remaining attachments stay in the draft.

In the company portal, open **Teilnehmende verwalten / Manage participants**. Choose the organisation if you have access to several. The portal loads the selected company's participant directory when you open it. This action is available when LMS is enabled. The directory shows up to 40 matching people per page. Name, class and reference filters search the whole authorised company roster.

In the company's participant centre, open **Kurse und Teilnahme / Courses and attendance** for an active participant. The detail view lists that company's course enrolments and confirmed attendance counts. Save an optional participant reference unique within the company. Clearing the field removes the reference. An older membership version or a duplicate company reference must be resolved before saving again.

Use **Assign courses** to search for upcoming published courses by title and select several at once. Your selection persists across searches and pages. Check each course time zone and select **Enrol in … courses**. The receipt appears in the attendance view. If any course has become unavailable, the selection stays open for review and the portal saves no new enrolments.

Open **Einladungen und Verlauf / Invitations and history** to see requests, accepted links, removal of accepted links, reference changes and new enrolment changes for the selected company. A request entry confirms receipt. The participant's consent appears as a separate event. Entries show the time and activity, with the newest first. Ending a company link also removes current course enrolments. Once the link ends, the portal and its enrolment integration reject new enrolments for that company until the participant links again.

The course chat admits assigned lecturers and eligible enrolled learners through current room membership. Linked company contacts can read their own course group. Under **Administration → Companies → Retained data**, an administrator can provide a reason to inspect the tenant’s course chat. The system records each inspection, including when Premium is off. Personal chats and unrelated groups use their own access rules.

Use **Attach file** in a course chat to scan a file before sending it, with or without a message. The file becomes visible with the confirmed message. Members and linked company readers can download the exact shared version while their course access remains active. Audited admin inspection can retrieve retained attachments with the same company and reason. The course materials list is managed independently.

Use the attendance register to mark present, absent or excused by session, optionally recording arrival, departure and a note. Authorised staff and company contacts can see the class register, upload evidence as a protected PDF and import the session’s CSV template. Review the proposed rows before confirming the entire import. Changes after the first marking require a reason and the current version. If another editor changes a row while you are editing it, you can still copy your unsaved entries before loading the new version. An issued completion document must be revoked before corrections that would change its eligibility. Learners see their allowed course and completion information.

Open **Kursfeedback & Qualität / Course feedback & quality** in the learning activities to leave feedback after the course ends. Eligible learners and customers can submit feedback. Ordinary summaries omit authors and appear after three responses. The server retains the author privately to check eligibility and prevent duplicate submissions.

In **Mini-Quiz**, open **Fragenbank / Question bank** to search prompts and topics from the course organisation. Create a question with two to six answer options and mark the correct choice. Add a bank question to the quiz to pin the displayed revision. You can combine it with manual questions, adjust the pass threshold and attempt limit, and optionally shuffle the entire new quiz revision on save. Changes or archiving in the bank leave already published questions and accepted attempts intact.

In an active Premium Academy, choose **H5P importieren / Import H5P** in the question bank. The importer supports text-only, single-answer H5P.MultiChoice 1.16, H5P.TrueFalse 1.8, H5P.SingleChoiceSet 1.11 and H5P.QuestionSet 1.20 or 1.21 containing the supported question formats. Choose an H5P file of up to 8 MiB and review the questions, correct answers and declared CC0 1.0 or CC BY 4.0 licence. You can save each supported collection of up to 20 questions in one action. Add the saved questions to a quiz, individually or as a collection. Learners complete the interactions in the normal course quiz and can open **Quelle und Lizenz / Source and licence** for the package and question-level credits. Quiz scoring and attempt limits follow the course settings. Committed answers are included as interactions in the course xAPI archive. [H5P package definitions](https://h5p.org/documentation/developers/json-file-definitions)

In the internal portal, **Kursmaterialien / Course materials** shows existing published H5P activities where a course has them. In an active Academy, authorised staff can open **Interaktive H5P-Aktivitäten / Interactive H5P activities**, review a supported package and publish it after format and content validation. The supported player loads approved library versions from a separate HTTPS origin. Learners can open the activity, complete it and return to their saved course progress. See the [H5P runtime setup](../deploy/lms-content/h5p/README.md) for the supported library versions, wildcard host and test configuration.

If a quiz contains at least two questions from the bank, staff can choose **Fragen pro Versuch ziehen / Draw questions for each attempt** and set a number smaller than the pool. Each candidate is pinned to its chosen bank revision. Learners select **Fragen ziehen und Versuch starten / Draw questions and start attempt**. The server randomly selects that number of distinct questions. Reloading, retrying the start or saving a draft keeps the same selection. A new permitted attempt draws again. The course start and attempt rules continue to apply.

A published mini quiz shows current questions and your attempt allowance. Once the course starts, answers are saved as a private online draft. Wait for the saved confirmation before leaving, reloading or submitting. A submit consumes an attempt only after the server accepts it. Correct answers stay server-private. Submission and pass state require online confirmation. Completion requires a completed enrolment, ended sessions, verified attendance under the pinned completion policy and a passed current required published quiz. The standard attendance threshold is 80% per session. A published policy can change it and require additional evidence or staff verification. The server issues the protected completion PDF when all applicable requirements are met. Revocation retains history and constrains
reissue; the PDF is not a new official qualification or legal signature.

In **Lernaktivitäten → Kompetenzen / Learning activities → Competencies**, course managers can create a reusable framework with named levels and coded competencies, then assign a specific revision to the course. Instructors select a current participant, choose a competency and level, and release a visible reason. They can attach the learner's best attempt on the currently published quiz and a released individual or team assignment assessment. Staff can also attach a released text exam mark. The decision keeps the source title, score and exact review revision. Managers can archive a framework to prevent new assignments, then restore it when needed. Existing course assignments and assessment history keep their original framework revisions. A decision can also pin the released score from a text exam without including the exam answers or feedback. Publishing a correction adds to the learner's history. Existing courses and evidence retain their framework revision when a manager archives or revises the framework.

In **Lernaktivitäten → Peerfeedback / Learning activities → Peer feedback**, a course instructor can open an optional text exchange. Participants submit contributions without identifying details and may withdraw before matching. The teaching team approves each contribution before matching a minimum of three entries. Participants receive one anonymous contribution to review. Staff approve replies before publishing them. Recipients can report released feedback. The teaching team can uphold or withhold the reply and publish a response. After releasing the current round, staff can open a new one. When opening a round, staff can choose the criteria of a published course assignment. The round displays the pinned criteria and can optionally require scores from their defined levels. Staff approve replies before any points reach the recipient. Peer scores stay in the round. If the round allows attachments, a participant can attach a scanned PDF or TXT file. Use a neutral document that contains no identifying information. The uploader, matching reviewer and current authorised staff receive the exact file under a neutral download name where their current round and course rights permit. The round selector gives staff and participants access to earlier rounds and the released feedback dispute workflow.

After a delivered course, an authorised customer can request it again with new future dates. The new request copies teaching time and requirements, with no automatic allocation. Files need new explicit sharing; learner attendance, feedback, notebooks, contracts and quiz attempts are not copied. See [Course workspace](GUIDE.md#section-course-learning-workspace).

<a id="section-user-guide-management-people-expertise-and-access"></a>

## Management: people, expertise and access

At `/admin/people`, current `qualifications.verify` can open a person's declared expertise and **Beleg und Prüfverlauf anzeigen / Show evidence and review history**. A reviewer sees only the exact certificate version the person explicitly shared for that topic. Download that version and assess it before **Mit diesem Beleg verifizieren / Verify using this evidence**. An optional expiry uses **UTC**; leave it empty for no expiry. Unchanged fields retain the original exact instant. A concurrent
review/edit conflict keeps the reviewed evidence/version rather than silently applying a newer background state; explicitly reload before reviewing the new version.

The existing **Expertise verifizieren / Verify expertise** manual management decision remains available and records its manual basis in the same protected history. Current job matching uses the lecturer’s own declared topic; expiry or withdrawal of a management attestation does not erase that declaration. You can explicitly change its expiry or revoke verification. Existing `users.manage` access to CVs remains separate; qualification permission alone does not open CVs, contracts, invoices or
every certificate/version. A history entry is not a download grant. See [Qualifications](GUIDE.md#section-qualifications).

Choose **Zugang sperren / Suspend access** or **Zugang aktivieren / Activate access** for another person, review the named confirmation and submit it. Wait for server confirmation. Cancellation leaves the current account status unchanged. Your own account cannot be suspended here; the server also protects the last active administrator. Suspension denies protected data and claims, preserving assignments/history and existing roles for authorised follow-up. Full session revocation is an additional
administrative operation.

<a id="section-user-guide-shared-topics-tools-and-programming-languages"></a>

## Shared topics, tools and programming languages

Open `/topics` to search German/English catalogue labels and aliases or filter by kind. Related course-template links appear only when your account may read them. Profiles, templates and job requirements reference the same catalogue identities; a self-selected label still does not verify expertise.

With `taxonomy.manage`, use **Eintrag erstellen / Create entry** or **Bearbeiten / Edit** to enter both labels/descriptions, kind, up to 20 aliases and an optional parent. Save online and wait for confirmation. Cycles and archived parents are refused. A concurrent-edit conflict preserves your draft; **Aktuellen Stand laden / Load current state** reloads the current version for review.

Archive rather than deleting a used identity. Active children must be archived first. Existing references and verified expertise remain intact, but archived entries cannot be newly selected for profiles/templates/jobs. Authorised management can include archived results and restore them under an active parent. See [Taxonomy](GUIDE.md#section-taxonomy).

<a id="section-user-guide-chats-and-course-channels"></a>

## Chats and course channels

In a current chat, open the chat transfer tools and choose **Chat-Archiv herunterladen / Download chat archive** to save the complete retained history visible to your account as `luminovia.chat.archive` version 1. This includes message text, source display names and timestamps, reply references, reaction counts and available attachment metadata. An attachment remains at its original access-controlled location. One archive supports up to 2,000 messages and 8 MiB. If the full history exceeds either limit, use the separate history-page download and request earlier blocks of up to 500 messages.

In the same chat, choose the file, review the preview and explicitly save it to **Meine gespeicherten Archive / My saved archives**. Portal files are verified against their original installation, conversation and account. Earlier `luminovia.chat.history` pages can be imported if their rows still match uniquely visible original messages. The private read-only archive keeps source labels and timestamps. Importing it creates no live messages or notifications. Room membership, deletion, personal hide rules and retention continue to apply. The private library holds at most five archives per chat, 20 per account and 32 MiB per account. Remove a saved archive from its archive view. The different message-draft import accepts up to five new message bodies for explicitly sending under the current account.

At `/chats`, choose a person from **Kontakte / Contacts** to start a direct conversation, or open one of your existing rooms. Conversation names and course labels are retrieved when you search conversations or use the filter controls. If those labels cannot load, title search remains available and offers to retry the filters. Active administrators and lecturers can open **Dozierenden-Lounge / Lecturer lounge** and join the shared room. Staff can create topic groups; authorised management can create a separate participant-facing course channel for an actual linked course. Commercial lecturer discussions and participant channels have separate membership.

A linked message already visible in the conversation receives focus directly. An older linked message opens with its recent context in a dialog. Closing the dialog returns to the conversation at the previous scroll position.

Company/lecturer direct-message contacts are searchable only when a confirmed or cancelled job claim connects the lecturer to the company's own current organisation. This is checked for both parties when creating a DM and again for existing rooms, message history and sending; a stale room membership alone cannot preserve access after the assignment relationship is absent. Past assignment history remains valid, while unrelated companies, open offers and generic management permissions do not grant a company/lecturer contact.

Use **Löschfrist für diesen Chat / Retention for this chat** in the conversation tools to review that room's policy. Authorised managers can set a room override, disable expiration or inherit the installation default. Administrators can set the default in **Persönliche Einstellungen / Personal settings**. Available periods are eight hours, seven days and fourteen days. The setting applies to existing and new messages. The scheduled job removes expired messages and their message history. Files have their own lifecycle.

Open **Kurschats ohne Nachrichten / Course chats without messages** to show empty course rooms. Search and direct links from courses can also open these rooms. Chats with activity and pinned chats appear directly in their usual list.

Open **Filter / Filters** beside the chat search to show conversations by company, staff member, course or lecturer. Choose a specific entry when available. The filter button marks an active category even after you close the controls. Text search matches names and course or company labels from your accessible rooms. The filters work in both the active list and the archive. On mobile, use the back arrow in a conversation to return to the same filtered list.

Write the message and choose **Nachricht senden / Send message** while connected. A failed request leaves the draft available to retry. A message is shown as sent only after server confirmation. Search the room’s text, load earlier messages, mark it read or mute it through the available controls. Reactions use the displayed emoji choices. Your own messages can be edited within the server’s 15-minute window; deletion asks for confirmation and leaves a tombstone. Safe web links open as links;
pasted HTML remains text.

Live updates for messages carry identifiers, not message text. The portal loads text through the membership-checked chat history API. Stored message bodies, edit/deletion snapshots and retry receipts are encrypted and authenticated with per-installation, versioned keys kept in Supabase Vault; plaintext is released only through the existing permission-checked server functions. Text search has no durable plaintext index: it decrypts only currently visible messages on the server. Global chat search refuses an authorized scan exceeding 10,000 messages rather than returning partial results; search within a conversation instead.

This is server-side encryption at rest, **not end-to-end encryption**: the running database server and its authorised superuser can decrypt messages. The message, sender and room metadata remain visible to the database, and older backups/WAL created before the encryption migration may still contain plaintext. Restore requires the matching protected Vault recovery material as well as the database; losing a key version makes its messages unavailable rather than returning plaintext.

Use the trash icon next to a chat and confirm **Chat für mich löschen / Delete chat for me** to clear your view of the entire conversation and remove it from your list. Other members retain their history. A new message brings the chat back with the new history.

Attach or drop one supported file onto the composer and wait for format/content validation before sending; progress is not server confirmation. If the installation enables malware scanning, the gateway also checks new chat attachments before release. **Personen erwähnen / Mention people** loads current eligible room members on demand. Select up to 20 explicitly; typed `@names` alone are text. The first committed structured mention can renew that message's one notice for a recipient. Exact retries, ordinary edits and remove/re-add cycles do not repeatedly renew it. A mention can override room mute while the global
chat-category preference still applies. Quiet hours affect attention counts, not message delivery.

The group owner or authorized course manager can add/remove permitted members; room-scoped moderators use the disclosed group deletion control. Removal closes the member's active room view and later protected access. Administrator status gives no private DM or group membership. Topic-group creation loads no course catalogue. For a participant channel, current `courses.manage` opens a purpose-scoped course search: **Auswahl durchsuchen / Search choices**, **Weitere Auswahlmöglichkeiten laden /
Load more choices**, then choose the real run by title, organization, first date/zone and short reference. Several offers for one run produce one course choice. Internal job text and fees are absent; the final create action still checks membership and one-channel-per-run rules. Typing/presence remain pending. See [Chat](GUIDE.md#section-chat) and [Scoped choices](GUIDE.md#section-job-pickers).

<a id="section-user-guide-files-and-qualification-evidence"></a>

## Files and qualification evidence

Open **Mein Konto → Meine Dateien / My account → My files** to search authorised documents by filename, personal tag or folder. Staff with job or course management can also open **Verwaltung → Dateien / Administration → Files**. Both entries use the current account’s file permissions. From the administration area choose **Kursmaterialien öffnen / Open course materials** to find shared teaching documents in the LMS library. Open a course’s **Materialien / Materials** section to manage its shares. The previous administration file link redirects to the new location. Existing `/files` links still work. Archive and refresh controls sit beside the search. If no files match, choose **Suche und Filter zurücksetzen / Clear search and filters** to clear the text, folder and tag filters together. The server returns 40 per page; load further matches explicitly. **Persönlich organisieren / Organise for me** stores your own tags/virtual folder for that currently accessible file. Another account can organize a shared file differently; these fields do not move bytes, rename the shared file or grant access. A stale-edit conflict preserves your draft until you explicitly reload.

Tick the boxes beside individual files or choose **Alle Dateien auswählen / Select all files** to select all matches for the current search and filters, including further result pages. Use **Alle Markierungen aufheben / Clear all selections** to start a new selection. Changing the search or filters clears the previous selection.

**Als ZIP herunterladen / Download as ZIP** uses the exact validated version in the selection. The portal checks current access for each download and saves one ZIP when the downloads succeed. If the ZIP cannot be completed, check the selected versions and your connection, then retry with a smaller selection if needed.

**Tag hinzufügen / Add tag** adds one personal tag while keeping the existing tags and folders. **Dateien archivieren / Archive files** removes the selected own documents from normal availability and retains their stored versions and current filenames. Open the personal material archive to restore eligible files. **Dateien endgültig löschen / Permanently delete files** requires the applicable deletion permission and a review of each document. Check the preview for protected records and dependencies. If a document blocks confirmation, remove it from the selection and open a fresh review. After a confirmed change, the result records the completed files and keeps unsuccessful items selected for review.

See [Files](GUIDE.md#section-files). Choose **Datei hochladen / Upload file**, select or drop one file, and wait until upload and format checks finish. You can remove or replace the selected file before submitting. The current allowlist is PDF, PNG/JPEG/WebP, plain text and modern Office documents (`.docx`, `.xlsx`, `.pptx`), up to 100 MiB per file, subject to the environment's configured owner/global quotas. Archive and large video files are outside this upload allowlist. This file limit does not establish production capacity acceptance. Unsupported formats and malformed signatures are unavailable for download; a validation failure leaves the upload unavailable. The [optional malware scan](#file-malware-scanning) applies before release when the installation requires it.

Use a document’s actions to download it, inspect its versions, rename it, add a new version or archive it where permitted. **Vorschau / Preview** opens PDF, PNG, JPEG, WebP and plain text in a wide dialog. The toolbar shows the format, size and course version when available. It displays the first 128 KiB of a text file and indicates when more text is available through download. Download Office files to open them in the appropriate application.

Preview starts with a fresh authorised read. Use **Herunterladen / Download** in the dialog to request the same exact version. A download option remains available if the browser lacks a PDF viewer. Closing the preview cancels its browser request and releases the temporary preview. Previous validated versions retain their bytes and hash. Archived files and documents linked to retained contract or invoice snapshots follow their existing retention rules.

File downloads distinguish lost access, a version that is not ready, a missing Storage object and temporary service failure. The version receipt distinguishes format validation from a confirmed malware scan. Standard downloads check the private Storage payload against the recorded size and, when available, the SHA-256 digest. The server verifies current access and the exact version again immediately before returning bytes. If either changes while a download is being prepared, open the file again from its current location.

Management with current `jobs.manage` can attach **Vor der Übernahme sichtbar / Visible before claiming** or **Nach der Übernahme sichtbar / Visible after claiming** material. Opening a nonpersonal upload scope starts the bounded offer picker; ordinary browsing/personal uploads do not. Apply a literal search, load another page if needed and choose the offer. The uploader appears after the server confirms that exact selection. This does not claim a job, expose financial fields or authorize a
different task. After-claim resources require a current confirmed allocation or explicit management permission; room files inherit current membership. See [Scoped choices](GUIDE.md#section-job-pickers).

At `/profile`, upload a personal certificate and wait for format/content validation. In **Qualifikationsbelege / Qualification evidence**, choose an already selected expertise topic, then **Zertifikatsversion auswählen / Choose certificate version**. Review the filename, version and hash, tick the explicit sharing consent and choose **Version freigeben / Share version**. Only that exact validated own version is shared for that topic. Uploading/replacing a file does not automatically share its newer version or verify
the qualification.

**Freigabe zurückziehen / Withdraw access**, sharing a replacement, archiving the document or deselecting the expertise topic ends the old download grant. Re-adding the topic does not restore it. Withdrawal/replacement does not revoke an existing verification or cancel accepted assignments; a necessary eligibility change is a separate management decision. Protected history records sharing and review events without granting access to withdrawn bytes. Errors, role withdrawal or suspension hide
unavailable evidence; reconnect/reload through the permitted workflow. See [Qualifications](GUIDE.md#section-qualifications).

<a id="section-user-guide-wiki-and-forum"></a>

## Forum discussions

Open **Chats → Forum** to find or start a discussion. The list identifies pinned, locked and answered discussions with labelled status badges. Search by topic and narrow by category. If no results match, clear the search and filters at the results. A new discussion starts with the current category selected when available. The rich text editor supports headings, lists, safe links and labelled code blocks. Changing the interface language leaves the language of existing posts intact.

The thread owner or moderator can choose an accepted answer. **Zur hilfreichen Antwort / Go to the helpful answer** moves focus to the accepted post when it is loaded. Subscribe to receive supported in-app reply notifications. Report a post with a reason for moderator review. Authorised moderators can pin, lock or archive threads and resolve reports. Locked or archived threads block ordinary replies and edits. Deleted posts are marked as deleted. Access depends on the account’s current permissions.

Old article links open the forum. Existing article records and revisions are retained for authorised API access.

<a id="section-user-guide-contracts-and-receipt-acknowledgements"></a>

## Contracts and receipt acknowledgements

**Mein Profil → Mein Vertrag / My profile → My contract** displays your current registered contract with its status and dates. If no contract is currently in effect, the profile shows the latest registered version. **Vertragsverlauf / Contract history** opens your full record, including earlier versions and addenda. In the profile, lecturers can open **Eigene Vertragsdateien / Your contract files** and choose **Eigenen Vertrag hochladen / Upload your contract** to save a PDF after format and content validation. Filing the PDF leaves formal registration to authorised staff. You can also find personal contract PDFs by filename in **Dateien / Files**. Contract file contents and versions are available to their lecturer owner. An authorized staff uploader can read only the exact personal-contract versions they uploaded on that lecturer's behalf while retaining `contracts.manage`.
Staff review is limited to the exact pending PDF through the audited review action. It grants no general access to personal files. Each real PDF record identifies its version, effective/expiry instants and SHA-256. Download the precise registered version before acknowledging receipt. An older metadata-only record has no download or acknowledgement action until a genuine checked PDF version is registered.

Tick **Ich habe diese Vertragsfassung erhalten und zur Kenntnis genommen / I have received and read this contract version**, then choose **Empfang bestätigen / Acknowledge receipt**. The server stores receipt against the exact version/hash and timestamp. This action is **not an electronic signature** or a claim of legal signature sufficiency. Use an already executed agreement and the approved external signing/legal process when required.

Open **Verwaltung → Unternehmen & Personen → Verträge / Administration → Companies & people → Contracts** for the contract overview with current contract-management permission. To work with a specific lecturer, open **Verträge verwalten / Manage contracts** from that lecturer's profile or from their details in **Konten & Zugänge / Accounts & access**. The selected lecturer is fixed; choose the master/addendum type, parent agreement for an addendum, title and explicit-zone effective/expiry times. Upload an already signed PDF from the registration form and wait for format/content validation, or select an eligible validated file. The [optional malware scan](#file-malware-scanning) applies before release when the installation requires it. Staff uploads retain the lecturer as owner and record the uploader; after registration, delegated access requires the original uploader’s current contract permission. The candidate picker exposes filenames and exact version identifiers. The review download checks staff permissions and the pending version again before releasing verified bytes. In local development use fictional PDFs. Each registration creates an immutable version; changing the displayed status does not rewrite accepted assignment terms. New claims use the applicable valid contract version; a revoked/expired replacement cannot silently fall back to an older agreement. Receipt acknowledgement is not an electronic signature. An
available-contract notification links to your own contract. The inbox can explicitly check due expiry reminders; external scheduled delivery depends on its separately activated worker. Protected assignment-confirmation PDFs are available from the permitted time/finance workflow and retain accepted terms. External signing-provider integration remains separate work.

A lecturer cannot read or edit another lecturer's personal contract, CV or private qualification evidence; independent staff and explicit evidence grants are checked separately.

Staff with the required permissions can open **Unternehmensverträge / Company contracts** from the selected company in **Verwaltung → Unternehmen & Personen → Unternehmen / Administration → Companies & people → Companies**. Active company members can go directly to **Mein Profil → Unternehmensverträge / My profile → Company contracts** or open the same tool in the company portal. Choose your organisation, select a contract PDF and use **PDF hochladen / Upload PDF**. After format/content validation, the PDF is saved and can be downloaded by active members of that organisation. The [optional malware scan](#file-malware-scanning) applies before release when the installation requires it. PDFs filed by staff, including older internal PDFs, are not shared with the company. Internal staff retain access only when they hold both company-management and contract-management permissions. Every upload, list, status check and download rechecks the current membership or staff permissions; membership revocation blocks further access. Ordinary file search, document tables and generic rename/delete operations do not expose these company PDFs. Existing files remain available to authorised staff after the company is archived, but new uploads are disabled. Filing a PDF does not create a lecturer agreement, register/sign a contract or change any assignment, invoice or existing contract. Closing the dossier cancels an in-progress browser download; the server may already have completed the request.

A company needs an active framework agreement to create or edit courses. A PDF uploaded by a company member awaits approval by authorised administration or management staff. Staff-filed agreements count after file validation and stay private. Staff can record an expiry date or withdraw approval in **Unternehmensverträge / Company contracts**. If an agreement expires, another active agreement for the same company can keep planning available. A personal lecturer agreement cannot activate company planning.

<a id="section-user-guide-earnings-invoices-and-recorded-payments"></a>

## Earnings, invoices and recorded payments

Choose **Exporte / Exports** in the appropriate finance workspace for your own or company invoices and spending, or for the accounting snapshots and reports your staff access allows. Invoice PDFs, payment actions and the accounting register remain accessible in the accounting workspace. Search checks invoice numbers and, in the company and customer registers, organisation names. A fresh, complete single page is searched locally. Larger registers use server search across all pages. The characters % and _ are literal. In staff **Buchhaltung / Accounting**, authorised finance staff can load a `luminovia.invoice-metadata/1` JSON file into the external invoice registration form. It fills invoice number, dates and amount for review. The ordinary workflow still requires the exact clean PDF, the eligible underlying assignments and explicit confirmation.

In **Meine Finanzen / My finances** or the staff finance view, search directly above the invoice list. Use **Filter / Filters** for status, currency and available labels. The first page contains up to 40 invoices, with due items first. For complete personal and staff histories of up to 160 invoices, the browser checks linked documents and claims, calculates payments and orders the entire list by due priority. It displays 40 cards at a time. Larger or incomplete lists use the server-ranked first page. **Weitere Rechnungen laden / Load more invoices** continues the current search. Finance totals cover the complete permitted history. When a single response contains the entire valid history, search and filters run immediately in your browser and retain the original totals. Longer histories use server search across all pages. For up to 1,000 invoices with up to 32 payments each, the browser can add individual payments and calculate monthly totals by currency. Reversed payments are excluded. Larger, incomplete or ambiguous results use the authorised server summary. A CSV export reads current records when you request it. Complete exports use the same search and label filters as the visible list. Notes are requested only for a text search on this path and are excluded from the CSV. If a single read is incomplete, the export starts again with the authorised server pages. Opening a personal receipt link requests only that invoice.

Choose **Honorare als CSV / Earnings as CSV** to read and download the complete authorised earnings list. The Exports page fetches this list when you request the file. Keep the current session and page open until the download starts.

Earnings and invoices load independently. A retry in one section leaves the other available. In **Plattformfinanzen / Platform finances**, open **Auftragsvolumen & Plattformerlöse / Assignment volume & platform revenue** when you need the detailed revenue report.

At `/finance`, lecturers review only their own accepted compensation by **Erwartet / Expected**, **Prüfung erforderlich / Review required**, **Abgeschlossen / Completed**, **In Rechnung gestellt / Invoiced** and **Bezahlt / Paid**. EUR, AUD, USD and CHF remain separate original-currency totals. Amounts represent the accepted assignment compensation; the portal does not calculate tax or convert currencies.

To submit an invoice, choose **Rechnung einreichen / Submit invoice**, enter its number, issue date and due date, select up to 50 own eligible assignments in one currency, then upload its PDF. An assignment becomes invoice-eligible only after its last scheduled accepted-block session ends; attendance and quizzes are not prerequisites. The server defaults a missing due date to issue date plus 30 days and preserves an explicit valid due date. A cancelled or partially released/inconsistent block is
excluded from direct submission and shown in the separate review flow; recording a review note does not create or approve an invoice. Selecting a currency disables assignments in other currencies. Wait for PDF format validation, then submit and wait for server confirmation. The server derives the total from the accepted assignments and prevents active double invoicing; it does not parse the PDF’s tax/grand total. A rejected/cancelled invoice releases its claims for another permitted submission.

After confirmation, choose **Rechnung ansehen / View invoice** for the receipt and payment history. From a rejected or cancelled ordinary invoice, choose **Korrigierte Rechnung einreichen / Submit corrected invoice** to review its assignments against current eligibility. Resolve any unavailable selections, use a new invoice number, and upload the corrected PDF. The original invoice remains visible with its decision.

Administration with current gross-finance permission additionally sees the protected full-fee/net/platform report. It separates offered volume from accepted agreement values, keeps EUR, AUD, USD and CHF separate and identifies legacy records whose historical full price is unknown. Lecturer costs from those legacy accepted deals are still included; known full-fee subtotals do not fabricate missing amounts. Financial dashboard cards follow the same role boundaries.

Finance management with current finance permission can show all authorised lecturer records, download the exact invoice version, review it and record an approval/rejection/cancellation note. **Zahlung eintragen / Record payment** documents a payment already made; it does not initiate a bank transfer. Enter the original-currency amount, explicit-zone timestamp and reference. A partial payment leaves the invoice approved; the final payment marks it paid. Overpayment is rejected.

Staff inbox notifications open the submitted invoice or pending review request directly in **Plattformfinanzen / Platform finances**. Lecturer notices about approvals open **Meine Finanzen / My finances**. A link to an individual invoice loads that invoice within the current finance or own-invoice permissions.

Invoice status and payment notices open the linked invoice in **Meine Finanzen / My finances**. Open the invoice’s payment history to see recorded payments.

For a confirmed assignment billed through the portal, **Abrechnung öffnen / Open billing** opens its finance view and checks current eligibility. After submitting an invoice, choose **Rechnung ansehen / View invoice** in the confirmation. For a rejected or cancelled ordinary invoice with eligible assignments, choose **Korrigierte Rechnung einreichen / Submit corrected invoice**. Review the earlier assignments, use a new invoice number and attach the corrected PDF. The original invoice remains in the history.

In an invoicing exception review, open the settlement worksheet and enter the evidence for each agreed teaching day, separate assessment or qualifying non-teaching course day. Use the rate in the accepted assignment. The worksheet distinguishes fully delivered units, valid timely cancellation, unauthorised short notice, independent customer cancellation, excused unfunded absence and remuneration actually received for a non-teaching day. It deducts credited amounts and prevents counting the same calendar date as both a non-teaching day and a teaching or assessment date. A partly delivered individual unit, disputed case or individual variation requires a separate review. After checking the result, finance staff may attach the lecturer's totals to the shared resolution note. Customer fee inputs remain in the worksheet. The worksheet does not change the agreed fee, submit an invoice or record a payment. If the standard framework applies, **Zahlungsfristen berechnen / Calculate payment deadlines** shows the interim, final and applicable receipt or cancellation deadlines from verified dates. It calculates each customer receipt separately and does not save the planning dates.

Finance reviews an eligible exception and confirms the applicable contract version, reviewed amount and agreed due date. The lecturer finds the approval in their finance area and submits their scanned final invoice. The portal uses the amount, currency and due date on the approval. Under **Exceptional invoices awaiting submission**, finance can revoke the approval with a reason before the invoice is submitted.

Open the invoice series for the assignment under Earnings & invoices. Finance selects the executed contract version, reviews the instalment and enters its agreed due date. During approval or revocation, the dialog stays open until the response arrives. The lecturer submits the scanned PDF against the confirmed approval. The preceding entry must be settled before another interim invoice is approved. For the final invoice, finance enters the full reviewed entitlement. The portal credits the recorded interim payments and links those receipts. If the balance is zero, invoice review closes it as fully credited.

**Zahlungsverlauf / Payment history** retains each entry; an authorised **Zahlungseintrag stornieren / Void payment record** corrects an erroneous entry with a reason and recalculates the outstanding balance without deleting its history or moving money.

Use **Rechnungslabels bearbeiten / Edit invoice labels** to classify an authorised invoice with up to 10 comma-separated labels of 50 characters each. The owner or authorised finance manager can save these metadata labels without changing its accepted amounts, document or payment history. Profile labels and invoice labels are separate. Search invoices by number/person/note and combine status, currency and label filters. The invoice CSV exports the current authorised filtered result. Earnings and
protected platform reports have their own exports. All exports preserve original currency and neutralize spreadsheet formula prefixes in authored text. Protected period statements and scenario projections are available through the time/finance workflow below; further report formats remain separate scope. Tax/payroll/banking integration is outside this invoice-tracking scope.

## Accounting and exports

Open **Exporte / Exports** in the appropriate finance workspace to select up to 100 authorised invoices and download a confirmed CSV or versioned JSON snapshot. Keep the exports page open in your current session until the browser starts the download. Lecturer exports use accepted compensation. Company exports use the recorded invoice total and payment history in the original currency. Finance managers can export authorised lecturer invoices, and company contacts can export their own company invoices. The export preserves rounding, reversals and outstanding totals. Tax fields remain empty when the source record does not provide a verified breakdown.

Use **Exporte für diese Auswertung / Exports for this report** in financial analytics to open the exports tab with the current company selection and reporting dates. Under **Finanzanalyse / Finance analytics**, adjust the filters and download CSV or JSON. Each file includes the verified scope, inclusive dates and the current monthly report in its original currencies. The CSV puts assignment counts and teaching minutes on one workload row per month and money on separate currency rows. Unavailable financial fields are blank. Switching the report selection or leaving the page cancels a download still in progress.

### Lecturer finance report

In the staff finance workspace, open **Analysen → Dozierendenfinanzen / Analytics → Lecturer finances**. Active admins and managers with `finance.manage` can choose a teaching account. The default **Vergangenheit & Ausblick / Past & outlook** period includes upcoming courses. Choose a calendar-year preset or enter explicit dates for a different scope. Dates are inclusive in the staff account's reporting time zone, with up to 731 days per report.

**Aufträge im Zeitraum / Assignments in this period** lists confirmed courses with at least one active session that overlaps the selected dates. It shows the name, delivery status, active schedule, teaching time in the selected period, and agreed fee for the whole assignment. Authorized readers see the recorded customer price and the current agreed platform share, including accepted financial amendments. The overview counts each listed assignment once and groups fees by currency. A course spanning several date selections can appear in each list. Use the monthly figures below to add amounts across consecutive periods. Internal assignments can appear without invoiced amounts, and older orders may have no recorded customer price or platform share. Opening an authorized order link keeps the lecturer and dates on the return link.

| Figure | Reporting date |
| --- | --- |
| Confirmed assignments and fees | First active session of each confirmed assignment. Teaching minutes cover the portion of active sessions within the selected period. |
| Invoiced and outstanding | Issue date of the lecturer invoice. The outstanding balance uses recorded settlements against the invoices in that group. |
| Net cash paid | Actual payment date, less repayments on their receipt date. |
| Recorded customer amount and platform share | First active session, using the original revenue ledger. Access requires `finance.gross.read`. The report indicates missing snapshots. |

Choose **CSV herunterladen / Download CSV** or **JSON herunterladen / Download JSON** to download the complete named assignment list and the monthly report. Keep the report open until the download starts. The portal checks current finance access after reading the assignment pages. The account and period stay selected during a temporary connection loss.

Both files use `luminovia.lecturer-finance/2` and preserve original currencies. The CSV marks named course rows with `record_type=assignment`. JSON places those rows under `assignments.items` and places their counts and fees under `assignments.summary`. Each course row carries the full assignment fee. The `fee_in_period` field marks courses whose first active session falls in the selected range and whose fees are included in the monthly figures. Use the monthly figures to add amounts across consecutive reports. Company contacts open their own **Unternehmensfinanzen / Company finances** workspace to review and export company-scoped data.

With current gross-finance permission, choose **Record an external invoice to a company** to register an already issued invoice. Select the accepted assignments for one organisation and currency, enter the number, dates and exact total, then upload a dedicated PDF and wait for format/content validation. Review the entries against that PDF before confirming. An invoice that differs from the accepted charge requires an explanation, and the accepted amount stays in the original record. Record incoming payments and correct entries through a reasoned reversal. A payment with the same amount, instant and bank reference is counted once while its entry remains active. A staffing change before delivery preserves the existing invoice and its receipt. The CSV and JSON are portal interchange formats.

Staff with access to customer invoices start in that register. The agreement picker starts with up to 40 entries. Use **Vereinbarungen nach Auftrag oder Unternehmen suchen / Search agreements by assignment or company** to search the eligible agreements, or **Weitere Vereinbarungen laden / Load more agreements** to browse the next page. Your selections stay in the form. **Zahlung dokumentieren / Record payment** shows fresh booked entries and the outstanding balance. To correct an entry, select **Zahlungseintrag berichtigen / Correct a payment entry** next to it, enter the reason, then choose **Gegenbuchung dokumentieren / Record reversal**. The original entry and its reversal remain in the journal.

In **Buchhaltung / Accounting**, search for a customer invoice by number or company name and for a lecturer invoice by number. The search covers the current permitted register, including older pages. A search in **Exporte / Exports** keeps invoices you already selected for the snapshot. When documenting a payment, **Offenen Betrag übernehmen / Use outstanding amount** inserts the current open balance. Verify the amount against the actual receipt and enter its timestamp and bank reference.

In the Control Center, open a number under **Überfällige Kundenrechnungen / Overdue customer invoices** to review that invoice in the staff accounting area. The invoice balance has a direct action to download the reviewed PDF or record and correct payments. Closing the balance opens the general invoice register.

Company contacts open **Unternehmensfinanzen → Buchhaltung → Rechnungseinreichungen / Company finances → Accounting → Invoice submissions** for their current organisation. Choose **Rechnung zur Prüfung einreichen / Submit an invoice for review**. Download the example or load a `luminovia.invoice-metadata/1` JSON file, choose the eligible agreements in one currency, and attach the dedicated validated invoice PDF. Review the exact amount, dates and document before submitting. The company can track the decision and review explanation there. In the company history and management review queue, **Weitere Einreichungen laden / Load more submissions** opens the next group of 25 entries in the current selection.

Use **Vereinbarungen suchen / Find agreements** to search all eligible agreements for your company, including older entries. **Weitere Vereinbarungen laden / Load more agreements** opens the next group of 25 matches. Changing the search keeps your selected agreements. If a submission conflicts with a change, **Vereinbarungen aktualisieren / Refresh agreements** rechecks the exact selected claims in the open form. Review the updated selection before sending again. Your other inputs and PDF stay in the form. If a replacement PDF fails, upload it again or restore the last verified PDF and confirm the declaration again. If a submission changes during review, **Einreichungen aktualisieren / Refresh submissions** reloads the queue before another decision.

Authorised management and finance staff open **Verwaltung → Plattformfinanzen → Rechnungseingang / Administration → Platform finances → Incoming invoices**. Inspect the submitted invoice, its exact PDF and the related agreed charges before deciding. A rejection or an invoice total that differs from the agreed charges requires a reason. Approval registers the reviewed invoice once in Accounting. Pending and rejected submissions have no effect on recorded balances. Review access is restricted to this queue and its evidence. Other finance views keep their existing permissions.

The review dialog shows the verified PDF name before download. After a confirmed decision the current queue updates in place. Loaded pages and the action to read older submissions remain available.

Open **Customer credit notes** on the original invoice to record a credit note already issued. Enter its number, issue date, amount and reason. Check the details against the scanned PDF and confirm the evidence. Authorised finance staff can later download the exact PDF version. Payments, outstanding amounts and invoice exports are handled separately.

The internal OpenAPI explorer and download describe accounting permissions, eligible agreements, invoice pagination, customer invoice registration, payment entries and reversals, and immutable export creation and retrieval. Use exact decimal strings in the original currency. Pass both parts of the cursor from the last invoice for the next page. Use source `company` for current company memberships. This scope omits gross agreement values, internal adjustment reasons and claim identities, including for accounts that also have platform finance rights. The exported `luminovia.accounting/1` snapshot uses source `customer`. Reading it again requires current company access to every included invoice. Company settlement details show balances and totals. Finance staff can see the application and refund journals in their staff workspace.

Open the **Settlement journal** in **Exports**. Choose a period and optionally filter by entry type, currency and posting status. The preview, detail CSV, totals CSV and JSON follow that selection and your current finance access. The journal covers applied customer credits, customer refunds and lecturer repayments. The totals CSV gives entries, reversals and the net per entry type and original currency. Reversals appear on their own dates and the detail exports link them to the original movement.

The inclusive reporting dates use UTC for timestamps. A period can span up to 366 days and must contain at most 5,000 movements. Narrow the period if the server rejects a larger result. The report uses `luminovia.settlement-journal/1`. The existing invoice snapshot remains available as `luminovia.accounting/1`.

<a id="section-user-guide-workbench-favourites-and-reusable-workflows"></a>

## Workbench, favourites and reusable workflows

Under **Verwaltung → Kursbetrieb / Administration → Course operations**, open **Kurse & Aufträge / Courses & assignments**, **Kursanfragen / Course enquiries**, or **Kursabschluss-Nachbereitung / Course closeout follow-up**. The assignment overview links to block import, appeals, assignment management and the standalone creator. Importing teaching blocks requires both job and course management permissions. In the follow-up overview at `/workbench`, current course managers can open outstanding tasks from confirmed course closeouts and update the status permitted for each task. Existing exact escalation links from the Control Center remain available. The general task editor described in the historical feature section has been retired.

Company contacts use **Besetzung prüfen / Review staffing** on an assignment card to load its decisions. Open **Verlauf der Änderungsanträge / Change request history** in the company's assignment to read previous requests. The current request action is available as soon as the assignment's eligibility is known. When creating a standalone offer in Administration, open **Themen des Auftrags / Assignment topics** to add topics for matching. Course-based offers use the topics from their course.

The chat task action links a new private task to a currently accessible message without automatically copying its body. Losing the source message/room access also removes access to that task/history. A generic task is not a support ticket or permission to read a private DM. Use the task's history action for permitted before/after state.

Select up to 50 current task revisions for a bulk state change. One denied/stale item rolls back the complete batch; do not assume partial success. Save a reusable template with explicit rows and day offsets, then apply a selected revision to create new private tasks. Retries reuse their operation identity and later template edits do not rewrite existing tasks.

Add currently permitted customer/topic favourites and review explainable recommendations. Favourites are private references and disappear from usable projections when destination access ends. Saved job filter views remain in `/jobs`; they do not automatically become saved filters for every module. See [Workbench](GUIDE.md#section-workbench).

<a id="section-user-guide-timesheets-protected-statements-and-control-center"></a>

## Timesheets, protected statements and Control Center

The former `/timesheets` route now redirects to `/finance`; the separate time-record editor is retired from the current interface. Versioned timesheet RPCs and retained records remain in the backend, but an API client must still obey current assignment, finance and version checks. Recorded time does not reprice accepted compensation.

On the native internal installation, `timesheets` and `timesheet_history` use the
finance reader. Enable the pricing writer for `save_timesheet` and
`manage_timesheet` after installing the matching reader and writer projections.
The account-token API does not gain access to these operations.

* Lecturers and senior lecturers save completed intervals inside their own
  confirmed session. Use explicit UTC offsets, whole break minutes and the
  current version. A new draft starts with expected version zero.
* Submit a draft with a fresh request UUID. Reviewers with `finance.manage`
  can approve or reject submitted time and request corrections to approved
  time. Rejection and correction require a reason. Edit a rejected entry
  before submitting it again.
* Retry a management action with the original request UUID and unchanged
  payload. A different payload requires a new request. On a version conflict,
  reload the entry before making another edit. Invoiced work is frozen.
* History is visible only to the lecturer and finance reviewers. It records
  the original and updated states. A successful retry creates no extra event.

The lecturer profile shows verified teaching time in hours. Current management-confirmed delivery is counted, including the actual duration of partial or interrupted teaching. A matching approved timesheet supplies the break deduction. Sessions without a delivery record can count through an approved timesheet. A cancelled delivery contributes zero. The profile exposes the aggregate only.

Choose a finite period using its displayed zone and exclusive end date, at most 93 days. Your protected period statement contains own accepted compensation, invoice state and approved minutes in original currencies; an assignment confirmation preserves its accepted terms. Export errors or changed/revoked facts do not produce a successful PDF. These are printable facts, not bank transfers, tax calculations or legal signatures.

The finance overview and analytics distinguish agreed amounts, invoiced totals, payments recorded and balances due. The platform overview compares confirmed assignments with full occupancy. Use the scope selector to show confirmed work alone. In Analytics the course outlook initially follows report dates for ranges of up to 367 days. Select a separate rolling period, quarter or calendar year when needed. Open **Finanzen bestätigter Aufträge / Confirmed assignment finances** in the Control Center to see agreed lecturer costs and recorded lecturer payments in the applied period. Assignments are grouped by their first active teaching session and payments by their recorded payment date. Gross and margin columns require separate permission, and the number of assignments without known gross is shown beside the known amount. Authorised staff can download the same period as CSV. The default CSV contains confirmed figures and payments. Select **Offene Angebote und Anfragen im CSV ergänzen / Include open offers and requests in CSV** before downloading to retain the previous spreadsheet format and its pipeline columns with probability fixed at zero. Both downloads recheck current permissions.

The company portal can download monthly accepted fees as CSV for the selected company filter. The report uses the company-local twelve-month window, keeps original currencies and reads the currently authorised projection before saving.

**Plattformgewinn aus bestätigten Aufträgen / Platform contribution from confirmed work** shows recorded customer prices less their associated lecturer fees, including negative months. This is the contribution before taxes and other expenses. Review the missing-price messages to see where the subtotal has incomplete data.

**Möglicher Plattformgewinn / Possible platform profit** adds the known margin on still-open positions to that confirmed amount. **Möglicher Gesamtumsatz / Possible revenue** includes confirmed prices, open positions and priced submitted requests. Requests have no agreed fee and add no profit. Neither scenario represents cash received. All figures stay in the selected original currency. A confirmed internal course with a recorded price and zero fee contributes its full price once. For older confirmed assignments without any assignment schedule, the finance overview uses the first planned session of a published or filled job unless release, replacement or emergency records exclude it.

In the private lecturer profile, **Meine nächsten 90 Tage / My next 90 days** shows the actor's confirmed assignments, scheduled teaching hours and fees per currency. **Meine Finanzen → Analysen / My Finances → Analytics** has a separate chart for recorded receipts and lets you add a planning amount per full future month and currency. These assumptions are not saved and do not change contracts or payment records.

Open **Verwaltung → Plattformbetrieb → Leitstand / Administration → Platform operations → Control Center** with `jobs.manage`. Use the period filter to review unstaffed offers, missing materials, overdue tasks, company requests and preparation items within your permissions. The **Offene Kursstarts / Course starts with open preparation** shortcut opens a separate list with its own time window for outstanding preparation. Each list has a record limit. Use **Auftragsänderungen / Assignment changes** for cancellations, sick notifications, withdrawals and handovers.
See [Finance operations](GUIDE.md#section-timesheets-finance-control-center).

<a id="section-user-guide-notifications-and-preferences"></a>

## Notifications and preferences

Use the shell bell for the latest eight personal notices and the total unread count. **Alle Benachrichtigungen / All notifications** at the top of the preview opens the full inbox. **Weitere Meldungen laden / Load more notifications** retrieves another page. Mark individual notices read/unread, or choose **Alle bisher eingegangenen Meldungen lesen / Read all notifications received so far** for the previously fetched time boundary. The bulk action applies to notices you can currently see. Newer arrivals remain unread. Read state changes only after server confirmation. Resource titles/links are checked
against current access; a removed chat or inaccessible record is not opened by an old notice.

At `/settings`, choose future optional chat, forum, job-update, reminder, calendar and invoice notifications. Save online. Concurrent changes require reloading and reviewing the current version; switching language preserves the form. Existing messages are not deleted. Confirmations, cancellations and available-contract receipts remain in the portal inbox independently of the optional inbox switches. Administrator status does not open another person's inbox.

In the internal portal, open **Benachrichtigungen / Notifications** and use the delivery table to turn **E-Mail** and **Push** on or off separately for each supported category. The table covers chat, forum, new offers, assignment and contract receipts, course notices, calendar invitations, invoices, company order receipts, reminders, announcements and other supported deliveries. Company order receipts currently use email only. The table keeps its own version and affects future delivery, including notices that are still queued. The portal inbox, email channel switch, quiet hours, current resource access and browser push consent each keep their own rules. Password and sign-in messages are handled by account security.

**Fällige Erinnerungen prüfen / Check due reminders** checks your confirmed, unreleased assignment sessions within24hours and own active contracts expiring within30days, at most once a minute unless preferences change. New notices appear in-app. At `/settings`, the email delivery form lets you turn email notifications on or off and choose quiet hours in your intended IANA zone. Email is selected by default for company, lecturer and staff accounts in the internal portal that have never saved a delivery choice. A confirmed account address is required for optional email delivery, and existing choices stay in effect. Quiet hours delay email; they do not hide in-app notices. Changes are server-confirmed and version protected. After a version conflict, explicitly load the current preferences. The editor waits for the server response and replaces the draft only after a successful reload. The
server's separately activated finite mail worker also refreshes due reminders for eligible accounts with email enabled. Email is not active merely because the form exists: private server configuration, timer activation and provider acceptance remain required. Web Push has a separate explicit device opt-in at `/settings`. If browser/provider support is available, grant permission, register your own labelled device and wait for server confirmation. A device removed on the server disappears from the list even if browser cleanup fails. The portal reports that remaining local cleanup separately. Review/remove your own devices; another account cannot take
over the same subscription. Refusal/unavailability is shown honestly. A registered device, headless test or provider fixture does not prove a visible desktop/mobile notification. Real browser/installed-PWA permission and delivery plus worker/VAPID activation require separate evidence. Digests remain separate work. See [Web Push](GUIDE.md#section-web-push), [Notifications](GUIDE.md#section-notifications) and [Mail operations](../deploy/hostinger/README.md).

<a id="section-user-guide-voluntary-staff-contact-sharing"></a>

## Voluntary staff contact sharing

Under `/profile`, the separate contact-sharing form previews your saved account email/profile phone. Both sharing choices start off. Active staff can explicitly share either value with other active staff, then save online. Other members open the person's profile to use the permitted email/phone action. Pure client/participant accounts receive no staff contact details through this feature, and administrator status does not override a person's choice. Revoke sharing in the same form. This does not
change the existing private management profile or general directory projection. See [Staff contact visibility](GUIDE.md#section-staff-contact-visibility).

The separate **Ruhezeiten / Quiet hours** form at `/settings` stores a daily start/end and IANA zone, including overnight windows. During quiet hours the bell emphasizes committed booking/cancellation/available-contract receipts and currently authorized important announcements. The full unread count and inbox records remain; nothing is deleted, deferred or marked read automatically. The four category switches have their independent version/settings contract. Save online and review conflicts; an
unsaved DE/EN form survives a language change. Quiet attention uses the existing periodic inbox refresh, so a boundary is not claimed to update instantly. See [Notifications](GUIDE.md#section-notifications).

<a id="section-user-guide-portal-announcements"></a>

## Portal announcements

At `/announcements`, read current, unarchived publications for your actual account roles and display window. The shell shows up to three unacknowledged revisions without moving focus. **Gelesen, ausblenden / Read and dismiss** records only your receipt of that published revision and marks its corresponding own notice read. A new published revision requires its own acknowledgement; this is not a signature. An inaccessible/expired old link does not reveal a draft or history.

Current `announcements.manage` opens `/admin/announcements`. Save DE/EN title/body, audience roles and a finite display window as a new draft; ordinary readers keep seeing the previous publication. Before publishing, review the audience, display window and draft text and confirm the release. Publication must be due now. Publish future drafts manually once their display window begins. Important publication creates a committed deduplicated inbox notice. Archive closes reads/ACKs; recovery preserves the old publication/ACK identity and original audience/window without rebroadcast or automatic
extension. No scheduler, real email or push is implied. See [Announcements](GUIDE.md#section-announcements).

<a id="section-user-guide-administrative-audit-reader"></a>

## Administrative audit reader

At `/admin/audit`, Administration and Management with current `audit.read` can inspect the administrative log. Dedicated Academy admins open **Administrationsprotokoll / Administration audit trail** from **Verwaltung / Administration**. Open **Filter / Filters**, choose an inclusive local date range (at most 93 days), IANA time zone, an allowed action and/or literal text search, then use **Filter anwenden / Apply filters**. The report shows its applied dates, time zone, action and search beside the results. **Filter zurücksetzen / Reset filters** returns to the default date window and its first page. Search covers actor display name, action identifier and resource UUID. Pages contain at most 40 events. Use **Ältere Seite / Older page**, **Neuere Seite / Newer page** and **Aktualisieren / Refresh**.

The view covers reviewed setup changes, temporary support grants, customer enquiries, administrative account changes, deletions, approved file transfers and payment events. File receipts record the action and resource identifier. Payment amounts require the corresponding finance authority. Private messages, file contents, secrets and bank references remain outside the view.

The log records structured activity such as account creation, invitations, access email requests, mail, push and webhook delivery outcomes for courses and accounting, successful spreadsheet imports, changes to courses and enrolments, attendance, support ticket administration, teaching assignments, billing and company settings. Entries expire from the view after 30 days and the scheduled database cleanup removes expired rows. In the internal installation, an active administrator can use **Protokoll leeren / Clear audit trail** and confirm permanent removal of the operational entries. Accounting records and workflow receipts have their own lifecycles. A resource UUID is not a link or permission grant. See [Administration audit](GUIDE.md#section-admin-audit).

<a id="section-user-guide-search-and-remaining-scope"></a>

## Search and remaining scope

The shell's **Im Portal suchen / Search the portal** uses server-authorised cursor search across jobs, format-validated files, permitted forum discussions and chat messages, people, courses, companies and authorised commercial metadata. Enter at least two characters, then select **Suche starten / Run search** or press Enter. Load another page when available. Private drafts, message/task source access and commercial capabilities remain enforced, and the destination checks access again. A copied UUID, favourite or old notification never becomes a grant. If a large chat history exceeds the global scan limit, select a specific area for other results or open the conversation and search its messages directly.

In a linked customer enquiry, use **Kursentwurf aus Anfrage öffnen / Open course draft from enquiry**. This opens the recoverable course creator with the source company and time zone and shows the original description for review. Review the text, add the dates, and save either to course planning or directly to the separate offer editor. Opening the same enquiry revision in multiple tabs resumes the same draft for your account. If you leave the enquiry while the request is saving, you stay on your current page and can resume the saved draft later. After planning a series, **Auftrag für Durchlauf vorbereiten / Prepare offer for run** opens the exact new run in the same offer editor.

Open **Gespeicherte Angebotsentwürfe / Saved offer drafts** in a standalone or course-backed offer form to resume or duplicate an unfinished offer. Incomplete changes save automatically to a private draft. If a save fails, choose **Speichern wiederholen / Retry saving**. The library links to the resulting assignment after the offer is confirmed.

A course manager can change the company of an unused standalone draft. Enrolments and authored materials keep a used course tied to its original company. The editor reports a conflict if such records already exist; the rest of the course stays editable in its current company.

When copying a course, choose the schedule and content to reuse, then review the preview before saving. You can include an unpublished offer based on its base compensation and optionally its eligibility requirements. The saved copy opens in **Bearbeiten / Edit** and the address can reopen the same draft. The copied offer needs its own terms and publication review.

Use **Dozent:in wechseln / Replace lecturer** on an eligible future assignment to transfer the whole assignment. An urgent cover request begins in the teaching-day absence workflow. Previously agreed assignments and recorded teaching remain in their history.

Under Finance, **Auslagen / Expenses** provides assignment-linked requests and scanned receipts. A lecturer can correct and resubmit a returned request. Finance records decisions, including partial approvals with a reason, and records a single reimbursement. Linked invoice and original-currency movement details are included in the authorised settlement view.

In **Auftragsvolumen & Plattformerlöse / Assignment volume & platform revenue**, use the assignment status filter to separate claimed contracts from open offers. Search, currency and status also apply to the freshly authorised CSV export. Profit from accepted assignments shows the sum of known platform shares per currency before further operating costs. It is independent of payment receipt.

The receivables view shows the overdue subtotal per currency from the returned invoice list. At the 100-invoice limit, narrow the organisation or date range to inspect further invoices.

**Confirmed assignment finances** shows a period total for each currency with multiple months. It includes all confirmed lecturer costs. The known margin subtracts only fees paired with a known customer price. Unpriced work remains visible in costs. Recorded lecturer payments appear separately. The browser derives the margin and period totals from authorised monthly figures. The CSV export requests a fresh full report, which may also contain currencies used only in open offers.

**Company spending** reuses the loaded monthly figures when switching the company filter. A link directly to one company loads that company's figures only. Each export checks access again.

The Control Center shows the applied period separately from edits to the date fields. Use **Zeitraum anzeigen / Show period** to request the edited dates, or **Datumseingaben zurücksetzen / Reset date inputs** to restore the applied dates. Then open **Kursbetrieb und Forderungen / Training operations and receivables** for the current period. Filter by company for course coverage and invoices, and by course topic for course coverage. Assigned and open hours count required teaching positions. A confirmed cover session replaces one of those positions. Weekly availability counts only shared time after confirmed teaching and shared absences. **Gesehen / Acknowledge** changes your view of the issue. The underlying course or invoice stays available from the issue link.

In the Control Center, **Eskalieren / Escalate** turns a current course issue into an operations task. Select the responsible staff member, describe the next step, and set a deadline no later than the first session. Open the linked task to update its status. Its assignee, deadline and overdue state appear in the course issue queue.

Finance can export settlement across assignments as CSV or JSON for an inclusive date range of up to 93 days in the signed-in profile's time zone. Keep the export dialog open until the browser starts the download. The export reports current settlement and preserves the original currency per row. It includes grouped customer receipts only when the existing settlement authority can attribute the corresponding amount to an individual assignment.

The full target remains larger than this source. Remaining work includes broader module-specific bulk/recovery and saved filters, replacement amendments after invoicing, richer quality follow-up, global-event files/invitations, knowledge attachments, and general contract-renewal/retention administration. Computed readiness, open/emergency whole-block replacement, personal calendar subscriptions and teaching delivery already have connected workflows; consult their guides for limits.
Existing management/course/resource lists retain their documented bounds. Already implemented time/statement/PDF/Push/calendar-source workflows are not relabelled as missing merely because their current full native/device/hosted gate is pending. The [complete feature map](PRODUCT.md#section-smart-operations-spec), [roadmap](FEATURES.md) and QA results separate source, tested, untested and external acceptance.

<a id="section-user-guide-offline-and-support"></a>

## Offline and support

The installed shell can show an offline page. At `/calendar`, you may additionally opt into saving a minimal own next-30-day teaching schedule on that device. The snapshot stores only titles, instants and zones, displays saved/expiry time, expires after seven days and is cleared on sign-out/account change. In browsers with `BroadcastChannel`, clearing it or changing account also invalidates open tabs on the same origin without sharing schedule data between them. It excludes private events, contacts, contracts, messages, files and quiz data. A dated offline snapshot can be stale after a remote change; reconnect and refresh before acting. Offline
mutation is neither queued nor confirmed.

Installing on a shared device means consciously choosing whether this minimal snapshot should be stored there; remove it when no longer needed. Real installed desktop/mobile/browser behavior requires its own acceptance. Other authenticated API responses and private file bytes are not broadly cached by the service worker. See [Calendar connections](GUIDE.md#section-calendar-connections).

Use `/help` and the responsible administrator for account or access problems, supplying the visible error and non-sensitive record reference. Do not send passwords, tokens, private calendar URLs, contracts or unrelated people's data as troubleshooting material. Open **Hilfe & Support → Meine Tickets / Help & Support → My tickets** for your own tickets. Staff with permission use the queue in **Verwaltung → Plattformbetrieb / Administration → Platform operations**. **API & Integrationen / API & integrations** contains the documentation, Swagger and OpenAPI JSON. Open the course workspace for preparation and **Klassenbuch / Class log** for signed lesson entries. `/readiness` remains available to authorised users.
See [Support](GUIDE.md#section-support-desk), [readiness](GUIDE.md#section-course-readiness) and [delivery](GUIDE.md#section-teaching-delivery).

<a id="section-user-guide-api-explorer"></a>

## API documentation and Swagger

### Account planning API tokens

In **Verwaltung → Konten & Zugänge / Administration → Accounts & access**, open the account's **API-Zugriff / API access** tab. Use **Mein API-Zugriff / My API access** to open your own account directly. An administrator can grant read and update access for course templates, courses and assignments to an eligible active staff account. Choose **API-Rechte speichern / Save API permissions**, then use **Token erstellen / Create token** with selected scopes and a lifetime of 1–90 days. Copy the complete token when it appears and store it in the server's secret manager. The list shows token metadata and the revoke action. Removing a permission revokes tokens that carry it. Native planning permissions apply at every use. An administrator account subject to the configured native MFA requirement is ineligible for a machine token. A human administrator can manage an eligible management account's tokens with their verified sign-in.

Send the token as `Authorization: Bearer <account-planning-token>` from a server client. Use `GET /functions/v1/portal-api/v1/token_planning_targets` to find eligible course templates, courses and assignments by label or ID. Pass one URL-encoded `input` JSON object with `p_kind` set to `course_template`, `course_run` or `job`. Continue with the returned `next_cursor` as `p_after_id`. Use `PATCH /functions/v1/portal-api/v1/token_planning_plan` for reads and revision-checked updates of those records. The request JSON accepts `p_document`, `p_request_id` and `p_apply`. A read needs `planning.read`, and a rehearsal or application containing updates needs `planning.write`. Use the native signed-in workflows for creation, publication, archiving or deletion. The read-only browser explorer and the downloadable OpenAPI reference are under **API & Integrationen / API & integrations**. [API reference](API_REFERENCE.md)

**API & Integrationen / API & integrations** opens the documentation,
Swagger and OpenAPI download from one link in Help & Support. Direct links
to `/api/docs`, `/api/swagger` and `/api/openapi.json` still work.

Under **Dein erster API-Aufruf / Your first API request**, choose **Beispiel
öffnen / Open example** to find the operation that reads your own portal
settings. Enable account requests explicitly when you want to test it. Swagger
offers a read-only reference. Search for a verb and path such as `GET` and
`ui_preferences`, or use the method filters. For a single result, **Direktlink
zur Operation / Direct link to operation** makes the documentation URL point to
that result. The same selection follows you between the documentation and
Swagger. The URL carries the method and documented path only.

<a id="section-user-guide-course-building-blocks-profile-pictures-and-comments"></a>

## Course building blocks, profile pictures and comments

**Durchführungen / Runs** lists scheduled courses and their marketplace status. **Vorlagen / Templates** holds reusable content, including building blocks and their suggested durations.

For example, use **Kurs anlegen / Create course** to save the shell, file permissions and exercises for a Linux practice day as a template. Start a run from that template for a Friday from 9 am to 4 pm, and save it as a draft while planning. When you need a lecturer, prepare the linked teaching offer and publish it in the marketplace. The run shows the status of that offer.

Under **Courses → Templates**, find the 22 subject templates derived from the 24 supplied PDF versions. Search by short code or content and open the description. Source references show the exact version with filename, revision, pages and an expandable checksum; original files are not publicly hosted. Both versions remain visible for LPC3/LPC4.

Open **Kurse → Kurs anlegen / Courses → Create course** or start from an existing template. In **Kursinformationen / Course information**, select the template and company or enter new content. **Als Vorlage speichern / Save as template** saves the reusable content without scheduling a run. Set the format and optional venue or access link under **Durchführung / Delivery**. Set the time zone and sessions under **Termine / Dates**. The creator saves incomplete changes automatically. In **Prüfen und speichern / Review and save**, check your entries and open **Geplante Termine ansehen / View scheduled sessions** to verify the exact time ranges. Choose **Entwurf speichern / Save draft** to finish course planning or **Speichern und Vergütung erfassen / Save and set compensation** to open the linked assignment at its pricing step. You can publish a saved offer or withdraw an eligible unassigned offer from the course editor. If the server saves new reusable content but does not confirm the run, the dialog reports that state and uses the same template on retry.

As authorised management, choose **Plan course run**, assign the client and adjust delivery mode, location/link, time zone and sessions. The scheduling template can distribute the ten teaching days over weekdays; review holidays, breaks and actual teaching times yourself. Changing one date keeps the delivery settings and attendance history for other dates whose start and end times stay the same. A new run does not copy other people's personal data, contracts or allocations.

Open **Auftrag erstellen / Create assignment** from the course to review the course and company details. **Speichern und Vergütung erfassen / Save and set compensation** in the planning assistant opens the same assignment workflow at **Besetzung und Vergütung / Staffing and compensation**. For authorised pricing roles, an optional template budget prefills the currency, the rate basis and an editable total from the scheduled sessions. Use **Prüfen und speichern / Review and save** to check the audience, price and sessions. Choose **Auftragsentwurf speichern / Save assignment draft** to create the private assignment or **Veröffentlichung prüfen / Review publication** to open the publication review. Confirm publication there when eligible lecturers should see the offer.

In the assignment, administration or management can confirm a lecturer for the whole block and explicitly select an available prerequisite exemption. The server still checks the current person, capacity, price and overlapping confirmed dates. Administrators can set **Von Übernahmevoraussetzungen befreit / Exempt from assignment prerequisites** in the account or company detail. The company setting records an exemption for future company prerequisite rules.

Under **My profile**, choose a PNG, JPEG or WebP profile picture. The editor explains the square centre crop. The new picture becomes selected only after confirmed processing and storage; a rejected image does not replace the existing one. **Remove profile picture** clears the current selection. Authorised team/course contacts can see the selected image; it is not published as a public Internet file. Initials appear offline and editing is disabled.

Templates and individual jobs have **Comments & teaching notes** for the authorised teaching team. Write a question or teaching note, edit your own posts or withdraw them with confirmation. Management can hide/restore posts with MFA and a reason. A version conflict signals an intervening change; review the current post before continuing. Comments do not change accepted fees or assignment terms and remain separate from client/participant accounts.

<a id="section-user-guide-withdrawing-from-a-claimed-teaching-block"></a>

## Withdrawing from a claimed teaching block

Open the assigned job and choose **Withdraw from this assignment**. At least
seven days before its first session, confirm a direct withdrawal. With less than
seven days, explain the reason and submit the application. The assignment remains
binding while pending or after rejection. Administration or Management reviews
the request from its inbox link and supplies a decision note. The lecturer sees
the outcome in the personal inbox and job detail. Approval releases the complete
block, and Management explicitly reopens the vacancy. Started/invoiced work needs
separate review. [Detailed workflow](GUIDE.md#section-assignment-withdrawals).

<a id="section-user-guide-optional-contacts-and-job-references"></a>

## Optional contacts and job references

Open a job and use **Contact and job reference** to add an optional external brief/link and contact details. The creation confirmation also links directly to this section. Contact details default to confirmed assignees; management can deliberately release the entered details to authorised offer viewers. Private customer-directory entries are not shared automatically. Editing requires current management MFA; an explicit reload resolves a version conflict. [Details](GUIDE.md#section-job-briefing).

<a id="section-tour-and-help"></a>

<a id="section-tour-and-help-guided-exploration-and-help"></a>

# Guided exploration and help

Public help is available from sign-in without an account.

<a id="section-tour-and-help-open-help-and-guides"></a>

## Open help and guides

Open **Help & guides** (**Hilfe & Anleitungen**) at `/help` for searchable step-by-step instructions, common problems and practical recovery steps in both languages. Deep links such as `/help?topic=jobs` select a module, and `/help?topic=files` opens file guidance. `/help?topic=troubleshooting` explains connection problems, missing permissions, unconfirmed actions and safe issue reporting. General error displays link there.

Interface instructions are authored in German and English; real authored customer/course content is never translated by this feature.

<a id="section-tour-and-help-implementation-and-operating-boundary"></a>

## Implementation and operating boundary

- `frontend/shared/help/guide.ts` loads bilingual instructions from `/help-catalogs/*.json` for actual portal modules. Changes to live workflows should update those catalogues and tests together.
- Public help contains authored documentation only.
- Public routes expose no private records. Existing PostgreSQL, Storage, Auth, MFA and API policies are unchanged. No database migration, new dependency, service registration or hosting configuration is required.
- Public help can be included in the existing PWA shell cache.
- This PR does not certify every remaining master-specification feature or deploy to production. The usual successful CI release gates still apply to authorised development updates.

<a id="section-tour-and-help-verification"></a>

## Verification

`npm test`, `npm run test:coverage`, `npm run typecheck`, `npm run lint`, `npm run format:check` and `node tests/frontend-checks/code-integrity.mjs --exports` cover source quality and regression checks. `npx playwright test --config tests/frontend-checks/public-help-playwright.config.ts` runs public desktop/mobile browser checks against a separate frontend with synthetic configuration, without a database. It aborts and fails attempted backend calls in fresh public sessions. The same browser specification also runs inside
the ordinary complete `./portal test` CI workflow, which separately verifies real authenticated business behavior and retained data. Actual outcomes are recorded in the relevant pull request checks; this command list is not itself a pass record.

Follow-up functional/dead-code review and concrete regression evidence: GUIDED_EXPERIENCE_AUDIT.

Old `/welcome` links open the dashboard. Existing private welcome progress is retained and still available through its versioned API. Use **Help & Support** to browse portal instructions.

<a id="section-dashboard"></a>

<a id="section-dashboard-personal-dashboard-overview"></a>

# Personal dashboard overview

The dashboard gives you the next confirmed assignments, today's teaching, recorded income for the current month and the relevant actions for your role. Open the full calendar for a complete teaching schedule and private appointments.

<a id="section-dashboard-content-by-account-and-permission"></a>

## Content by account and permission

| Area | Content and boundary |
| --- | --- |
| Next assignments | Your upcoming confirmed teaching work, the agreed total fee per assignment in its original currency and the next open preparation step for your first linked course. |
| My teaching day | Open by default with your scheduled teaching today, approved meeting link or venue, course contact and permitted materials. |
| Monthly income | Your recorded invoice payments for the current profile month, less repayments, grouped by original currency. |
| Open jobs | Published offers available to your role. The server checks claim eligibility when you accept an offer. |
| Management follow-ups | Drafts, past claim deadlines and soon-starting unfilled assignments for staff with `jobs.manage`. |

Client-only and participant-only accounts receive links to the client portal or their course overview. Accounts with several roles see the sections their permissions allow. The header bell opens notifications, including urgent notices. Use Chat for messages and the corresponding sections for files and contract receipts.

Existing finance cards retain their own permission checks: platform revenue, client spend or personal net compensation is returned according to role as before. Role-priced job projections expose only the current lecturer's applicable quote; management without gross-finance permission receives no monetary values for those offers. The preview cards request no additional gross-revenue or other-person contract list. Private policy percentages are not dashboard defaults.
See [delegated roles and private compensation](GUIDE.md#section-delegated-roles-pricing).

<a id="section-dashboard-freshness-without-extra-history-queries"></a>

## Freshness without extra history queries

The next-assignment panel reads one checklist step for the nearest confirmed teaching assignment. It shows the first applicable unfinished check that blocks readiness, followed by the first unfinished check if none blocks. The link opens that course. A course with all checks complete shows its ready state.

The header bell uses the signed-in account's notification data. Dashboard areas refresh through their current account-scoped queries when data changes or the browser reconnects. Open the full calendar, chat or file centre for their current records and history.

The dashboard requests `dashboard_financial_summary` with `p_projection: "inputs"` once per visit. A single authorised snapshot supplies amounts in their original currencies. The browser groups platform or personal amounts by currency in integer cents and caches only the totals. Company contacts continue to receive company totals. For more than 512 source records, the database returns the complete summary to bound transfer size. The no-argument request remains compatible with existing clients.

The invoice list derives totals, the latest twelve populated months per currency and available labels locally when one unfiltered response contains the complete history. For longer histories, a separate read checks the invoice count and the last payment on each invoice before calculating the full overview. A previously complete filtered result permits local sorting on refresh for the same account, scope, day and filters. When a result grows beyond the local limit, the list restarts with a server-ranked first page. Exports still request current data.

All previews remain in the existing in-memory cache. A failed optional area offers its own retry without hiding other dashboard sections. Retained old preview values are not displayed after an error. Switching accounts uses different actor keys; the existing Auth boundary also clears the cache and resets private local state.

<a id="section-dashboard-presentation-and-verification"></a>

## Presentation and verification

The new cards use existing brand colours, responsive grids, semantic lists and named regions. Dates and times follow the profile time zone; `Europe/Berlin` is used if the profile zone is invalid. The interface supports DE/EN throughout; personal titles and filenames retain their authored language.

The component tests check role-scoped content, recorded income and preparation states, alongside expiry and management follow-ups.

```bash
npm --prefix frontend run test -- tests/dashboard.test.ts
```

The complete browser workflows in `frontend/e2e/dashboard.spec.ts` run against disposable data. Their results are available under the desktop and mobile jobs of the Portal checks workflow.

<a id="section-personal-dashboard"></a>

<a id="section-personal-dashboard-personal-dashboard-and-teaching-day"></a>

# Personal dashboard and teaching day

Under **Darstellung & Sprache → Dashboard anpassen / Appearance & language → Customize dashboard**, you can show, hide and order **My teaching day** and management follow-ups where your role allows them. The next assignments and their preparation status, open jobs and finance overview are available to the roles that use them.

`private.dashboard_preferences` is accessed through current-identity `dashboard_preferences` and `save_dashboard_preferences` RPCs. No administrator can edit another account's layout. CAS versions prevent silent overwrites; failed saves retain the draft and explicit reload lets the user review current state. The UI confirms the layout only after the server response.

<a id="mein-unterrichtstag"></a>

<a id="section-personal-dashboard-my-teaching-day"></a>

## My teaching day

`teaching_day` returns only the active current lecturer's own confirmed, unreleased assignment sessions overlapping today in the profile's IANA time zone. Both day boundaries are calculated independently, preserving DST transitions. The preview is bounded to 100 sessions; the day/zone and a refresh control are visible. Role withdrawal, cancellation and transferred/released intervals remove the session and its shared context on the next read. A safe HTTPS teaching link or venue and the original
assignment details remain available.

The additive `20261116091027_teaching_day_course_workspace.sql` extends this existing RPC without changing the released `20261116091009` source or its public wrapper/grants. For a linked nonarchived course, each session additionally includes:

- The actual course-run ID and link to `/courses/:id/workspace`.
- The effective name, business email and phone for the exact course organisation. An active course selection takes precedence over the current company default. Only an unambiguous reachable contact is inferred for an organisation that has never saved a default. The UI uses the existing safe mailto and telephone helpers.
- Current shared preparation done/total counts from `course_preparation_items`. Zero items is labelled as no shared checklist, not as readiness or 100% complete.
- Up to ten currently permitted, clean, hash-bearing exact `course_resources` versions and an accurate permitted total. A later private current-version replacement never silently replaces the agreed shared version. Removed shares stop appearing. Each preview links to the existing protected workspace, where download still requires its own current authorization/hash check. No Storage path or reusable download token is returned.
- When several sessions share a course or job, the dashboard computes the applicable preview and total once per request. Each refresh checks the current file permissions and visible versions.

The original job-material preview remains separately labelled and bounded to 20 rows, with a link to remaining assignment files when needed. Its existing file permissions remain authoritative. Course-resource preview access uses the existing `course_resource_allowed` helper; this change creates no new table or file grant.

The three versioned `teaching_preparation` checkboxes remain the current claimant's private notes: materials prepared, link/room checked and contact checked. They do not change the shared checklist, client progress or computed operational readiness. Shared status is read-only in this preview; editing follows the owning workspace's permissions. The separate PR24 Readiness Centre, when integrated, is a staff operational calculation and does not supply the explicitly selected contact or replace
this private checklist.

<a id="section-personal-dashboard-payload-and-compatibility"></a>

## Payload and compatibility

The DTO validates UUIDs, instants, the IANA zone, hashes and preview bounds. Missing shared fields in an older payload become null/empty unavailable context. They do not manufacture a course, contact or completed shared checklist. Original fixture/checklist behavior remains supported. The query is account-keyed, and no offline mutation is treated as confirmed.

<a id="section-personal-dashboard-evidence-and-acceptance-boundary"></a>

## Evidence and acceptance boundary

Actual focused checks for this extension: five disposable PostgreSQL groups passed, covering explicit same-organisation contact selection, foreign/archived contact denial, exact old reviewed versions versus private replacements, bounded resource totals, unchanged personal-file RLS, course archival and role/cancellation/transfer revocation. Six dashboard component cases and five existing contact cases passed, including DE/EN links, real shared counts versus private checkbox state and honest
legacy-payload defaults. The existing nine personal-dashboard SQL groups are an additional regression entry point.

`backend/tests/api/dashboard_personal.rs` now asserts the real Auth/RPC shared contact/resource/count projection and exact scoped cleanup. `frontend/e2e/` (former `tests/e2e/dashboard-personal.spec.ts`) now asserts the actual course contact, safe actions, shared progress, resource workspace link and absence of internal notes, alongside persisted private checklist/layout, reload, DE/EN, mobile/desktop and axe checks. These native cases are authored; their combined execution is owned by the current complete
`./portal test` run. Reviewed-version metadata fixtures do not claim a new object transfer; the existing course workspace suite separately exercises real staging/format-validation/Storage/exact-byte downloads.

No hosted service, production record, private mailbox or external recipient is changed by this source extension. Current combined/retained-data/platform and activation outcomes belong in the relevant pull request checks.

<a id="section-job-discovery"></a>

<a id="section-job-discovery-find-jobs-and-save-private-views"></a>

# Find jobs and save private views

The `/jobs` marketplace searches on the server and loads 50 results at a time. **Load more jobs** fetches the next page. It does not collect a complete catalogue in the background or raise the global 1,000-row Data API limit. The interface shows the number actually loaded; it calls the current search complete only when no next page remains.

The former `jobsQuery` loaded an unpaginated table and then filtered in the browser. `supabase/config.toml` limits those responses to 1,000 rows. The native API check reproduces that limit with 1,057 owned offers before reading the same authorised inventory completely through the new API. Authored checks and actual native acceptance are documented separately in the relevant pull request checks.

<a id="section-job-discovery-using-and-understanding-filters"></a>

## Using and understanding filters

Enter the desired values and choose **Apply filters**. Typing alone does not trigger another job query. Filters remain copyable as URL parameters and can be reopened through normal browser navigation. **Back** from a search result restores the applied filters.

- Search and customer text are compared literally and case-insensitively. `%`, `_` and brackets are text, not search operators. Search also covers labels/aliases of linked expertise topics.
- Multiple topics, tools or programming languages mean that an offer must require all selected identifiers. Existing archived selections remain recognisable; new selections use active catalogue entries.
- Calendar dates use the explicitly chosen IANA zone. At least one actual session must overlap a selected local calendar day. An unscheduled gap between day 1 and day 10 does not match. A session crossing midnight can match both actually occupied days. Day boundaries are calculated by zone rather than as fixed 24-hour intervals.
- Teaching duration is the sum of actual session intervals, including fractional minutes. It is not the elapsed period from the first to the last course day.
- Money bounds and sorting require an original currency. Unit prices also require a fee unit. Different currencies or hourly/daily rates are not silently compared or converted. Returned amounts describe the current actor's authorised prospective compensation per position, not raw public-table sentinels or a gross/platform projection.
- **No conflicts in my calendar** checks only the actor's own private events, active allocations and blocked periods. Free published future positions with an open claim deadline must also exist. A positive result reserves nothing. The atomic claim checks the current agreement, terms and all session conflicts.

Sorting supports newest/oldest creation in the inventory, next start, title, teaching duration and explicitly comparable total/unit fees. Every sort uses the job UUID as its unique second key. Equal timestamps or amounts therefore do not produce an indeterminate page order.

<a id="section-job-discovery-current-role-priced-quotes-and-consent"></a>

## Current individual lecturer quotes and consent

New commissioned offers use the current lecturer's individual compensation setting and a recipient-specific quote version. Discovery, exact detail and dashboard suggestions share the same authorised amount, total and quoted terms version. Legacy net-only offers retain their existing amounts. For a daily rate quoted per teaching unit, the unit price uses the agreed number of teaching units. Changing a personal setting advances future consent; none of these reads or changes rewrites an accepted assignment. The [current pricing contract](API_REFERENCE.md#recent-settings-and-action-contracts)
and [historical role-policy section](GUIDE.md#section-delegated-roles-pricing) explain the transition.

Raw `jobs.amount` and `jobs.total_amount` zero sentinels are not authoritative prospective quotes for commissioned offers. The authorised projection can return `null` for nonlecturer management or when the recipient-specific rate is unavailable, including a currency or gross-budget mismatch. The strict [discovery DTO](../frontend/app/lib/jobs.ts) preserves that absence without numeric coercion. Cards and detail display restricted compensation, and an unpriced claim is disabled. An
explicitly returned numeric zero remains a real quote rather than a missing value. The projection exposes neither gross amounts, policy percentages nor another tier's quote.

Price filters and monetary sorting use the same actor-specific quote shown in the result. Unknown amounts do not match price bounds, including a minimum of zero. Monetary sorts place unknowns last in either direction; their internal cursor-order sentinel is never returned as compensation. Original-currency and fee-unit requirements still apply.

Active lecturers can browse published marketplace offers within their audience and open their own confirmed assignments from Courses or Calendar. These reads are independent of agreement and CV status. Topics, languages and qualification evidence help describe the offer. Taking on a new assignment normally requires an active personal lecturer agreement covering the teaching dates and a cleared current CV. The server also checks availability, current terms and capacity on acceptance and manual assignment. Administration and management can apply an explicitly configured or reviewed prerequisite exemption when it is available. The acceptance records the agreed terms and the applicable contract reference.

An offer shows when its teaching dates are being checked against your confirmed assignments. The claim becomes available once the required checks pass and you accept the current terms. Expand **Fragen zum Angebot / Questions about the offer** to open its teaching discussion. Closing the section keeps a comment draft on the current page.

The detail checkbox binds consent to the exact displayed job identifier, quoted version, amount, total, currency, fee unit and terms. A refreshed quote cannot reuse consent for different displayed values. The claim sends the quoted terms version and idempotency key to the existing server transaction; the browser supplies no recipient role or accepted price authority. Existing own claims continue displaying their immutable accepted snapshots. A retry remains subject to current access checks and
refers to its original claim identity and current status, not a newly confirmed allocation.

Observed role changes reset the infinite-page query key. Independently, the server binds cursor fingerprints to the current actor/tier and global policy version as well as the canonical filters. A cursor captured under a different quote context is rejected and requires a fresh search. A policy-context change invalidates the old cursor without rewriting an existing offer's captured quote. These checks do not make several HTTP pages a frozen snapshot.

<a id="section-job-discovery-private-saved-views"></a>

## Private saved views

**Save applied filters** stores the currently applied URL search under a chosen name. Unapplied form inputs are not silently included. Select a saved view to load its filters and sorting into the URL and form. **Rename view** changes its name; **Remove view** removes only that personal filter selection.

Views persist in PostgreSQL, at most 20 per account. Reloading or signing in again does not remove them. Other accounts and ordinary administrative permissions do not open another person's views. A version conflict remains visible and cannot overwrite a newer state. Reload the current view list and review the selection again. An identical creation retry after a lost response uses the same UUID and creates no second view. These writes are disabled offline.

Filters are stored as closed, type-checked JSON. Browser roles, user identifiers, unknown fields or alternative gross amounts provide no additional filtering permissions. A saved filter expands neither job nor calendar access. Current roles/account suspension are checked on every API request; client-only/participant-only accounts do not load lecturer jobs or saved lecturer views here.

<a id="section-job-discovery-connections-and-preserved-interfaces"></a>

## Connections and preserved interfaces

The detail view queries exactly the requested permitted UUID through [jobs API](../frontend/app/lib/jobs.ts) and the `/jobs/:id` route. An older job therefore remains accessible through its link even if absent from the former unpaginated 1,000-row response. Atomic claiming, idempotency, capacity and cancellation/reopening history remain authoritative, with current role-priced consent as described above. The quote replacement is additive; it does not rewrite earlier migration bodies
or accepted records.

The dashboard receives complete authorised counts and at most two job suggestions through [dashboard API](../frontend/app/lib/dashboard.ts) and its own aggregate RPC. It does not confuse a small preview with the total count. Own allocation counts and at most five upcoming-session metadata records also come from that query. Management counts are returned only with current management permission. The dashboard does not request a lecturer overview for client-only/participant-only accounts.
Suggestions use the same private item helper and nullable quote schema as discovery and detail; they do not calculate a price from the raw job table.

The calendar fetches only permitted titles for the actor's own confirmed allocations. Without own allocations, it starts no job-title query. It does not load the marketplace to label old sessions. This grants neither foreign titles nor private calendar entries, including to administrators. Global courses and private-event editing remain separate existing workflows. The global view reads course sessions for the visible range and includes just the permitted template title, company name and topic labels for those courses. Opening the calendar does not load the full template, company or topic directories.

The file/chat job selectors use a [dedicated purpose-bound paginated search](GUIDE.md#section-job-pickers). It uses actual upload or course-chat permission and loads no full marketplace records. Revision-specific native acceptance belongs in the relevant pull request checks; this documentation change does not rerun it. The administrative M6 Kanban remains explicitly limited to the newest 500 offers and discloses that limit; older permitted offers can be edited through search and details.

<a id="section-job-discovery-api-and-database"></a>

## API and database

The original API, public invoker wrappers, saved-view table and discovery indexes come from [20261116080735_job_discovery_and_saved_views.sql](https://github.com/Luminovia-Training-Consulting/Luminovia-Management-Tool/blob/d9d0bed61cd7f353cf1437b9d63b106dcf0330d2/supabase/migrations/20261116080735_job_discovery_and_saved_views.sql). The later [20261116080748_role_aware_job_discovery.sql](https://github.com/Luminovia-Training-Consulting/Luminovia-Management-Tool/blob/d9d0bed61cd7f353cf1437b9d63b106dcf0330d2/supabase/migrations/20261116080748_role_aware_job_discovery.sql) owns the current private quote/context helpers and replaces `job_discovery_candidates`, `job_discovery_item` and `job_discovery`. It preserves the public signatures
and saved-view operations. Existing `job_detail` and `job_dashboard` implementations call the replaced item helper, so their prices and consent versions follow the same projection.

[The marketplace candidate migration](https://github.com/Luminovia-Training-Consulting/Luminovia-Management-Tool/blob/d9d0bed61cd7f353cf1437b9d63b106dcf0330d2/supabase/migrations/20261124164736_optimize_job_discovery_candidates.sql) applies the active-offer and filter conditions before checking visibility and pricing. It looks up the first session for the open or earliest-start view and calculates total teaching time only when the sort or filters require it. The public response, cursor format and existing visibility and pricing rules are preserved.

For role-split offers, [the follow-up compensation migration](https://github.com/Luminovia-Training-Consulting/Luminovia-Management-Tool/blob/d9d0bed61cd7f353cf1437b9d63b106dcf0330d2/supabase/migrations/20261128123400_keep_personal_discovery_compensation.sql) keeps marketplace and detail quotes aligned: a lecturer's saved personal percentage takes precedence over the role snapshot captured on the offer. The already released authorization migration remains immutable.

| Public RPC                                                | Purpose                                                                                                     |
| --------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| `job_discovery(p_filters,p_cursor,p_limit)`               | Up to 100 authorised offers, `has_more`, next-page cursor and canonical filters in a bounded JSON response. |
| `job_detail(p_job_id)`                                    | One permitted job with sessions, requirements and aggregate position counts.                                |
| `job_dashboard()`                                         | Authorised counts, two suggestions and bounded own upcoming allocations.                                    |
| `assignment_job_titles(p_job_ids)`                        | Only titles of own confirmed allocations, at most 1,000 requested identifiers.                              |
| `saved_job_views()`                                       | At most 20 own versioned views.                                                                             |
| `save_job_view(p_id,p_name,p_filters,p_expected_version)` | Creation with a stable UUID/version 0 or update of an observed own version.                                 |
| `remove_job_view(p_id,p_expected_version)`                | Removal of an observed own version.                                                                         |

Public invoker entry points call restricted private implementations with an empty search path. Internal filter/projection helpers have no execution grants for PUBLIC/anon/authenticated. The private views table has RLS and no direct browser grants. Job access uses the existing `can_read_job` boundary; discovery neither resets accepted compensation nor introduces administrator access to other people's private calendars.

Cursors contain sort value, UUID and a fingerprint of the canonical filters plus current server-derived quote context. Cursors from a different search, actor/eligibility-tier context or global policy revision, nonfinite values and invalid page sizes are rejected. A page is a currently authorised query, not a database snapshot frozen across multiple HTTP requests. New or reordered offers may require reloading the search. The new quote/context helpers have no direct execution grants for PUBLIC,
anon, authenticated or service-role callers; discovery grants no additional access to private policies.

<a id="section-job-discovery-verification"></a>

## Verification

Focused commands:

```bash
npm --prefix frontend run test -- tests/jobs.test.ts tests/dashboard.test.ts tests/agenda.test.ts
cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --test db job_discovery
cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --test db api_surface
./portal test
```

The SQL suite uses only owned temporary UUID databases. It checks more than 1,000 records sharing timestamps, complete stable pages, exact older detail identifiers, original currencies/units, actual session gaps/zones, own calendar conflicts, private views/quotas, concurrent CAS changes and role/account revocation. The generic API check continues validating all actual public references, RLS, invoker boundaries, absence of anonymous grants and empty definer search paths.

`backend/tests/api/job_discovery.rs` adds actual Auth/REST acceptance, including the old 1,000-row limit and signing in through a new session. `job-discovery.spec.ts` covers desktop/mobile, actual subsequent pages, saved views surviving reload, private account boundaries, DE/EN, dark mode and axe. Existing claim/lifecycle browser tests retain actual booking and snapshot checks; their detail refresh now waits for the precise new detail API. Authored tests alone do not constitute passed native
acceptance.

Current compensation is configured per lecturer and remains independent of role changes. The [job-discovery SQL suite](../backend/tests/db/job_discovery.rs), [delegated-pricing SQL suite](../backend/tests/db/delegated_pricing.rs), and [replacement handover SQL suite](../backend/tests/db/replacement_directed_handover.rs) cover current pricing, authorised discovery, quote privacy, replacements and immutable accepted snapshots. The
older [role-percentage probes](https://github.com/Luminovia-Training-Consulting/Luminovia-Management-Tool/blob/3f281bfdc6ff8487ca45a313f73e7fe6a5375782/scripts/role-aware-job-discovery.archived.mjs) are historical references only. The Nuxt [job](../frontend/tests/jobs.test.ts) and [claim](../frontend/tests/job-claim.test.ts) unit suites cover nullable values without coercion, genuine numeric zero, restricted rendering, changed-quote consent and resetting observed pages.

<a id="section-job-lifecycle"></a>

<a id="section-job-lifecycle-jobs-lifecycle-lecturer-positions-and-board"></a>

# Jobs and the offer board

This module connects publication, whole-block acceptance, cancellation, reopening,
commercial reporting and course-chat membership. PostgreSQL authorizes every
change. A browser drag, selection or pending HTTP request never confirms a teaching
assignment.

<a id="section-job-lifecycle-offer-and-assignment-states"></a>

## Offer and assignment states

An offer has `draft`, `published`, `filled` or `archived` status. The confirmed
lecturer receives the complete schedule. Acceptance preserves a `job_claims`
snapshot and one `assignment_sessions` row per appointment. Contracts, fees
and earlier assignments remain available under their existing access rules.

- Management with `jobs.manage` and verified MFA can create/publish/unpublish,
  edit and archive offers before any acceptance. Edits use the reviewed lifecycle
  version; a concurrent update rejects the stale request with `40001`.
- Metadata editing covers title, description, location, terms and claim deadline.
  Term changes use the existing terms-version trigger and require fresh consent.
  Session/date restructuring belongs to course planning or a new offer. No API
  silently rewrites accepted dates, currency, fees or contract/terms snapshots.
- A safe duplicate creates a new unpublished course run and fresh sessions,
  copying the source building-block reference and required qualifications.
  It copies no claims, documents, invoices, contracts or chat members. Copying
  course-backed jobs requires `courses.manage`; copying a gross-priced offer
  additionally requires gross-finance access. Past dates require a new plan.
- Offer creation/edit/reopening has an optional finite future claim deadline,
  no later than the first session, interpreted in the displayed IANA time zone.
  Empty means no claim deadline. When editing or reopening, an unchanged local
  deadline preserves its exact stored instant, including an instant in a repeated
  daylight-saving hour. A newly entered or changed local time must resolve to one
  instant; nonexistent spring-forward times and ambiguous fall-back times are
  rejected instead of silently selecting an offset. There is no
  scheduled-publication worker.

<a id="section-job-lifecycle-explicit-per-position-pricing"></a>

## Pricing and earlier bookings

The quote covers the whole teaching assignment. The company enters its rate
per hour, day, 45-minute teaching unit or entire course. Finance-authorised
management can set the platform share. The default split is 50 percent,
subject to the configured commission policy. The lecturer sees their own
fee. Financial reports keep confirmed amounts and each original currency.

Earlier offers with several confirmed lecturers keep every existing
assignment and accepted amount. The migration closes any unfilled places.
A full replacement requires a single active lecturer.

<a id="section-job-lifecycle-atomic-acceptance"></a>

## Atomic acceptance

`claim_job` keeps its existing arguments and default single-position behavior.
Under an active profile shared lock and per-lecturer advisory lock, it locks the
job, checks remaining capacity, expertise/verification validity, required personal
contract, accepted terms version and every session. Existing personal appointments,
unavailable windows and active assignments block overlaps; management has no
private-calendar bypass.

Every session is reserved in one transaction. The database serializes
claims on the offer and allows one confirmed lecturer. An exclusion
constraint protects active calendar intervals. Acceptance changes the
offer to `filled`.

Idempotency keys belong to an operation. Retrying a previously confirmed key after
cancellation returns that cancelled historical claim, never a new confirmation.
The UI retires a successful claim key and derives confirmation from actual current
claims, allowing a new claim after an explicit reopening without a page reload.
A lost-response retry retains its original key.

<a id="section-job-lifecycle-cancellation-and-replacement"></a>

## Cancellation and replacement

In **Zuweisung und Auftragsverlauf / Assignment and offer history**, managers
can see the company and the lecturer. Eligible assignments can be cancelled
or handed over in full. The schedule and compensation are listed at the top
of the offer. **Auftragsaktionen / Offer actions** contains duplication,
publication status changes and available deletion actions. When reopening a saved draft in the assignment detail, choose **Veröffentlichung prüfen / Review publication**, verify the saved offer, then confirm **Veröffentlichen / Publish**.

A lecturer uses **Withdraw from this assignment** in the job detail. At least
seven days (168 elapsed hours) before the first session, the server confirms a
direct whole-block withdrawal; a reason is optional. With less than 168 hours
remaining, a 5–1000-character reason is mandatory and creates a pending application.
Exactly seven days belongs to the direct path. The server checks the actual first
start instant again when submitting, independent of browser time or display zone.

Administration or Management with current `jobs.manage` and verified MFA reviews
the application from its inbox link to the job. Both approval and rejection require
a 5–1000-character decision note. The author cannot review their own request, even
with a management role. A pending or rejected request retains every confirmed
session and course-chat membership. Approval releases the complete assignment;
rejection keeps it binding and the lecturer may submit a new reasoned application.
The lecturer receives the decision in their personal inbox and sees the reason in
the job detail. Request reasons stay in private storage, accessible only to the
author and current authorized job managers, and are absent from notice payloads.

A manager can still perform reasoned administrative cancellation of another
lecturer's assignment. The legacy cancellation RPC also enforces the short-notice
rule for an actor's own assignment, so a direct API call cannot bypass review.
Started blocks and **any** invoice-item history are refused and require separate
financial review. These workflows record no bank payment, refund or credit note.
For sickness that affects a specific teaching day, use [urgent teaching cover](GUIDE.md#section-replacement-marketplace). See [withdrawal operations](GUIDE.md#section-assignment-withdrawals) for ordinary withdrawal, retry and migration boundaries.

Cancellation:

1. Marks the claim cancelled without changing its accepted money/terms snapshot.
2. Retains session rows and sets `released_at`, removing those intervals from
   future conflict checks and calendar allocations.
3. Moves the vacancy to draft. Other confirmed positions remain confirmed.
4. Removes the cancelled lecturer's course-chat membership. If they owned the
   room, another active, non-revoked confirmed member becomes owner; otherwise ownership is empty. A separately assigned management owner remains unchanged.
5. Records the cancellation reason in the audit log, a claim event and an in-app
   notification. The actor/request ledger makes exact retries idempotent.

Management explicitly reopens the unassigned future job with a reason and,
if needed, a refreshed/cleared deadline. A qualified replacement must claim online
under the same all-or-none checks. Each genuine audited reopening renews the single
optional in-app notice for previously cancelled lecturers: it becomes unread with a
fresh timestamp. Retrying that same completed request does not renew it again;
disabling optional job updates suppresses renewal. There is no automatic substitute selection or
administrator drag-to-confirm shortcut. Accepted resource/history read access
remains according to existing job policies; cancellation is not a general erasure
of legitimately accepted records. Private contracts/messages/calendar entries do
not gain broader administrator access.

Invoice submission now takes the same lecturer advisory lock before checking
confirmed claims and inserting invoice items. This closes the demonstrated race
where an invoice and cancellation could both commit against the same assignment.

<a id="section-job-lifecycle-board-and-api-integration"></a>

## Board and API integration

The administrator board uses pinned `@dnd-kit/react` and `@dnd-kit/dom` 0.5.3,
localized announcements/instructions, pointer and keyboard controls, and a normal
status selector. Only never-accepted offers register as draggable. `filled` is a
read-only column. All changes call the versioned publication RPC; accepted and
cancelled history must be managed in the detail view.

`job_board()` fetches one bounded batch (latest 500), including title, status,
version and authorized aggregate position counts. Cards make no independent
requests and add no polling. Job mutations invalidate affected query families,
not every profile/document/wiki query in the application.

Public RPCs use authenticated invoker wrappers; the scoped private implementations
have an empty search path and explicit execution grants. Authentication comes from
`auth.uid()` and database permissions, never a caller-supplied role/user ID.

| RPC                                                                                           | Purpose                                                                                                                                           |
| --------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| `job_lifecycle(p_job_id)`                                                                     | Authorized version, actions, position counts and own/managed claim history. Other lecturers' identities are not exposed through aggregate counts. |
| `manage_job_offer(p_job_id,p_action,p_expected_version,p_request_id,p_payload)`               | Versioned `draft`, `published`, `archived`, `edit`, `duplicate`, `reopen`; reopening requires `reason`.                                           |
| `cancel_job_assignment(p_claim_id,p_reason,p_request_id)`                                     | Audited own/authorized whole-block cancellation.                                                                                                  |
| `create_capacity_job(p_payload,p_capacity,p_request_id,p_organisation_id,p_platform_percent)` | Create a standalone job with one lecturer. Pass capacity one. |
| `job_board()`                                                                                 | MFA-protected management board batch.                                                                                                             |

The legacy `set_job_status` remains for compatible never-accepted publication
changes. It cannot reopen cancelled work or bypass immutable history.
`commission_report` appends capacity; `client_requests` appends the
`assigned_lecturers` array while preserving the original first-lecturer scalar
fields for old API consumers. The Control Center opens the selected request
directly. API consumers can pass `p_request_id` with `p_organisation_id` to
fetch that request even if it falls beyond the 500-row list limit. An unknown
or inaccessible request returns an empty array.

<a id="section-job-lifecycle-migration-and-verification"></a>

## Migration and verification

The job lifecycle migrations introduced the board, booking history and exclusion constraints. The 7 December single-lecturer migration closes unused capacity and preserves confirmed bookings. Its native regression suite covers concurrent claims, exact retries, reopening and retained compensation.

The PostgreSQL regression suites are
[`jobs_lifecycle.rs`](../backend/tests/db/jobs_lifecycle.rs)
and [`jobs_capacity.rs`](../backend/tests/db/jobs_capacity.rs).
The offer editor and job detail also have component and browser tests.

The SQL invoice fixture verifies transaction behavior using fictional clean PDF
metadata; it does not claim to scan actual bytes. The canonical commercial API
suite owns real upload validation acceptance.

`backend/tests/api/jobs_lifecycle.rs`, `backend/tests/api/jobs_capacity.rs` and Playwright
`job-lifecycle.spec.ts` / `job-capacity.spec.ts` are wired into the canonical
isolated suite. Their actual native/browser result is recorded by the combined
acceptance run in QA results; authored tests alone are not acceptance evidence.
The browser cases cover a lecturer page staying mounted through cancellation and
reopening, actual board input controls, partial capacity, DE/EN, dark mode and
mobile/desktop accessibility. Run the supported `./portal test` entry point for
complete native Auth/API/browser validation; do not point fixtures at development
or production data.

This module
does not declare saved marketplace filters, automatic substitute selection,
scheduled publication, complete advanced marketplace filtering or all platform
production acceptance complete.

<a id="section-job-pickers"></a>

<a id="section-job-pickers-purpose-scoped-offer-and-course-choices"></a>

# Purpose-scoped offer and course choices

The file upload and participant-channel dialogs use one bounded, server-side
picker. They no longer load the first 1,000 complete jobs, sessions and
requirements. The marketplace has its own separate discovery contract; its
lecturer eligibility is not the authority for an administrative file/course task.

<a id="section-job-pickers-connected-ui-behavior"></a>

## Connected UI behavior

- Ordinary file browsing and personal uploads start no privileged picker query.
  With current `jobs.manage`/MFA, choosing before-/after-claim material opens the
  offer picker. Search applies explicitly; **Load more choices** requests one more
  page. The existing file uploader appears only after the server resolves the
  exact selected job in the authorized response. MIME checks, quarantine, actual
  format validation, immutable bytes, quotas, retry identity and download policy remain in the
  existing [file pipeline](GUIDE.md#section-files).
- Creating a topic chat starts no offer query. Switching to a participant channel
  with current `courses.manage`/MFA opens the course picker. Each linked course run
  appears once even if it has several historical offers. Labels use authorized
  course-template title, run organization, first course session and explicit
  IANA zone, with a short run reference. An unscheduled run is labeled honestly.
  Hidden job descriptions, customer quote fields and fees are not projected or
  searched by this purpose. The representative value remains a real job UUID for
  the existing `create_chat_group(p_job_id)` API; the resulting participant room
  has the real `course_run_id` and no commercial `job_id` link.
- A search preserves an already selected permitted value explicitly outside its
  result page. It does not silently select the first match. Exact selection is
  resolved in the same request, without a separate RPC per option. An older job
  binding for a run does not produce a second course choice.
- A `42501` response hides the options and connected operation immediately and
  stays hidden through later network failures until an authorized refresh succeeds.
  Ordinary transport errors preserve an existing operation draft. No private
  picker data are persisted in browser storage. Upload/group mutations still
  revalidate their own current permissions and report success only after commit.

Pure client/learner accounts have no privileged picker query. A separate explicit
capability can authorize a purpose without granting lecturer-marketplace access;
this does not grant job detail, fee or private-room access. Existing actual action
constraints, including eligible group members and one participant channel per run,
remain authoritative. Selection does not reserve an offer or alter a claim.

<a id="section-job-pickers-api-and-database"></a>

## API and database

The additive CLI-created migration is
`20261116080741_scoped_administrative_job_pickers.sql`. All previous 29 migration
sources are preserved. Other M8 feature migrations remain separate.

`job_picker(p_purpose,p_search,p_cursor,p_limit,p_selected_id)` returns:

```json
{
  "items": [
    {
      "id": "real-job-uuid",
      "title": "Authorized offer or course title",
      "customer_name": "Authorized customer or run organization",
      "course_run_id": "course-run-uuid-or-null",
      "starts_at": "first-session-instant-or-null",
      "time_zone": "Europe/Berlin"
    }
  ],
  "has_more": true,
  "next_cursor": {
    "at": "timestamp",
    "id": "sort-uuid",
    "fingerprint": "hash"
  },
  "selected": null
}
```

This is an illustrative shape; actual UUIDs/instants are validated. Closed purpose
`job_attachment` requires `jobs.manage`/MFA and includes existing jobs independently
of lecturer claim eligibility or publication state, matching upload registration.
`participant_course` requires `courses.manage`/MFA and includes only runs with a
real job binding. It returns course metadata, not a commercial job DTO. It adds
no silent published/nonarchived filter that the existing channel action lacks.

Search is literal, case-insensitive and at most 160 characters. `%`/`_` are text.
The UI requests 40 rows; the API permits 1–100. Cursor fingerprints bind purpose
and search. Stable order is job `(created_at,id)` descending for file choices,
course-run `(created_at,id)` descending for course choices. The earliest existing
job provides the latter's compatibility binding; later duplicate offers do not
create more course rows. Each page rechecks current rights and is not a frozen
multi-request database snapshot.

Indexes support job/run cursors, representative job lookup and first course
session lookup. Schedule projection is limited to returned choices and one
selected item; whole session lists are not returned. Public invoker RPC calls a
scoped private implementation with empty search path and explicit authenticated
execution grants. The internal candidate helper revokes PUBLIC/anon/authenticated
execution. Browser actor IDs and editable metadata confer no authority. Existing
`reserve_document`, `create_chat_group`, marketplace discovery and online whole-
block claim interfaces are unchanged. The unused legacy `jobsQuery` export was
removed after its final two production callers were replaced.

The administrative Kanban remains independently limited to its newest 500 offers,
with its existing DE/EN notice. It still needs its own paging/status-transition
model; this picker does not add per-card queries or claim through drag-and-drop.

<a id="section-job-pickers-verification-and-remaining-acceptance"></a>

## Verification and remaining acceptance

Focused executed checks use separate UUID databases in the explicitly owned,
network-disabled scratch container. Six PostgreSQL groups passed, including
1,062 equal-timestamp jobs, 1,057 distinct course runs, representative selection,
literal/cursor bounds, strict purpose permissions/MFA, no commercial projection,
first-session/IANA metadata, existing upload/channel API binding, duplicate-channel
refusal, current suspension/role withdrawal and private helper/anonymous ACLs.
Nine picker component/API-contract cases and the combined 55-case picker/file/chat
focused run passed. The generic API-surface suite also passed all six checks,
including actual frontend RPC binding, RLS, anonymous grants and empty definer
search paths. Final native combined acceptance belongs to the root QA record.

`backend/tests/api/job_picker.rs` authors actual Auth/MFA/REST cap and purpose
checks, selected upload reservation and participant channel creation. A reservation
is quarantined metadata, not evidence that file bytes were validated. The two discovered
desktop/mobile cases in `frontend/e2e/` (former `tests/e2e/job-pickers.spec.ts`) additionally author a real
format-validated upload, paging, course deduplication, DE/EN, dark mode, axe, viewport fit
and ordinary-account query exclusion. These native API/browser cases have not yet
run for M8. Existing M7 acceptance does not cover this migration. Record the final
canonical and retained-data results in the relevant pull request checks and
QA results; no production or external delivery is claimed here.

<a id="section-assignment-handover"></a>

<a id="section-assignment-handover-assignment-waitlists-and-consented-substitution"></a>

# Retired assignment waitlists

The assignment list and detail use direct online booking after a vacancy is published. [The waitlist retirement migration](https://github.com/Luminovia-Training-Consulting/Luminovia-Management-Tool/blob/d9d0bed61cd7f353cf1437b9d63b106dcf0330d2/supabase/migrations/20261207101100_retire_job_waitlists.sql) stops new entries and waitlist alerts on reopening. Previous interest and inbox history are retained. The normal [urgent teaching cover](GUIDE.md#section-replacement-marketplace) workflow remains available for an accepted teaching day.

The downloadable OpenAPI lists the deprecated `job_waitlist`, `my_job_waitlist` and `set_job_waitlist` operations for older clients. A current lecturer can read their own retained interest with titles redacted by present access. An active account with portal access can send `p_join=false` to remove its own entry and related historical notice. Withdrawal remains idempotent and returns an empty title whether or not the entry existed.

<a id="section-assignment-handover-evidence"></a>

## Retired waitlist verification

The former filled-offer browser regression (`tests/e2e/job-waitlist.spec.ts`, retired with the React suite; see [Nuxt job journeys](../frontend/e2e/jobs.spec.ts)) checks that the assignment detail and marketplace expose no waitlist controls or requests. The [native waitlist checks](../backend/tests/db/waitlist_authority.rs) test rejected joins, retained history, reopening without waitlist alerts and normal competition for the vacancy.

<a id="section-assignment-withdrawals"></a>

<a id="section-assignment-withdrawals-assignment-withdrawal-requests"></a>

# Assignment withdrawal requests

This implements the later product instruction that lecturer withdrawals with less
than seven days' notice need review. Ordinary job claims remain immediately
confirmed, first-come, first-served; this adds no claim approval queue.

<a id="section-assignment-withdrawals-lecturer-and-management-flow"></a>

## Lecturer and management flow

Open **Änderungsanträge / Change requests** to see open cases and their source assignments. Use **Stornierung beantragen / Request cancellation** to open the existing cancellation amendment. Lecturers can choose their confirmed assignment to report a sick teaching day or request a withdrawal. Management can select an assignment and open its staffing panel for a handover or replacement. Pending withdrawal requests link directly to the assignment review. **Verlauf / History** shows closed amendments, withdrawal decisions and authorized cancellation, sickness and whole-assignment handover events. The Control Center links to the desk; current unscheduled or unstaffed work stays visible in the Control Center.

Open the confirmed job, expand **My assignment** and then **Withdraw from assignment**.
Choose the available withdrawal action. The displayed
window comes from PostgreSQL. At least seven days (168 elapsed hours) before the
first session, a direct withdrawal can be confirmed; its reason is optional. At
less than seven days, the dialog requires a 5–1000-character reason and submits a
pending application. It never removes calendar sessions or chat access while the
application is waiting. The submission transaction checks the time again, so an
old browser dialog cannot bypass the boundary.

Administration or Management opens the inbox notice, follows the job link, reads
the application and chooses approval or rejection with a decision note. Current
`jobs.manage` and AAL2 are required. A requester cannot approve their own work.
Approval cancels the entire claimed block atomically. Rejection leaves the
assignment confirmed. The lecturer receives the outcome in the inbox and sees the
note in the job. A rejection can be followed by a new application. If administrative
cancellation or substitution overtakes the application, it is closed as superseded.

Direct withdrawal or approval retains accepted fees, currency, terms, source and
contract snapshots, releases every session, removes assignment-only course-chat
membership and returns the vacancy to draft. Explicit participant-room membership,
other confirmed assignments and current enrolments retain access. Management explicitly reopens it.
Started or invoiced assignments require separate operational/financial review;
this feature does not create refunds, payments or accounting records.

Participant-room memberships created before source tracking are deliberately
unknown. If no other confirmed assignment or enrolment proves access, release
stops atomically until an authorized room manager uses **Resolve access basis**
to record independent access or a current assignment/enrolment basis. The former
survives release; the latter is removed once its last supporting source ends.
The same explicit decision is required before removing an enrolment when its remaining legacy chat membership has no recorded origin. A room owner is not silently removed. An authorized manager may explicitly remove
an unneeded member once no assignment or enrolment retains access. These decisions
are recorded in the audit trail. Existing ambiguous rows are never auto-classified.

<a id="section-assignment-withdrawals-api-and-privacy"></a>

## API and privacy

| RPC                                                                             | Result and scope                                                                                                                                     |
| ------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| `resolve_participant_chat_origin(p_room,p_user,p_independent)`                  | A current authorized room manager explicitly records the basis of a participant-room membership.                                                     |
| `assignment_withdrawals(p_job_id)`                                              | Current actor's confirmed claims and own applications, or current authorized management applications. Null job selects a bounded cross-job snapshot. |
| `request_assignment_withdrawal(p_claim_id,p_reason,p_request_id)`               | Own confirmed future assignment only; returns application ID and current status.                                                                     |
| `review_assignment_withdrawal(p_withdrawal_id,p_approve,p_reason,p_request_id)` | Current management capability, MFA and non-author check; approves or rejects a pending application once.                                             |

Public wrappers are security invoker, private implementations have an empty
search path and explicit authenticated grants. Private application/command tables
have RLS and no client table grants. Reasons are plain authored text in private
application storage. Inbox rows contain only a kind and resource ID; link targets
are reauthorized when read. No private calendar, contract or DM administrator
bypass is added. No real email delivery is activated by implementing these notices.

Mutations require online confirmation. Actor-scoped UI caches refresh after a
confirmed response; uncertain responses retain the same request UUID for retry.
The command ledger binds actor, operation and payload; a changed payload cannot
reuse an old command. A rejected application needs a fresh explicit operation.
The existing lecturer/job/claim locks also serialize invoices, substitutions and
competing decisions. The old cancellation RPC refuses own short-notice attempts,
including actors who also have a management role. See [urgent teaching cover](GUIDE.md#section-replacement-marketplace) for reporting a specific teaching day affected by illness.

<a id="section-assignment-withdrawals-migration-and-operations"></a>

## Migration and operations

Apply `20261116170334_assignment_withdrawal_requests.sql` and the following
`20261117120000_participant_chat_membership_origins.sql` only through the existing
reviewed migration/update procedure. It adds private workflow tables, a cancellation
trigger and scoped RPCs; published prior migrations stay unchanged. Existing claims
and commercial rows are preserved, with no invented historical applications.
This code change does not install the migration in any hosted or ordinary database.

Revert application code through the existing recovery procedure if necessary;
do not drop application records or rewrite accepted history to roll back. Pending
applications require an authorized operational decision. Preserve workflow tables
in backups with the rest of the database. PR and QA records describe checks actually
executed; source/component tests alone do not prove native Auth, HTTP, retained data
or production readiness.

<a id="section-replacement-marketplace"></a>

# Urgent teaching cover

Open your confirmed assignment and select **Für einen Unterrichtstag krankmelden / Report sick for a teaching day**. Pick the day in the assignment's time zone and confirm. Its upcoming sessions appear together as **Notfall / Urgent cover** at the top of the regular **Assignments** list. Sessions that have already started and the other teaching days keep their existing allocation. The form requires only the teaching day.

Another available lecturer can accept the offer through the usual terms confirmation. The first database-confirmed claim reserves the released sessions. A company restriction removes the offer from the restricted lecturer's list and prevents a direct claim. An assignment with an existing invoice or a reserved invoice series requires course management review.

The old replacement link redirects to **Assignments**. Completed handovers are retained in the assignment history.

<a id="section-course-building-blocks"></a>

<a id="section-course-building-blocks-course-building-blocks-source-references-and-teaching-offers"></a>

# Course building blocks, source references and teaching offers

The approved curriculum catalogue contains **22 distinct building blocks from 24 supplied PDF versions**. Every block already has one reusable course template after the additive migration runs. Startup does not need OneDrive, Poppler or the original PDFs, and does not reset edited templates.

<a id="section-course-building-blocks-customer-independent-operation"></a>

## Customer-independent operation

A building block describes reusable teaching content, not a customer account. Source provenance does not assign an organisation, user membership, contract or commercial agreement. Create the actual customer under **Customers**, select that organisation when planning each course run, and reuse the same teaching template for other customers as needed.

Administration may invite client users and grant explicit organisation memberships. The server checks current membership and permissions for organisation requests and financial projections; client access is not a general catalogue, private-contact or teaching-discussion entitlement. This describes the existing organisation-scoped model, not a claim that every product module has a separate tenant workspace. See [customer/course operations](../deploy/hostinger/README.md) and client access.

Public documentation, examples and screenshots must use neutral descriptions or fictional organisations. Actual customer names, contacts and other business records are configured privately in the application and are not included as public provenance or product branding. Historical migration versions remain immutable; review the source hashes in the M4 review rather than rewriting installed history.

<a id="section-course-building-blocks-daily-workflow"></a>

## Daily workflow

1. Open **Courses → Templates**, search by code, title or curriculum and inspect the source. The detail shows the source filename, document revision/creation dates, content pages and complete SHA-256 fingerprint. Original PDFs are not publicly hosted and filenames are not broken download links.
2. Choose **Aus Vorlage erstellen / Create from template**. The source template is preselected and supplies the course content. To enter new content, open the topics, tools and programming languages picker and search in German or English. Follow **Kursinformationen / Course information**, **Durchführung / Delivery**, **Termine / Dates**, and **Prüfen und speichern / Review and save**. Add the venue or access link later if needed. The creator saves incomplete planning automatically, including changes to a draft without dates. A course run needs one complete session. New runs ignore extra rows that have neither a start nor an end. In the internal course form, add each teaching day on its own row and enter its start and end. Save validates each actual instant and flags ambiguous local times at daylight-saving changes.
3. To continue into assignment pricing, choose **Speichern und Vergütung erfassen / Save and set compensation** in the last planning step. Open an existing course to continue its saved assignment draft. The course needs an active company and at least one complete session before creating an offer. Save a private draft or start the publication review when ready.
4. In the offer form, set the currency, rate unit and compensation you are authorised to edit. The preview shows the relevant price split. An optional template budget pre-fills the fixed total and can be changed before saving. The saved assignment uses the reviewed course version, company and sessions.
5. A lecturer sees only their compensation and the source reference. Claiming reserves every actual session immediately through the existing atomic claim transaction. Gross offers appear in the appropriate client's request/spend list; net-only offers retain unknown gross and do not fabricate customer quotes.

If the course title or optional course content needs correction, saving from Review returns to **Course information**, shows the validation message and moves keyboard focus to the field. The course dates and other draft entries stay in place.

Open **Courses → Edit** to update venue and access link. Publish the linked teaching offer to list it for eligible lecturers. If a sole linked offer has an editable future schedule, saving dates updates the course and the offer together. Eligible linked drafts also offer selectors for template, organisation, time zone and delivery mode. Changing the display time zone preserves the scheduled instants. For confirmed work, **Propose schedule change** opens the amendment form for the selected assignment and uses the existing approval workflow.

Open the course card to see linked assignments, their status, staffing and the price information available to your role. Course management can filter runs by confirmed lecturer. Open the assignment editor from the course to update the listing. Eligible unaccepted offers support direct date and authorised price changes. For confirmed work, eligible date changes open a proposal for review. The amended terms take effect through the consent workflow.

A saved job contact takes precedence over the course's selected contact. A job linked to a course then uses that course's company contact. Standalone jobs use the existing company dispatch settings. Inherited details are available to current managers and confirmed lecturers. They remain separate from the editable job contact. Clearing the course selection restores automatic company contact selection for linked assignments.

To replace a lecturer, open **Dozent:in wechseln / Replace lecturer** beside their confirmed claim and select an eligible replacement. The entire future unbilled block transfers in one transaction. A conflict keeps the original assignment in place. On confirmation, the former lecturer sees that another lecturer is taking over and the replacement receives an assignment confirmation. The original accepted terms remain in the claim history.

Building-block/template discussions are attached to the actual reusable template, so teaching notes persist across runs of that template. Job discussions remain attached to the individual job. These are teaching-team discussions; clients/learners do not receive their bodies. Course enrolment, invoices and private commercial/DM/calendar boundaries remain independent and enforced.

<a id="section-course-building-blocks-source-identity-and-editorial-decisions"></a>

## Source identity and editorial decisions

The record's **Kurzzeichen** determines identity. The supplied `Bausteinbeschreibung-LPIC3.pdf` and `Bausteinbeschreibung_LPC3.pdf` both identify **LPC3** and contain the same curriculum after layout whitespace is normalised. The equivalent LPIC4/LPC4 pair identifies **LPC4**. Their PDF bytes differ and both versions are retained, rather than creating duplicate courses or pretending the files are identical. The LPIC-named variants have document revision 09 September 2026; the underscore LPC
variants have 05 September 2025. The newer version is the primary catalogue reference.

The maintained course naming is authoritative: LPC3 and LPC4 are module codes which together prepare for LPIC-1 102-500 after already completed 101-500 content, with LPC4 following LPC3. That project instruction is recorded in prerequisites/notes. Historical source titles and curriculum, including old certification identifiers, are preserved visibly; this import does not certify that those documents match current external exam requirements.

All other supplied codes remain separate: BVMM1, CIS2–CIS5, COS1–COS2, DLO2, EAA1–EAA2, GLCC, GRDB, ITE1, KIE1, LPC1–LPC4, MASL1–MASL2 and PTE1–PTE2. No CIS1 file was supplied and no missing course is invented. Source authors, book prices, ISBNs and room-preparation sections are not imported as curriculum. Wrapped lines and the repeated adjacent DLO2 bullet are normalised for reading; course content is otherwise left in its authored language.

<a id="section-course-building-blocks-data-and-authority"></a>

## Data and authority

| Owning entity                                                | Purpose                                                                                                                                      |
| ------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------- |
| `backend/data/course-building-blocks.json`                           | Reviewed import artifact with 22 source-derived curriculum definitions and 24 exact-byte source versions; no PDFs or absolute personal paths |
| `building_blocks`                                            | Curated source curriculum, identity, stated duration, notes and default reusable template                                                    |
| `building_block_sources`                                     | Immutable filename/hash/page/date versions; only the primary-selector flag can change                                                        |
| `course_templates`                                           | Editable teaching content derived from the source, with a matching building-block/source foreign-key pair                                    |
| `course_runs` / `course_sessions`                            | Actual customer/delivery/time-zone and precise dates; reused directly by a job                                                               |
| `private.course_run_job_requests`                            | Actor/request UUID binding for durable retries of both financial modes; never exposed in lecturer APIs                                       |
| Existing private commission/request/accepted-revenue records | Real gross agreement and client linkage when known; accepted snapshots and old net semantics remain unchanged                                |

Source curriculum and editable teaching templates intentionally have different responsibilities. Editing a template does not rewrite the original catalogue definition. A template copy retains its exact source link, while run duplication continues to omit jobs, contracts, learners and chat members. Published offers, accepted assignments and protected course activity keep their linked source lineage. Eligible, unaccepted drafts can select another active template through the audited course editor. New source editions require an additive reviewed source and template version; accepted work does not
follow a mutable “latest document” pointer.

Staff may browse the approved source catalogue. Management writes require `courses.manage` and verified MFA; the new offer API also requires `jobs.manage`. Clients do not gain a general curriculum browse permission. Learners can read the source associated with their actual enrolled/completed course, and lose it upon revocation. No content import grants verified expertise, eligibility, a contract, attendance or a review automatically.

<a id="section-course-building-blocks-developer-apis-and-invariants"></a>

## Developer APIs and invariants

- `course_run_job_defaults(p_course_run_id uuid)` returns the trusted run/template/source/customer/delivery/topic/session DTO with a `source_revision`. Exact source session IDs are named `source_course_session_id` in this preview and stored as `job_sessions.course_session_id`.
- `create_course_run_job(p_course_run_id uuid, p_payload jsonb, p_platform_percent numeric default null, p_client_id uuid)` returns one job UUID. `p_client_id` is a required fresh request/idempotency UUID, retained unchanged for retries; it is not an organisation or client-account ID. The closed payload contains `source_revision`, currency, fee unit, optional terms, contract requirement, draft/published status and optional explicit deadline; accounts with gross-finance permission supply the customer price. Management can set the customer price and an explicit platform percentage on its own offers. The legacy net-price workflow accepts the lecturer fee. Source identity, customer, title, location and dates cannot be injected.
- The source fingerprint covers trusted curriculum/context/topic values and exact session IDs/epoch instants. It is independent of the SQL display time zone and excludes financial values. It is checked after course/template/organisation locks. A source changed after preview yields `course_run_source_changed`; the app preserves the entered financial draft and asks the user to inspect/reopen the latest course.
- The actor/request lock is acquired before the run lock. A matching retry returns the original UUID and changed request parameters conflict. A course run has at most one active marketplace draft. Open or publish that draft before creating another offer. For older duplicate drafts, the most recently created draft stays active and earlier drafts are available as archived offers. Each offer is for one lecturer and covers the whole schedule. Duplicate the course run in course planning for a separate cohort with its own schedule.
- The run needs an active actual customer (`course_run_customer_required`). Missing, past, nonfinite or overlapping sessions and deadlines after the first session are rejected without partial writes. Creating the job copies existing source session IDs and requirements without creating another organisation, template or run.
- Gross calculation uses the authoritative commission function inside the transaction. The lecturer sees their own accepted fee. The claim records the applicable agreement and checks overlaps across all sessions.
- `job_building_block_reference(p_job_id uuid)` returns only authorised source identifiers. It uses the same current job-access predicate as the marketplace/comments. `JobBuildingBlockReference` and `BuildingBlockReference` share the source display component; no second source-of-truth UI is maintained.

The typed frontend schema lives in `frontend/shared/courses/course-building-block-schema.ts`. Native catalogue queries live beside the existing operations queries; server wrappers are security invokers and privileged implementations stay unexposed. Every new exposed table has RLS, direct authenticated writes are denied, and source/schema/provenance guards also protect against accidental privileged edits.

<a id="section-course-building-blocks-reproduce-and-maintain-the-import"></a>

## Reproduce and maintain the import

```bash
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-ops -- --course-catalogue
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-ops -- --course-catalogue --source-dir "/path/to/the/provided/Building Blocks"
```

The second command reads originals with system Poppler `pdftotext`, checks every PDF hash and curriculum mapping and compares the reviewed artifact. It does not change a PDF or database. `--write` explicitly rewrites the catalogue artifact only after a human-readable diff review. The disposable candidate runner uses `--sql` to emit one transaction of plain inserts and missing default links. The generator checks the reviewed identities and source pages locally. It leaves existing template text untouched. The historical label change is sealed in the migration archive and cannot be regenerated from a new curriculum. Changes to a course code or the primary source of a used template require a separate version review.

Use `luminovia-ops --course-catalogue` (`backend/crates/luminovia-ops/src/ops/course_catalogue.rs`) with `backend/data/course-building-blocks.json` and `backend/data/course-catalogue-identities.json`. The original PDF files stay outside the repository. The running portal does not depend on their paths.

Company-owned course templates are separate from the customer-neutral catalogue. Choose the company explicitly before editing a template. Use the authorised wiki API to link an existing article draft to that template. The server checks current membership and template ownership, including for accounts with multiple company memberships. A draft or a course run cannot use a foreign company's template through a saved reference. Global editorial access remains a separate capability.

<a id="section-course-building-blocks-customer-neutral-correction-and-installation-boundary"></a>

## Customer-neutral correction and installation boundary

The forward migration removes the original single-provider restriction and uses a bounded catalogue namespace independent of customer organisations. It neutralises only exact original catalogue labels and pristine default templates with no course runs, authored edits, topic changes, archive state or save-audit record. Historical used/edited templates, all source revision identifiers and accepted job/financial records remain unchanged. The same reviewed source can be reused for different customer
organisations without creating another course identity.

The five actual PostgreSQL upgrade groups verify two independent customer organisations sharing one template, scoped offers and an accepted claim before the change, exact retained records, edited templates and another neutral catalogue namespace. The existing 16 catalogue SQL groups and six catalogue unit checks also pass. Eight historical branded screenshots have been removed from public documentation. Exact PR23 CI passed the HTTP/SQL and persistence stages but failed two mobile pointer
actions (82/84 browsers). Strict pointer readiness and safe geometry diagnostics were added; the next complete outcome is recorded on PR23. The initial local canonical command had refused another checkout's shared QA lock. The historical results below describe their recorded source revisions only.

This migration replaces a constraint and includes bounded data changes, so it retains the existing operator-review gate. A source change or these local checks do not install it on any hosted instance. Do not rewrite historical migration files or bypass that gate.

<a id="section-course-building-blocks-verification-status"></a>

## Verification status

The complete canonical application run 03 passed in `.local/tests/0260b044/RESULT.txt`, completed **2026-11-15T16:43:20.241Z** (16 November Australia/Brisbane). It included all 16 course-building-block PostgreSQL cases and the actual `backend/tests/api/course_building_blocks.rs` Auth/TOTP/REST journey, followed by both complete course-building-block browser journeys (desktop 7.8s, mobile 7.8s). The entire integrated run passed 52/52 browser cases, production build, 2/2 built-PWA cases and checked
isolated cleanup. Root the relevant pull request checks own the full aggregate source/runtime/Edge/SQL/API counts and exact submitted-revision CI status.

The course-building-block browser flow exercised catalogue search, DE/EN switching without losing the filter, dark/light rendering, exact source versions/checksum, literal template comments, generated ten-session run, authoritative financial-only offer, reused customer/template/run/source-session IDs, hidden customer gross and a real ten-session lecturer claim. Automated axe and document overflow assertions passed. Final desktop/mobile fictional screenshots were visually inspected: source
metadata is styled/readable, the intended palette accent is visible and desktop compensation stays beside the first content. No original PDF, real person, credential or MFA QR was captured.

Visual review of run 02 found that a direct lecturer job route did not load source-card CSS from the lazy course page. Shared `building-blocks.css` now loads from its actual shared component; source/planner rules were moved rather than duplicated. An undefined brand variable was corrected to the real palette token. Run 03's direct-navigation source-border and catalogue-accent assertions passed on desktop/mobile. The prior 02 screenshots are not final style evidence.

Five Node catalogue/provenance/reproducibility checks and three schedule tests passed incrementally. The catalogue SQL-generator guard was strengthened during run 03's already frozen application snapshot to reject both nested SQL dollar delimiters in future supplied source content. The new synthetic case first reproduced the missing exception, then all 5 Node checks passed; read-only original-source verification again matched 24 PDFs/22 blocks and the generated migration/data reproducibility
case passed. Only the import utility/test changed after that snapshot: no application, schema, reviewed JSON or embedded migration changed. Root records this narrow targeted correction separately, and exact submitted-revision CI runs the full current command.

All mutating API/browser checks use the random disposable stack and checked scoped cleanup. Normal/hosted data and original PDFs are untouched. Local Chromium/axe/source metadata acceptance does not assert current external exam requirements, hosted release readiness or a complete manual accessibility assessment.

Combined hosting/application acceptance also passed in canonical04 (`4c7c897`,17:31 UTC, exit 0): all new feature SQL/API/desktop/mobile journeys plus the full regression suite. See the relevant pull request checks. This is local acceptance; the M4 hosted migration review remains a separate gate.

<a id="section-course-learning-workspace"></a>

<a id="section-course-learning-workspace-course-workspaces-preparation-and-learning-evidence"></a>

# Course workspaces, preparation and learning evidence

The `/learning` hub and `/courses/:id/workspace` connect an actual course run to its assigned lecturers, current client-organisation members and explicitly enrolled participants. The course catalogue detail and client portal link to these workspaces. An unrelated lecturer, another client organisation, removed enrolment or inactive account does not gain access by guessing the URL. Course-management capabilities retain their current MFA requirement. Prospective lecturers browse live offers in the marketplace. Confirmed teaching allocation grants access to the course workspace.

The course menu groups the tools by task. Open **Kurstermine / Course dates** for the schedule and venue, **Einschreibungen / Enrolments** to add or change a participant's enrolment, and **Teilnehmende / Participants** for the course roster. **Schulklasse / Class** shows the current class and its assignment controls when available. Open **Materialien / Materials** for the course files, **Lehrteam / Teaching team** for the configured team, and **Klassenbuch / Class log** for this course's entries. The attendance checklist has its own **Anwesenheit / Attendance** section.

In the internal portal, the LMS catalogue loads one page of courses at a time. Recently loaded pages can appear immediately when you return to the catalogue. The catalogue and pending course invitations load independently.

On a narrow screen, choose a **Kursbereich / Course section** and then **Öffnen / Open**. Arrow keys browse the options before you confirm. The destination receives keyboard focus. The selector stays within reach while scrolling Standard and Premium course rooms in the portal. If a company opens an older exam link and the course has no exam available, the course explains this and keeps the other permitted sections available.

In Premium courses, use **Klausur erstellen und planen / Create and schedule exam** to set up a PDF or text exam with your authorised course role. **Klausuren korrigieren / Mark exams** contains grading and release controls. Participants take the exam in their course and see released results under **Klausurergebnisse / Exam results**. Course ratings have a separate section.

Each visible course destination has its own link, which scrolls to the corresponding section after the course loads. A copied link retains the current course. Access to the course, enrolled people and grading actions still depends on the current role and edition.

<a id="section-course-learning-workspace-delivered-workflows"></a>

## Delivered workflows

- Management creates shared preparation items. Assigned teaching staff record progress with optimistic version checks; clients see only explicitly client-visible items. These are shared course tasks, separate from the existing lecturer's personal preparation list.
- A current company contact appears automatically when the course has no own selection. Where the course contact editor is available, management can select another eligible contact or return the course to automatic inheritance. The workspace returns only the effective name, business email and phone within the caller's current contact visibility.
- Management shares a particular format-validated material version with staff, clients, participants or all authorised members and classifies it as material/report. Receipts reference that exact shared version. Replacing the underlying document does not silently replace the agreed file. Withdrawal and membership removal prevent subsequent downloads. The existing document/contract RLS is unchanged: course sharing does not grant general file-centre access.
- Enrolled participants can self-report attendance only around the actual session window. A self-report is labelled unverified. Assigned staff verify an ended session's state and actual minutes, with a required reason. Every correction retains before/after evidence, actor and time in a private audit ledger and rejects stale versions. Clients receive the authorised course attendance report; staff alone see correction reasons/history.
- The Academy participation report applies the current company-participant relationship to each participant before pagination. Company accounts and assigned teaching staff therefore see only participants currently linked to that course's organisation; ending a participant link removes their row on the next request. Course management can retain its explicitly authorised historical report view, while removed enrolments stay excluded.
- In an internal Premium course, open **Lernaktivitäten → Fragen & Antworten / Learning activities → Questions & answers**. Enrolled participants and the current teaching team may ask questions. Teaching staff can answer or update a saved answer. Use **Weitere Kursfragen laden / Load more course questions** for older entries. A question or answer notification opens the exact question within the course. Personal course notebooks remain owner-only, including against general management access. Notebook conflicts retain the draft and provide explicit reload.
- After the course ends, enrolled participants and the linked client can submit versioned course feedback. The server retains the author privately for eligibility and duplicate prevention. Ordinary summaries disclose no names/IDs/timestamps and release average/comments only after three responses. The UI explains this policy and warns that free text can identify its author; it does not claim true anonymous collection.
- Teaching staff author/publish a mini quiz with immutable revisions, 2–6 options per question, pass threshold and maximum attempts. Learners never receive correct-answer fields. Attempts require current enrolment and a started course, serialize per learner, enforce the current revision/attempt cap and preserve accepted retry IDs. A new published revision has its own evidence and limit.
- A participant can issue a completion record only after the course ends, management has marked their enrolment completed, at least 80% attendance has been verified in every session, and any published quiz is passed. The record preserves issued name/course/timezone/session/attendance/quiz facts. Its PDF is generated on the server from these stored facts, with a stable record ID; it makes no legal-signature or external-certification claim. Assigned staff must explicitly revoke an active record
  before correcting its attendance evidence. Reissue requires a new staff attendance verification after revocation and all eligibility checks; the old record remains historical and its PDF is unavailable.
- A linked client can repeat a previously delivered request with new future dates. Topic, scope and quoted original-currency budget become a **new submitted request** through the existing validated/idempotent request workflow. No accepted assignment, rate snapshot or calendar allocation is copied or confirmed by this action.

All UI labels and explanatory notices are DE/EN; authored syllabus, questions, answers and notes stay in their authored language. Online writes wait for database confirmation. The open workspace refreshes periodically, on reconnection and on explicit refresh. The browser hides the learning workspace when offline and closes it if the server withdraws access.

<a id="section-course-learning-workspace-database-and-protected-documents"></a>

## Database and protected documents

Migration `20261116091015_course_learning_workspace.sql` adds private RLS tables for course settings, preparation, exact resource shares/receipts, attendance/corrections, Q&A, owner notebooks, protected feedback, quiz versions/attempts and immutable completion facts with auditable revocation. Direct browser table access is revoked. Public functions remain invoker wrappers around checked private implementations:

| RPC                                                                       | Purpose                                                                                                |
| ------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| `my_course_workspaces()`                                                  | Up to 200 currently authorised course runs, ordered by first session (latest first), then by course ID. Unscheduled courses sort last. Schedule counts and instructors are assembled for the returned runs. |
| `course_workspace(p_run_id)`                                              | Permission-scoped course projection, exact file versions and current action flags                      |
| `course_workspace(p_run_id, p_projection => 'browser')`                   | The same course, top-level schedule and participant context with empty legacy attendance history and per-participant session arrays. The browser reads the session register separately. |
| `course_workspace_action(p_run_id,p_action,p_payload,p_expected_version)` | Explicit checked preparation/contact/resource/notebook/Q&A/feedback/attendance/quiz/completion actions |
| `repeat_client_request(p_request_id,p_sessions,p_client_id)`              | New idempotent client request from a delivered original                                                |
| `course_document_access(p_kind,p_id)`                                     | Current authorised exact resource-version or stored completion/report facts                            |

For a completed course, company contacts can open **Diesen Kurs erneut anfragen /
Request this course again** in the course overview. Once the server confirms
the new request, **Anfrage im Unternehmensportal ansehen / View request in
company portal** opens that exact booking request.

The `course-documents` Edge endpoint supports exact shared resource bytes, course completion/attendance PDFs, and the separately owned reviewed financial statement/assignment-confirmation RPCs. It checks actual Auth and current database permissions before and after storage or rendering. If it records a download receipt, it checks the same caller and document facts again before sending bytes. A change or revocation blocks the download. Reviewed resource bytes must match their stored SHA-256. The handler buffers at most the recorded length for exact-size grants and cancels oversized Storage streams. Earlier grant shapes remain bounded by the 100 MiB Storage limit. Responses are attachments with private/no-store headers and no public signed-link bypass. Browser downloads from the Files and course-document gateways recheck the initiating account, native Auth session and assurance level before releasing bytes. Token refresh within the same session and assurance level preserves the download.

The PDF/font libraries are pinned and bundled locally with integrity lock and license notices; the licensed DejaVu font is explicitly included through CLI `static_files` and selfhost `staticPatterns`. The exact selfhost worker has a read-only source mount, writable temporary cache and 512 MiB ceiling. Fonts support German accents and Greek/Cyrillic; unsupported characters return an explicit error rather than silently changing
names. [DejaVu font license](../backend/src/assets/LICENSE-DejaVu.txt).

Selfhost routing allows only the exact `course-documents` endpoint. The separately implemented `calendar-feed` capability endpoint is also explicitly registered: only its exact GET skips the router's ordinary JWT check; its own handler verifies owner-issued revocable capabilities. Other methods, suffixes and workers retain normal authentication. Hostinger Caddy (`api-gw`) and Academy Envoy (`api-ingress`) access logging remain disabled. An actual upstream transport-error probe demonstrated that Caddy error logging still retained query
capabilities: its default runtime logger now strips every query from URI/URL fields and removes Referer. The new real 502 regression verifies calendar tokens, recovery token hashes and arbitrary private query values are absent while status/error diagnostics remain available. Runtime unexpected-error logging also records only fixed event, allowlisted error class and optional UUID reference; error messages/objects/stacks containing request URLs are not serialized.

<a id="section-course-learning-workspace-actual-evidence-and-remaining-acceptance"></a>

## Actual evidence and remaining acceptance

Executed on 16 November 2026 against disposable local resources:

- Eleven real PostgreSQL groups passed, including foreign/member/MFA denial, shared CAS updates, scoped contact, exact reviewed material without widened RLS, notebook/Q&A isolation, check-in versus verified audited correction, three-response feedback threshold, revisioned capped/idempotent quiz, eligibility/immutable completion/revocation/reverification, repeat-request idempotency and current revocation.
- Five meaningful React tests passed for permission-adapted UI, confirmed notebook/preparation persistence, stale-private-data removal and answer-only quiz submission/DE–EN state.
- Eleven Edge tests passed: six HTTP/Auth/hash/revocation cases, three real PDF/font/determinism/pagination cases and two capability-log privacy regressions. German/Greek/Cyrillic completion output was rendered with Poppler and visually inspected; no clipping or missing glyphs remained after word wrapping was corrected.
- An actual container using the configured **Edge Runtime 1.79.1 digest** passed a read-only, no-network, 512 MiB **user worker** PDF rehearsal. Its first run correctly exposed the missing static-font packaging; the owning CLI/selfhost configurations were fixed and the fresh rehearsal passed. Temporary labelled containers and files were cleaned.
- Sixteen actual isolated Envoy route cases and the full selfhost configuration validator passed. The central six-group database/API surface guard passed with 157 literal frontend RPC references. TypeScript/ESLint (since migrated to `oxlint`/`oxfmt`) and source formatting passed at the integrated checkpoint.
- All eleven actual Caddy HTTP groups passed after the transport-error privacy correction, preserving public/API routing, headers, private path denial, maintenance fencing and atomic release behaviour. Owned fixture containers/network were removed.
- A real release-archive regression preserved all fourteen selected PDF runtime/font/lock/license assets with exact manifest hashes and extracted tar bytes. This verifies packaging completeness in a synthetic release fixture; it does not create or approve a production release.

`backend/tests/api/course_workspace.rs` covers the canonical actual Auth/MFA/REST/file-validation/Storage/native-gateway flow, including changed underlying file versions and deterministic protected completion bytes. `frontend/e2e/` (former `tests/e2e/course-workspace.spec.ts`) supplies two workflows per desktop/mobile target, including client shared preparation/material download and learner notes/Q&A/quiz/feedback/completion PDF, DE/EN/dark/axe and screenshots. Those native suites count as passed only when the root's complete
command actually executes them; QA results owns final combined/CI evidence.

No real learner records, production course data, real email recipients, hosting or service settings were changed by this work. Existing fictional course-building-block catalogue references can be used with these workflows; the module does not fabricate attendance, quiz passes, signed certificates or legal acceptance.

<a id="section-course-readiness"></a>

<a id="section-course-readiness-course-readiness-centre"></a>

# Course Readiness Centre

In the course view, choose **Vorbereitung öffnen / Open preparation** to load and jump to **Schritte vor dem Kursstart / Steps before the course starts**. It uses the same server-calculated checks as the Control Center. Existing `/readiness` and `/readiness/:id` links still open the readiness overview and detailed workspace.

In **Unterrichtsablauf / Teaching outline**, the assigned lecturer uploads the plan for the whole course. The check completes when all currently assigned lecturers have linked a scanned file version. Select the file and upload it from the checklist. The author and authorised course managers can open the linked file. Daily material confirmations remain separate and continue to appear on their respective teaching days. The management Log records changed confirmations for daily materials and access, attached teaching outlines and explicit no-exam decisions. It shows the actor, course and time. File names, access credentials and teaching content stay in the course.

Readiness writes lock the current caller profile before waiting for the course or lecturer state. A role or status change that commits first prevents a stale request from recording preparation.

<a id="section-course-readiness-authoritative-calculation"></a>

## Set the exam requirement

In **Kurse und Durchführung / Courses and runs**, set **Klausur erforderlich / Exam required** on the template for future runs. During creation choose the template default or explicitly select **Ja / Yes** or **Nein / No** for that run. Reopening a draft retains the decision. JSON import previews distinguish an explicit `exam_required: false` from an inherited setting.

For existing courses with the LMS exam workspace, authorised editors can change the requirement there. Scheduling the exam and creating questions are separate tasks. If the course has no exam, confirm the absence of an exam in the readiness checklist where requested.

## Authoritative calculation

Each open check shows its cause and responsible role. The effective preparation deadline is the earlier of the configured deadline and 24 hours before the first session. An open check is overdue when that deadline passes. The scheduler uses the same checks to notify the responsible manager or backup. Draft-only courses stay out of the scheduler.

| Before starting | Who records it | Where |
| --- | --- | --- |
| Teaching venue, meeting link or company platform | Company or management | Edit delivery details for the course or override an individual session. |
| Teaching outline for the course | Assigned lecturer | Upload a scanned file in **Unterrichtsablauf / Teaching outline**. |
| Exam decision | Assigned lecturer or management | Create a written exam, schedule an exam or link the scanned participant exam PDF. If the course has no exam and none is required, explicitly confirm **Ohne Klausur bestätigen / Confirm no exam**. |
| Material for each local teaching day | Assigned lecturer | Check **Material ist bereit / Material is ready** for your assigned day. Open course materials beside the checkbox to upload or reuse a file. |
| Schedule and staffing | Management | Review dates and confirm once all teaching intervals are staffed. Changing dates or staffing affects the confirmation. |
| Reachable course contact | Company or management | Use the selected course contact or the company's current default. A phone number or email is required. |
| Access to the venue or online platform | Assigned lecturer | Check **Zugang geprüft / Access checked** after the company or management records the delivery details. Reconfirm after an applicable allocation or delivery change. |

In Premium courses, **Klausur öffnen / Open exam** leads to exam setup. In Standard courses, use **Ohne Klausur bestätigen / Confirm no exam** when the readiness check offers it.

Material confirmations continue to match their original teaching day and allocated intervals. Other unchanged days remain confirmed after a date change. Existing confirmation history remains available even when a check needs reconfirmation. Personal preparation and course start remain separate from teaching attendance and proof of delivery. Invoices and contracts have their own workflows.

<a id="section-course-readiness-responsibility-instructions-and-history"></a>

## Responsibility, instructions and history

Management with current `courses.manage` configures the meeting link, preparation deadline and instructions, and creates, edits or archives tasks. A task can be assigned to the acting manager or a currently assigned active lecturer. Assigned lecturers can acknowledge only their own current instructions and complete or revoke completion of their own tasks. Management can document completion too. Changing task title or responsible person clears the current completion and preserves its previous value in private
history. Archiving retains the row and history.

Instruction receipts bind the exact numbered version. Editing instructions or changing their acknowledgement requirement advances that version, retaining older receipts. A new assigned lecturer does not inherit another lecturer's receipt. All writes use optimistic versions and request UUIDs. Matching uncertain retries return the original result; changed payloads cannot reuse the same request. The UI retains a request UUID while retrying an unchanged form. No mutation reports success before the
online server response.

<a id="section-course-readiness-privacy-and-integration"></a>

## Privacy and integration

Current course managers and confirmed assigned lecturers can see the preparation appropriate to their roles. For its own published or booked course, a company account can see only the delivery and contact checks. Participant membership and unrelated lecturer roles do not grant preparation access. Suspension and current allocation are checked on every read and write. Private tables have RLS enabled and no browser table grants; public RPC wrappers use invoker security and narrowly granted private implementations fix an
empty search path.

Course preparation exposes clean current files in the caller’s permitted job or course room. The authenticated file gateway checks access on download. The linked course, calendar, job and file screens keep their existing permissions.

Queries refresh on focus/reconnect and every 30 seconds while the centre is open. The dashboard shares the same cache without another timer. A denied refresh removes retained preparation content. Mutation handlers invalidate readiness only after server success; database recomputation remains authoritative regardless of browser invalidation. The implementation preserves DE/EN interface strings, authored content, intended IANA time zones, system/light/dark tokens and responsive layouts.

<a id="section-course-readiness-api-and-schema"></a>

## API and schema

The additive `20261116121554_course_readiness.sql` migration creates five private RLS-enabled ledgers: settings, tasks, instruction receipts, request idempotency and preparation events. Historical migrations are unchanged. These public authenticated functions form the API:

| RPC                                                                         | Purpose                                                                                                                                                                      |
| --------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `course_readiness(p_course_run_id?)`                                        | Authorised current snapshots; an explicit inaccessible ID fails closed. The overview bounds results to 250 nonarchived courses, excluding those ended more than 30 days ago. |
| `course_card_readiness(p_course_run_ids)` | Returns the title and checklist progress for up to 24 exact course IDs. Cards request only visible courses and keep their direct checklist link while progress loads. |
| `save_readiness_settings(run, payload, expected_version, request_id)`       | Versioned applicability, instructions, meeting and deadline.                                                                                                                 |
| `confirm_course_sessions(run, expected_version, request_id)`                | Confirm the current schedule and staffing for management.                                                                                                      |
| `save_readiness_task(run, task_id?, payload, expected_version, request_id)` | Create/edit/archive a responsible task.                                                                                                                                      |
| `complete_readiness_task(task, completed, expected_version, request_id)`    | Record or revoke completion with history.                                                                                                                                    |
| `mark_course_day_prepared(run, day, schedule_key)`                          | Assigned lecturers confirm their material preparation for the local teaching day. Changes to that day’s intervals require a new confirmation.                                |
| `set_course_access_prepared(run, access_key, prepared)`                     | Assigned lecturers confirm or reopen the access check for the current delivery and allocation.                                                                 |
| `mark_course_exam_prepared(run, version)`                                   | Legacy exam receipt for existing clients. It has no effect on course readiness.                                                                               |
| `set_course_company_platform(run, expected_version)`                        | Eligible course managers and contacts of the exact company select the company’s platform through the same versioned editor as the meeting link.                              |
| `acknowledge_course_instructions(run, instruction_version, request_id)`     | Historical instruction receipt API. The readiness checklist uses day preparation now.                                                                                        |

Preparation events keep detailed before/after records privately. Company-wide audit rows contain only safe action and course identifiers, without authored instructions or private contract content. The general audit viewer's reviewed action allowlist is a separate integration boundary.

<a id="section-course-readiness-verification-status"></a>

## Verification status

Executed focused evidence at the initial source checkpoint: 16 actual PostgreSQL groups in an owned networkless disposable fixture; 13 unit/component/API-adapter cases; whole-project TypeScript; focused ESLint (since migrated to `oxlint`/`oxfmt`). These cover incomplete courses, applicability, agreement/qualification revocation, clean/current material and membership rules, exact scheduling, stale/concurrent settings, idempotent retries, instruction versioning, task permissions/corrections, customer contact privacy,
suspension/cancellation, private-ledger/anonymous denial, literal authored content, offline mutations, server failures, DE/EN draft preservation and untrusted links.

`backend/tests/api/readiness.rs` additionally exercises actual native Auth/MFA/REST, a real format-validated Storage material upload, instruction/task flows and immediate suspension. `frontend/e2e/` (former `tests/e2e/readiness.spec.ts`) exercises actual management and lecturer UI, outsider denial, DE/EN, light/dark, responsive overflow, axe checks and offline refusal on desktop/mobile. These are canonical native/browser acceptance entry points; consult the source-bound QA results for their actual execution rather than
inferring a pass from their presence. The whole regression, native upgrade/retention, PWA and deployment status is recorded separately in the PR and QA results, not inferred from these focused checks.

No hosted database, real customer, production service, SMTP recipient or public marketing website was changed for this feature. X-platform installation and legal acceptance are not claimed.

<a id="section-teaching-delivery"></a>

<a id="section-teaching-delivery-attendance-and-proof-of-teaching-delivery"></a>

# Class log and attendance

## Signed class log

Open **LMS → Klassenbuch / LMS → Class log**. The class log inside a specific course opens only its entries. Each completed scheduled course appointment has its own entry, including appointments on the same day. The assigned lecturer opens **Eintrag schreiben / Write entry**, records the topic and explains what and how they taught, then reviews and confirms the signature. The portal records the signed text, scheduled interval, signer, time and revision together. **Neue Fassung schreiben / Write new revision** keeps the previous signed content in the history. If the appointment or current revision changes during editing, reload it and review the entry before signing again.

Authorised course managers can read signed entries. Current company contacts can read signed entries for their own courses. Their scope is checked again when opening an entry. Earlier private teaching notes and delivery evidence stay in their existing access scopes. Eligible accounts can open lecturer ratings from **LMS → Dozent:innen bewerten / LMS → Review lecturers**.

## Premium course session register

### Spreadsheet imports

Use the import panel in the owning workspace. Each panel provides a UTF-8 CSV and native XLSX template. Replace fictional examples with your own values, keep the headers and use one visible worksheet. Administrative spreadsheet imports also accept semicolon-separated CSV. Choosing a file opens the preview. If validation reports an error, jump to the first invalid row, correct the values and review the preview before confirming. Each spreadsheet supports up to 200 records.

- **Companies** creates new company records. Open a company to import its contact directory entries.
- In **Courses → Runs**, **Import course drafts with one session** is under **Planning and import** when at least one active template is available. Drafts use the exact title of an existing template and, optionally, the exact name of a company. Enter the session start and end in local time using the zone in that row. Template import is under **Planning and import** in **Templates**. The course list shows the first session in the course time zone. If combined search and filters produce no results, **Clear search and filters** returns to the list. Course schedule validation brings focus back to **Sessions** and keeps the entered dates available for correction.
- Company accounts open **Kursplanung / Course planning** in their course list. Select the destination if the account belongs to several companies. Download the company-specific CSV or XLSX template for one-session drafts, or open **Vorlagen → Kursplanung / Templates → Course planning** to import reusable templates. A draft row uses the exact title of an active template for the selected company. The file creates private drafts or company-owned templates. Request changes to confirmed assignments through **Auftragsänderungen / Assignment changes**. Use the portable course JSON for courses with several sessions.
- **Course enrolment** uses the Luminovia IDs of eligible existing participants. This does not create new user accounts.
- **Topics** imports top-level topics, tools and languages. Use `topic`, `tool` or `language` in the kind column.
- **Personal calendar** imports private appointments atomically, using explicit offsets and an IANA display zone. Repeating the same appointment skips it.
- **Attendance** uses the selected session’s roster, reviewed and saved as a batch.

Other administrative imports commit each confirmed row through its ordinary write operation. If a row has an uncertain result or the session cannot be checked temporarily, stay in the same preview and choose **Retry pending rows**. The import keeps its original retry keys and continues from the first unconfirmed row. **Verify import completion** checks the session and refreshes the view after all writes were already confirmed. **Export unsaved rows as XLSX** preserves literal cell values and includes only rows known to be unsaved. Retry an uncertain row in its original preview.

In **Courses**, open an authorised course and choose a session in the attendance register. Download its CSV or XLSX template to get the current roster identifiers and column order. The register accepts UTF-8 CSV and XLSX with one visible worksheet. Keep the headings and identifiers, fill `present`, `absent` or `excused`, and leave the status and optional cells empty for rows that should stay unchanged. Use literal values and enter optional arrival and departure instants as text with a UTC offset, for example `2026-11-20T09:20+01:00`. A change to an existing attendance record requires a correction reason. Each import supports up to 200 rows.

Select the file to preview the changes. The file stays in the browser and the names in the preview come from the current course roster. Confirm the preview to submit the versioned rows as a single operation. If an imported participant is removed or a reviewed record changes before submission, reload the register and review the file again. Scanned PDF evidence uses the separate attachment action.

## Teaching delivery record

The legacy teaching evidence workflow uses the retained records from `20261116121600_attendance_delivery.sql`. Existing notification links open the exact record at `/delivery?session=<id>`. The legacy overview is available at `/delivery?view=evidence` to authorised accounts. Only previously retained records appear in the archive. New sessions use the class log. Existing draft, review and correction records can still be resolved. The [functional acceptance contract](CONTRIBUTING.md) explains the isolated checks for the workflow.

<a id="section-teaching-delivery-daily-workflow"></a>

## Daily workflow

The overview groups the visible sessions by course and local teaching day. The rings compare confirmed teaching minutes with planned minutes for the displayed dates. Each session contributes up to its planned duration. Open a teaching record by clicking its session card. Returning to the overview restores the selected audience and page while you remain in the delivery workspace. If an old link to a teaching record is no longer available, **Übersicht der Leistungsnachweise / Delivery evidence overview** returns to the sessions your account can currently access.

In the legacy record view, a lecturer opens a retained draft or reopened record, updates actual start/finish instants in its intended IANA time zone, selects complete, partial, cancelled or interrupted delivery and saves a draft. Partial delivery, cancellation and interruption require explanatory notes. A cancelled session has no delivered interval. Actual intervals must be finite, ordered and no longer than 24 hours. The frontend rejects ambiguous/nonexistent DST wall times; the database requires explicit offsets and
retains the intended zone.

The lecturer reviews the saved draft and explicitly submits it. Unsaved form edits disable submission so the screen cannot submit a different previously saved value without notice. Completed/partial/interrupted evidence cannot be submitted before its scheduled session begins or with an actual finish in the future. A cancellation may be reported before the scheduled date. No offline mutation is queued or displayed as successful.

Management selects its management overview to see retained evidence across assignments and compare scheduled with delivered minutes. A current course/finance manager with MFA can confirm, dispute or request correction. The reviewer cannot approve their own teaching evidence. Disputes/correction requests require explanations. Lecturer corrections carry a new reason and create a new immutable revision on submission. Prior submissions, review events and customer acknowledgements remain
available in history.

An explicitly assigned customer representative may choose the customer confirmation view and confirm the latest management-confirmed revision for their organisation. Their projection omits draft fields, lecturer notes, correction explanations, internal review notes and invoice identifiers. A removed organisation membership or an unconfirmed newer correction removes that customer access immediately on the next server read. Confirmation of an old revision never automatically confirms the
replacement revision.

<a id="section-teaching-delivery-data-and-permissions"></a>

## Data and permissions

The additive `attendance_delivery` migration creates four RLS-enabled private tables with no browser table grants:

| Record                         | Purpose                                                                                                      |
| ------------------------------ | ------------------------------------------------------------------------------------------------------------ |
| `private.delivery_records`     | Session identity, current workflow state, CAS version and editable unsubmitted draft                         |
| `private.delivery_submissions` | Immutable lecturer-authored numbered evidence, actual interval/zone and original scheduled interval snapshot |
| `private.delivery_events`      | Immutable submission/review/customer events, actor and timestamp with appropriate explanations               |
| `private.delivery_operations`  | Immutable actor/request receipts for exact idempotent retries                                                |

The existing `assignment_sessions → job_claims → jobs → course_runs` relationships determine ownership and customer scope. Browser-supplied user or role IDs never establish authority. A first submission requires a current confirmed allocation. If an allocation has been released, its lecturer can correct an existing submission only after an independent reviewer reopens that revision. The prior evidence and scheduled interval remain in history. Revoked or suspended actors cannot read or mutate delivery records. Current `courses.manage` or `finance.manage` and
AAL2 determine management access; support permissions confer no such access.

All writes lock the claim and session and compare the expected record version. Concurrent draft edits and reviews have one winner. Idempotent response-loss retries return their original result, while a request key reused for different values is refused. Current authority is checked before returning a stored receipt. Immutable-evidence triggers prevent replacement or deletion of prior submissions/events/receipts even by ordinary direct SQL writes. New business operations never disable those
triggers.

<a id="section-teaching-delivery-sql-api"></a>

## SQL API

| RPC                                                                                 | Behavior                                                                                                 |
| ----------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| `delivery_sessions(p_scope, p_before_at, p_before_id, p_limit)`                     | Cursor-paged own, MFA management or organisation-scoped customer projection; explicit `has_more`         |
| `delivery_session(p_session_id)`                                                    | Exact currently authorized detail, including older notification deep links                               |
| `delivery_history(p_session_id)`                                                    | Revision and event history, redacted for customer representatives                                        |
| `save_delivery_draft(p_session_id, p_expected_version, p_payload, p_request_id)`    | Validated edits to a retained draft with outcome, actual times, time zone, notes and correction reason |
| `submit_delivery(p_session_id, p_expected_version, p_request_id)`                   | Freeze current saved draft in a new numbered submission                                                  |
| `review_delivery(p_session_id, p_expected_version, p_action, p_note, p_request_id)` | Independent confirm, dispute or request_correction decision                                              |
| `confirm_customer_delivery(p_session_id, p_expected_version, p_request_id)`         | Explicit confirmation of current management-confirmed submission                                         |

Public RPCs are invokers around isolated, empty-search-path private authority functions. Anonymous execution is revoked. Invalid inputs, transitions and mismatched retries return HTTP 400. Denied access returns HTTP 403 for authenticated accounts. A stale version returns HTTP 409. The interface supports German and English.

<a id="section-teaching-delivery-cross-module-integration"></a>

## Cross-module integration

The delivery feature does not generate invoices or modify accepted fees, original currency, tax, claim terms, invoice PDFs or payment history. An invoiced claim can retain additional corrected delivery evidence while its accepted invoice stays byte-identical. Any financial amendment remains the explicit commercial workflow's responsibility.

Submitted and reviewed evidence creates minimal committed inbox notifications and audit entries without copying private notes. `private.delivery_notification_target()` resolves event destinations under current permissions; the shared notification resolver must include it. SMTP delivery remains subject to the separately owned notification-outbox/provider setup, never inferred from insertion of an inbox row.

Use **Diese Seite als CSV herunterladen / Download this page as CSV** in the delivery overview. The server refreshes the selected page under the current account and view before the download. The formula-safe file contains the returned sessions, original timestamps and time zones, scheduled and reported minutes, and stable outcome, status and revision codes. Missing submissions have blank evidence columns. Use the paging controls to export another page. Drafts, notes, correction reasons and invoice identifiers are excluded from the download.

<a id="section-teaching-delivery-acceptance-and-continuation"></a>

## Acceptance and continuation

```bash
npm --prefix frontend run test -- tests/assignment-changes.test.ts
./portal test --phase system
./portal test --phase browser
```

`backend/tests/db/course_lesson_log.rs` covers signed entries, permissions, history, and the retained-only evidence archive. `backend/tests/db/delivery.rs` covers the authority, versioning and evidence rules. `backend/tests/api/delivery.rs` exercises actual fictional Auth/MFA/REST submission, concurrent review, customer redaction, correction history and inactive-token denial. `frontend/e2e/` (former `tests/e2e/delivery-correction.spec.ts`) follows notification links through review and revision, checks a downloaded CSV and tests access by an unrelated lecturer in both Chromium projects. The work log records which revisions passed the checks. The canonical runner's shared lock protects independent stacks.

Remaining gates: exact combined `./portal test`, actual native retained-data/security CI, independent review, eligible merge and merged-source verification. Physical PWA platforms, other browsers and manual accessibility acceptance remain separate product-wide checks. Evidence identifies freelance teaching delivery; it does not assert employment, tax treatment or legal signature sufficiency.

<a id="section-client-request-briefs"></a>

<a id="section-client-request-briefs-customer-request-teaching-briefs"></a>

# Customer request teaching briefs

Customer requests now contain explicitly required whole teaching units, a 45- or 60-minute unit length, preparation instructions and a list of required documents. Teaching minutes must fit within the actual planned session duration. Breaks may occupy the remaining session time. For a new per-unit budget, the form multiplies the requested units by the maximum unit rate. Later brief revisions change teaching requirements and keep the submitted budget.

The additive CLI migration `20261116091023_client_request_brief_and_history.sql` stores private versioned briefs and append-only request snapshots. Initial creation is atomic with the existing validated request creation. A repeated client key must match the same normalized initial brief. Edits use an expected version and the exact request row lock used by publication and cancellation. Only submitted requests with no linked published job may change. Existing older requests are explicitly recorded
as a baseline, not invented prior history. The UI pages through all retained revisions in groups of 25.

`create_client_request_with_brief`, `save_client_request_brief`, `client_request_brief`, `client_request_history` and `client_request_document_access` check the active database identity and exact current organisation membership. Existing gross-finance capability requires current MFA. Participants, unrelated customers and lecturers gain no new request access. Private tables have RLS and no direct authenticated write grants; history has no update/delete API. Database-owner maintenance and exact
fictional fixture cleanup remain possible.

The request card offers an explicit upload/share action through the existing private upload and format-validation flow. It accepts only the uploader’s own clean personal `material` document versions, categorized as material or report. Contracts, CVs, qualifications/evidence and invoices cannot be attached, even by an administrator. An already shared version may be retained by another current member of the same organisation. Ordinary document/Storage RLS is unchanged. The `request_resource` kind in the
existing course-documents Edge function authorizes the exact request/version, verifies downloaded SHA-256 and rechecks both actual Auth and current request rights before returning bytes. Later private replacement versions do not silently replace agreed bytes; removed shares or memberships stop subsequent downloads.

Repeat booking copies teaching units, unit length, instructions and document requirements, then validates them against the newly chosen sessions. Attachments must be explicitly shared again. No enrolments, attendance, notebook, feedback, quiz attempt or completion record is copied.

<a id="section-client-request-briefs-verification"></a>

## Verification

Focused actual checks: nine PostgreSQL groups passed using disposable migration replay, including invalid-creation rollback, organisation/MFA isolation, real concurrent CAS, exact clean-version restrictions, unchanged private-file RLS, replacement/removal, immutable paged history, publication lock, repeat booking and membership/account revocation. Four component tests passed for retained conflict drafts, pending confirmation, teaching-time validation and read-only protected downloads in DE/EN.
The protected Edge suite includes request/version dispatch and authorization rechecks.

`backend/tests/api/client_request_brief.rs` exercises actual Auth/REST, the existing upload validation, exact uploaded/downloaded bytes, replacement, CAS, history and revocation. `frontend/e2e/` (former `tests/e2e/client-request-brief.spec.ts`) exercises real initial UI submission, revision, format-validated upload, exact byte download, reload/history and DE/EN accessibility on both configured browser sizes. These are authored canonical acceptance cases; their actual combined execution belongs to the root-owned complete QA run. They are
not presented as already passed here.

<a id="section-support-desk"></a>

<a id="section-support-desk-internal-support-desk"></a>

# Internal support desk

The support desk adds a persisted request, reply and resolution workflow. It is
separate from private chats and commercial documents. User-authored subjects,
descriptions and replies retain their authored language; interface text is
available in German and English and uses the existing theme and responsive shell.

In **Hilfe & FAQ / Help & FAQ**, search for several keywords in either language.
Results match words in any order and accept spellings without accents. **Filter /
Filters** beside the results selects a topic area and keeps it in the guide URL.
Open **Probleme lösen / Solve problems** for common fixes and the information to
include in a request. From an eligible signed-in account, **Problem melden /
Report a problem** opens the same form as **Meine Tickets / My tickets**. Public
help at `/help` includes the sign-in recovery instructions and support contact
guidance. See `/help?topic=support` and `/help?topic=api` for the individual guides.

Ticket creation and updates hold the current caller profile while waiting for request/ticket locks. Updates recompute support authority after a profile wait, including the manager flag used for internal notes. Suspension or staff-role withdrawal that commits first prevents both a new restricted write and an otherwise successful stored-response retry.

<a id="section-support-desk-access-and-lifecycle"></a>

## Access and lifecycle

Open **Hilfe & Support → Meine Tickets / Help & support → My tickets** to
follow your own tickets at `/support`. Open **Filter / Filters** beside the
ticket list to search by subject or description and choose a status.
**Problem melden / Report a problem** opens the same new-ticket form. Search and status are kept when
returning from a ticket. **Ältere Tickets / Older tickets** and **Neuere Tickets
/ Newer tickets** move between pages.

The staff queue is under **Verwaltung → Plattformbetrieb → Supporttickets /
Administration → Platform operations → Support tickets** at
`/admin/platform/support`. Use the queue buttons for open and in-progress
tickets, tickets waiting for a reply, completed tickets or all tickets. The
selected queue stays visible next to the search. Status and priority have
both labels and colour accents. In a ticket, use **Ticket zuweisen / Assign
ticket**, choose a team member or **Mich auswählen / Select me**, then save.
The requester can see replies. Internal notes are labelled separately in the
composer and are visible only to authorised support staff.

An active account with the explicit `support.manage` capability can read
other people's tickets, assign support staff, choose priority, add
restricted notes or change workflow status. The migration initially assigns
that capability to the Administration and Management roles.
It does not grant support-only accounts financial, contract, calendar or chat
permissions. Assignees must currently be active and have the support capability.

The normal lifecycle is Open → In Progress → Waiting for User → Resolved →
Closed. In Progress can resolve directly and Waiting for User can return to
In Progress. Each status change requires a reason. Requesters can reopen resolved
tickets and tickets closed within the preceding 30 days, with a reason; support
staff can also reopen older tickets. Replying or adding an attachment requires an
open workflow rather than silently reopening closed history. Version checks
reject stale changes and actor-scoped request keys make identical uncertain
retries safe. After a stale update, load and review the current version before retrying. The composer keeps your unsent text. Replies, internal notes and events append to history. The ticket form stays open until the save completes. If you navigate away before the response, the portal keeps your current page.

Management can link records only when its separate resource permissions permit
the link. Requesters can initially select currently readable courses, their own
assignments and their customer organisation memberships. These references never
grant access to the underlying record; later projections recheck access.
If another person updates the ticket while you edit its links, review **Aktuelle Verknüpfungen / Current related resources**. The review adopts the current values for fields you left untouched. If you both changed a field, you can choose the latest value or explicitly keep your change before saving.

<a id="section-support-desk-confidentiality-and-files"></a>

## Confidentiality and files

Tickets, messages, events and request ledgers live in RLS-enabled private tables
without browser table privileges. Public functions are invoker wrappers around
reviewed private routines with an empty search path and current actor checks.
In the ticket detail, **Datei auswählen / Choose file** displays the filename
and who can see it. Remove the selection or confirm the upload after reviewing
that information. Internal notes and their history are removed on the server from requester
projections. They do not notify the requester. Staff-capability loss immediately
redacts retained staff UI projections while detailed permission checks refresh.

Attachments use the existing authenticated upload gateway and format checks.
The attachment must be a new dedicated personal material upload with exactly
one clean, hash-bearing version. Existing CVs, contracts, invoices, course files,
room files and replacement histories cannot be attached as a shortcut. Linking
freezes the dedicated document and its version as evidence. The existing file
gateway rechecks ticket access and restricted-note visibility, so a guessed
document ID does not bypass ticket ownership. Internal attachments remain
restricted to staff with current support permission. Ordinary document rename, replacement or
deletion is refused for this linked evidence; no new anonymous Storage access or
reusable signed URL is introduced.
The attachment's ticket permission is authoritative even for its original
uploader. Losing support authority removes access to restricted evidence.

The document gate captures the exact previously installed private permission
function in a definer-only helper and replaces the original function in place.
Existing RLS policies retain their function OID. Non-support documents delegate
to that captured policy, including a stricter qualification-evidence policy when
installed; the support module does not recreate generic certificate privileges.
The clone is not executable by anonymous, authenticated or service-role callers.
Support attachment checks remain final: a denied internal attachment never falls
back to its uploader's ordinary personal-document access.

The focused `backend/tests/db/support_replacement_access.rs` regression runs
eight actual SQL groups against current main plus the operational migrations and
eight against an independently tightened predecessor in separate disposable UUID
databases. It verifies predecessor body/OID preservation, effective clone grants,
certificate metadata/version isolation, and internal attachment denial after MFA
or staff-capability loss, including the original uploader. An additional exact
local commit can be replayed without editing its history:

```sh
PORTAL_TEST_MODE=1 PORTAL_DB_CONTAINER=supabase_db_luminovia-portal-test-extensions-20261116 \
cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --test db support_replacement_access
```

All 24 SQL groups passed with that pinned PR17 source, including its actual
stricter qualification migration. The tests exercise the document/version RLS
projections used by the authenticated file gateway; they do not assert a native
HTTP download or actual Storage-byte transfer. Existing 12 support SQL groups
and strict diagnostics for 30 operational PL/pgSQL implementations also passed.

<a id="section-support-desk-notifications-and-reporting"></a>

## Notifications and reporting

Committed public activity creates or refreshes one `support_update` notification
per recipient/ticket. New tickets notify currently eligible support staff; later
updates notify the requester and current eligible assignee. When the ticket is unassigned or the saved assignee no longer has support access, the current support team receives the notice.
Note contents and attachment contents never enter notification bodies.
`private.support_notification_target` resolves a current authorised ticket title
and destination for integration with the existing inbox target resolver.

The support overview groups current counts by category and shows outstanding
tickets and elapsed hours to the current resolution. This is operational support
reporting, not an employment or payroll clock. Reopening clears the current
resolution timestamp while preserving earlier reasons and transitions in history.

<a id="section-support-desk-api-and-verification"></a>

## API and verification

- `support_context()` returns current support capability, eligible assignees,
  authorised resource choices and manager-only category summaries.
- `support_tickets(search, status, before_at, before_id, limit)` searches only
  permitted ticket subjects/descriptions with bounded tuple pagination.
- `support_ticket(ticket_id)` returns the currently authorised detail and history.
- `create_support_ticket(payload, request_id)` creates an owned request.
- `update_support_ticket(ticket_id, action, payload, expected_version, request_id)`
  appends a reply/note/attachment or applies a reasoned workflow, assignment,
  priority or resource-link change. For action `links`, include `partial: true`
  and the link fields to change. Omit a field to retain its current value and
  send `null` to remove a link you have authority to change. Link payloads without
  `partial` retain the historical whole-set replacement behavior.

Focused PostgreSQL evidence: `cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --test db support` passes 12 real groups including simultaneous
retry and stale-version races, internal-note/file secrecy, ownership, MFA,
resource forgery, immutability and revocation. Seven unit/component tests pass
for literal rendering, reviewed-version preservation, pending/denied responses,
DE/EN drafts, offline controls and retained staff-projection redaction.

`backend/tests/api/support.rs` and `frontend/e2e/support.spec.ts` are guarded real
Auth/MFA/REST/file-validation/browser journeys discovered by `./portal test`. Their
execution and exact-source combined acceptance must be recorded by the integrating
session; authoring these tests is not a claim that they have passed. This source
does not enable real email, change hosted data or establish production acceptance.

<a id="section-workbench"></a>

<a id="section-workbench-private-workbench-and-reusable-workflows"></a>

# Private workbench and reusable workflows

This historical section describes the former general workbench. The current `/workbench` interface is the course closeout follow-up list. The original task APIs model own tasks, authorised shared operations tasks, workflow templates, private topic/customer favourites and explainable job recommendations. Task and template text remains unchanged across locales. Chat-linked private tasks lose access when the source message or room access is revoked.

Creation retains one request identity across unconfirmed retries. Edits require an exact server revision. Bulk completion/reopening submits at most50 exact ID/revision pairs; one denied/stale entry rolls back the complete transaction. No success or new state is shown before the server confirms. Foreign private tasks remain unavailable even to administrators. Operations delegation and shared-template editing require current management permission/MFA; assignees can update state without rewriting
another creator's task details. Private tasks cannot be silently promoted into shared ones. Reassignment renews its committed task-assigned notice only for a new real reassignment.

Workflow templates use explicit add/remove task rows with0–365-day offsets, not delimiter parsing. Applying a specific revision produces new private tasks and preserves existing tasks when the template later changes. Retrying an unconfirmed application uses the same request identity. Templates can be archived; their creator must retain the required sharing capability before the UI offers shared editing.

Task pages use bounded stable creation-time/UUID cursors and state filters. History records before/after versions and is current-permission checked. The page shows authorised before/after title/state; the underlying authorised snapshots retain the complete saved fields. The server supplies operation capabilities and eligible assignees. Favourite customer choices remain limited to currently visible directory/course relationships; inaccessible/archived resources are omitted. Recommendations show
verified requirement counts and favourite reasons, exclude current qualification expiry and known schedule conflicts, and never substitute for a fresh atomic assignment claim.

Executed focused checks:11real PostgreSQL groups cover private/admin isolation, stable creation retries, concurrent revision conflicts/history, atomic bulk rollback, current-MFA delegation, immutable/private chat source with revocation, workflow application retries, favourite visibility and recommendation expiry/conflicts/cursors. Ten workbench component tests cover non-optimistic conflicts, exact bulk revisions, private message drafts, invalid DST rejection, structured rows, stable application
retries and offline blocking; six existing chat presentation/edit tests still pass. Whole TypeScript and focused ESLint (since migrated to `oxlint`/`oxfmt`) passed at this checkpoint. Guarded Auth/REST and desktop/mobile DE/EN/axe/reload/offline fixtures are authored; their actual execution belongs to the combined QA report, not these focused passes.

Private task/template/history references deliberately restrict account deletion. Test-only cleanup removes exact fictional owners' dependent private rows in the canonical disposable project before deleting Auth identities; production deletion/retention is not implemented by that fixture. This source does not itself activate mail/push, create tasks for real people or certify a production release.

Notification/search deep links use `?task=UUID` and the exact current-permission-checked `work_task_detail` lookup, so a target beyond the first50rows opens without scanning every page. A dedicated regression places55newer rows ahead of an existing task and checks peer/admin/source-revocation refusal. The editor retains its original version even if a background detail refetch arrives, preserving draft/CAS behavior. Direct links also expose the authorised history action. Migration20261116091022
is an additive forward change; previous migrations are unchanged by this lookup.

<a id="section-timesheets-finance-control-center"></a>

<a id="section-timesheets-finance-control-center-actual-teaching-time-financial-facts-and-control-center"></a>

# Actual teaching time, financial facts and Control Center

Migration `20261116091017_timesheets_finance_and_control_center.sql` adds a private teaching-time ledger, printable financial facts and capability-scoped operational projections. The frontend routes are `/timesheets` and `/control-center`; every string supports German and English. Author-written notes and agreement text retain their authored language.

<a id="section-timesheets-finance-control-center-teaching-time-workflow"></a>

## Teaching-time workflow

Lecturers record completed actual teaching intervals inside their own confirmed, unreleased assignment sessions. Times are explicit instants, interpreted in the displayed account IANA zone; nonexistent or ambiguous local DST times are rejected in the form. Break minutes are integral and leave positive net teaching time. A session has one timesheet and active time intervals cannot overlap, including across assignments. Actual time never reprices an accepted compensation snapshot.

Saving uses a client-generated UUID and expected version, with identical lost-response creation retries handled idempotently. The lecturer submits a draft. Financial review requires current `finance.manage` plus MFA and may approve or reject a submitted version. Submitted and approved versions cannot be directly edited. An approved correction requires an explicit financial-review action and reason; the earlier approval remains in append-only history before the owner creates a corrected draft.
Any invoice-item history freezes further time changes, including cancelled/inactive invoice history. The existing lecturer mutex serializes this with invoice creation.

The UI preserves conflicting input, offers an explicit refresh, waits for server confirmation and disables writes/downloads offline. The history view shows recorded before/after states and review notes. Fresh authorised CSV downloads use the existing formula-safe exporter. Assignment-confirmation and earnings-statement PDFs use the protected document Edge function, with a current-identity check before download; they are not browser print placeholders. Approved time is supporting invoice
evidence. Invoice preparation continues to use the unchanged accepted compensation.

The public APIs are:

- `timesheets(p_from date, p_until date, p_all boolean default false)` → `{time_zone, can_review, items, sessions}`. Own scope is the default; all-lecturer scope requires current financial permission and MFA.
- `save_timesheet(p_id uuid, p_payload jsonb, p_expected_version integer default 0)` → the confirmed row. Exact payload: `{session_id, starts_at, ends_at, break_minutes, note}`; actor and state fields are rejected.
- `manage_timesheet(p_id uuid, p_action text, p_expected_version integer, p_request_id uuid, p_reason text default '')` → the confirmed row. Actions: `submit`, `approve`, `reject`, `request_correction`.
- `timesheet_history(p_id uuid)` → owned or currently authorised financial history.

All periods use `[from, until)` in the current account zone and are finite, with a maximum of 93 calendar days. Oversized time/statement results fail explicitly and require a shorter period; financial totals are not silently truncated. Direct private-table access is revoked and RLS is enabled as defence in depth. No user-editable metadata confers financial permission.

<a id="section-timesheets-finance-control-center-printable-facts-and-financial-scenarios"></a>

## Printable facts and financial scenarios

`assignment_confirmation(p_claim_id uuid)` and `finance_statement(p_from date, p_until date, p_all boolean default false)` return `{data, hash}`. The SHA-256 hash covers deterministic canonical JSON facts, excluding changing generation timestamps. Assignment facts include the exact accepted original-currency compensation/terms and retained sessions/status. Own financial statements contain only the caller's accepted net deals, current invoice status, approved minutes and currency-separated
totals. The statement period selects assignments by their first session; payments are the current recorded amounts associated with those assignments, not a fabricated period cashbook.

Recorded invoice payments are allocated across their claim items in exact original-currency cents using a deterministic largest-remainder allocation. The allocation totals match the actual payment ledger without independent-rounding drift. They do not represent customer receipts into Luminovia's bank account.

`finance_forecast(p_from date, p_until date, p_pipeline_probability numeric default 0)` requires current financial permission and MFA. Its exclusive date range is limited to 367 days, separate from the 93-day statement/timesheet APIs. Its monthly buckets include empty calendar months for currencies with forecast rows and separate accepted lecturer costs, known accepted gross/margin, unknown gross claims, probability-weighted open offer costs/gross and recorded lecturer invoice payments. Gross values, margins and unconverted customer-request amounts require the additional current `finance.gross.read` capability. The probability is an explicit scenario
assumption from zero to one, not a company commission rule or a booking commitment. Original currencies are never silently converted; legacy gross values are not invented.

<a id="section-timesheets-finance-control-center-operational-projection"></a>

## Operational projection

`control_center(p_from date, p_until date)` requires current `jobs.manage` plus MFA. It returns bounded, date-filtered lists of unstaffed offers, missing clean teaching materials, recent cancellations/handovers, currently readable overdue tasks and customer-request metadata. Contract and qualification expiry data require their separate explicit capabilities. Course preparation and aggregate quality require course management; averages stay hidden below three feedback responses. Private tasks and
revoked/private message-derived tasks remain protected by the task's current owning authorisation helper.

Apply a period in the Control Center filter and use the three counts for open staffing, overdue tasks and missing course materials. The course preparation overview shows responsibility and deadlines. Review company requests, contract and qualification deadlines, progress and quality where permitted. Each operational list displays at most 200 records. Use **Assignment changes** for cancellations and handovers. Confirmed finances use a keyboard-scrollable table for the applied period. The Control Center calls `finance_forecast` with a zero probability for open offers and requests. Gross columns require separate permission.

The review notification kind is `timesheet_reviewed`, under reminder preferences. `private.timesheet_notification_target(uuid)` resolves only an owned or explicitly financial-authorised row and creates a date-scoped internal `/timesheets` link in the recipient's current IANA zone. External delivery stays generic.

<a id="section-timesheets-finance-control-center-evidence"></a>

## Evidence

Fourteen native PostgreSQL groups passed for exact own-session fields, real concurrent CAS, idempotent submission, MFA review, protected approval/correction history, invoice-history freeze, unchanged compensation, stable owned facts/hashes, exact-cent payment allocation, independent no-overlap enforcement, probability-weighted future costs, three-response quality thresholds, gross/currency separation and Control Center private-task isolation. Seven meaningful frontend cases passed for real
confirmation timing, protected submitted state, conflicting review input, owned PDF requests, scenario controls, permission gating and period validation. The actual REST/MFA suite and desktop/mobile DE/EN/axe/PDF workflow are defined in `backend/tests/api/timesheets_finance.rs` and `frontend/e2e/` (former `tests/e2e/timesheets-finance.spec.ts`); their full isolated execution is a separate acceptance gate. No production installation, real mail, accounting/tax certification or bank integration is implied by source
checks.

<a id="section-calendar"></a>

<a id="section-calendar-calendar-private-events-assignments-and-published-global-events"></a>

# Calendar: private events, assignments and published global events

`/calendar` offers month, week, day and list views in the personal IANA time zone. Own private events remain editable. A confirmed allocation linked to a course you can read opens the same detail window as **Kurs ansehen / View course**. The wider window puts the schedule and course description side by side on desktop and stacks them on small screens. Below them, the linked job opens its own details. Standalone allocations and allocations with restricted course details open the job directly. The title query loads only the actor's own confirmed job identifiers. Availability and blocked periods remain a separate connected workflow at `/availability`.

<a id="section-calendar-shared-calendar"></a>

## Shared calendar

Open **Kalenderfunktionen → Kurskalender / Calendar tools → Course calendar** to see published shared events and course runs within your permissions. The calendar uses your profile time zone and event details show the stored zone, description and any HTTPS link. From the details, download an individual ICS file with the title and exact times. The description and related link stay in the portal.

Global events are queried only for the actually visible FullCalendar range. The start is inclusive and the end exclusive; an event must actually overlap the range. Switching month/week/day or navigating backwards/forwards changes the query through `datesSet` without remounting the calendar. A window is limited to 93 days. Pages of 50 results, an explicit **Load more events** action and `(updated_at,id)` as a unique descending cursor prevent a silent full-catalogue fetch or the former confusion
of the global 1,000-row REST limit with a complete inventory. The displayed number counts loaded global events, excluding separately displayed course sessions. The browser builds the next page cursor from the last published event received. Unpublished and archived events stay in the management view.

Course sessions, confirmed assignments and private events retain their own read scopes. The calendar loads the visible range as you navigate.

<a id="section-calendar-manage-global-events"></a>

## Manage global events

Accounts with **current `courses.manage` permission** see management controls for the visible global-calendar range. They can:

- Create a draft with title, description, start/end, IANA zone and optional HTTPS link.
- Edit an observed draft and explicitly publish it.
- Withdraw publication.
- Archive an event and recover it as an unpublished draft.
- Search literally by title/description within the time window and load subsequent pages.

**Saving explicitly creates a draft.** Editing a published event withdraws its publication. Only another click on **Publish** makes the saved version visible. Archiving preserves the UUID and its version/request history. Recovery publishes nothing automatically. This intentionally differs from the separate unpublished-revision model for announcements. The interface explains this workflow before saving. An event saved outside the visible time window appears after navigating to its window.

Every change uses an observed version and a stable request UUID. An unchanged retry after a lost response returns the same confirmed server state. Different content with the same request UUID is rejected; concurrent versions do not overwrite one another. A version conflict preserves the draft for review. Authoritative access revocation immediately hides the private list and dialog, including during subsequent network failures. Only a successful authorised refresh opens a clean view again. Writes
are not confirmed offline.

<a id="section-calendar-invitations"></a>

## Global event invitations

In the internal portal, open **Einladungen verwalten / Manage invitations** on a published global event. Search by name and confirm the Luminovia User ID shown next to the person, or enter their known Luminovia User ID directly. Choose **Einladen / Invite**. An event version supports up to 100 recipients. The panel lists replies and lets you withdraw an invitation. If a current recipient lookup is denied, the panel hides names and account codes until an authorised read succeeds again.

The notification opens the recipient's exact invitation. They can accept, accept tentatively or decline. The recipient sees their own reply. Calendar managers see the roster. Publishing an edited event gives it a new version and requires fresh invitations. Delivery is in-app.

<a id="section-calendar-time-and-links"></a>

## Time and links

Set your account default under **Profil → Zeitzone / Profile → Time zone**. Choose an IANA zone from the dropdown and save the profile. The dropdown lists common zones first and groups the other available zones below. The calendar, dashboard schedule and notification timestamps use this zone where they show times in your personal view. When creating a private event, you can choose the time zone in which you entered its local times.

Set the interface under **Profil → Standardsprache / Profile → Default language**. Use the adjacent account settings to change your email address or open the password form. On narrow displays, the cards stack. The account restores the saved language when you sign in, including on another device. **Deutsch (Schweiz)** uses Swiss spelling for translated interface text and Swiss date and number formats. Existing text authored by users keeps its spelling. Changing the language keeps the original currency on financial records.

Use **Datum wählen / Choose date** next to the calendar period to jump to a specific day while keeping the current view and filters. If the selected company has no visible appointments in that range, its filter remains selected. Use **Filter zurücksetzen / Clear filters** to show all loaded appointments again.

Open **Kalenderfunktionen / Calendar tools** and choose **Anzeige / Display** to change how the calendar displays appointments with **Kalenderanzeige in / Show calendar in**. The calendar remembers your choice for your account in the current browser. **Profilzeitzone / Profile time zone** restores the account default. A zone change keeps the selected calendar date and leaves stored events and their original zones intact. In a repeated hour the calendar labels the UTC offsets. Global event details show both the original event times and the displayed times when the zones differ.

If calendar colors changed in another tab, use **Aktuelle Farben laden / Load latest colors**. The form keeps your selected changes and loads the other swatches from the server. Review the combined palette before saving again.

Database values are finite absolute instants with a stored IANA zone. New API payloads contain an explicit UTC/offset component and four-digit years. Form input is converted according to its zone. Nonexistent local times during the DST jump and ambiguous new local times during the fallback are rejected. Unchanged existing time fields retain their exact seconds and already unambiguously stored DST offsets during text-only edits.

Optional links accept only `https://` with ASCII DNS names or a complete IPv4 address and a valid optional port. Credentials, whitespace/control characters, backslashes, invalid hosts/ports and other protocols are rejected server-side and client-side. The browser opens links with `noopener noreferrer`. The platform does not fetch the destination server-side or claim to check its availability or external content.

<a id="section-calendar-api-and-permissions"></a>

## API and permissions

Additive migration created with the actually pinned Supabase CLI: `20261116080743_global_calendar_publications.sql`. Existing `global_events` rows and IDs remain; description, link, archive state and version/update metadata are added.

| RPC                                                                                     | Purpose                                                                                                                                                    |
| --------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `global_calendar_events(p_from,p_to,p_manage,p_search,p_before_at,p_before_id,p_limit)` | Authorised overlap within a bounded range; at most 100 records, `has_more` and a tuple cursor. `p_manage=true` requires current management permission/MFA. |
| `calendar_course_runs(p_from,p_to,p_after_id)` | Up to 250 published courses with authorised overlapping sessions in a window of at most 93 days. Omit the cursor on the first request, then pass `next_after` until it is null. Related metadata may be null under current access policies. |
| `manage_global_event(p_id,p_action,p_expected_version,p_request_id,p_payload)`          | Versioned/idempotent `save`, `publish`, `unpublish`, `archive`, `recover` actions. New drafts use `p_id=null`, version 0.                                  |

Public functions are invoker entry points into private implementations with an empty search path. Internal helpers are not executable by PUBLIC/anon/authenticated. Private request history has RLS and no browser table grants. Ordinary active client/participant/lecturer accounts may read only current publications. Direct table queries remain RLS-bound. A `p_manage` flag, foreign UUIDs or editable JWT user metadata grant no permissions.

Writes first lock the actor's profile `FOR SHARE`. The explicitly VOLATILE implementation then checks current roles, activation and MFA in a separate statement before acquiring request/event locks. Existing role management locks the same profile `FOR UPDATE`; an already-running role revocation therefore wins before a waiting write. There is no administrative bypass into other people's private calendars.

The audit projection adds exactly `calendar.global_save`, `calendar.global_publish`, `calendar.global_unpublish`, `calendar.global_archive`, `calendar.global_recover` and preserves the existing allowlist, including announcements. The viewer still returns only actor name, action, resource UUID and timestamp; descriptions, URLs and JSON details are not disclosed.

<a id="section-calendar-checks-and-boundaries"></a>

## Checks and boundaries

Actually executed focused checks: **11 RTL/unit cases**, **9 PostgreSQL groups** in owned temporary UUID databases and **6 generic API-surface groups**. Coverage includes more than 1,000 equal sort values, complete pages, permissions/MFA, actual concurrent CAS updates, controlled public role revocation against a waiting write, safe links, finite bounds, archive/publication workflow, private-calendar boundaries and safe audit filters. Frontend cases check preserved DE/EN/CAS drafts, lost
responses, revocation, DST and range changes without remounting the calendar.

```bash
npm --prefix frontend run test -- tests/agenda.test.ts tests/agenda-tools.test.ts
cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --test db calendar_global
cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --test db api_surface
./portal test
```

`backend/tests/api/calendar_global.rs` is authored for actual Auth/MFA/REST checks; `calendar-global.spec.ts` adds desktop/mobile, publication/draft, description/link, DE/EN, offline write prevention, dark mode and axe. These native scenarios were **not executed** during focused implementation. Their acceptance and combined PWA/persistence/CI results are documented separately by the later complete run in the relevant pull request checks.

This does not mark global-event attachments, invitations, background reminders, SMTP/push delivery, automatic publication, ICS subscriptions or private-event drag editing complete. They remain in the full master-prompt plan. Production services, real people and the public website were not changed.

<a id="section-calendar-export"></a>

<a id="section-calendar-export-personal-calendar-files"></a>

# Personal calendar files

The calendar page provides a deliberate monthly ICS download, suitable for import into calendar applications. Each click reads current authorised database records through `export_my_calendar`; it does not export stale calendar UI/query-cache data. The invoker RPC retains RLS and additionally fixes all ownership to the current active identity. No actor ID can be passed. Only confirmed, unreleased teaching sessions are included by default. Own private events require an explicit checkbox.
Administrators do not receive another person's private calendar through this endpoint.

The request has exact overlapping instant boundaries, a finite maximum of 93 days and a ceiling of 500 events. Overflow raises SQLSTATE 54000 rather than silently omitting events. The UI supports a month or an inclusive date range within it in the displayed IANA zone. The file includes event identity, title, start/end and intended zone metadata; no fees, terms, participant lists, contacts, documents or signed URLs. UTC DTSTART/DTEND preserve repeated Berlin DST instants and Brisbane times without floating-time ambiguity.
RFC 5545 text escaping and75 octet Unicode-aware folding prevent authored titles becoming additional calendar properties.

The file is a snapshot. Later cancellations/changes do not update an already imported calendar. It is not an active subscription or proof of Google/Outlook/Apple import acceptance. Files leave the portal's controls when saved/imported; the UI explains the selected calendar provider will receive their contents. No private schedule cache or service-worker rule is added. Offline export is disabled.

Verification source: `frontend/tests/agenda-tools.test.ts`, `backend/tests/db/calendar_export.rs`, `backend/tests/api/calendar_export.rs`. The first native run passed four SQL groups and three serializer tests. Current complete-command outcomes belong in the relevant pull request checks; authored API/browser cases alone are not a passed result.

<a id="section-calendar-connections"></a>

<a id="section-calendar-connections-calendar-subscriptions-and-explicit-offline-teaching-preview"></a>

# Calendar subscriptions and explicit offline teaching preview

The personal calendar now includes a read-only subscription section and an explicitly saved offline teaching preview. Both are available on desktop/mobile; the offline card remains reachable even when ordinary calendar queries are pending or failed. There is no automatic private-data caching or subscription creation.

<a id="section-calendar-connections-read-only-capability-feed"></a>

## Read-only capability feed

Each account can create up to20 calendar subscriptions. A browser generates32random bytes/64hex characters; the database retains only their SHA-256 hash. The complete provider URL exists only in the current browser session and is masked in the UI. Private personal events are excluded by default and require their own explicit checkbox. A subscription expires after90days; the user can renew/rotate or revoke it with an exact current revision. The old URL stops resolving after rotation. Creation and
immediate rotation retries use stable request identities, with changed payload/stale/revoked retries refused.

Anyone holding a feed URL has read capability for that chosen calendar scope; the UI explains this before creation. Copy it only to the intended calendar provider. The database list never returns a token/hash, and admin roles do not provide another account's subscription list or personal events. Calendar clients control refresh timing, so a provider may display an older snapshot after a cancellation until its next refresh. Revocation cannot erase calendar copies already made by a provider.

The exact public GET `/functions/v1/calendar-feed?token=…` hashes the capability, checks current active ownership/expiry/revocation and renders a bounded private UTC ICS. Before responding, it reads the permitted feed again and releases the calendar only when the served facts still match. It exports confirmed unreleased assignments only while the owner currently has a lecturer or senior-lecturer role and remains eligible under current company restrictions, plus private events only for an opted-in feed, in a finite window and maximum2000events. Revoking the lecturer role removes teaching entries without deleting the accepted assignment or invalidating an active owner's separately opted-in private feed. It includes no fees, customer contacts, private file URLs or messages. Invalid, unknown, revoked or unavailable capabilities get the same generic404.
Responses use private/no-store, no-referrer and nosniff; the handler emits no cookie or redirect. Secret query values also need the owning proxy/runtime's access-log redaction before hosted activation.

<a id="section-calendar-connections-explicit-offline-preview"></a>

## Explicit offline preview

Saving offline fetches a fresh current-account calendar snapshot online after verifying the actual Auth user. It explicitly requests no private events and whitelists only confirmed teaching titles, start/end instants and intended IANA zones. Links, contacts, private events, IDs for jobs/assignments, files, commercial figures and messages are omitted. The selected horizon is the next30days; expiry is seven days after saving. The UI shows saved time/expiry and explains that later
changes/cancellations may be missing and that this is not a current assignment confirmation. Claims and business changes still require online server confirmation.

The opt-in snapshot is stored in a separate IndexedDB record scoped to the current account. No record means no opt-in/cache; opening the page alone performs no snapshot save. Same-account reload can retain a valid snapshot. Logout/account transitions synchronously change the cache identity/generation **before Auth state is exposed**, abort requests and transactions, and queue deletion. Read/write/open callbacks check account/generation, preventing late old-account responses or pending database
opens from repopulating the next account. The delete button is available offline and can cancel a pending save. Expired/invalid/foreign snapshots are unreadable and are cleared when checked; foreground expiry also clears the displayed snapshot. Closed browsers do not promise physical background deletion at an exact wall-clock instant.

Validation and removal of an expired snapshot happen in one storage transaction, so cleanup cannot erase a newer save. The offline view hides its previous result when the account or storage state changes, including while an explicit deletion is still running.

The app shell is the Nuxt 4 SPA paired with `frontend/public/push-sw.js`. No API/private-file runtime cache is added. A cold offline page with a retained native SDK session can display only the explicitly saved own teaching snapshot when the current profile query is pending/paused or fails; the protected route outlet, announcements and tour remain unmounted. The fallback opens the snapshot directly, labels freshness timestamps with their display zone (UTC if the profile zone is unavailable), preserves each event's
recorded IANA zone and allows local deletion. It exposes no online-save or assignment action. A profile already known to be inactive or missing suppresses and clears the snapshot. Cold offline use still requires the previously installed/cached shell and a retained local authenticated session: existing SDK expiry/sign-out behavior is preserved. Seven days is the maximum snapshot age, not a promise that access survives logout or an expired session. Browser storage/device protections and
operating-system clock remain local-device boundaries.

<a id="section-calendar-connections-actual-validation"></a>

## Actual validation

Executed native PostgreSQL suite covers hash-only storage, owner/admin/peer isolation, exact create retries, private opt-in and foreign exclusion, service-only snapshots, rotation/old-token refusal, stale revision, explicit revocation, suspension and expiry. Its first run reproduced the rotation retry40001 problem; the owning unmerged migration was corrected and the same regression now passes. Nine tests with actual fake-indexeddb transactions exercise minimal whitelisting, private-event
rejection, server-verified identity, HTTP/account-switch cancellation, logout, expiry, explicit deletion, and an IDB open delayed until after account transition. Four component tests check private-default-off, confirmation-before-URL/masking, stable retries, unmount abort and offline controls. Whole TypeScript/focused ESLint (since migrated to `oxlint`/`oxfmt`) and the existing three actor-boundary/six chat regressions pass at this checkpoint.

`backend/tests/api/calendar_subscriptions.rs` is a guarded actual Auth/REST/native-HTTP fixture for unauthenticated feed GET, private/no-store/no-referrer/no-cookie headers, generic refusal, explicit private opt-in, rotation and revocation. `calendar-connected.spec.ts` exercises real desktop/mobile subscription UI, RAM-only secret display, current confirmed teaching export/minimal IndexedDB contents, offline warning/control state and logout deletion. Those authored fixtures await combined-run
execution; their existence is not a passing acceptance claim. The former Edge handler's Deno tests have been superseded by the native Rust calendar-subscription handlers. No hosted token/provider subscription or production data was created by this source checkpoint.

The cold-start regression in `frontend/e2e/` (former `tests/e2e/pwa.spec.ts`) belongs to the built-preview phase, separately from same-page offline checks. It saves a real fictional confirmed assignment online, closes the page (discarding all Vue/query memory), boots a fresh page offline through the registered service worker, checks only the whitelisted snapshot, verifies unchanged same-origin public caches, then confirms logout deletion and another signed-in account's empty cold-offline view. Five component
regressions use actual paused/error queries and IndexedDB for the fallback, known inactive/missing-profile purge, and normal online loading. Their focused checks do not replace the required canonical built-preview browser execution.

<a id="section-availability"></a>

<a id="section-availability-availability-and-blocked-periods"></a>

# Availability and blocked periods

Historical availability workflow: `/availability` now redirects to `/calendar`; the separate editor described below is not a current page.
At `/availability`, lecturers, management and administration accounts manage their own time windows. The private calendar links to this view. **Available** is a planning hint; **Unavailable** prevents new overlapping job allocations. A blocked period does not alter existing confirmed assignments: a conflicting new blocked period is rejected instead.

Windows have precise instants, an IANA time zone, a private note and an explicit management-sharing choice. Sharing is off by default. Language changes preserve the form draft. Nonexistent or ambiguous local DST times are not silently normalised; when time fields remain unchanged during an edit, the original seconds and already determined offsets are preserved.

<a id="section-availability-privacy-and-management"></a>

## Privacy and management

Even administrators cannot read other people's windows or notes directly from the table. The own-record RLS policy uses the current active account. The separate management view requires `availability.read_shared` and verified MFA. It returns only explicitly shared periods, status, time zone and the display name of a still-active lecturer account. It reads neither private appointments nor private notes. Withdrawing sharing affects subsequent server requests; the view offers an explicit refresh
action.

The interface limits a view to 93 local calendar days and returns at most 500 own or 1,000 shared windows. Server-side time bounds are also finite and limited; a small UTC allowance accommodates the DST fallback. The own-record API additionally allows up to 366 days per request. Availability is not a binding course commitment; only the existing atomic job claim confirms an assignment.

<a id="section-availability-transactions-and-preserved-history"></a>

## Transactions and preserved history

The additive migration `20261115210134_lecturer_availability.sql` follows the introduction of released historical allocations. Availability changes and active allocations use exactly the same lock order as job claims: the profile row with `FOR SHARE`, followed by the existing user-specific transaction advisory lock. Upgrading to `FOR UPDATE` within allocation would risk a deadlock and is avoided.

A new allocation trigger rejects overlapping **Unavailable** windows with `23P01`. The existing claim error path therefore rolls back the entire multi-day block, including earlier partial allocations. Conversely, the window trigger rejects blocked periods over confirmed, unreleased allocations. Cancelled and released intervals remain in history and do not block a new period. A release exits the trigger before new profile locks and adds no occupied time. Private calendar appointments are neither
duplicated nor converted.

Creation uses a UUID retained in the form. An identical retry after a lost response does not create a second record. Editing and removal check a version number; foreign identifiers, stale changes and existing sessions of suspended accounts remain rejected. There is no optimistic booking confirmation.

<a id="section-availability-api-and-tests"></a>

## API and tests

- `my_availability(p_from, p_to)` reads only the actor's own windows.
- `shared_availability(p_from, p_to)` returns the reduced opt-in management projection.
- `save_lecturer_availability(p_id, p_payload, p_version)` creates with version `0` or edits an observed version. The payload contains only `kind`, explicitly offset `starts_at`/`ends_at`, `time_zone`, `notes` and `share_with_management`.
- `remove_lecturer_availability(p_id, p_version)` removes the actor's own observed version.

Public RPCs are invoker functions; privileged operations are in the private schema with an empty search path and explicit execution grants. Direct client write grants are not provided.

Eight actual temporary PostgreSQL test groups include concurrent job claiming against blocked-period creation, rollback of a multi-day block that fails only at its final session, adjacent intervals, cancellation history, MFA/foreign-access/note protection, versions, retries and suspension with existing tokens. Component and date tests add DST, exact unchanged instants, draft preservation and actual pending save responses. `backend/tests/api/availability.rs` and `frontend/e2e/` (former `tests/e2e/availability.spec.ts`)
are intended for the isolated complete command; claim actual native/API/browser acceptance only from the relevant pull request checks.

<a id="section-taxonomy"></a>

<a id="section-taxonomy-shared-topic-and-tool-catalogue"></a>

# Shared topic and tool catalogue

The catalogue at `/topics` connects the same topic identifiers to profile expertise, course templates and job requirements. The three kinds are topic, tool and programming language; spoken profile languages remain a separate field. Entries have German and English labels and descriptions, up to 20 search aliases and an optional parent. Related course templates appear only when the current account may actually read them; links open the existing template details.

Active authenticated accounts can search and read. Search covers both labels and aliases, treats search characters literally and returns at most 500 entries. The interface waits 200 ms after text input and aborts superseded requests. Actor-bound query keys prevent reuse of another account's catalogue cache. The parent selector reads active catalogue labels in pages, including entries past the first 500 results. It keeps the saved parent visible while filtering choices.

<a id="section-taxonomy-management-and-history"></a>

## Management and history

`taxonomy.manage` is assigned to the `admin` and `management` roles. Changes require this current database permission. The browser uses the reviewed operations to save changes. The topics relation has no direct write grants for signed-in accounts.

Creation and editing use the complete form data. Changes and archive transitions check the observed version number; stale edits cannot overwrite newer information. The form draft remains visible on conflict. The explicit **Reload current version** action reloads data and closes the draft; the current version can then be opened. An error or pending request is never displayed as a successful save.

A short global write lock on the small catalogue prevents two apparently valid concurrent parent moves from jointly creating a cycle. Self-references and descendants as parents are rejected. The migration validates existing hierarchies and aborts atomically for legacy cycles; it does not rewrite historical relationships.

Archiving preserves the identifier, existing course/job links and existing expertise with verification status and expiry. Active children must be archived first. New associations of an archived entry are blocked at the database boundary for profile expertise, course templates and jobs. Restoration requires an active parent. Archiving is not a confidentiality level: existing references may continue displaying their label.

<a id="section-taxonomy-api-and-checks"></a>

## API and checks

Public functions are invoker-only entry points into restricted private functions with an empty search path and explicit execution grants:

- `taxonomy_catalogue(p_search, p_kind, p_include_archived)` returns catalogue entries and permitted course templates. Archived search results require management permission.
- `save_taxonomy_topic(p_id, p_payload, p_version)` creates with `p_id = null` and version `0`, or updates an observed active version.
- `set_taxonomy_topic_archived(p_id, p_archived, p_version)` archives or restores an observed version.

Sources are in `frontend/shared/operations/taxonomy.ts` and `frontend/app/lib/topics.ts`, with the additive migration `20261115203718_taxonomy_catalogue_management.sql`. Existing migrations are not replaced. The meaning and scope of database permissions are documented in [ARCHITECTURE](CONTRIBUTING.md).

Focused checks:

```bash
npm --prefix frontend run test -- tests/operations.test.ts
cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --test db taxonomy
```

The SQL check creates and removes only its own temporary databases inside the local test container. Ten actual PostgreSQL groups cover MFA/roles, structured validation, literal search, opposing concurrent parent changes, course/participant access and revocation, legacy qualifications, stale versions, all three archived-association boundaries and atomic refusal of an invalid legacy hierarchy. An actually failing test found the original UPDATE name-resolution defect; acceptance checks passed only
after its correction.

`backend/tests/api/taxonomy.rs` adds actual Auth, TOTP and REST checks in the explicitly isolated combined project. `frontend/e2e/` (former `tests/e2e/taxonomy.spec.ts`) contains real desktop/mobile journeys covering DE/EN draft preservation, archive/restore, a read-only account, offline operation and axe. These checks must run only through the isolated complete command. An authored browser/API test alone is not a passed run; actual acceptance status is in the relevant pull request checks.

<a id="section-profiles-reviews"></a>

<a id="section-profiles-reviews-profiles-personal-labels-course-history-and-reviews"></a>

# Profiles, personal labels, course history and reviews

This module is an intentional internal staff directory with resource-scoped client/participant visibility, not an anonymous public directory. It supplies actual JSON RPC APIs and connected Nuxt/Vue routes. All actors need an active account; role information is read from trusted database rows.

In **Mein Profil / My profile**, choose **Profil bearbeiten / Edit profile** to jump to the form for your display name, phone, time zone and biographies. Keyboard focus moves to the form heading. Press Tab to reach the display name.

<a id="section-profiles-reviews-api-contract"></a>

## API contract

| RPC                       | Parameters and result                                                                                                                                                                                                                                                    |
| ------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `people_directory`        | Optional `p_search` (100 chars), `p_label` (40 chars), `p_topic_id` UUID. Returns up to 200 safe profile summaries with authored biography, country/languages/labels/topics and permission-scoped average/count.                                                         |
| `person_profile`          | `p_user_id`. Returns the permitted profile, self-reported experience, approved teaching minutes and `can_moderate`. No email, phone, CV, rates or financial fields.                                                                                                      |
| `profile_courses`         | `p_user_id`. Returns confirmed taught course blocks grouped by actual assignment instants: `current`, `upcoming`, `past`, with course ID/title/timezone/topic IDs and `can_open` matching full-course read permission. No rates, terms or private customer contact data. |
| `own_profile_details`     | No parameters. Returns own country/languages/teaching experience/labels.                                                                                                                                                                                                 |
| `save_profile_details`    | `p_payload` containing the complete replacement of country/languages/teaching_experience/labels. Labels: at most 20 × 40 chars; languages: 15 × 50. Caller identity always comes from Auth; unknown fields reject.                                                       |
| `enrolment_candidates`    | Management capability + MFA; up to 500 active eligible participant and administrator names/IDs.                                                                                                                                                                                |
| `course_enrolments`       | `p_course_run_id`; management + MFA. Safe names/statuses for that run.                                                                                                                                                                                                   |
| `manage_course_enrolment` | `p_course_run_id`, `p_user_id`, `p_status` (`enrolled`, `completed`, `removed`). Management + MFA; completed requires an actually ended course. Audits every change.                                                                                                     |
| `reviewable_courses`      | Own completed attendance only, actual assigned lecturers, no self-review. Includes own existing versioned review for editing.                                                                                                                                            |
| `submit_course_review`    | `p_course_run_id`, `p_lecturer_id`, `p_rating` (integer 1–5), `p_comment` (2000 chars), `p_version` (0 for new). Returns review UUID; stale/concurrent versions reject.                                                                                                  |
| `delete_course_review`    | `p_review_id`, `p_version`. Author-owned versioned tombstone clears authored comment and removes it from profile views.                                                                                                                                                  |
| `lecturer_reviews`        | `p_user_id`; up to 100 recent review projections under resource authorisation. Other lecturers/clients do not receive reviewer IDs or names. Author/moderator can see own/relevant moderation status.                                                                    |
| `moderate_course_review`  | `p_review_id`, `p_hidden`, `p_reason` (mandatory, max 1000). `reviews.manage` + MFA; audited hide/restore. Authors cannot unhide by editing or withdrawing/re-submitting.                                                                                                |

These public functions are SECURITY INVOKER wrappers around narrowly permissioned private implementations with an empty search path. Direct writes to profile detail, attendance and review tables are denied. Every exposed new table has RLS. Details table is owner-only; the directory is the deliberate minimal sharing boundary. Detailed reviewer table rows are restricted to the author or an authorised MFA moderator.

<a id="section-profiles-reviews-visibility-and-data-integrity"></a>

## Visibility and data integrity

Staff can read basic directory profiles. Course and review history is limited to the lecturer, explicitly authorised staff, current company members reading their own assignments, and participants reading the history of their active or completed courses. Ordinary lecturer accounts do not receive another lecturer’s qualification topics in a profile or topic-filtered search. A lecturer can see their own topics, and authorised qualification reviewers retain access.

The company lecturer directory lists active lecturers and opens a limited profile with shareable verified qualifications and confirmed career teaching time. Individual anonymised ratings are scoped to courses in that company’s current memberships. Profile contact information, qualification files, other company work and reviewer details stay protected. Revocation removes membership-based access on the next read. Actual enrolment, course completion, assigned lecturer and no-self-review rules still govern review submission.

Profile labels are authored descriptions, never verified qualifications, permissions or role grants. Actual topic verification remains separately managed. Ratings are one per course/lecturer/reviewer, serialize concurrent creation, and use optimistic versions. Public average/count calculations use the same authorisation and exclude withdrawn, moderated or non-completed-enrolment records. Reviewer identity remains omitted from ordinary projections. Comments render as text, including literal
code/HTML characters.

Course detail URLs `/courses?run=<id>` open the real authorised course dialog and management enrolment controls. Profile course links use this actual route only when the actor may open full course details; otherwise the permitted minimal history remains text. Closing the dialog clears its URL selection. `/people`, `/people/:id`, `/my-reviews` and the own-profile details widget are central integration points. The profile direct-message action appears only for a contact returned by the actual chat
contact API.

<a id="section-profiles-reviews-executed-evidence"></a>

## Executed evidence

- `cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --test db profiles`: **14 real disposable PostgreSQL checks passed**, replaying the complete migration set. Covers labels/limits, profile privacy, real current/upcoming/past blocks, client scope, mandatory MFA, explicit completed attendance, no self/fake/cross-course review, concurrent creation, anonymisation, stale versions, moderation, revocation, withdrawal/recovery and suspension/anonymous denial.
- Two label-boundary unit checks passed; feature formatting, ESLint (since migrated to `oxlint`/`oxfmt`) and current integrated TypeScript passed.
- `backend/tests/api/profiles.rs`: **passed in the isolated canonical run `m3-test-04`**, using actual Auth/TOTP/REST. Covers persisted labels and safe directory, completed-course enrolment, restricted history, author-versioned anonymous reviews, MFA moderation, cross-participant denial and immediate revocation/suspension with existing sessions.
- `frontend/e2e/people.spec.ts`: **passed on desktop Chromium (11.6 s) and mobile Chromium (10.7 s) in `m3-test-04`**. The actual browser journey saved/reloaded own details, searched and filtered the directory, opened and closed the authorised course deep link, enrolled a completed participant through an MFA management session, submitted a real review, verified anonymous escaped output, moderated the review, and verified its removal from the lecturer view and moderation notice for its author. Each
  actor uses an independent browser context.
- Profile and participant-review pages passed the configured axe WCAG 2 A/AA, 2.1 AA and 2.2 AA checks and horizontal-overflow assertions on both browser targets. Desktop/mobile profile screenshots were visually inspected: readable stacked/mobile and two-column/desktop layouts, visible labels/course periods, anonymous rating and literal escaped HTML. These automated checks do not establish every accessibility requirement or real-device acceptance.
- The complete canonical command passed all 46 application browser scenarios and two built-PWA scenarios, then cleaned up the isolated services. Local report and screenshots: `.local/tests/b1c83645/RESULT.txt` and `.local/tests/b1c83645/screenshots/*-person-profile.png`.

No production records, real attendance or real learner evaluations were used. QA results owns the final integrated outcome and remaining acceptance. Course participants remain optional: no enrolment is created merely because someone has a participant role.

<a id="section-qualifications"></a>

<a id="section-qualifications-qualification-evidence-and-verification"></a>

# Qualification evidence and verification

The M8 source adds explicit sharing of a **specific own certificate version for a selected topic** to the existing manual management attestation. The evidence picker searches server-side with actual page cursors (20 entries, at most 50). Upload remains in the existing private file pipeline with byte-format validation. A file, upload or sharing grant alone does not verify a qualification.

In your own profile, select a topic, choose a clean certificate version, confirm the sharing text and save. Management opens the evidence/review-history view for that topic, downloads exactly that version if needed and confirms verification with an optional future UTC expiry. The existing manual review path remains available. A new upload/file replacement does not change an existing sharing grant. Replacing or withdrawing evidence changes neither an existing verification nor accepted
assignments. A professionally required revocation is an explicit management decision; its validity continues to affect future claims through the final course end.

<a id="section-qualifications-permissions-and-file-versions"></a>

## Permissions and file versions

`qualifications.verify` with current MFA authorises the targeted evidence workflow, no longer blanket reading of other people's certificates. The new Files action `qualification_evidence_download` requires the current binding ID. It checks permission, owner, personal certificate type, clean exact version, size and SHA-256 before downloading. Before sending the file, it rechecks the sharing grant after Storage retrieval and after recording the download receipt. It creates neither general document/version rights nor a reusable Storage URL. Revocation or an error
hides cached evidence details in the interface; private files are not retained offline.

Existing separate permissions remain: `users.manage` with MFA can still read other people's CVs; contract/finance permissions retain their previous scope. The qualification feature adds no CV, contract or invoice access. Management and administration can upload a certificate for an active subordinate lecturer when their current permissions allow it. The selected lecturer owns the file. The uploader can consult that file while their delegated authority remains active. Other private certificates remain available to reviewers only through an explicit topic share.

Withdrawal, replacement, document archiving or removal of a topic ends the former evidence download grant. Adding a topic again does not restore an old grant. Review history contains decision/basis and events; a historical entry grants no historical download access. Existing verifications are not assigned invented retrospective history.

<a id="section-qualifications-database-and-apis"></a>

## Database and APIs

New CLI migration: `20261116080746_qualification_evidence_and_attestation_history.sql`. Existing migrations remain unchanged. Private tables `qualification_states`, `qualification_evidence`, `qualification_events` and `qualification_requests` have RLS and no browser table grants. Current topic selections remain in `lecturer_topics`; the new core does not alter underlying job claims, accepted terms or calendar allocations.

| RPC                              | Contract                                                                                             |
| -------------------------------- | ---------------------------------------------------------------------------------------------------- |
| `own_qualification_certificates` | Only own clean personal certificate versions, literal search and a bounded cursor.                   |
| `qualification_review`           | Current topic state, CAS version and only currently shared version metadata.                         |
| `save_qualification_evidence`    | Own explicit binding; `p_version_id=null` withdraws access; CAS and request ID required.             |
| `attest_qualification`           | Current management permission/MFA, CAS/request ID, optional exact current binding.                   |
| `verify_lecturer_topic`          | Unchanged legacy signature; delegates manual attestation to the same internal decision/history core. |
| `qualification_history`          | Bounded history with a cursor for the owner or a currently authorised reviewer.                      |
| `qualification_evidence_access`  | Current narrowly scoped version for the authenticated download adapter, never a storage path.        |

Mutations first lock the active acting profile, then check its current role/permission. Role management and suspension use the same profile lock. Waiting calls cannot bypass an already committed role revocation with an old JWT. Topic/CAS state and evidence are then locked consistently. Reusing a request ID with a changed payload is rejected; confirmed retries write no additional decision and return the **currently sanitised state**, excluding revoked private metadata. At most 30 new changes per
actor/minute; retries consume no second change.

History is immutable to browsers. Only privileged server-side cleanup can delete it: owner/account deletion cascades own private data, deleting a reviewer account removes its personal reference, and server-side version purge removes affected evidence references and their events. Normal startup, profile changes, soft archiving and the UI perform no such purge. This controlled boundary also supports existing UUID-scoped test-fixture cleanup; it is not a delivered retention interface.

<a id="section-qualifications-verification-and-boundaries"></a>

## Verification and boundaries

Focused executable checks:

```bash
cargo test --locked --manifest-path backend/Cargo.toml --test db qualifications
cargo test --locked --manifest-path backend/Cargo.toml -p luminovia-workers --lib file_download
npm --prefix frontend run test -- tests/people-details.test.ts tests/people-directory.test.ts
```

Executed in the M8 working source: **16 actual PostgreSQL groups**, **22 component cases** (16 new and six People cases), **four Edge download tests**, Edge typecheck/lint (since superseded by native Rust checks), TypeScript and scoped ESLint (since migrated to `oxlint`/`oxfmt`) passed. All six API-surface groups also passed after actual replay of the current migrations.

SQL cases use an owned random temporary database in the authorised local scratch container. They check actual lock barriers for role revocation through both old and new decision paths, CAS/retry/rollback, only explicitly shared versions, topic removal, MFA and controlled cleanup. Edge tests exercise the actual download logic, including version/hash/owner mismatches and withdrawal during object retrieval. Component cases check explicit consent, lost responses, expiry, cache disposal and targeted
queries.

`backend/tests/api/qualifications.rs` and `frontend/e2e/` (former `tests/e2e/qualifications.spec.ts`) are intended for the canonical isolated `./portal test` environment. Their existence is not yet executed Auth/upload/browser evidence. Root documents complete native acceptance after the actual run. No external issuer authenticity check, signature validation, automatic email or legal-compliance certification is claimed.

<a id="section-qualification-passport"></a>

<a id="section-qualification-passport-personal-qualification-passport"></a>

# Personal qualification passport

The own profile offers an explicit German/English PDF download for an active lecturer account (including the existing administrator teaching access). The export reads only the current authenticated subject. It has no subject-ID parameter, management export mode, public link, automatic sharing or certificate-byte attachment.

The structured projection lists selected expertise with separate verified, unverified and expired states. Current certificate availability is independent of the last recorded attestation basis/date and exact historical evidence hash. A withdrawn binding does not silently revoke an existing qualification decision. Legacy verified rows without recorded attestation history state that the date/basis is unknown. No education history, certificate status or new verification is invented. Optional
country, language and teaching-experience fields remain explicitly labelled unverified self-declarations; contact details, CV contents, private storage paths, contracts and fees are excluded.

`own_qualification_passport(p_locale,p_as_of)` uses the actual current active lecturer identity, an empty private search path and restricted execution grants. The new additive migration leaves all earlier source bytes unchanged. Its bounded timestamp labels the snapshot; current expiry is evaluated against server time. The protected document gateway creates one server timestamp for both reads, renders reviewed fields using the existing pinned Unicode PDF/font runtime, then checks actual Auth and
exact facts again. Changed qualifications, evidence availability, exported profile facts or access prevent byte release. The SHA-256 fact hash is a reproducibility/integrity reference, not a signature or external certification. Download responses are private/no-store; browser unmount/account change aborts late downloads and Blob URLs are revoked by the existing shared downloader.

The export supports at most 250 selected expertise records and returns an explicit error instead of silently truncating them. Unsupported font characters are reported to the user. It does not cache private PDF responses for offline use.

Focused evidence: five actual isolated PostgreSQL groups cover states, hashes, legacy provenance, owner/admin/participant boundaries, withdrawal, rejected proof and suspension; four component checks cover explicit consent, DE/EN, offline refusal and abort. Thirteen Edge checks include the actual deterministic Unicode PDF renderer and long-report pagination. Fictional German/English PDFs were rendered and both languages' pages visually inspected for clipping, margins and legibility; English text
was also extracted and checked. The guarded Auth/REST/Edge API and browser download scenarios are authored separately and require execution in the canonical combined acceptance before claiming a native end-to-end pass.

<a id="section-profile-avatars"></a>

<a id="section-profile-avatars-profile-pictures-and-their-permission-boundary"></a>

# Profile pictures and their permission boundary

Avatar upload uses the private document pipeline. Every installation verifies PNG structure and integrity before publication. It does not publish pictures on the internet or make a personal-document bucket readable to peers. Original teaching materials and unrelated local pictures are not imported.

<a id="section-profile-avatars-data-and-api"></a>

## Data and API

- `profile_avatars` stores one selected immutable `document_versions.id` for each user. Its direct RLS grants only the active owner a read; clients do not directly write selections. The version foreign key is indexed.
- `set_profile_avatar(p_version_id uuid default null)` selects an owned, clean, nonarchived personal document of kind `avatar`, or removes the current selection when passed null. Metadata, bytes and ownership remain separate. Repeating the same selection does not create another audit event. A failed new upload leaves the previous selection unchanged.
- `profile_avatar(p_user_id uuid)` returns only `{version_id, updated_at}` or null for a permitted profile with no available image. It reuses `private.can_read_person`: current staff peers see intentional staff profiles; clients and enrolled learners see only their actual assigned teacher. Existing private contact/evidence/contract/calendar/DM boundaries remain intact. Suspended actors or inaccessible people receive a permission error.
- `POST /functions/v1/files` with JSON `{ "action": "avatar", "user_id": "…", "version_id": "…" }` uses the caller's actual Auth identity, active account and selected-profile RPC. The optional version binds bytes to the browser's selected image; the server rejects stale versions before metadata or Storage reads and confirms the returned version in `X-Avatar-Version`. Older callers may omit the version and receive the current permitted clean selection. Current visibility and selection are rechecked after Storage before returning PNG bytes. Headers include `no-store, private`, `nosniff`, no-referrer and a restrictive content policy. No public/signed URL is produced. Generic `action: download` retains its existing personal-document rules,
  including for administrators.

<a id="section-profile-avatars-image-safety-and-privacy"></a>

## Image safety and privacy

The profile editor accepts PNG/JPEG/WebP input up to 10 MiB, checks encoded dimensions before browser decoding (edge ≤8192 and ≤16 million pixels), centre-crops a square, resizes to at most 512 px and creates a new PNG. Original filenames, EXIF/GPS data, comments and compressed colour-profile metadata are not copied. This is a normal rasterisation step; it is not a promise to remove information visibly present in the image itself.

API callers upload this **canonical PNG** through the normal multipart document endpoint with `scope=personal`, `kind=avatar`, a fresh `client_id` and file field. The stored output is ≤2 MiB, ≤512 px per edge, 8-bit RGB/RGBA, noninterlaced PNG. The server validates PNG signature, CRCs, chunk order, complete bounded zlib scanlines/filter bytes and permits only image data, colour intent and pixel-density chunks. It rejects textual/EXIF/ICC chunks, oversized images, malformed/truncated/trailing
data and inflation bombs. Database guards independently enforce personal ownership, canonical MIME and byte-size limits; the gateway holds bytes in private quarantine and verifies the stored bytes. The upload gateway publishes only structurally valid, size-bounded PNG bytes. Original general-file formats and access rules are unchanged.

Replacement selects a new exact format-validated version. Selecting another image or removing it does not silently delete retained old private document objects; retention/purge remains the documented platform follow-up. Archiving a selected underlying image makes the picture unavailable. Ordinary readers cannot request old avatar versions through the picture action.

<a id="section-profile-avatars-browser-lifecycle-and-design"></a>

## Browser lifecycle and design

The same `Avatar` component appears in the navigation, lecturer directory, lecturer profile and own profile editor. Initials provide a readable branded fallback when no image is selected, retrieval is denied/unavailable, or the browser is offline. Queries include both actor and target identity and are memory-only with zero idle retention. Picture responses are not service-worker cached. Every object URL is revoked on version/identity changes, offline transition or unmount; a late previous-actor
response cannot replace the current image. Current metadata is periodically/refocus revalidated, while the gateway authorises every new byte request. Previously viewed pixels cannot be retrospectively erased from another device.

The editor explains centre crop/visibility, offers accessible file-picker/removal controls, reports actual format-validation/save status and handles invalid images without false success. German/English and light/dark use existing brand tokens. The shell additionally now catches rejected sign-out SDK promises; failures preserve the current workspace/query cache and allow retry, while pending state prevents duplicate submission and success waits for server acknowledgement.

<a id="section-profile-avatars-executed-evidence-and-acceptance"></a>

## Executed evidence and acceptance

Incremental checks passed: 10 real disposable PostgreSQL cases; native Rust worker PNG/gateway-boundary tests under `backend/crates/luminovia-workers/src/worker/` (replacing the former Deno tests); 8 Vitest cases (3 shell logout, 2 source-dimension and 3 Blob-lifecycle/offline cases); targeted ESLint (since migrated to `oxlint`/`oxfmt`) and the complete current TypeScript check. Gateway units explicitly verify replacement/removal or membership revocation during Storage retrieval denies the old response. The PostgreSQL fixtures explicitly do not claim real bytes or Auth; separate actual
API and browser suites cover those boundaries.

The following integration suites passed in the canonical guarded `./portal test` project and cannot mutate normal development:

- `backend/tests/api/avatars.rs` uses the shared actual Auth/MFA fixture/cleanup helper, real PNG/format-validation/private Storage/hash bytes, invalid-format/metadata/dimensions, generic download/Storage/signed-URL denial, separate client/enrolment visibility/revocation, replacement/removal and suspension.
- `frontend/e2e/` (former `tests/e2e/avatars.spec.ts`) uses actual distinct browser identities, real JPEG input containing fictional source metadata, browser crop/resize, validate/save/reload, exact clean PNG/no EXIF, safe invalid-source retention, permitted peer display, removal, English/dark axe/overflow checks and fictional screenshots.

Complete local acceptance is recorded below. Physical-device image picking, browser implementations beyond the tested engine and deployed hosting/security remain separate acceptance gates. See the relevant pull request checks for the exact submitted-revision CI and broader product evidence.

<a id="section-profile-avatars-m4-02-integration-checkpoint"></a>

### M4-02 integration checkpoint

The canonical `./portal test` run `6bb8adbe` passed the actual avatar API suite with real Auth/MFA, format validation, private Storage/hash/bytes and scoped revocation/cleanup. Both full avatar browser journeys passed: desktop 4.9 seconds and mobile 5.2 seconds, including actual source EXIF, 512 px crop/rasterisation, validate/save/reload, peer visibility, metadata stripping, malformed-source retention, removal and English/dark axe/overflow assertions. Their retained fictional screenshots were visually
inspected for readable controls, helper/error text and layout. The blue circle is an intentionally flat-colour image fixture, not an absent picture.

That whole invocation failed two pre-existing global-offline browser cases because the avatar editor unnecessarily repeated the application-wide offline status. The duplicate local notice and unused translation were removed; controls still disable offline and the global connection banner remains the single source for connectivity feedback. A new focused regression and the other avatar/shell source checks passed 8/8. The unchanged actual global-offline browser regression and the complete
build/PWA/cleanup gates await the next canonical invocation; no complete passing command is inferred from this partial checkpoint.

<a id="section-profile-avatars-m4-03-final-local-acceptance"></a>

### M4-03 final local acceptance

The complete canonical command passed in `.local/tests/0260b044/RESULT.txt`, completed at 2026-11-15T16:43:20.241Z (16 November Australia/Brisbane). It repeated the actual avatar API/SQL/Edge checks and passed both avatar browser journeys: desktop 5.0 seconds and mobile 5.1 seconds. The unchanged global-profile offline regression passed on both layouts at 2.4 seconds each after removing the redundant notice. All 52 application browser workflows, the production build and both built-PWA checks
passed, followed by owned-project cleanup. The final desktop profile screenshot was visually reviewed again; the prior mobile review and unchanged avatar layout remain consistent with the passing final mobile assertions.

This establishes the tested local workflow and permission boundaries, not a claim that every production platform or every possible failure has been certified. No further avatar application/test source changed after this accepted snapshot. GitHub integration and release status belong to the root delivery record.

Combined hosting/application acceptance also passed in canonical04 (`4c7c897`,17:31 UTC, exit 0): all new feature SQL/API/desktop/mobile journeys plus the full regression suite. See the relevant pull request checks. This is local acceptance; the M4 hosted migration review remains a separate gate.

<a id="section-staff-contact-visibility"></a>

# Voluntary contact sharing within the teaching team

At `/profile`, each active team account can independently share its saved email address and telephone number on its internal team profile. Both choices are off by default. The preview shows the values actually saved in Auth and the personal profile; an unsaved telephone draft is not confirmed as the shared value. The setting persists after a reload. The contact profile offers safe email and telephone actions when the saved value is suitable.

The existing `people_directory` and `person_profile` projections retain their previous scope without an email address or telephone number. A separate, narrowly scoped `person_contact(p_user_id)` function checks the active account identity, both people's current trusted team roles, profile access and the target person's explicit sharing choices on every request. Client-only and participant-only accounts do not receive staff contact details even when they can access a course profile.
Administrative rank does not bypass consent. Existing separate account-management permissions remain in effect; the profile interface explains this boundary.

Preferences are stored in `private.staff_contact_visibility`, protected by RLS without direct browser grants. `contact_visibility_preferences()` reads only the current user's settings. `save_contact_visibility_preferences(p_payload,p_expected_version)` accepts only two Boolean choices and the matching version; the user's identity and contact details come from the server. A stale or concurrent save cannot overwrite a newer version. A conflict preserves the draft and offers an explicit reload.
Non-team accounts cannot enable sharing.

Shared contact details are read from the current saved sources on each request, rather than maintained as a directory copy. Disabling sharing, losing a role or suspending an account prevents subsequent disclosure. Information already read by another person cannot be recalled. The interface revalidates normally stale data on focus or reconnect; an open profile requires a reload to show a visibility change immediately. A failed access check does not display retained contact details. New query keys
contain both account identities, and the existing authentication boundary clears the private cache when accounts change.

Contact values are rendered as text. Email links encode the complete address so its characters cannot inject additional mail headers. Telephone links accept only simple phone numbers and typical separators; executable or parameterized content is not linked. No message is sent and no call is made automatically.

## Focused checks performed on 16 November 2026

- Eight isolated PostgreSQL test groups passed: private defaults, active team roles, exactly selected fields, client/participant/administrator boundaries, real concurrent version conflicts, manipulated input, current stored values, unchanged minimal profiles, revocation, role loss and suspension.
- Five component tests passed: safe contact actions, confirmed saving without a foreign browser-supplied ID, conflict with explicit reload, hiding retained values after denied access, hostile values and DE/EN switching.
- `backend/tests/api/staff_contact.rs` and `frontend/e2e/` (former `tests/e2e/staff-contact.spec.ts`) were created for the canonical disposable full test run. They count as passed only after actual execution; the relevant pull request checks record integrated results.

```bash
cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --test db staff_contact
npm --prefix frontend run test -- tests/profile.test.ts
```

No real contact details, production records or email credentials were used.

<a id="section-chat"></a>

<a id="section-chat-chat-structured-mentions-and-group-moderation"></a>

# Chat, structured mentions and group moderation

This extends the existing member-only chat described in CHAT_SECURITY.md.
It uses the same PostgreSQL, Auth, Realtime, authenticated file gateway and in-app inbox.
No separate application server or external notification service is introduced.

<a id="section-chat-connected-user-flow"></a>

## Connected user flow

- Open an authorized person's profile and select **Nachricht / Message**. The
  existing `/chats?contact=<user-id>` route calls `create_dm` and replaces the
  destination only after the server confirms the room. This path is retained.
- In a conversation, **Personen erwähnen / Mention people** loads that room's
  current eligible members on demand. Select up to 20 people. Typed `@names`
  remain ordinary text and do not notify guessed recipients. Names render as
  escaped text in the selection and the committed message.
- Drafts retain text, selected recipients and retry identity after an uncertain
  response. A changed body, attachment or recipient list creates a new operation.
- Drop one file onto the composer or use the keyboard-accessible file picker.
  Both use the existing room-scoped upload-validation/progress pipeline. Sending is
  disabled until a format-validated upload is confirmed. Rejected uploads are not attached;
  multiple-file drops are rejected without starting an upload.
- Group message deletion controls appear only when the authorized history API
  reports the actor may moderate that room. A confirmation explains the retained
  deletion notice and audit history. The existing `delete_message` API remains
  authoritative. Group membership does not grant access to another private DM.

<a id="section-chat-persistence-and-public-apis"></a>

## Persistence and public APIs

Migration `20261116080730_chat_structured_mentions.sql` is additive. All earlier
delivered migrations stay unchanged.

| API                                                                                            | Contract                                                                                                                                            |
| ---------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| `chat_mention_candidates(p_room_id)`                                                           | Current active, role-eligible room members, excluding the caller; unauthorized rooms are denied.                                                    |
| `send_message_with_mentions(p_room_id,p_body,p_client_id,p_document_id,p_mention_ids)`         | Atomic message, whole selected recipient list, first-mention notices and idempotency record; returns confirmed message UUID.                        |
| `edit_message_with_mentions(p_message_id,p_body,p_expected_version,p_client_id,p_mention_ids)` | Sender-only, current membership, existing 15 minute window, bounded rate, expected content version and exact retry binding; returns `{id,version}`. |
| `chat_messages_with_mentions(...)`                                                             | Same bounded cursor/search parameters as `chat_messages`, with `content_version`, current authorized `mentions` and `can_moderate`.                 |
| `chat_history_page(p_room_id,p_before_at,p_before_id,p_search)`                                 | Up to 40 authorised messages in descending creation-time and ID order. Includes current reply previews in the same response. A reply is null when its parent is no longer visible. |
| `chat_history_context(p_room_id,p_message_id)` | Reads an exact visible message with up to seven preceding authorised messages. Requires current room access. A missing, hidden or deleted target in an accessible room returns null. |

Existing `send_message`, `edit_message`, `chat_messages`, reactions, reads, mute,
membership and deletion APIs remain supported for existing headless consumers.
The UI uses the additive structured APIs; it does not implement authorization in
browser metadata. Existing send limits, clean-attachment checks and membership
locks also apply to structured sends. Structured operations allow at most 20 unique,
non-null recipients and reject self, foreign, removed or role-ineligible targets.

The directory refreshes authorized rooms independently of personal pins and
archives. Preferences refresh every 30 seconds while the directory is visible,
and changes made in this session refresh preferences immediately. A delayed or
failed preference read cannot prevent the directory from discarding rooms that
are no longer authorized. History refreshes after joining or rejoining Realtime. After a reaction, only the room's conversation refreshes because reactions do not change its preview or unread count.
Leaving a room or replacing a message search cancels its in-flight history and
reply-preview requests. Polling still revalidates the authorized history and
catches changes that do not emit a subscribed event.

`messages.content_version` increases on text/edit/deletion changes, including old
API edits. Private content-version records own immutable mention-version rows.
An old API edit creates a new current version with no structured mentions rather
than silently retaining recipient data from an earlier body. New edits preserve
exact operation results for retries and reject stale revisions with40001.

The private operation ledger binds caller, request key and exact normalized
parameters. Reusing an old plain-send key for a structured send is rejected.
These private records contain retry parameters and are not exposed through REST,
administrative audit projections, chat history or an administrator-wide bypass.
They follow the existing retained message-revision policy; tombstones are not a
claim that every historical private byte has been purged.

<a id="section-chat-notification-semantics"></a>

## Notification semantics

Mentions reuse **one** existing `chat_message` notification per recipient and
message UUID. No new notification kind or separate duplicate counter exists.

The first ever committed structured mention of a recipient for a given message
inserts the notice or renews the same row to unread with a fresh timestamp. This
also works when an ordinary notice for that message was already read. Explicit
mentions can override that room's mute, while the recipient's global chat
category preference and optional notification filters still apply. PostgreSQL's
BEFORE INSERT filter runs before the conflict update, including renewal.

Private version history proves whether the recipient has ever been mentioned.
The same request retry, subsequent text edits with the same recipient and
remove/re-add cycles do not renew the notice again. Mentioning while chat notices
are disabled still records the mention; enabling notices later does not turn a
remove/re-add into retroactive delivery.

After member removal, suspension, role loss or deletion, current API permission
checks and the existing inbox target resolver redact destinations/content as
appropriate. The history projection does not expose removed members through a
stale mention list. A standard administrator cannot inspect private mention
history or read another person's DM. No real email, push, typing or presence
delivery is claimed by this module.

<a id="section-chat-actual-verification-and-remaining-acceptance"></a>

## Actual verification and remaining acceptance

Focused local evidence during implementation:

- 11 real PostgreSQL groups passed on the explicitly owned, network-disabled M7
  scratch container, using a separate UUID database and full migration replay.
  They cover identity/version/idempotency, first-notice renewal, room mute/global
  opt-out, removal/role loss, legacy edits, tombstones, moderator/DM boundaries and
  private helper/table ACLs and a genuine competing-edit transaction race.
- 28 Vitest cases across six chat files passed after the initial UI integration,
  including eight new mention/drag/moderation scenarios and an editor revision
  retained across background refreshes. Later final source and
  full application acceptance must be recorded by the combined QA run.
- Actual Auth/MFA/REST checks and desktop/mobile browser scenarios are authored for
  canonical `./portal test`; they have not been executed for M7 at this checkpoint.

Native/browser acceptance must include a validated dropped attachment, profile-to-DM
navigation, current-member mentions, exact read/renew behavior, permission loss,
group moderation, DE/EN, dark mode, mobile overflow and axe checks. Do not treat a
mocked component pass or the earlier M6 acceptance as these M7 results.

<a id="section-files"></a>

<a id="section-files-file-centre-search-personal-tags-and-virtual-folders"></a>

# File centre: search, personal tags and virtual folders

The file centre at `/files` searches server-side across all documents the current account may actually read. The previous workflow first loaded a list and then searched only in the browser. Because local and self-hosted REST queries are intentionally limited to 1,000 rows, older files remained invisible. A component probe that failed before the correction reproduced exactly this empty state with 1,001 metadata rows. The limit remains; the new search filters before the page boundary.

<a id="section-files-search-and-loading"></a>

## Search and loading

`document_discovery` uses case-insensitive, literal filename search across currently accessible files, including the owner's pending and failed uploads. `%`, `_`, `!`, backslashes and spaces are ordinary search characters. Optional owner, category, job, personal tag and folder filters apply before pagination. The interface waits 250 ms after input, aborts superseded transports and preserves input focus. Open **Ordner und Tags filtern / Filter by folder and tags** for personal folders, tags and unfiled items. The collapsed control shows how many filters are active. Portal search links open the exact file. The file identifier stays in the URL fragment, which browsers omit from page requests. Old search bookmarks still prefill the file search. After opening one, the portal removes its search term from the address bar.

A page contains 40 rows; the API permits at most 100. The cursor contains `created_at` **and** the document UUID. Equal timestamps therefore do not lose or duplicate entries. **Load more files** actually loads the next server page and merges IDs without duplicates. There is no invented global result total; the display counts loaded files. Every fetch rechecks `private.can_access_document` and the current active account. An empty job/owner filter grants no additional access.

The discovery query loads no file contents and does not periodically poll every loaded page. Focus, reconnect, explicit refresh and existing document mutations revalidate results. The attachment job catalogue is requested only when upload is open in an authorised job context. Existing subject/job views and attachments retain their metadata/scan/version queries; this document does not claim new pagination for every embedded legacy view.

<a id="section-files-batch-actions"></a>

## Selection, ZIP download and file changes

The selection in **My files** follows the current search and filters. Selecting all traverses the matching `document_discovery` pages with the existing cursor. Each ZIP entry comes from a protected read for the selected document and version. The browser packages those bytes and gives repeated filenames distinct names within the ZIP.

Document archiving and personal tags use `rename_document` and `save_document_organisation`, respectively. Archiving retains document history. Tag changes use each selected file's personal organisation version and leave its folder intact. Permanent deletion opens the existing deletion review for each selected document and reports the completed and blocked or unsuccessful items. Review the remaining selection before retrying a change.

Course file actions use the current course's sharing and download permissions. Removing a share withdraws that course link and keeps the original file. Archiving an item in the LMS library changes its catalogue status and keeps existing authorised shares available. Tags edited in the LMS belong to its material metadata. Personal tags in **My files** belong to your account.

<a id="section-files-my-organisation-only"></a>

## My organisation only

Each account can give a **currently accessible** document up to 20 personal tags of 60 characters each and a personal virtual-folder label of up to 80 characters, independently of other readers. Tags are normalised with the existing label validator and stored without case-insensitive duplicates. One tag per input line preserves commas within a label. An empty folder means unfiled; the special filter option finds exactly those files.

The association is a private account/document pair in `private.document_organisation`. Another lecturer or administrator receives neither these tags nor the folder. Two accounts can organise the same shared file differently. Filters apply across all currently accessible files, not only pages already loaded. Tag/folder filters compare complete labels case-insensitively.

A virtual folder is a personal label, not a Storage directory or hierarchical folder manager. It moves no bytes, changes neither ownership nor sharing and claims neither security classification nor DLP. Private contract/invoice/chat/profile files receive no new administrative grant.

`save_document_organisation` derives the account only from `auth.uid()`. The API accepts only document identifier, `tags`, `folder` and expected version. Version `0` represents an absent own association. Concurrent changes have exactly one winner; a stale version is rejected with `40001`. The draft remains visible. **Reload current organisation and close draft** explicitly discards it and reloads current metadata before another edit.

Archiving, revoked room/job permissions or account suspension prevent the association from acting as substitute permission. Hidden documents also disappear from searches through personal tags and cannot be organised further. A current server error stops displaying retained discovery data. The existing Auth account switch additionally clears the in-memory cache; query keys include the account. There is no persistent offline cache.

<a id="section-files-stable-dialogs-and-current-resource-access"></a>

## Stable dialogs and current resource access

A temporary connection or gateway failure on the next page of archived personal materials keeps confirmed rows visible. Retry continues from the same last item. Other errors, including access denial or an expired session, hide the list and close any open restore confirmation. Select the material again after a successful reload.

A pending filter fetch replaces result rows but preserves an already open archive/version/edit dialog and personal organisation drafts. New results use their own rows; data from other filters or accounts is not adopted. A legitimate empty filter result does not end a started operation.

Only actually opened targets receive a bounded exact-metadata check through the existing `documentQuery`. Account, document identifier, successful list observation and focus generation separate this check from old responses. Writes remain disabled while a check is unresolved. `null`, deleted/wrong target identifiers and permission errors discard the affected modal and its protected drafts. This also covers individual room-access revocation where the list response succeeds but is empty.
Subject/job file lists use the same protection.

A previously blocked filename must not reappear from an old search cache or a merely appended page. Only an actually new complete response from the current observer can renew this quarantine. Network and version conflicts preserve permitted drafts; `42501` discards the original target. Late successes or failures from an old operation do not close a different draft opened in the meantime. There are neither per-result-row queries nor an additional polling loop.

After an acknowledged rename/archive write, the file lists explicitly cancel reads started before that acknowledgement and then fetch current results. Invalidation alone can reuse an initial filter request with no cached data, allowing an older pre-archive snapshot to restore a deleted row. A deterministic held-response regression reproduced this and now proves the old request is aborted, exactly one write occurs and a new post-commit read determines the empty result. The independent
exact-resource ACL query is not cancelled. All 51 focused discovery/version/polling cases pass on this correction; its complete current-head native results are recorded separately.

This correction was reproduced first and checked by **47 passing file-component cases** with controlled transport barriers, cache/paging/focus transitions and exact write counts. Native complete acceptance remains separately recorded in the relevant pull request checks.

<a id="section-files-preserved-file-pipeline"></a>

## Preserved file pipeline

Uploads check bytes, MIME type and size, hold the file in quarantine, and verify its integrity before publication. All installations validate actual file bytes and supported formats. Private storage keeps version history and supports rename and archive. Downloads continue using the existing authenticated file gateway with current resource checks and the selected version; tags or folders provide neither a public URL nor a Storage bypass. A metadata row is not evidence that a file exists or passed format validation.

The additive CLI-generated migration is `20261116080732_file_discovery_personal_organisation.sql`. The previous 24 migrations are not replaced. The new table has RLS, no client write grants and no admin exception. Public RPCs remain invoker entry points into restricted private implementations with an empty search path and explicit execution grants. A timestamp/UUID index supports discovery pages and an account-bound folder index supports private filters.

<a id="section-files-verification-and-continuation"></a>

## Verification and continuation

```bash
npm --prefix frontend run test -- tests/files.test.ts
cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --test db files_discovery
```

Before combined M7 acceptance, focused checks passed 18 file component/unit cases, six actual discovery PostgreSQL groups and six generic API-surface groups. The API-surface run found no anonymously executable application functions; this does not claim actual native Auth/REST/browser acceptance. TypeScript, scoped ESLint/format checks (since migrated to `oxlint`/`oxfmt`) and script syntax also passed.

Focused SQL checks use owned temporary UUID databases. They show the old 1,000-row problem and check more than 1,000 accessible metadata records, literal search, complete pagination with equal timestamps and concurrent records, foreign/admin access, private shared-file associations, CAS races, invalid payloads, archiving, revoked permissions and existing suspended token identities. Component checks cover deep links, focus during a pending response, actual cursor forwarding, DE/EN drafts, pending
saves, conflicts, offline operation and hiding old data. Existing scan-polling, version and exact-download checks remain.

`backend/tests/api/files_discovery.rs` reproduces the actual REST row cap with more than 1,000 fictional metadata records and checks the new API with actual Auth accounts. `frontend/e2e/` (former `tests/e2e/file-discovery.spec.ts`) adds desktop/mobile, actual pages, a real format-validated upload and byte-identical download after organisation, role boundaries, DE/EN, dark mode, offline operation, archive and axe. Authored native API/browser cases are **not** passed runs. The combined checks actually executed are documented in
QA results.

Independent course/organisation file contexts, hierarchical shared folders, expiring sharing links, restricted archive formats and retention/purge tools remain further master-prompt work. This change creates no external storage, public sharing or new infrastructure.

<a id="section-resource-comments"></a>

<a id="section-resource-comments-comments-on-templates-and-jobs"></a>

# Comments on templates and jobs

`ResourceComments({kind: "template" | "job", resourceId})` provides a resource-specific teaching-team discussion. Jobs use the same `private.can_read_job` check as job RLS; templates require their actual read permission and a teaching-team/management role. Course or invoice access does not give clients and course participants access to teaching-team discussions. Administrator accounts remain subject to the usual role, MFA and resource rules.

The collapsed discussion displays the mean and number of ratings for the
current job or template. Opening it loads comments and editing controls.
Choose one to five stars, enter a note or do both. The most recent visible
rated post from each author counts once. Text-only replies do not displace
a rating. Hiding or withdrawing that post restores any earlier visible
score. The resource boundary prevents sharing private notes across jobs.

Records and earlier text versions are stored in unexposed private tables with RLS and no direct user grants. The server supplies the author and timestamps. The UI renders plain text, including line breaks and escaped HTML. Comments do not automatically include gross prices and do not change accepted assignment terms.

<a id="section-resource-comments-api"></a>

## API

| RPC                                                                   | Behaviour                                                                                                                                     |
| --------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| `comment_context(p_kind,p_id)`                                        | Current writing/moderation capabilities; no rows when access is denied.                                                                       |
| `resource_comments(p_kind,p_id,p_before_at,p_before_id,p_limit,p_summary)`      | Newest first, complete timestamp/UUID cursor, at most 100 rows. Hidden posts are visible only to their author and authorised moderators.      |
| `add_resource_comment(p_kind,p_id,p_body,p_request_id,p_rating)`               | Up to 5000 characters including the rating header, actual actor identity, durable resource-bound retry with the same UUID; at most 10 new posts/minute and 100/day per actor. |
| `edit_resource_comment(p_comment_id,p_body,p_version,p_rating)`                | Only the actor's own accessible posts, with a checked version; no silent overwrite, author change or removal of moderation.                   |
| `withdraw_resource_comment(p_comment_id,p_version)`                   | Author withdrawal removes the text from ordinary read projections; the withdrawal notice and protected history remain.                        |
| `moderate_resource_comment(p_comment_id,p_hidden,p_reason,p_version)` | Current management capability for the resource type and MFA; reason and current version required; audited.                                    |

Archived entries remain readable to authorised people, prevent new posts/edits and still allow authors to withdraw their own posts. Hidden drafts, revoked roles and suspension are checked again on every server call. Text already read cannot be removed retrospectively from a recipient's memory; subsequent requests remain protected.

Error codes: `42501` for missing permissions, `22023` for invalid text/cursor or a changed retry, `40001` for a version conflict, and `54000` for the posting limit. An uncertain network attempt keeps the same request ID while the draft remains unchanged. Offline operation or a pending mutation never produces a false publication confirmation.

<a id="section-resource-comments-implementation-and-verification"></a>

## Implementation and verification

Migration `20261115155038_resource_comments.sql`; frontend `frontend/app/components/templates/CourseRoom.vue` & `frontend/app/lib/course-workspace.ts`; actual SQL/API scripts `backend/tests/db/comments.rs` / `backend/tests/api/comments.rs`; Playwright `comments.spec.ts`. The shared API fixture helper and `defer` cleanup contract are explained in the [developer guide](CONTRIBUTING.md).

The complete local M4-03 run passed eleven actual temporary PostgreSQL checks covering boundaries, ten concurrent identical writes producing one record, cursors, author/moderator versions, withdrawal, role revocation and suspension; three component checks covering the access gate, separate drafts and uncertain retry/server confirmation; actual Auth/TOTP/RPC calls and separate desktop/mobile browser journeys for writing, reloading, editing, moderating and withdrawing. Additional acceptance after
integration with hosting code is documented separately in the relevant pull request checks. The private history is not a completed statutory retention/deletion policy.

Combined hosting/application acceptance also passed in canonical04 (`4c7c897`,17:31 UTC, exit 0): all new feature SQL/API/desktop/mobile journeys plus the full regression suite. See the relevant pull request checks. This is local acceptance; the M4 hosted migration review remains a separate gate.

<a id="section-announcements"></a>

<a id="section-announcements-portal-announcements"></a>

# Portal announcements

Announcements are authenticated, bilingual portal notices. A shell banner shows
at most three currently visible, unacknowledged revisions. The complete
`/announcements` page uses explicit server cursor pages and can open one exact
published revision from an inbox link. Neither view opens a modal or moves focus
when new content arrives.

<a id="section-announcements-administration-and-publication"></a>

## Administration and publication

`/admin/announcements` requires the current `announcements.manage` capability and
verified MFA. The migration grants this capability to the existing administrator and management roles. Browser metadata and submitted actor IDs cannot grant it.

1. Create a German and English title and plain text body, a finite display window
   and a valid IANA time zone. Select current account roles as an optional audience;
   an empty selection means all active accounts. Marking a notice important is an
   explicit choice with a separate inbox effect.
2. **Save draft** persists a new immutable revision. It does not change the
   currently published text, audience, display window or notification target.
3. **Publish now** explicitly releases that draft. Its start must already have
   been reached, and its end must still be in the future. A future start is
   rejected with a manual-publication explanation. There is no publication
   scheduler, scheduled email worker or automatic future publication.
4. **Archive** immediately closes the current publication to new reads and ACKs. **Recover** restores the retained publication subject to its original audience
   and display window. It preserves revision identity, acknowledgements and notice
   identity; it does not rebroadcast or extend an expired publication.

Management search checks the latest draft and current publication's bilingual
text. Status filters distinguish draft, published and archived parents. Reads
return at most 50 records per request; the UI requests 20 and navigates through
the server's stable timestamp-plus-UUID cursor. Administrative list responses
contain summary metadata rather than all bodies or all historical revisions.

Dates are canonical instants with an IANA display zone. Unchanged time inputs
preserve original seconds and resolved offsets when another draft is saved. The
shared date utilities reject invalid or ambiguous changed local instants. Expiry
is enforced on every server read and ACK; visible cards also use one local expiry
timer, rather than a recurring timer or per-second network request.

<a id="section-announcements-revision-acknowledgement-and-inbox"></a>

## Revision acknowledgement and inbox

Acknowledgements bind the authenticated account to one published revision UUID.
They are persisted only after current active-account, audience and display-window
checks succeed. Exact retries return the original timestamp. An acknowledgement
hides that revision from the user's banner and marks its corresponding own inbox
notice read. It cannot acknowledge another account's copy.

A later published revision has a new UUID and is visible again. Saving a draft
alone does not reset an earlier acknowledgement or expose the draft. The ordinary
full page includes currently authorized acknowledged revisions with their read
state. Superseded, archived, expired or no-longer-authorized IDs cannot be fetched
through the exact-revision endpoint.

Only important publications insert a committed, deduplicated
`portal_announcement` inbox record, keyed by published revision UUID and recipient.
Recipients are active accounts matching actual current database roles at
publication. Information-only publications have banners and a page without an
inbox event. Accounts created or joining an audience afterward can read current
publications; no retrospective notification fanout is claimed.

Important notices count as attention during quiet hours only while that exact
publication remains currently readable. The three existing mandatory receipt
kinds retain their original attention behavior. The accepted four-category
notification preference API and public `notification_inbox` wrapper are unchanged.
The ordinary inbox retains historical records; its existing current-permission
resolver returns an empty title and destination for unavailable revisions.

<a id="section-announcements-storage-permissions-and-api"></a>

## Storage, permissions and API

The additive CLI migration is
`20261116080739_portal_announcements.sql`. Earlier delivered migrations and the
separate quiet-preference migration remain unchanged.

Private RLS-enabled tables store announcement state, immutable draft revisions,
immutable publication receipts, own acknowledgements and exact operation retry
records. State points separately to the latest draft and current publication.
An index resolves current publication IDs without scanning every parent; ordinary
list queries start from current publication pointers rather than loading revision
history. No public table grants expose drafts, audiences or operation parameters.

| Public RPC                                                                     | Contract                                                                                                                                                                   |
| ------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `manage_announcement(p_id,p_action,p_expected_version,p_request_id,p_payload)` | Current MFA management; `save`, `publish`, `archive`, `recover`; exact request binding and atomic side effects. New draft creation uses null ID and expected version zero. |
| `admin_announcements(p_search,p_state,p_before_at,p_before_id,p_limit)`        | Bounded metadata pages; finite, complete tuple cursors and literal search.                                                                                                 |
| `admin_announcement(p_id)`                                                     | Current authorized draft and published snapshots for the editor.                                                                                                           |
| `announcements(p_search,p_unacknowledged,p_before_at,p_before_id,p_limit)`     | Current published, unarchived, in-window, actual-role-authorized revisions only.                                                                                           |
| `announcement(p_revision_id)`                                                  | One exact currently authorized publication; draft and historical guesses fail.                                                                                             |
| `acknowledge_announcement(p_revision_id)`                                      | Idempotent own acknowledgement and own corresponding inbox read state.                                                                                                     |

Every management mutation locks the caller's active profile before evaluating
current role/MFA permission, then locks the announcement. Account role changes
and suspension use the existing exclusive profile lock. ACKs follow the same
profile-first boundary before current audience checks and the publication lock.
This prevents a write that waited behind a completed role withdrawal from using
its earlier authorization result.

Version checks reject competing edits with exact `40001`; no accepted snapshot is
edited in place. Operation keys bind actor, action, expected version and exact
payload. Reusing a key for different parameters fails. The editor keeps the
version captured when it opened even if a background detail read refreshes, and
retains an uncertain draft and retry key until confirmation. Permission errors
hide cached private metadata and open editor content.

Publication state, immutable publication receipt, important-notice fanout, audit
and operation record commit together. A failed side effect rolls the whole
operation back. Reviewed administrative audit actions expose actor, action,
resource and time only; bodies and retry payloads are not included in the audit
viewer. Historical snapshots and retry records are retained: this module does
not claim a purge or legal retention policy.

<a id="section-announcements-actual-validation-and-remaining-acceptance"></a>

## Actual validation and remaining acceptance

Implemented focused checks, using the explicitly owned network-disabled M7
scratch container and a separate UUID database:

- 16 real PostgreSQL groups passed, including current MFA/roles, immutable drafts,
  first publication and exact retries, private newer drafts, per-revision ACK and
  resurfacing, competing CAS transactions, archive/recover, explicit future-start
  denial, display expiry, bounded cursor pages, literal search, quiet behavior,
  private ACLs, and rollback after an intentionally failing notification trigger.
- Two of those groups observe real profile barriers through `pg_stat_activity`:
  management write and ACK wait behind role withdrawal, then fail with `42501`
  without the denied mutation or an unintended inbox read.
- 18 feature component tests and the three existing shell logout tests passed
  during integration. They cover delayed ACK, uncertainty, cache revocation,
  bilingual state, local expiry, actor change, exact-revision navigation, bounded
  pagination, draft/CAS/retry preservation and administrative permission loss.

`backend/tests/api/announcements.rs` contains five actual Auth/MFA/REST scenarios for the
canonical disposable stack. `announcements.spec.ts` contains two workflows on
desktop and mobile, including real draft/publication separation, MFA, revision
ACK, archive/recover, manual future publication, information-only notices,
English/dark mode, overflow and axe. These native API/browser cases are authored
and listed, not yet executed for M7 at this checkpoint. The root's combined
canonical and retained-data acceptance must record the final frozen source and
actual results. No production, real email or push delivery is claimed here.

<a id="section-notifications"></a>

<a id="section-notifications-notifications-and-preferences"></a>

# Notifications and preferences

The bell, dashboard and `/notifications` use the same account-bound source. The preview shows eight entries and the actual count of all unread notifications. On request, the inbox loads another 40 notifications using a stable timestamp/UUID cursor. Read/unread changes and bulk acknowledgement appear only after a successful server response. Bulk acknowledgement applies only through the previously fetched timestamp; newly arriving notifications remain unread.

`/settings` offers German/English language, light/dark colour scheme and four notification preferences: chat, forum, matching/reopened jobs and reminders. These four switches are stored server-side per account with a version number. A concurrent save does not overwrite a newer version; the draft remains available and can be explicitly reloaded. Language changes preserve the draft. Writes are disabled offline.

<a id="section-notifications-security-and-data-flow"></a>

## Security and data flow

The additive migration `20261115204354_notification_inbox_and_preferences.sql` extends the existing notification table. Public invoker RPCs delegate to private definer functions with an empty search path, explicit execution grants and checks of the current active account identity. Administrative permissions do not open another person's inbox. Mixed own/foreign ID batches are rejected in full. The preferences table is private and permits no direct browser writes.

The API resolves resource links and titles against current resource permissions. After chat membership is revoked or a resource is removed, neither its old title nor a still-usable link is returned. The frontend validates the response structure; links must be internal paths. Authored text is rendered as text. A failed fetch does not continue displaying a previously cached private preview. Query keys contain account identity. Requests support abort signals. The internal header preview refreshes every 30 seconds. The Academy preview and the inboxes for Academy and participant-only portal accounts recheck current access every ten seconds while active. Other inboxes load history on demand.

Optional new notifications respect preferences at insertion time. Turning a preference off does not delete existing notifications. Confirmation and cancellation of a binding allocation continue to be recorded independently of these switches. Before preparing an external assignment or contract notice, the internal worker checks that the recipient still has an operational portal role.

When a course assignment is first published, learners currently enrolled in the course receive a **Kurse / Courses** notice in the portal if their optional job and course updates are enabled. The notice shows the published assignment title and opens the course submissions section. Publishing a later revision preserves the original read status. Access to the notice follows the learner’s current enrolment and course access.

Matching notifications use the published topic and qualification preferences. The notification check considers open offers, upcoming sessions, active accounts and qualifications valid through the final session. The binding claim checks the applicable agreement, calendar and capacity.

<a id="section-notifications-reminders-and-boundaries"></a>

## Reminders and boundaries

The explicit reminder-refresh action creates idempotent notices for the actor's own confirmed, unreleased sessions within 24 hours and own active contracts expiring within 30 days. A server-side limit prevents repeated calculation within one minute. A changed preference permits immediate recalculation. Released historical allocations and revoked contracts do not produce current reminders.

The [email extension](../deploy/hostinger/README.md) uses per-account delivery settings, IANA-zone quiet hours and a transactional outbox. The versioned settings are stored server-side. The [finite Hostinger mail worker](../deploy/hostinger/README.md) generates due reminders for eligible active accounts with email enabled and processes newly queued events; manual reminder refresh can also queue a new email. Existing inbox history is never replayed.

[Web Push](GUIDE.md#section-web-push) adds explicit per-device consent, private subscriptions and a finite encrypted delivery worker. The in-app attention settings below remain independent of external delivery quiet hours. Chat updates respect the chat preference and muted-room setting. The email names the event and leads to the portal inbox for the conversation. Invoice emails name the submission, status or payment event for the current invoice owner. Authorized finance managers can receive a separate notice to review a submitted invoice. Chat and invoice emails keep message text, invoice numbers, amounts and documents within the signed-in portal.

Calendar invitations, course schedules, readiness alerts and assignment changes use the calendar preference. Assignment-change emails distinguish new requests, decisions, applied changes, reschedules and cancellations using the state recorded when the notification was queued. They name the affected course and link to the request after rechecking the recipient’s access. Request notes, proposed terms and fees stay in the portal. Published course offers identify the course and include its dates when available.

Worker templates and timers ship disabled; source changes do not install or activate them. Real SMTP authentication, external delivery and physical desktop/mobile push acceptance require their separate operational evidence. Digests remain pending. In-app notices and mandatory receipts remain available independently of external channels. Combined verification of the integrated M7 and connected operations source is recorded only when actually executed in the relevant pull request checks.

<a id="section-notifications-personal-in-app-quiet-hours"></a>

## Personal in-app quiet hours

The second form at `/settings` stores an own daily quiet period with an enable switch, start, end and IANA zone. Language changes preserve its draft. Its separate save button is **Save quiet hours**; the four existing category switches and their original API/version contract remain independent.

Quiet hours affect only the attention shown by the **bell counter**. During the active window, it continues counting unread binding booking, cancellation and new-contract notices. The connected announcements module additionally includes explicitly important, currently authorised portal announcements; archived, expired or no-longer-authorised revisions do not count. The inbox and its preview still contain every authorised notification; nothing is deleted, discarded, moved or automatically marked
read. For example, 17 optional notifications plus three important receipts remain 20 unread notifications, while the bell counts three important notices. Its accessible label also states the active quiet period and complete unread count. Disabling quiet hours returns the bell to the full count. Only an explicit read/unread action changes read state.

The start is inclusive and the end exclusive. Different endpoints may span midnight. Actual local clock minutes in the selected IANA zone govern the rule: skipped DST minutes do not occur; both occurrences of a repeated minute use the same quiet-hours rule. No server or browser clock is changed. A saved quiet period retains its explicitly selected zone. Before anything is saved, the default uses the current own profile zone with a disabled 22:00–07:00 window.

The server calculates `quiet_active` from its current time when the inbox is fetched. `attention_count` is added only during an active window. The complete `unread_count` remains unchanged. The shell uses its existing 30-second interval and normal revalidation; the interface claims neither millisecond-precise transitions nor additional delivery technology. This feature is **not** SMTP, email, push or background-delivery scheduling.

The additive migration `20261116080737_notification_attention_preferences.sql` creates a separate private preferences table. `attention_preferences()` reads only the current active account. Before the first save, the own version is 0 without creating a row. `save_attention_preferences(p_payload, p_expected_version)` accepts exactly `enabled`, `start_time`, `end_time` and `time_zone`; the account comes from `auth.uid()`. An account-bound transaction lock also serialises concurrent first saves.
Stale versions are rejected with `40001`; the draft remains until explicitly reloaded. Unknown fields, invalid times/zones and equal endpoints are rejected. Ordinary accounts, administrators and existing suspended sessions receive no other person's quiet hours. Direct table access and anonymous function execution are not granted.

`backend/tests/db/attention.rs` checks SQL boundaries, including actual IANA/DST cases. The additional **authored** scenarios `backend/tests/api/attention.rs` and `frontend/e2e/` (former `tests/e2e/attention.spec.ts`) cover actual Auth/REST accounts, initial and subsequent version conflicts, unchanged category preferences, 17 optional plus three important notices, account/admin/suspension boundaries and explicit read state. Browser cases include UI save/reload, DE/EN drafts, offline operation, dark mode, mobile width
and axe. Actual native execution and results still belong in the relevant pull request checks; the existence of these files does not claim a passed run.

<a id="section-notifications-api-and-verification"></a>

## API and verification

The existing inbox/category contract comprises the five public functions `notification_inbox`, `mark_notifications`, `notification_preferences`, `save_notification_preferences` and `refresh_my_notifications`. The two attention RPCs described above extend this contract. Complete parameters are in [API_REFERENCE](API_REFERENCE.md). Focused checks:

```bash
npm --prefix frontend run test -- tests/notifications.test.ts
cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --test db notifications
./portal test
```

The SQL groups cover ownership, atomic batches, version conflicts, cursor limits, current resource permissions, mandatory notices, reminder windows, released allocations and qualification expiry. `backend/tests/api/notifications.rs` verifies actual Auth/MFA/REST calls. `frontend/e2e/` (former `tests/e2e/notifications.spec.ts`) covers desktop/mobile, a paginated inbox, settings surviving reload, language, dark mode, offline operation and axe. Authored tests do not constitute passed acceptance; combined checks actually
executed are recorded in the relevant pull request checks.

<a id="section-web-push"></a>

<a id="section-web-push-web-push-on-desktop-and-mobile"></a>

# Web Push on desktop and mobile

This vertical adds opt-in push for supported desktop browsers and mobile installed web apps. Both platforms remain in scope. Unsupported/blocked browsers keep the in-app inbox and optional email channel. There is no automatic permission prompt when opening the portal. The settings page explains installation, denied browser/OS permission and per-device removal in German and English. On iPhone/iPad, the UI explains the supported Home Screen web-app route (iOS/iPadOS16.4+); on desktop/Android it
explains installation through the browser. Browser/OS permission and actual platform support still control delivery.

Primary references checked16November2026: [MDN Push API](https://developer.mozilla.org/en-US/docs/Web/API/Push_API), [WebKit mobile Web Push](https://webkit.org/blog/13878/web-push-for-web-apps-on-ios-and-ipados/), [Apple Web Push](https://developer.apple.com/documentation/usernotifications/sending-web-push-notifications-in-web-apps-and-browsers), [web-push library](https://github.com/web-push-libs/web-push), [Supabase functions](https://supabase.com/docs/guides/database/functions)
and the standalone service worker `frontend/public/push-sw.js`. The current `supabase@3.7.0` CLI is pinned in root `package.json`; unrelated changelog breaking changes do not require an application rewrite.

<a id="section-web-push-data-and-consent"></a>

## Data and consent

Migration20261116091013 adds private RLS-protected configuration, device subscriptions and committed-event outbox. Authenticated browser RPCs derive the owner from current `auth.uid()` and an active profile: `my_push_devices`, `register_push_device`, `remove_push_device`. A browser supplies no authorising role/user ID. Admin rights do not expose foreign devices, provider endpoints or encryption keys. Each owner has at most five active devices, with a 90-day consent lease. The account settings show the expiration date and offer explicit renewal during the last seven days. Removing a device
prevents new delivery; a provider may already hold a generic message with a300-second TTL.

Subscription URLs are restricted to exact HTTPS origins `fcm.googleapis.com`, `updates.push.services.mozilla.com` and `web.push.apple.com`, with no credentials/custom port/query/fragment. Other provider endpoints are refused, rather than treated as arbitrary server fetch destinations. Native P-256/auth keys are validated; ownership of an existing endpoint cannot be reassigned to another account. Configuration/key changes are service-only; rotating the public application key revokes existing
registrations, requiring renewed device registration.

In the service worker, a push is shown only if its opaque per-device token matches the current browser binding. The binding database contains only the account identifier and an opaque random token; it stores no authentication token, message/file content or private schedule. Logout/actor transitions clear the binding, unsubscribe the browser and close displayed notifications. Reloading the same account preserves consent. The most recent account transition in this browser origin controls its one
push binding; private cross-account notifications are never retained as a fallback.

`frontend/public/push-sw.js` handles Web Push events directly without caching API or private-file responses. It accepts only a bounded generic payload identity/locale/token and shows a fixed German/English portal update. It ignores payload-supplied text or destinations. Clicking focuses an existing inbox tab or opens the same-origin inbox in a new tab, so open forms stay in place. Normal authentication and current-resource authorisation apply. No signed/private link is delivered, and no API/private-file runtime cache is
introduced.

<a id="section-web-push-server-delivery"></a>

## Server delivery

The native Rust worker subcommand `luminovia-worker --push --run --watch` (`backend/crates/luminovia-workers/src/push/`, managed by `deploy/hostinger/finance/luminovia-push.service` alongside `luminovia-notices.service` for email outbox delivery) replaces the former Node worker and finite timer templates; it is disabled by default, wakes via session-mode PostgreSQL `PgListener` (`LISTEN/NOTIFY` plus a 30–60s safety sweep, default 45s), and produces standard AES128GCM encrypted requests and ES256 VAPID authentication natively in Rust. VAPID private keys and service-role keys remain only in server-private configuration, never `VITE_` variables, bundles, database rows or repository files. The public application key is not a secret.

New notifications become eligible for dispatch only after their transaction commits and only to active current devices. Push uses the same category preferences as email, with first course publications following the job-updates preference independently of email consent. There is no replay of historical inbox records. Push inherits the account's IANA quiet-hour pair from delivery preferences, independently of email opt-in. `refresh_push_reminders` creates bounded15-minute session/contract reminders for active push-only
accounts; a final shared task producer can extend this same hook.

The [native push operator](../deploy/hostinger/README.md#web-push-key-administration) owns key changes. Service-only delivery APIs are `refresh_push_reminders`, `lease_notification_push`, `prepare_notification_push`, `finish_notification_push`. Leases use `SKIP LOCKED`, fresh tokens, attempt limits and300-second fences. Preparation rechecks active account/device, expiry, configured channel and category/quiet hours. The worker sends no resource title, course/contract terms or chat body.

Before HTTPS, the worker checks the exact provider host, rejects private/reserved DNS results and pins the validated resolution to that request. TLS hostname/certificate verification stays enabled; redirects are never followed. Provider response bodies are discarded and never logged. HTTP2xx means provider acceptance, not device display/read.404/410 deactivates the subscription;429/5xx uses bounded backoff with bounded Retry-After. Ambiguous post-request network failure is `uncertain`, never a
blind resend. Expired sending leases are also terminal uncertain. Logs contain only fixed aggregate status counts. The finite run has a240-second cancellation signal with15-second API/provider operations and an outer300-second systemd bound. Shared maintenance locking prevents crossing the existing backup/update exclusive boundary.

<a id="section-web-push-activation"></a>

## Activation

The persistent systemd units `deploy/hostinger/finance/luminovia-push.service` and `deploy/hostinger/finance/luminovia-notices.service` ship disabled and are not installed by a source build (`deploy/hostinger/notification-push/` retains only bundled third-party licenses). Root-owned `0600` server configuration outside `www` supplies:

- `PORTAL_PUSH_ENABLED=true` only for reviewed activation.
- `PORTAL_PUSH_API_URL` with the actual private Supabase gateway.
- `PORTAL_PUSH_SERVICE_KEY`, server-only.
- `PORTAL_PUSH_VAPID_SUBJECT=mailto:info@luminovia.org`.
- Matching generated `PORTAL_PUSH_VAPID_PUBLIC_KEY` and `PORTAL_PUSH_VAPID_PRIVATE_KEY`.

Generate a keypair privately with the pinned library and retain it in the approved recovery secret store; never print or commit the private key. Set the same public key through the Rust operator (legacy installations use the service-only `configure_web_push` RPC), verify private environment and installed `luminovia-worker` binary path (invoked as `luminovia-worker --push --run`), then install/start the persistent `luminovia-push.service` (`luminovia-worker --push --run --watch`, event-driven via `PgListener`) under the reviewed target's operational procedure. No-flags execution performs zero network calls; `--run` and literal `enabled=true` are both required. An activated server
does not grant browser permission or register devices automatically. A desktop and a mobile user must each explicitly consent in their supported browser/PWA.

<a id="section-web-push-actual-checks-and-remaining-platform-evidence"></a>

## Actual checks and remaining platform evidence

Executed focused source checks: real disposable PostgreSQL consent/ownership/defaults/endpoint rejection/rollback/50-worker race/fencing/idempotency/410/queued-removal checks; eight Node crypto/provider/worker/service-worker checks, including actual AES128GCM decrypt and ES256 signature verification; fourteen component/platform checks, including desktop, Android, iPhone install flow, installed iPadOS PWA and permission denial. Relevant ESLint (since migrated to `oxlint`/`oxfmt`) and TypeScript passed before another agent's
in-progress course source was added. Synthetic production build passed with58 public precache entries/2638.50KiB and the actual imported push worker. The uninstalled systemd templates pass `systemd-analyze verify`.

A real isolated built-PWA native probe used secure loopback6391, a synthetic backend, a fresh browser context and an ephemeral public VAPID key. The actual worker was active and PushManager existed, but this headless Chromium returned Notification.permission=denied and subscribe aborted with AbortError. No subscription or external push was created. This is a recorded platform limitation, not proof of desktop/mobile provider delivery. The owned preview was stopped.

`backend/tests/api/web_push.rs` connects actual disposable Auth/PostgREST to the real worker and standard encryption without contacting an external provider. `frontend/e2e/` (former `tests/e2e/push.spec.ts`) checks real own/foreign device separation, server-confirmed removal, DE/EN, reload and offline behavior on desktop/mobile. Their authored source is not a passed full run; exact execution belongs to the combined QA results. Real visible notifications on both a supported desktop and installed mobile PWA remain a separate
native acceptance step when a permission-capable device is available. No claim of such delivery, live VAPID activation, installed timer or physical mobile acceptance is made by this source checkpoint.

<a id="section-web-push-immutable-worker-distribution"></a>

## Immutable worker distribution

Schema 5 releases replace the former Rolldown Node push bundle and Python mail worker with the consolidated native Rust `luminovia-worker` subcommands `--push` (`backend/crates/luminovia-workers/src/push/`) and `--notices` (`backend/crates/luminovia-workers/src/notices/`), preserving OS-user/group/systemd/`RuntimeDirectory` privilege separation (and keeping `luminovia-removal-auth`, `luminovia-h5p`, and `luminovia-storage-export` separate). No Node runtime, `node_modules` or Python worker is required on the VPS; host activation needs the private environment, actual systemd installation and browser consent. (Historical license notices remain under `deploy/hostinger/notification-push/licenses/`.)

Fourteen package checks pass, including actual extracted Python/Node dry runs outside node_modules, all eight existing crypto/provider/service-worker contracts repeated against the extracted standalone bundle, exact source/lock/hash/license provenance, and negative wrong-lock/license/local-import/known-short-secret cases. Source/bundle provider checks now verify both Node DNS lookup callback forms (`all=true` and single address), temporary pre-write DNS/connect retry, and post-write uncertain
acceptance. This is standards/transport-contract evidence, not a successful external desktop/mobile delivery claim.

<a id="section-admin-audit"></a>

<a id="section-admin-audit-administrative-audit-log"></a>

# Administrative audit log

Open **Administration → Activity log** at `/admin/audit`. Dedicated Academy installations use `/administration/audit`. Current administrators and management can read the operational log. Management has a separate read permission and cannot clear the log. Administrators can clear it after explicit confirmation. Dedicated editions require an active licence for the clear operation and allow reading during the grace period.

<a id="section-admin-audit-deliberately-reduced-projection"></a>

## Captured activity and privacy

The log combines reviewed workflow events with committed changes to selected business tables. It covers accounts and invitations, roles, organisations and contacts, courses and schedules, assignments, learning activity, shared documents, invoices and payment activity, support, announcements, imports, and selected settings. Each event shows a timestamp, an action and an optional resource ID. A display name is the acting account's current display name. Automated events can have no named account.

Mail events distinguish account-mail requests, notification queue outcomes and self-hosted Auth relay outcomes. An accepted SMTP submission means the next server accepted the message. An uncertain outcome is shown separately from a failure. The selected Auth log actions and relay reports carry no email addresses, SMTP content, passwords, token values or private IP details. The log also excludes private messages, personal calendar entries, file contents and protected document payloads. Amount and currency on payment receipts require the corresponding current finance permission.

<a id="section-admin-audit-queries-and-interface"></a>

## API diagnostics

The Portal HTTP alias gateway returns an `X-Request-Id` generated by the server. Operators can use it to match request timing, a registered operation name and a denial or completion status in the native Rust gateway logs (`luminovia-api`). The gateway omits request arguments, account and company identifiers, private responses and provider error details from these diagnostics. Access to service logs is separate from the Activity log.

## Filters and retention

The date, action and text filters keep their meaning across pages. Text search covers display names, action IDs and resource IDs. The API uses a timestamp and an ID cursor, with 40 results per page in the portal. Operational entries are hidden after 720 hours and removed by a scheduled database job every 15 minutes. The online API returns only entries in this window, even if physical cleanup is temporarily delayed.

**Export JSON** downloads the events matching the applied filters, across all pages, with the same current permissions and field visibility as the log. The export accepts up to 1,000 matches. Narrow the date range or search if prompted, then export again.

**Clear log** removes the entire operational history after confirmation, regardless of the filters. Committed actions continue to create new entries after a clear. The confirmed `clear_administration_activity(p_confirm: true)` call returns the number of removed entries. Durable business, accounting and deletion receipts remain available to the workflows that use them. Database backups have their own configured retention.

<a id="section-admin-audit-verification"></a>

## Verification

Use `backend/tests/db/admin_audit.rs` in the owned SQL fixture for access, expiry, pagination, mail and metadata protection, and confirmed clears. `backend/tests/api/admin_audit.rs` checks the native HTTP path. `frontend/e2e/` (former `tests/e2e/admin-audit.spec.ts`) covers the role-aware portal view in Chromium.

<a id="section-website-enquiries"></a>

<a id="section-website-enquiries-website-enquiry-intake-and-management"></a>

# Website enquiry intake and management

<a id="section-website-enquiries-published-source-boundary"></a>

## Published source boundary

PR25 merged as main `4f7f6c0`, publishing `20261116143242_website_enquiry_intake.sql` after the unchanged 68-file history. The repository now contains 69 published migration sources, all immutable. Source integration does not establish hosted installation or public Website activation.

The enquiry helper is discovered by main's existing owner-only notification resolver. The obsolete resolver rename/wrapper and authenticated EXECUTE grant are removed before publication, preserving the accepted resolver's identity, fallback branches and restricted ACL. Current SQL tests exercise the actual inbox projection and denied direct helper calls. HTTP fixtures must validate either the canonical disposable backend or the exact ownership-checked native candidate, including its private TLS
trust; ordinary services remain excluded. The native fixture issues an explicit CA:FALSE server leaf so rustls and OpenSSL both validate it. Tests retain certificate and hostname checks.

The Portal can receive an authenticated integration submission, retain the
validated original enquiry and consent record privately, and let management
review it, identify or create a customer, record responsibility and clarification,
and convert it transactionally into an existing course-planning run. It does not
invent a customer account, accepted financial agreement, tax treatment or quote.
The public Website has not been changed or connected by this source change.

<a id="section-website-enquiries-current-website-boundary"></a>

## Current Website boundary

The separate public Website uses a static Vite/React build on GitHub Pages. Its optional bilingual enquiry form posts to a server-side relay, which validates a Turnstile challenge for the configured Website hostname and submission ID. Only that relay holds the separately provisioned intake token. The regular email contact remains available.

Use the [Website relay instructions](https://github.com/Luminovia-Training-Consulting/Website/tree/main/integrations/portal-enquiry) to configure the public build, the intended relay route and the Portal intake. The tested source supports this integration with an exact confirmation receipt. Public activation requires a reviewed privacy notice and approved Website, challenge, relay and Portal configuration. The Portal's server token is stored outside the static build.

The former Node rehearsal script (`scripts/website-enquiry-rehearsal.mjs`) has been removed; portal-side website enquiry checks now run via the native Rust worker subcommand `luminovia-worker --website-enquiry` (`backend/crates/luminovia-workers/src/website_enquiry_bin.rs`), `cargo test --locked --manifest-path backend/Cargo.toml -p luminovia-db --lib website_enquiry_http`, `backend/tests/db/enquiries.rs` and `backend/tests/api/enquiries.rs` against a fresh isolated stack. The configured public Worker, Turnstile widget and production intake need their own activation and proof.

<a id="section-website-enquiries-intake-contract"></a>

## Intake contract

The existing Supabase Edge architecture provides
`POST /functions/v1/website-enquiries`. The normal gateway's public API key/JWT
boundary remains enabled. The function additionally requires the separate
`X-Luminovia-Integration-Token` server credential. Public Supabase keys, matching
Origin, user-supplied role fields and claimed client-IP headers never authenticate
the integration. No CORS permission is issued. If Origin is present it must
exactly match the configured Website origin; server-to-server calls may omit it.

Private server configuration:

- `PORTAL_WEBSITE_ENQUIRIES_ENABLED=false` by default.
- `PORTAL_WEBSITE_ORIGIN` is an exact HTTPS origin (loopback HTTP is accepted only
  for local tests).
- `PORTAL_WEBSITE_PRIVACY_NOTICE_VERSION` must identify the reviewed current
  notice; submissions for another version reject instead of inventing consent.
- `PORTAL_WEBSITE_INTEGRATION_TOKEN` is a private 32–256-character token provisioned
  outside source control, shared only with the approved trusted sender. Generate
  it from at least 32 cryptographically random bytes rather than choosing a phrase.

The generated self-host configuration leaves the token and origin empty and the
feature disabled. Missing/weak configuration fails closed with 503. The token is
compared using fixed-size SHA-256 digests and timing-safe comparison. Its digest
identifies a sender for persisted rate limits; neither token nor digest is returned
to public callers. Credential rotation must be coordinated with the trusted sender;
rotating the token also changes its sender-scoped retry/rate namespace.

The JSON body contains:

| Field                                            | Contract                                                                                     |
| ------------------------------------------------ | -------------------------------------------------------------------------------------------- |
| `submission_id`                                  | Stable UUID reused for an uncertain retry.                                                   |
| `company_name`, `contact_name`, `email`, `phone` | Bounded, validated contact input; optional phone is an empty string.                         |
| `topic`, `message`                               | Authored training topic and requirements; literal text, no authored HTML execution.          |
| `preferred_dates`, `duration`                    | Bounded requested preferences; no implied confirmed booking.                                 |
| `delivery_type`                                  | `online`, `onsite` or `flexible`.                                                            |
| `time_zone`                                      | Intended recognised IANA time zone.                                                          |
| `locale`                                         | `de` or `en`; authored text is not translated.                                               |
| `privacy_notice_version`, `consent`              | Notice identifier and the literal boolean `true`. This is evidence, not legal certification. |
| `website`                                        | Optional empty honeypot field; non-empty values reject.                                      |

Unknown fields, malformed JSON, oversize streamed bodies, missing consent and
invalid values reject before database delivery. Bodies are bounded to 24,000
bytes. A service-only RPC independently validates the payload and serialises each
sender using a transaction advisory lock. At most 10 new submissions per minute
and 100 per rolling 24 hours are accepted for one integration sender. Retrying the
same UUID and identical validated payload returns the original record, including
after management conversion; a changed retry returns 409. A retry consumes no
additional quota and creates no duplicate history or notifications.
HTTP and SQL accept the same conventional email-address subset as the detail
consumer. Quoted local parts, leading/consecutive dots and control characters
reject before acknowledgement; an accepted address must remain readable in the
management detail projection.

The successful response is `202 {"received":true,"receipt":"<your UUID>"}` only
after a confirmed database response. It exposes no internal enquiry/customer ID,
matching directory record, private message, contact record or management state.
Safe generic failures use 400/401/403/409/413/415/429/503 without database details.
This boundary protects the authorised integration; a public browser form still
needs its own approved spam/abuse controls before activation.

<a id="section-website-enquiries-management-workflow"></a>

## Management workflow

`/enquiries` and its detail routes require current `organisations.manage` and MFA
on every server request. Ordinary lecturers and customer accounts cannot search
or retrieve the intake, even using a guessed identifier. All intake/history/retry
tables are private and RLS-enabled; browser table writes are unavailable. The
original validated payload, including submitted identity and consent, remains
unchanged by triage. Interface text supports DE/EN and existing light/dark/system
themes. Data stays in actor-scoped memory, outside service-worker caches.
Mutations first hold the active caller's profile for share, then acquire the actor
request lock and enquiry row. Supported account changes take that profile for
update, so a decision and role/activity revocation serialize. Permissions are
checked again after the business-lock wait and before a historical receipt or
new write; a conversion retry also requires its current course capability.

Management can search the queue, assign an eligible active colleague, add an
append-only note and move Received → Under Review → Awaiting Customer or Closed.
Closed enquiries can return to review with a reason. A management email action
opens a manual local email draft; it does not send or claim delivery.

Link an existing active organisation first when appropriate. Explicitly confirming
“Create customer and contact” instead reuses the existing directory routines with
the supplied company/contact details. Its request identity and version check
ensure uncertain retries cannot create a second organisation or contact. Company
identity matching remains a human decision; the Portal does not guess membership
from an email domain or grant access based on a submitted company name.

Conversion additionally requires `courses.manage` and MFA. Management chooses an
existing course template or reviews the suggested title and description for a new
company-owned template. The original enquiry stays private and unchanged. It
then reviews exact sessions, time zone and teaching mode and confirms. The same transaction calls
the existing `save_course_run`, creates all sessions and marks the enquiry
Converted. Any invalid/overlapping session rolls back the template/run and enquiry
change together. Concurrent decisions use reviewed versions and row locks, yielding
one conversion. The result remains unpublished and has no job or commercial quote;
the enquiry opens that exact run directly for further planning. An already converted customer
link is preserved. The separate priced client-request workflow is not silently
populated with fabricated fees.

Requirements are currently captured as text. Public file uploads are not enabled
by this endpoint; any later public attachment workflow must reuse bounded file validation
and explicit private resource permissions rather than accepting arbitrary links.

<a id="section-website-enquiries-deployment-and-test-evidence"></a>

## Deployment and test evidence

The self-host router allowlist, exact gateway route (Hostinger Caddy `api-gw` / Academy Envoy `api-ingress`), and explicit read-only worker
mount include only the reviewed `website-enquiries` endpoint. Lookalike/subpaths
remain denied. No backend ports or new services are published. Existing JWT,
production and release gates remain intact; this source does not activate the
normal or hosted endpoint.

Executed focused evidence:

- `cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --test db enquiries`:
  16 real PostgreSQL groups pass, including simultaneous retries/conversions,
  sender limits, denial/MFA/revocation, customer/contact idempotency, rollback and
  preserved original records. Actual `plpgsql_check` reports zero body warnings
  or errors for all five new PL/pgSQL implementations.
  The concurrency cases use explicitly held SQL transactions and observed
  `pg_blocking_pids`, covering both revocation orderings and a capability change
  committed during an enquiry-row wait. No fixed sleep substitutes for a lock assertion.
- `cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --lib website_enquiry_http`:
  native Rust request, authentication, validation, header and acknowledgement-receipt checks
  (replacing the former Deno unit tests).
- `cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --test api enquiries`:
  end-to-end website enquiry API checks against the owned disposable Auth/REST stack
  (replacing the former Deno typecheck).
- Seven frontend unit/component tests pass for authority gating, literal original
  data, safe manual email draft, explicit pending customer creation, stale-version
  protection, DE/EN filters, denial/offline handling and DST/session conversion.
- `npm test`: all 233 tests in 50 files pass on this branch baseline. Shared
  routing/inbox integration and the combined source still require their own gates.
- `cargo run --locked --manifest-path backend/Cargo.toml --features finance-db --example selfhost_check -- --gateway-routing` now exercises 66 cases. The historical pass covered 14 routes.

The canonical runner discovers `backend/tests/api/enquiries.rs`, which exercises the native Rust website-enquiry listener (`backend/crates/luminovia-workers/src/website_enquiry_listener.rs` / `backend/crates/luminovia-db/src/website_enquiry_http.rs`) against
the owned actual Auth/REST database, and `frontend/e2e/enquiries.spec.ts` for real
management/customer/course planning, foreign-account denial and desktop/mobile
DE/EN/theme/accessibility checks. Their actual outcomes must be recorded after
`./portal test` runs; authored tests do not constitute passed acceptance.
Production, real contact delivery and public Website activation remain separate.

<a id="section-delegated-roles-pricing"></a>

<a id="section-delegated-roles-pricing-delegated-roles-and-private-compensation"></a>

# Delegated roles and private compensation

The current user requirement supersedes the earlier freely editable per-offer commission default. Real commercial percentages are private operational configuration. This public repository contains no initial production policy and never guesses one. A fresh install requires an administrator with verified MFA to set the intended policy in the administration interface before publishing a commissioned offer. The acceptance-only fixtures use clearly fictional settings, gated to the owned disposable
test stack.

<a id="section-delegated-roles-pricing-delegation-boundary"></a>

## Delegation boundary

The server reads current database roles. The role catalogue and account directory expose the roles and target actions the caller can manage. The internal self-service editor lets an administrator change their own administration, management, lecturer, participant and company roles while preserving any protected roles. Account activation and permanent deletion use their separate rules. The last active administrative account and active teaching assignments are protected.

An organisation grant is a separate record. The role edit can atomically add the Company role and an active organisation to a manageable account. Removing the role revokes active memberships and keeps historical references. Learner enrolments and organisation memberships keep their own authorisation when roles are combined.

<a id="section-delegated-roles-pricing-private-policy-and-offer-snapshots"></a>

## Private policy and offer snapshots

`private.compensation_policy` is an RLS-enabled, unexposed singleton with no seed row. `configure_compensation_policy` requires administrative gross-finance permission, MFA and the expected current version. Concurrent edits use a shared policy lock and reject stale versions. Audit records contain the new version, without rates.

`commission_access` exposes policy percentages and version only to a current administrative MFA session. Other roles receive capability flags and whether setup is complete. `commission_offer_policy` gives that administrator the captured policy for one offer, so a newer global policy cannot mislabel an existing quote.

Every new commissioned offer captures its own policy version and both percentages in the private offer ledger. Later global changes affect future offers. An explicit administrative reprice is allowed only before any claim history and advances the offer consent version. Original gross currency/unit, residual-conserving cents and the accepted private revenue ledger remain intact.

On upgrade, offers with no claim history move to the role-dependent model and their consent version advances. Their old public rate columns become zero sentinels. Initial policy setup enables their still-empty private policy snapshots. Offers with accepted or cancelled claim history retain their historical pricing model, and every accepted claim/revenue row remains unchanged. No database migration writes a real production policy.

<a id="section-delegated-roles-pricing-quote-and-claim-confidentiality"></a>

## Quote and claim confidentiality

The paginated marketplace (`job_discovery`), exact detail (`job_detail`) and dashboard suggestions (`job_dashboard`) share the current actor's authorised prospective quote. The earlier `job_offers()` interface remains supported with the same pricing boundary. An eligible lecturer sees only their current applicable net amount, derived from the private offer snapshot and actual server role. The current lecturer-actor predicate also includes the administrator role; management alone does not
qualify and receives `null` monetary values for role-dependent offers. An account with additional eligible roles follows the current server predicate, not its visible navigation label. The directly queryable `jobs` table stores no default or alternate lecturer rate for those offers. Company projections expose only their authorised organisations' gross amounts. Revenue and captured-policy RPCs remain administrative.

The displayed `terms_version` of a role-dependent quote is a composite of the base consent version and a role discriminator. The discriminator carries no percentage. Claiming locks the actor profile, validates the current quote token, then delegates to the existing atomic capacity/conflict/contract transaction. Role mutations take the matching profile lock. A stale quote after a role change or reprice returns `terms_changed`; claiming cannot silently accept a different amount. Claim and revenue
triggers independently calculate and validate the accepted net and conserved private revenue. Accepted claims retain the base document/terms version and an immutable compensation snapshot.

Same-request retries first pass the current active-actor and lecturer-eligibility checks. An allowed retry for the same job returns the existing claim identity and its current status, preserving the original accepted terms and amounts. It does not create a fresh confirmed allocation after cancellation, and an old request key grants no retry access after suspension or loss of eligibility. A later senior promotion, global policy edit, cancellation or new quote never rewrites an accepted deal.
Offline/optimistic confirmation remains prohibited.

<a id="section-delegated-roles-pricing-reading-monetary-values-correctly"></a>

## Reading monetary values correctly

Three different states must remain distinct:

| Value and source                                                                     | Meaning                                                                                                                                           | Required handling                                                                                                                  |
| ------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- |
| Numeric `0` in the directly readable job columns for a role-dependent offer          | A storage sentinel; it is not the current actor's quote.                                                                                          | Read the authorised discovery/detail projection or supported `job_offers()` interface instead of calculating a fee from the table. |
| `null` in an authorised prospective quote                                            | No applicable monetary quote is available to that actor, including nonlecturer management or an offer whose private policy is not yet configured. | Preserve `null`, show restricted compensation and disable an unpriced claim. Never coerce absence to zero.                         |
| A numeric amount, including a genuine numeric zero, returned by the authorised quote | The actor's applicable prospective compensation under that offer's captured policy.                                                               | Display the returned value without treating all numeric zeros as missing. The server still decides whether a claim is eligible.    |

The nullable monetary fields belong to the prospective `Job` DTO. Accepted `Claim` amounts are separate immutable snapshots, not placeholders to recompute from a later role or policy. The detail page uses an existing own claim for its accepted terms display.

Consent is more than a checked boolean or the base job version. The current detail page records the displayed job ID, quoted terms version, amount, total, currency, rate unit and terms as one consent fingerprint. A refreshed display cannot reuse consent for different values. The request sends the quoted version and idempotency key to `claim_job`; it sends neither an asserted lecturer role nor a client-calculated accepted price. The server locks and rechecks the actor before accepting the current
quote, and stores the accepted base terms version with the actual immutable compensation snapshot.

Management budgets are another projection. For role-priced offers, `job_lifecycle` returns `max_net_budget` only with current `finance.gross.read` and MFA: it uses the rounded captured senior-tier total per position multiplied by capacity. A legacy offer retains its stored net total multiplied by capacity. This is not the requesting manager's personal quote multiplied by capacity. An explicit `null` budget remains protected and must not fall back to a cached personal price. The UI separately
handles an absent field for compatibility with an older backend. None of these values gives access to a different lecturer's accepted contracts, invoices or private calendar.

<a id="section-delegated-roles-pricing-current-source-ownership"></a>

## Current source ownership

This guide describes the current 36-migration main source, including the merged discovery and role-quote bridge. The relevant reading path is:

| Source                                                                                                                                | Owning contract                                                                                                                                                                                 |
| ------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [Private role-pricing migration](https://github.com/Luminovia-Training-Consulting/Luminovia-Management-Tool/blob/d9d0bed61cd7f353cf1437b9d63b106dcf0330d2/supabase/migrations/20261116020953_delegated_roles_and_private_role_pricing.sql)                  | Current policy/offer snapshots, `job_offers`, role-specific quote versions, claim checks/triggers and the role-aware lifecycle budget. Read its later definitions after the earlier migrations. |
| [Discovery and saved-view migration](https://github.com/Luminovia-Training-Consulting/Luminovia-Management-Tool/blob/d9d0bed61cd7f353cf1437b9d63b106dcf0330d2/supabase/migrations/20261116080735_job_discovery_and_saved_views.sql)                         | Introduces the public discovery/detail/dashboard and own saved-view interfaces. Later private definitions below govern their current quote projection.                                          |
| [Role-aware discovery bridge](https://github.com/Luminovia-Training-Consulting/Luminovia-Management-Tool/blob/d9d0bed61cd7f353cf1437b9d63b106dcf0330d2/supabase/migrations/20261116080748_role_aware_job_discovery.sql)                                     | Owns the current private quote/context helpers and replacement candidate/item/page implementations, including price filters, sorting and cursor context.                                        |
| [Discovery API and DTOs](../frontend/app/lib/jobs.ts)                                                                       | Calls the bounded discovery, exact-detail and dashboard RPCs; validates nullable numeric quotes without coercion and includes observed role context in page keys.                               |
| [Shared DTOs](../frontend/shared/jobs/discovery-schema.ts)                                                                                                    | Prospective `Job.amount` and `Job.total_amount` are nullable; accepted `Claim` amounts remain separate numeric snapshots.                                                                       |
| [Marketplace](../frontend/app/components/templates/JobsBoard.vue) and [job claim client](../frontend/app/lib/job-claim.ts) | Server filters, private saved views and explicit next pages; restricted-price rendering, the full displayed-consent fingerprint and the online claim request.                                   |
| [Lifecycle API](../frontend/app/lib/job-management.ts) and [staffing client](../frontend/app/lib/job-staffing.ts)                         | Read the server budget, preserve an explicitly protected `null` and perform versioned lifecycle actions.                                                                                        |
| [Commercial pricing client](../frontend/app/lib/job-commission.ts)                                                                       | Uses the permission-scoped financial APIs for the captured offer policy; the ordinary job projection does not disclose policy percentages.                                                      |

The former unpaginated `jobsQuery` browser-list path is no longer the marketplace owner. The current server filters before its page boundary; the UI requests 50 results and the API permits 1–100 per page. Loading a page or selecting an own saved view is not an allocation or a replacement for final server checks. [Job discovery](GUIDE.md#section-job-discovery) describes the complete filter, saved-view and paging workflow.

<a id="section-delegated-roles-pricing-current-paginated-quotes-and-cursor-context"></a>

## Current paginated quotes and cursor context

Discovery filters and monetary ordering use the same actor-specific quote returned in each item, exact detail and dashboard suggestion. They do not use public zero sentinels, another tier or the latest global percentages to reprice an existing captured offer. Restricted values remain nullable through SQL, JSON, DTOs and rendering. Unknown amounts fail money bounds, including a minimum of zero, and sort after known amounts in either monetary direction. Their internal ordering sentinel is never
returned as compensation. Original-currency comparisons remain explicit; rate comparisons also require one fee unit.

The server cursor fingerprint binds normalized filters to the current actor, lecturer eligibility/tier marker and current global policy version. A mismatch in that context rejects the old cursor instead of silently continuing a different price order. Other role-list changes need not alter the server fingerprint; current authorization checks still apply. Updating the global policy version therefore invalidates the cursor without rewriting an existing offer's captured quote. The browser also
resets infinite-page state when its observed roles change; that convenience does not replace the server check for changes it has not observed.

Each page rechecks current access. Multiple HTTP pages are not one frozen database snapshot, so new or reordered offers can require a fresh search. The bridge adds private quote/context helpers, not a browser-readable policy table or an alternative claim API. Their explicit execution revokes retain the public invoker wrappers as the entry boundary. Final claims keep the full displayed-consent fingerprint, fresh quote-version validation and immutable accepted snapshots described above; management
budgets remain a separate authorised projection.

<a id="section-delegated-roles-pricing-verification"></a>

## Verification

`backend/tests/db/delegated_pricing.rs` replays the previous schema, creates a historical accepted commission, applies the migration, and verifies exact historical claim/revenue preservation. Its disposable PostgreSQL cases cover subordinate delegation, guest permissions, equal/higher/self protection, invitation rechecks, financial-grant composition, policy setup/CAS/privacy, direct-table sentinels, role-bound consent, mixed-role capacity claims, exact rounding, idempotent accepted receipts and
future-only policy changes. Existing accounts, commission, course-building-block and capacity suites retain independent checks. Native API/browser evidence is reported separately in QA results.

The current Nuxt [job](../frontend/tests/jobs.test.ts), [claim](../frontend/tests/job-claim.test.ts), and [management](../frontend/tests/job-management.test.ts) unit suites check restricted compensation, renewed consent after version/quote changes, and server maximum budgets:

```bash
npm --prefix frontend test -- tests/jobs.test.ts tests/job-claim.test.ts tests/job-management.test.ts tests/job-commission.test.ts
cargo test --locked --manifest-path backend/Cargo.toml --test ops_runtime_1 docs_and_policy
```

Run mutating [delegated-pricing SQL checks](../backend/tests/db/delegated_pricing.rs), [commission API checks](../backend/tests/api/commission.rs) and [Nuxt job browser journeys](../frontend/e2e/jobs.spec.ts) (replacing retired `tests/e2e/roles-pricing.spec.ts`) only through the owned isolated acceptance environment described in [LOCAL_DEVELOPMENT](CONTRIBUTING.md), normally `./portal test`. The SQL, actual Auth/REST/browser and native retained-data stages are distinct evidence. This documentation lists their entry
points without asserting a new execution, operational policy setup, deployment or complete security/legal certification.

The current [job-discovery SQL suite](../backend/tests/db/job_discovery.rs) checks authorised search and paging; [delegated-pricing SQL tests](../backend/tests/db/delegated_pricing.rs) check individual quotes, privacy and immutable claim snapshots. The older [role-percentage discovery probe](https://github.com/Luminovia-Training-Consulting/Luminovia-Management-Tool/blob/3f281bfdc6ff8487ca45a313f73e7fe6a5375782/scripts/role-aware-job-discovery.archived.mjs) documents the superseded model and is not part of current acceptance. The Nuxt [job](../frontend/tests/jobs.test.ts) and [commission](../frontend/tests/job-commission.test.ts) regressions cover strict nullable values and restricted rendering. Exact executed results are reported from the current source run.

<a id="section-permanent-deletion"></a>

<a id="section-permanent-deletion-permanent-deletion--working-implementation-contract"></a>

# Permanent deletion — working implementation contract

User decision on 16 November 2026: confirmed deletion is permanent; no trash or restore. Scope is deletion only. Existing create/edit/role assignment remains in place; no other PR is merged by this task (the only stated exception is already merged PR13). Companies may delete only their own jobs under current database membership. Normal or production data is never touched by tests.

The subsequent direct instruction authorises completing verification and merging PR35 once the current required checks and local acceptance pass. It does not authorise merging other PRs or deploying production.

<a id="section-permanent-deletion-http-boundary"></a>

## HTTP boundary

Extend the existing `accounts/v1` Edge facade, keeping credentials server-only:

- `GET /deletions/access` → `{ can_admin, kinds }`.
- `GET /deletions/operations` → `{ items: [operation] }` for currently authorised incomplete operations; recovery does not depend on browser storage.
- `GET /deletions/resources?kind=&q=&cursor=&limit=` → `{ items: [{id,kind,label,owner_label,can_delete}], next_cursor }`. Administrative metadata only; never private contract/message/calendar contents.
- `POST /deletions/preview` body `{kind,id}` → `{plan_id,kind,id,label,counts,blockers,can_confirm,expires_at}`. Eligible `organisation_contact` previews also include `contact_reassignment` with `course_count`, `company_default_count`, up to 100 active replacement contacts as `{id,name}`, and `has_more` if more eligible contacts exist. Course previews can include `course_reference_links` with visible link destinations for related support tickets and a website enquiry.
- `POST /deletions/confirm` body `{plan_id,request_id,confirmation:"DELETE"}` → `{operation_id,status,kind,id}`. Recompute scope under current authority/locks; a changed preview is a conflict. This starts an irreversible operation, not an archive.
- `POST /deletions/operations/:id` with an empty object resumes/reads that confirmed operation using current authority. `status` is `pending`, `failed` or `completed`; only completed receives a deletion success message. Return202 while uploads or external cleanup are pending.

<a id="section-permanent-deletion-caller-rpcs"></a>

## Caller RPCs

`deletion_access()`, `deletion_operations()`, `deletion_resources(p_kind,p_query,p_cursor,p_limit)`, `deletion_preview(p_kind,p_id)`, `deletion_confirm(p_plan_id,p_request_id,p_confirmation)`, `deletion_status(p_operation_id)` and `deletion_execution(p_operation_id)` are invoker wrappers. Execution yields a short-lived permit bound internally to current actor/assurance/operation; browser-supplied actor/role values never grant authority. All plans/permits/operations are private with RLS and no
direct browser grants.

For a large company, search active replacement contacts by name or open the next page. `deletion_contact_choices(p_plan_id,p_search,p_after_id)` returns `items` and `next_cursor` under that current actor's review. Use the same search when paging. A choice lists only its name and ID.

`reassign_organisation_contact(p_plan_id,p_replacement_id)` is an authenticated native RPC for the internal portal. It requires current `organisations.manage` and the caller's own unexpired contact-deletion preview covering the current direct references. Supply a different active contact from the same organisation, or explicit `null` to clear the selections. The result contains `course_count` and `company_default_count` for the updated rows. The write consumes the reviewed plan. A concurrent edit of an affected course or contact returns a review conflict. Load a fresh preview after a conflict or before separately confirming deletion.

Worker service-only RPCs consume the permit: `_deletion_work(p_operation_id,p_permit_id)` returns the operation projection, exact internal object manifest, `auth_user_id` if applicable, and active-upload count; `_deletion_apply(p_operation_id,p_permit_id)` removes the permitted relational scope after Storage acknowledgements; `_deletion_complete(p_operation_id,p_permit_id,p_storage_removed,p_auth_removed)` verifies target/Auth/Storage absence before reporting completed. Edge sets acknowledgement
flags only after actual native API absence checks and reacquires current caller authority before privileged steps. No worker accepts arbitrary table names, object paths or user identities from the request.

Permits bind the actual executor independently of the original issuer. A currently qualified administrator can recover incomplete administrative/company business operations after issuer revocation or removal; account hierarchy and self protection still apply. Private owner/scoped operations remain with the original authorised person. An account with unfinished private operations cannot be purged into an orphaned cleanup barrier. Recovery lists contain only reduced operation IDs, kinds,
target IDs and status.

<a id="section-permanent-deletion-roots-and-dependencies"></a>

## Roots and dependencies

Use a closed typed registry for managed business roots, covering accounts, documents, jobs, assignments, organisations/contacts, course templates/runs/sessions, taxonomy, wiki/forum/chat/comment/review/enrolment records, announcements/global events, contracts/invoices/payment tracking and personal saved resources. Protect current self/last administrator and existing hierarchy. Dependency conflicts must be explicit; ordinary accepted-snapshot, finance and privacy protections are never disabled.
Do not treat all foreign-key attribution as ownership or blindly cascade into another organisation/shared resource.

The implemented registry addresses UUID roots. Composite-key enrolment/settings rows are dependent records, not arbitrary table or string-key deletion endpoints. Direct private-calendar/availability/saved-view deletion remains owner-only, and another account’s personal or room documents cannot be deleted through administrator authority. Administrators can manage authorised job-scoped material; and private room/message/financial actions retain their existing resource/capability boundaries. Full
administrative business deletion is limited to current administrators, not the account-directory capability of Management alone. Every permanent-delete action rechecks the signed-in account and current permission. Installations can require native MFA for privileged accounts. An account with protected business references can be blocked explicitly; the confirmation is unavailable until those dependencies are resolved. This feature does not override financial retention or erase another person's shared records by attributing ownership to an editor.

An account's native Auth and profile records must actually disappear. Protected business references block deletion explicitly; no inactive profile marker or restorable account substitutes for removal. Historical audit events retain a nullable cleared actor attribution, counted and fingerprinted in the preview; accepted business records remain protected. Confirming an account operation fences/deactivates the target before external cleanup so an old JWT cannot regain application access. Completion
requires native identity absence, not suspension alone.

Posted and voided payment records are retained financial history: previews explicitly block their physical purge and preserve the existing reasoned void/correction workflow. Assignment removal revokes the affected lecturer's course-room/file membership only when no current allocation still grants it; remaining lecturers and unrelated manual room ownership remain intact. Curated business audit entries survive account deletion with a reduced blank actor label, while private deletion activity and
arbitrary details remain excluded from the global audit projection.

For company job roots derive one consistent organisation from stored request/commission/run relationships. Never use display names or grant global jobs.manage. Accepted/invoiced/shared dependencies outside company deletion authority produce a typed blocker; no partial success. A company-specific projection supplies own-job targets without granting staff discussion/net-fee/private-contract access. Close the former-lecturer→client historical-claim bypass in general job read channels.

<a id="section-permanent-deletion-storage-and-uploads"></a>

## Storage and uploads

Exact all-version manifests cover portal-clean and portal-quarantine, including rejected/error/archive versions. Never purge by Storage owner or uploader prefix. Fence new reservations, promotions, database writes and metadata resurrection for confirmed targets; remove bytes only through Storage API. Use service-released upload leases. Do not report completed while any upload can still promote bytes; crashed/stalled work must remain a visible safe pending/failure state, never silently expire
into success.

One immutable version has at most one active writer lease. Existing objects are verified/read on retry instead of issuing conflicting uploads. Every new Storage byte write needs a definite acknowledgement before the lease is released; an unknown transport outcome retains its barrier even when the client promise has rejected. Storage metadata absence alone cannot establish that an accepted remote write or provider cleanup has finished.

Shared SQL upload contract: `deletion_upload_begin(p_document_id,p_version_id)` service-only returns lease UUID after checking the document is not fenced; `deletion_upload_end(p_lease_id)` releases only server-owned lease after all awaited writes/cleanup. `_deletion_work` reports pending leases. Private document/Storage fence helpers must cover exact reserved paths; tests include a delayed promotion racing deletion and post-completion download404.

The deletion worker validates the complete correlated work receipt and every exact bucket/path before its first Storage removal. It also requires a matching completed receipt before reporting success; malformed or incomplete privileged responses fail closed.

<a id="section-permanent-deletion-ui-and-verification"></a>

## UI and verification

An interrupted writer leaves an explicit lease and pending operation. Do not clear that lease while its request or scan can still write. An operator must first prove that the exact owned writer has stopped, review the operation's exact paths and then release only that server lease before retrying cleanup. There is no timer that converts uncertain external work into completed deletion. No production operation is authorised by this implementation document.

Reusable bilingual confirmation dialog binds current actor, target and preview. Show impact/blockers and require explicit irreversible confirmation. No optimistic removal; cancel old queries before post-acknowledgement refresh. Admin console supports typed targets; account/file/job and company-own-job contexts use the same deletion action. Existing archive/moderation actions must not be described as permanent deletion.

For an internal course run, the preview includes its sessions, creation records,
delivery settings, preparation records and linked offers. Linked offers contribute
the same operational records as a direct offer deletion, including publication
plans, invitations and offer creation records. One `DELETE` confirmation applies
the reviewed scope. Reusable templates, unrelated courses and independent evidence
such as protected accounting and used grading records remain outside the cascade.

Check **Verknüpfte Vorgänge / Linked cases** if a course has an independent support ticket or website enquiry. A support manager can remove the course link from the ticket's related records. For an unused unpublished course, a staff member with company and course management can choose **Kurszuordnung entfernen / Remove course link** in the enquiry, record a reason and return the enquiry to review. Its original submission, company and history remain available. Reload the course deletion preview afterwards. Signed lesson records appear as protected dependencies before a course, job, assignment, account or organisation deletion can be confirmed.

If a selected course is blocked during bulk review, choose **Löschbare Kurse erneut prüfen / Review eligible courses again** to load fresh previews for the smaller selection. The narrowed review asks for the same explicit confirmation before starting deletion.

<a id="section-permanent-deletion-accepted-smart-operation-dependencies"></a>

## Accepted smart-operation dependencies

The additive PR35 repair includes initialized delivery/dashboard/contact preferences,
private subscriptions/favourites/notebooks, own acknowledgements and waitlists in
account scopes. A job owns its request briefs/revisions and exact matching/waitlist
notifications; an assignment owns its preparation and exact reminder notifications.
Other users' records, shared tasks, timesheet evidence and protected business
relationships remain blockers. The complete counts and row fingerprints are still
reviewed before confirmation. Notification deliveries in leased, sending or uncertain
states block purge even after lease expiry; application rechecks their rows before
removal. No worker is started by a deletion preview or this migration.

PR-only migration versions follow the complete accepted main prefix so retained-data
upgrades remain append-only. The current document helper keeps its OID/ACL and
delegates to the exact accepted support/qualification predecessor through a revoked
private clone. Dependency and blocker catalogue walks use explicit ordering: a
different PostgreSQL execution plan cannot invalidate unchanged reviewed records.

<a id="section-job-briefing"></a>

<a id="section-job-briefing-optional-job-contacts-and-external-references"></a>

# Optional job contacts and external references

Managers can add optional information in a job's detail page under **Contact and job reference**. The successful creation form also links directly to that section. Both standalone offers and course-backed offers use this same job-scoped editor. Existing offers have empty defaults; no customer contacts or external content are imported automatically.

<a id="section-job-briefing-fields-and-audience"></a>

## Fields and audience

The reference has an optional HTTP/HTTPS URL, an authored link label and an authored description. It may explain that a job follows an external brief or advertisement. A description can also stand alone without a URL. The application renders literal text and opens validated external links with `noopener noreferrer`; it never fetches the destination on the server.

The contact has optional name, email, telephone and notes. The manager chooses **Only after a confirmed claim** (default) or explicitly shares these entered details with **authorised offer viewers**. The internal customer/contact directory stays private and unchanged. This is not a public or anonymous publication.

Only current authorised staff can read this job projection. By default a currently confirmed lecturer sees contact fields; an unassigned viewer receives only a contact-availability hint. Cancellation removes after-claim contact visibility immediately through the refreshed server projection. Role revocation, suspension and loss of job access apply even with an existing token or historical claim. Management reads/writes retain the existing current MFA/capability requirements. Archived jobs remain
readable under their existing ACL and cannot be edited.

Before claiming a published offer, expand **Contact and job reference** to load the details available to your account. A direct link to the section opens it automatically. Each opening refreshes access with the server before displaying contact details.

<a id="section-job-briefing-saving-and-safety"></a>

## Saving and safety

Text limits count Unicode code points like PostgreSQL, so supplementary characters remain readable and editable at the allowed boundary. All fields are optional. Saving empty values removes the visible optional information. The editor freezes its reviewed version and retains the same operation key for an unchanged retry. A concurrent edit produces a conflict; only an explicit reload replaces the draft with fresh server state. Network uncertainty never becomes optimistic success. A current
access-denied response hides retained contact data and any open private draft.

The server rejects unknown payload fields, invalid types, oversized values, invalid email/control characters and URLs with unsafe schemes, missing authority, embedded credentials or impossible ports. The browser canonicalizes valid international domain names and IPv4 spellings before submitting the retry-bound request; the server independently validates ASCII DNS/IPv4 or bracketed IPv6 authority and rejects malformed hosts, backslashes and whitespace. Stored links are parsed again before
rendering; a browser-parser discrepancy retains readable text and an editable repair path without producing an unsafe link. Email/telephone actions open the user's chosen client; the application sends no message.

The information is separate from the accepted financial/contractual snapshot. Updating contact logistics never changes accepted fees, currency, terms, dates or invoice history. Safe job duplication deliberately does not copy these contact/reference fields: the new job's manager reviews and adds them explicitly.

<a id="section-job-briefing-owning-data-and-api"></a>

## Owning data and API

The additive migration `20261116163013_job_briefing_contacts_references.sql` creates `private.job_briefings` and `private.job_briefing_requests`, both with RLS and no direct browser grants. Public wrappers remain security invoker. Their unexposed implementations check current actor/resource authority, lock actor/request/job in a consistent order and use comparison-and-swap versions. Request identity binds actor, job, expected version and the exact original JSON payload. Only safe flags and
version enter the ordinary audit event; personal contact values remain in the private rows.

- `job_briefing(p_job_id)` returns the current authorised projection and write capabilities.
- `save_job_briefing(p_job_id, p_expected_version, p_request_id, p_payload)` stores an explicit complete set and returns confirmed current state.

The actor/job-scoped `job-briefing` query is refreshed after real claims and cancellations, on current capability changes and through bounded polling. No new list/card queries, service, email delivery or production deployment is introduced.

<a id="section-job-briefing-validation-entry-points"></a>

## Validation entry points

- `frontend/tests/job-management.test.ts`: briefing saving, stable retries, conflict/reload, access denial, safe links and visibility.
- `backend/tests/db/job_briefing.rs`: actual PostgreSQL permissions, defaults, strict payloads, races, current role/claim visibility, immutable accepted history, safe duplication and cleanup.
- `backend/tests/api/job_briefing.rs`: real Auth/MFA/REST and existing-token revocation in the canonical disposable stack.
- `frontend/e2e/` (former `tests/e2e/job-briefing.spec.ts`): actual management editing, lecturer claim/cancellation, DE/EN, dark theme, responsive layout and axe on desktop/mobile.

<a id="section-job-briefing-observed-browser-examples"></a>

## Observed browser examples

Both new browser journeys passed on96c3c5c with fictional data. The complete run still requires correction/repetition for its separate existing mobile-board failure; see the relevant pull request checks.

| Layout  | Management, German/light | Revoked contact, English/dark     |
| ------- | ------------------------ | --------------------------------- |
| Desktop | Saved optional details   | Contact hidden after cancellation |
| Mobile  | Saved optional details   | Contact hidden after cancellation |

## Assignment change requests

The open queue and completed history each show the newest requests first. Use **Ältere Änderungsanträge / Older change requests** and **Neuere Änderungsanträge / Newer change requests** to browse the list. An assignment's history follows its own records, including earlier requests. Select a request to review the full proposal and its decision history.

**Company requests.** From an eligible confirmed assignment or **Auftragsänderungen / Assignment changes** in the company portal, choose **Änderung für Auftrag beantragen / Request an assignment change**. Select the values to change and explain why. The company can propose schedule, title, venue and scope updates where available. An active customer price can be proposed in its existing currency and billing unit. Price changes require a separate finance review.

To prepare the same request from a file, expand **Änderungen aus JSON laden / Load changes from JSON**. Use **JSON-Vorlage herunterladen / Download JSON template** for the selected assignment and current revision. Edit `changes`, choose a JSON file or paste its contents, and load it into the form. Review the fields and enter a reason before submitting. `changes` accepts `title`, `location`, `scope`, `sessions`, `gross_amount` and `gross_total_amount` where those fields are available. Each session has `starts_at` and `ends_at` as ISO 8601 timestamps with a UTC offset. Prices use the current company currency and billing unit. A stale revision must be reviewed against the current assignment before submitting.

Management opens the proposal from **Verwaltung → Kursbetrieb → Auftragsänderungen / Administration → Course operations → Assignment changes**. Review the current and proposed values, then **Freigeben und übernehmen / Approve and apply** or record a reason for rejection. The approved operational change applies immediately. The decision, author, timestamp and recorded reason appear in the same request history. Independent legacy cases retain their recorded consent and decisions.

**Earlier and separate consent workflows.** Open **Assignment changes** or follow the link from one of your confirmed jobs.
Create a draft, check the before/after comparison, then submit it for consent.
Management and the assigned lecturer each approve the exact proposal. An
authorised manager can then apply it. Rejection or withdrawal leaves the booking
in place and records the reason. A new version requires fresh consent.

This workflow covers future, unstarted, single-position assignments with no
invoice or invoice-review history. For standalone jobs, a proposal can replace
the complete schedule. A dedicated course can move its existing sessions when
the assignment covers the full schedule and there are no enrolments, confirmed
schedules or dependent records. The course and job session identifiers stay
stable. The workflow also supports operational proposals for location and scope.
Accepted individual terms and rates are fixed in new proposals. Company contacts can propose available schedule,
location and scope changes for their company’s assignment and can read their
own proposals. Their view hides lecturer terms, compensation and decision notes.

Each course-backed offer covers the complete schedule and is allocated to one lecturer. For an eligible shared schedule, management submits the date change once. Future slots without retained evidence can be added or retired when the agreed billing units are preserved. The portal creates one proposal for each affected assignment. Each lecturer and an authorised manager consent to the corresponding version. Management can apply the change once all consents have been recorded. The portal then updates the shared course schedule and the linked assignments together. It preserves the agreed commercial terms and the identifiers of unchanged attendance-backed sessions. The original entries for retired dates remain in the history. The change must preserve the withdrawal deadline for learners with current enrolments.

After management applies a shared schedule change, enrolled learners can open the updated dates from their inbox under **Kurstermine / Course dates**. The notice stays available when a course moves from Premium to Standard while the learner retains access.

Company contacts can propose new dates for their shared courses. Management coordinates the submitted request and asks each affected lecturer for consent. New proposals preserve the lecturers’ agreed terms and fees. Earlier amendments remain in the history.

**Courses → View course** opens the assignment page when exactly one active assignment is available. The page shows its dates, documents and authorised prices. **Open course operations** leads to the course template, preparation and schedule. Administrators and management can apply a reasoned correction to an eligible confirmed single-position assignment. They can retire an erroneous future session. For daily, hourly, and teaching-unit rates, the portal calculates the difference using the corrected schedule and agreed billing unit. Schedule-only corrections carry forward fixed totals and previously negotiated adjustments. Staff with finance permission can also correct the fee as a separate action. The history records the assignment, before and after values, and the staff member who applied the correction. Company contacts submit requests for management to coordinate.

Commissioned net changes require gross-finance authority, retain the original
currency and customer charge, and preserve the original claim and revenue
records. An eligible later invoice uses the jointly accepted amount and stores
a reference to that amendment. The final session still determines when the
assignment can be invoiced. Cancellation records the decision for the complete
block. Compensation for cancellation is a separate finance review.

All decisions require an online database confirmation. The portal keeps the
consent and result history. Any required legal signatures follow the applicable
contract process.

## File malware scanning

Format and exact-byte integrity validation in private quarantine is the default for all multipart document uploads (course files, chat attachments, contracts, and submissions). Existing documents keep their per-version receipts and access rules; Academy branding PNGs use their separate publication path.

To require ClamAV before releasing new uploads or replacements, run a reviewed, digest-pinned `clamd` on host loopback (`127.0.0.1:3310`) or an approved private network (the bundled `clamav` container is retired in Schema 5 `native-compose-v1`) and set these variables in the file worker's private server environment (`luminovia-worker` / `luminovia-api`):

```text
PORTAL_FILE_MALWARE_SCAN=required
PORTAL_CLAMAV_HOST=127.0.0.1
PORTAL_CLAMAV_PORT=3310
```

- `clamd` must report its `VERSION` signature date in UTC; signatures older than 14 days or more than 1 day in the future are rejected.
- Configure stream and file limits to at least 100 MiB and enable `AlertExceedsMax`, `AlertEncryptedArchive`, and `AlertEncryptedDoc`.
- A blocked upload returns HTTP `422` (`scan_rejected`) and remains quarantined. An unreachable scanner, stale signatures, or malformed reply returns HTTP `503` (`scanner_unavailable`) and retains private quarantined bytes for retry with the same `client_id`. Detection names and file contents are never returned in API responses.
- Omit all three settings to use the format-only default. Verify required mode with `cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --test db documents` and `--test api documents` (using the harmless EICAR test fixture on a disposable loopback stack).

## LMS packages

LMS capabilities are split between **Standard** and **Premium** across both the internal Portal (per-company entitlement via **Administration → Companies**, RPCs `company_lms_activation` / `set_company_lms_activation`) and White Label **Academy** installations (signed licence `lms_package`: `standard` or `premium`, with active writes, read-only grace, and denied expiry). Downgrading or pausing Premium retains existing published versions, assessment records, and issued receipts.

| Area | Standard | Premium |
| --- | --- | --- |
| Planning & roster | Templates, drafts, publication, series, archive/restore, timeline, classes, accounts, enrolments, invitations | Shared with Standard |
| Curriculum & materials | Published curriculum links, materials library, metadata, reuse, attendance register, basic completion, programme structure | Internal CMS native module/lesson editor (`course_content_studio`), competency links, instructor rating rollup |
| Assessments & evidence | Native attendance stats (internal portal) | Question bank, native quizzes, text & timed PDF exams, course group chat, graded assignments, weighted gradebook, competencies, portfolio, formal receipts |
| SCORM / H5P / LTI / xAPI | Static sandboxed SCORM, ungraded practice H5P, basic manual LTI resource launch, native progress | Interactive SCORM runtime (`deploy/lms-content/scorm/`), assessed H5P & question imports, LTI Advantage / AGS grading, xAPI delivery & exports |

Routes: internal portal uses `/lms`, `/courses`, `/calendar`, `/courses/<id>/workspace#course-materials`, `#course-curriculum`, and `#course-exam`; Academy uses `/learning` and `/courses/<id>/workspace` (`/courses` redirects to `/learning`).
