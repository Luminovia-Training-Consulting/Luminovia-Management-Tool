/** Register bilingual irreversible-deletion guidance without translating authored target labels. */
import i18n from "../../lib/i18n";

const pairs: Record<string, [string, string]> = {
  releasedChatOwnership: [
    "Verwaltung gemeinsamer Chats übertragen",
    "Transfer management of shared chats",
  ],
  roleAssignments: ["Rollenzuordnungen", "Role assignments"],
  expertiseEntries: ["Fachkenntnisse", "Expertise entries"],
  profileDetails: ["Erweiterte Profilangaben", "Additional profile details"],
  avatarSelections: ["Profilbildzuordnungen", "Profile picture selections"],
  notificationEntries: ["Benachrichtigungen", "Notifications"],
  notificationPreferences: [
    "Benachrichtigungseinstellungen",
    "Notification preferences",
  ],
  deliveryPreferences: ["Zustellungseinstellungen", "Delivery preferences"],
  dashboardPreferences: ["Dashboard-Einstellungen", "Dashboard preferences"],
  contactVisibility: ["Kontaktsichtbarkeit", "Contact visibility"],
  pushSubscriptions: ["Push-Abonnements", "Push subscriptions"],
  calendarSubscriptions: ["Kalenderabonnements", "Calendar subscriptions"],
  personalFavourites: ["Persönliche Favoriten", "Personal favourites"],
  jobWaitlist: ["Wartelisteneinträge", "Waitlist entries"],
  course_preparation_items: ["Vorbereitungsaufgaben", "Preparation tasks"],
  course_exam_settings: ["Klausurplanung", "Exam settings"],
  course_exam_preparation: [
    "Bestätigungen der Klausurvorbereitung",
    "Exam preparation confirmations",
  ],
  course_exam_documents: [
    "Verknüpfte Klausurunterlagen",
    "Exam document links",
  ],
  course_timed_exams: ["Zeitgebundene Klausuren", "Timed exams"],
  course_text_exam_versions: [
    "Fassungen schriftlicher Klausuren",
    "Written exam versions",
  ],
  course_exam_time_revisions: [
    "Änderungen der Klausurbearbeitungszeit",
    "Exam time adjustments",
  ],
  course_access_preparation: [
    "Bestätigungen zum Kurszugang",
    "Course access confirmations",
  ],
  course_readiness_settings: [
    "Einstellungen zur Kursbereitschaft",
    "Course readiness settings",
  ],
  course_readiness_tasks: ["Aufgaben vor Kursstart", "Pre-course tasks"],
  course_readiness_events: [
    "Verlauf der Kursvorbereitung",
    "Course preparation history",
  ],
  course_instruction_receipts: [
    "Bestätigungen der Kursanweisungen",
    "Course instruction acknowledgements",
  ],
  course_start_policies: ["Regeln für den Kursstart", "Course start rules"],
  course_start_alerts: ["Hinweise zum Kursstart", "Course start alerts"],
  course_class_assignments: ["Klassenzuordnungen", "Class assignments"],
  course_meeting_links: ["Meeting-Links", "Meeting links"],
  training_course_copy_requests: [
    "Kopiervorgänge für Kurse",
    "Course copy requests",
  ],
  training_control_acknowledgements: [
    "Bestätigungen im Leitstand",
    "Operations acknowledgements",
  ],
  training_control_escalations: [
    "Eskalationen im Leitstand",
    "Operations escalations",
  ],
  course_material_metadata_revisions: [
    "Änderungen an Kursmaterialien",
    "Course material revisions",
  ],
  course_resources: ["Kursmaterialien", "Course resources"],
  course_attendance_audit: [
    "Änderungen an Anwesenheitslisten",
    "Attendance changes",
  ],
  course_questions: ["Kursfragen", "Course questions"],
  course_feedback: ["Kursfeedback", "Course feedback"],
  course_quizzes: ["Kursübungen", "Course quizzes"],
  course_quiz_versions: ["Fassungen von Kursübungen", "Course quiz versions"],
  course_completion_records: ["Kursabschlüsse", "Course completion records"],
  website_enquiries: ["Webanfragen", "Website enquiries"],
  course_welcome_revisions: [
    "Fassungen der Kursbegrüßung",
    "Course welcome revisions",
  ],
  academy_course_instructors: [
    "Lehrkraftzuordnungen der Academy",
    "Academy instructor assignments",
  ],
  academy_course_material_intake: [
    "Materialeingänge der Academy",
    "Academy material intake",
  ],
  academy_course_draft_requests: [
    "Entwurfsvorgänge der Academy",
    "Academy draft requests",
  ],
  academy_preparation_requests: [
    "Vorbereitungsvorgänge der Academy",
    "Academy preparation requests",
  ],
  course_submission_settings: [
    "Einstellungen für Abgaben",
    "Course submission settings",
  ],
  course_submissions: ["Abgaben von Teilnehmenden", "Learner submissions"],
  learning_program_courses: [
    "Zuordnungen zu Lernprogrammen",
    "Learning programme links",
  ],
  course_closeout_reviews: [
    "Abschlussprüfungen durch das Management",
    "Course closeout reviews",
  ],
  course_content_revisions: [
    "Fassungen von Kursinhalten",
    "Course content revisions",
  ],
  course_content_drafts: ["Entwürfe von Kursinhalten", "Course content drafts"],
  course_gradebook_policies: ["Bewertungsregeln", "Gradebook policies"],
  course_assignments: ["Kursaufgaben", "Course assignments"],
  lms_course_competency_pins: [
    "Kompetenzzuordnungen",
    "Course competency links",
  ],
  learning_portfolio_shares: ["Portfolio-Freigaben", "Portfolio shares"],
  course_curriculum_reviews: ["Lehrplanprüfungen", "Curriculum reviews"],
  lms_peer_rounds: ["Peer-Feedbackrunden", "Peer feedback rounds"],
  lti_course_registrations: [
    "Registrierte externe Lernwerkzeuge",
    "External learning tool registrations",
  ],
  course_completion_policies: ["Abschlussregeln", "Completion policies"],
  course_scorm_packages: [
    "Verknüpfte SCORM-Lernpakete",
    "Linked SCORM learning packages",
  ],
  course_h5p_packages: [
    "Verknüpfte H5P-Lernpakete",
    "Linked H5P learning packages",
  ],
  course_xapi_delivery_status: [
    "Übermittlungen von Lernaktivitäten",
    "Learning activity deliveries",
  ],
  lti_registration_grants: [
    "Freigaben externer Lernwerkzeuge",
    "External learning tool grants",
  ],
  courseTeachingOutlines: [
    "Zuordnungen zum roten Faden",
    "Teaching outline links",
  ],
  courseLessonLogVersions: [
    "Signierte Klassenbuchfassungen",
    "Signed class log revisions",
  ],
  courseNotebooks: ["Eigene Kursnotizen", "Own course notes"],
  courseResourceAcknowledgements: [
    "Lesebestätigungen für Kursmaterial",
    "Course material acknowledgements",
  ],
  emailDeliveries: ["E-Mail-Zustellvorgänge", "Email delivery records"],
  pushDeliveries: ["Push-Zustellvorgänge", "Push delivery records"],
  teachingPreparation: ["Unterrichtsvorbereitung", "Teaching preparation"],
  clientRequestBriefs: ["Kursanfragebeschreibungen", "Course request briefs"],
  clientRequestRevisions: [
    "Frühere Kursanfragefassungen",
    "Course request revisions",
  ],
  pendingExternalDeliveries: [
    "Externe Zustellungen zuerst abschließen oder eindeutig klären",
    "Complete or resolve uncertain external deliveries first",
  ],
  attentionPreferences: [
    "Ruhezeiten und Erinnerungseinstellungen",
    "Quiet hours and reminder preferences",
  ],
  welcomeProgress: ["Einführungsfortschritt", "Welcome guide progress"],
  chatMemberships: ["Chatmitgliedschaften", "Chat memberships"],
  messageReactions: ["Nachrichtenreaktionen", "Message reactions"],
  companyMemberships: ["Unternehmenszuordnungen", "Company memberships"],
  invitationRecords: ["Einladungsnachweise", "Invitation records"],
  assignmentHistory: ["Zuweisungsverlauf", "Assignment history"],
  jobChangeRecords: ["Gespeicherte Auftragsänderungen", "Recorded job changes"],
  jobBriefings: [
    "Auftragsinformationen und Kontakte",
    "Job information and contacts",
  ],
  jobBriefingRequests: [
    "Gespeicherte Änderungen der Auftragsinformationen",
    "Recorded job information changes",
  ],
  companyCourseRequests: [
    "Kursanfragen des Unternehmens",
    "Company course requests",
  ],
  jobPricingRecords: ["Auftragskonditionen", "Job pricing records"],
  jobDispatchRecords: ["Auftragsplanung", "Job dispatch records"],
  jobPublicationEmailRecords: [
    "E-Mail-Vorgänge zur Auftragsveröffentlichung",
    "Job publication email records",
  ],
  customerOrderReceipts: [
    "Bestätigungen für Unternehmensaufträge",
    "Company order receipts",
  ],
  assignmentPricingRecords: [
    "Zuweisungskonditionen",
    "Assignment pricing records",
  ],
  companyLecturerDecisions: [
    "Entscheidungen zur Lehrkraft",
    "Company lecturer decisions",
  ],
  emergencyAssignmentDays: ["Notfalleinsätze", "Emergency assignments"],
  assignmentWithdrawals: ["Rücktrittsanfragen", "Withdrawal requests"],
  assignmentWithdrawalCommands: [
    "Gespeicherte Änderungen an Rücktrittsanfragen",
    "Recorded withdrawal changes",
  ],
  jobSubstitutions: ["Vertretungen", "Substitutions"],
  replacementOffers: ["Ersatzangebote", "Replacement offers"],
  replacementOfferRequests: [
    "Gespeicherte Änderungen an Ersatzangeboten",
    "Recorded replacement offer changes",
  ],
  courseJobRecords: ["Kurs-Auftragszuordnungen", "Course job records"],
  organisationDetails: [
    "Interne Unternehmensangaben",
    "Internal organisation details",
  ],
  courseTopicAssignments: ["Kursthemenzuordnungen", "Course topic assignments"],
  messageRevisions: [
    "Frühere Nachrichtenfassungen",
    "Previous message revisions",
  ],
  messageVersions: [
    "Gespeicherte Nachrichtenfassungen",
    "Saved message versions",
  ],
  mentionRecords: ["Erwähnungszuordnungen", "Mention records"],
  mentionOperations: [
    "Gespeicherte Erwähnungsvorgänge",
    "Recorded mention operations",
  ],
  fileOrganisation: [
    "Persönliche Dateiordner und Schlagwörter",
    "Personal file folders and tags",
  ],
  announcementVersions: ["Ankündigungsfassungen", "Announcement versions"],
  announcementPublications: [
    "Ankündigungsveröffentlichungen",
    "Announcement publications",
  ],
  announcementAcknowledgements: [
    "Lesebestätigungen für Ankündigungen",
    "Announcement acknowledgements",
  ],
  announcementOperations: [
    "Gespeicherte Ankündigungsänderungen",
    "Recorded announcement changes",
  ],
  calendarChangeRecords: [
    "Gespeicherte Kalenderänderungen",
    "Recorded calendar changes",
  ],
  qualificationStates: ["Qualifikationsstände", "Qualification states"],
  qualificationEvidence: ["Qualifikationsnachweise", "Qualification evidence"],
  qualificationHistory: ["Qualifikationsverlauf", "Qualification history"],
  qualificationOperations: [
    "Gespeicherte Qualifikationsänderungen",
    "Recorded qualification changes",
  ],
  forumPostVersions: ["Frühere Beitragsfassungen", "Previous post versions"],
  forumSubscriptions: ["Forenabonnements", "Forum subscriptions"],
  forumReports: ["Beitragsmeldungen", "Post reports"],
  protectedPaymentHistory: [
    "Gebuchte Zahlungen bleiben erhalten; nutze die dokumentierte Stornierung",
    "Posted payments are retained; use the audited void action",
  ],
  auditAttributions: [
    "Verlaufseinträge bleiben ohne Personenzuordnung erhalten",
    "History entries retained without account attribution",
  ],
  pendingPersonalDeletions: [
    "Persönliche Löschvorgänge zuerst abschließen",
    "Complete personal deletion operations first",
  ],
  uncertain: [
    "Die Bestätigung wurde gesendet. Das Ergebnis ist noch unbekannt. Prüfe denselben Vorgang erneut.",
    "Confirmation was sent. Its outcome is still unknown. Check the same operation again.",
  ],
  pendingOperations: [
    "Unvollständige Löschvorgänge",
    "Incomplete deletion operations",
  ],
  versions: ["Dateiversionen", "File versions"],
  revisions: ["Gespeicherte Fassungen", "Saved revisions"],
  jobSessions: ["Auftragstermine", "Job sessions"],
  jobRequirements: ["Auftragsanforderungen", "Job requirements"],
  assignmentSessions: ["Zugewiesene Termine", "Assigned sessions"],
  building_block: ["Kursbausteine", "Course building blocks"],
  title: ["Endgültig löschen", "Delete permanently"],
  jobTitle: ["Auftrag endgültig löschen", "Permanently delete job"],
  intro: [
    "Verwalte löschbare Einträge anhand ihrer aktuellen Berechtigungen.",
    "Manage deletable records under your current permissions.",
  ],
  ownJobs: [
    "Eigene Aufträge endgültig löschen",
    "Permanently delete your own jobs",
  ],
  ownJobsHelp: [
    "Diese Liste enthält ausschließlich Aufträge deiner aktuell zugeordneten Unternehmen.",
    "This list contains only jobs belonging to your current company memberships.",
  ],
  action: ["Endgültig löschen", "Delete permanently"],
  shortAction: ["Löschen", "Delete"],
  shortActionNamed: ["Löschen: {{name}}", "Delete: {{name}}"],
  deleteTemplate: ["Vorlage löschen", "Delete template"],
  deleteTemplateNamed: [
    "Vorlage löschen: {{name}}",
    "Delete template: {{name}}",
  ],
  deleteCourseRun: ["Kurs löschen", "Delete course"],
  deleteCourseRunNamed: ["Kurs löschen: {{name}}", "Delete course: {{name}}"],
  accessRetry: ["Löschstatus prüfen", "Retry delete access"],
  accessRetryNamed: [
    "Löschrechte für {{name}} konnten nicht geprüft werden ({{code}}) – erneut versuchen",
    "Could not check delete access for {{name}} ({{code}}) – retry",
  ],
  actionNamed: ["Endgültig löschen: {{name}}", "Delete permanently: {{name}}"],
  irreversible: [
    "Diese Löschung ist unwiderruflich. Es gibt keinen Papierkorb und keine Wiederherstellung.",
    "This deletion is irreversible. There is no trash or restore.",
  ],
  impact: ["Umfang der Löschung", "Deletion impact"],
  plannedImpact: ["Geplanter Löschumfang", "Planned deletion impact"],
  courseDeliveryCascade: [
    "Die Bestätigung löscht diese Durchführung mit den oben aufgeführten Zuweisungen, Chaträumen und zugehörigen Einträgen.",
    "Confirmation deletes this course run together with the assignments, chat rooms and related records listed above.",
  ],
  blockers: ["Löschung derzeit gesperrt", "Deletion currently blocked"],
  blocked: [
    "Geschützte oder gemeinsam genutzte Abhängigkeiten verhindern die Löschung. Die angezeigten Daten bleiben erhalten.",
    "Protected or shared dependencies prevent deletion. The displayed records remain in place.",
  ],
  linkedAssignments: ["Verknüpfte Aufträge", "Linked assignments"],
  linkedAssignmentsHelp: [
    "Öffne den jeweiligen Auftrag, um seinen Status, seine Daten und seine Löschmöglichkeiten zu prüfen. Prüfe danach den Löschumfang der Durchführung erneut.",
    "Open each assignment to review its status, records and deletion options. Then check the course run’s deletion impact again.",
  ],
  courseSessionsHelp: [
    "Prüfe hier die gespeicherten Termine der Durchführung. Bei gebundenen Aufträgen findest du die Terminänderung im jeweiligen Auftrag.",
    "Review the sessions saved for this run. For linked assignments, open the assignment to change its schedule.",
  ],
  courseDatesIncluded: [
    "Die aufgeführten Kurstermine gehören zur Löschung dieser Durchführung. Die Kursvorlage kannst du für weitere Durchführungen verwenden.",
    "Deleting this run includes the listed sessions. You can reuse the course template for future runs.",
  ],
  reviewCourseSessions: ["Zu den Kursterminen", "Go to course sessions"],
  linkedCourseRuns: [
    "Durchführungen mit dieser Vorlage",
    "Runs using this template",
  ],
  templateRunsBlocked: [
    "Die aufgeführten Durchführungen verwenden diese Vorlage und verhindern aktuell ihre Löschung. Prüfe die Verknüpfungen und lade danach die Vorschau neu.",
    "The listed runs use this template and currently prevent its deletion. Review the links, then reload the preview.",
  ],
  bulkCourseReview: ["Auswahl löschen", "Delete selected"],
  bulkCourseTitle: ["Ausgewählte Kurse löschen", "Delete selected courses"],
  bulkCourseReviewFailed: [
    "Die Löschvorschau für diesen Kurs konnte nicht geladen werden.",
    "The deletion preview for this course could not be loaded.",
  ],
  bulkCourseBlocked: [
    "Die Auswahl enthält Kurse, deren Löschung noch gesperrt ist. Passe die Auswahl an oder prüfe sie erneut.",
    "Some selected courses cannot be deleted yet. Adjust the selection or review it again.",
  ],
  bulkCourseAcknowledge: [
    "Ich bestätige die endgültige Löschung der ausgewählten Kurse und der angezeigten zugehörigen Einträge.",
    "I confirm the permanent deletion of the selected courses and the related records shown.",
  ],
  bulkCourseCompleted_one: [
    "{{count}} Kurs endgültig gelöscht.",
    "{{count}} course permanently deleted.",
  ],
  bulkCourseCompleted_other: [
    "{{count}} Kurse endgültig gelöscht.",
    "{{count}} courses permanently deleted.",
  ],
  bulkCourseStopped: [
    "Die Sammellöschung wurde bei „{{name}}“ unterbrochen. Prüfe die übrige Auswahl erneut.",
    "Bulk deletion stopped at “{{name}}”. Review the remaining selection again.",
  ],
  bulkCourseRunning: [
    "Kurse löschen · {{done}} von {{total}} abgeschlossen",
    "Deleting courses · {{done}} of {{total}} complete",
  ],
  bulkChanged: [
    "Auswahl geändert · Prüfung verwerfen",
    "Selection changed · Discard review",
  ],
  bulkChecking: [
    "Löschprüfung · {{done}} von {{total}} geprüft",
    "Deletion check · {{done}} of {{total}} reviewed",
  ],
  bulkOpenReview: [
    "Löschprüfung öffnen ({{total}})",
    "Open deletion review ({{total}})",
  ],
  bulkMinimize: ["Verkleinern und weiterarbeiten", "Minimize and keep working"],
  bulkStay: [
    "Bleibe auf dieser Seite und behalte die Auswahl. Beim Verlassen werden keine weiteren Löschungen gestartet.",
    "Stay on this page and keep the selection. Leaving stops further deletions.",
  ],
  bulkResult: [
    "Löschbericht · {{done}} von {{total}} gelöscht",
    "Deletion report · {{done}} of {{total}} deleted",
  ],
  bulkCourseResume: [
    "Eine ausstehende Löschung kannst du unter „Unvollständige Löschvorgänge“ fortsetzen.",
    "You can resume a pending deletion under Incomplete deletion operations.",
  ],
  typeDelete: ["Zur Bestätigung DELETE eingeben", "Type DELETE to confirm"],
  acknowledge: [
    "Ich habe den angezeigten Umfang geprüft und möchte diese Daten endgültig löschen.",
    "I reviewed the displayed impact and want to permanently delete these records.",
  ],
  acknowledgeJob: [
    "Ich habe den Umfang geprüft und möchte diesen Auftrag samt den aufgeführten Daten endgültig löschen.",
    "I reviewed the impact and want to permanently delete this job and the listed records.",
  ],
  confirm: ["Jetzt unwiderruflich löschen", "Delete irreversibly now"],
  previewLoading: [
    "Der Löschumfang wird geprüft …",
    "Checking what will be deleted …",
  ],
  confirming: [
    "Die Löschung wird ausgeführt …",
    "Permanent deletion is in progress …",
  ],
  pending: [
    "Löschung läuft noch. Die Bereinigung ist noch nicht vollständig bestätigt.",
    "Deletion is still pending. Cleanup has not been fully confirmed.",
  ],
  failed: [
    "Die Löschung wurde nicht abgeschlossen. Prüfe den Vorgang erneut; es wird kein Erfolg angenommen.",
    "Deletion has not completed. Check the operation again; success is not assumed.",
  ],
  completed: [
    "Die endgültige Löschung wurde vollständig bestätigt.",
    "Permanent deletion has been fully confirmed.",
  ],
  operation: ["Vorgang: {{id}}", "Operation: {{id}}"],
  resume: ["Vorgang erneut prüfen / fortsetzen", "Check / resume operation"],
  error: [
    "Die Anfrage konnte nicht bestätigt werden. Prüfe Verbindung und aktuelle Berechtigungen und versuche es erneut.",
    "The request could not be confirmed. Check your connection and current permissions, then retry.",
  ],
  denied: [
    "Du hast aktuell keine Berechtigung für diesen Löschbereich.",
    "You currently have no permission to access this deletion area.",
  ],
  signInAgain: [
    "Deine Anmeldung konnte nicht bestätigt werden. Melde dich erneut an und prüfe den Löschvorgang.",
    "Your session could not be verified. Sign in again and check the deletion status.",
  ],
  templateAccess: [
    "Für Kursvorlagen gelten eigene Löschrechte. Bei Firmenvorlagen können verknüpfte Durchführungen oder Bausteine die Löschung einschränken.",
    "Course templates have separate deletion permissions. Linked runs or building blocks can restrict deletion of company templates.",
  ],
  verifyOperation: [
    "Die Löschung wurde nicht als abgeschlossen bestätigt. Prüfe nach Klärung deiner Zugriffsrechte, ob ein Vorgang offen ist.",
    "Deletion has not been confirmed as complete. Once access is restored, check for a pending operation.",
  ],
  reviewChanged: [
    "Die Anfrage konnte nicht bestätigt werden. Die Vorschau ist möglicherweise veraltet oder der Löschumfang hat sich geändert. Lade eine neue Vorschau und prüfe die Abhängigkeiten.",
    "The request could not be confirmed. The preview may be outdated or the deletion scope may have changed. Load a fresh preview and review the dependencies.",
  ],
  expires: [
    "Die Vorschau ist abgelaufen. Lade eine neue Vorschau und prüfe sie erneut.",
    "The preview expired. Load a fresh preview and review it again.",
  ],
  reload: ["Neue Vorschau laden", "Load fresh preview"],
  kind: ["Art des Eintrags", "Resource type"],
  search: ["Einträge suchen", "Search records"],
  empty: ["Keine passenden Einträge vorhanden.", "No matching records."],
  previous: ["Zurück zur ersten Seite", "Back to first page"],
  next: ["Weitere Einträge", "More records"],
  count: ["{{name}}: {{count}}", "{{name}}: {{count}}"],
  protected: ["Geschützt", "Protected"],
  linkedRecordType: [
    "Verknüpfte Daten ({{type}})",
    "Linked records ({{type}})",
  ],
  resources: ["Einträge", "Records"],
  cancel: ["Schließen", "Close"],
  account: ["Konten", "Accounts"],
  document: ["Dokumente", "Documents"],
  job: ["Aufträge", "Jobs"],
  assignment: ["Zuweisungen", "Assignments"],
  organisation: ["Unternehmen", "Organisations"],
  organisation_contact: ["Unternehmenskontakte", "Organisation contacts"],
  courseContactSettings: ["Kurskontakt-Zuordnungen", "Course contact links"],
  courseEnrolments: ["Kursteilnahmen", "Course enrolments"],
  courseAttendance: ["Anwesenheitseinträge", "Attendance entries"],
  courseAttendanceEvidence: ["Anwesenheitsnachweise", "Attendance evidence"],
  courseEvaluations: ["Kursevaluationen", "Course evaluations"],
  courseExamResults: ["Prüfungsergebnisse", "Exam results"],
  teachingTimesheets: ["Leistungsnachweise", "Teaching timesheets"],
  supportTickets: ["Supporttickets", "Support tickets"],
  courseCreatorDrafts: ["Kurserstellungsdaten", "Course creation records"],
  courseDeliverySettings: ["Kursdurchführung", "Course delivery settings"],
  sessionDeliverySettings: ["Termindetails", "Session delivery settings"],
  coursePreparationConfirmations: [
    "Vorbereitungsbestätigungen",
    "Preparation confirmations",
  ],
  courseWeightedPolicies: [
    "Richtlinien für gewichtete Kursnoten",
    "Weighted grading policies",
  ],
  companyDispatchContactSettings: [
    "Standardkontakt für Aufträge",
    "Default contact for teaching offers",
  ],
  replaceContactBeforeDeletion: [
    "Entferne oder ersetze zuerst die Kontaktzuordnung im Kurs-Workspace oder unter „Klassen und Auftragskontakt“ beim Unternehmen.",
    "Remove or replace the contact assignment in the course workspace or the company's assignment defaults first.",
  ],
  contactReassignmentTitle: [
    "Kontaktzuordnungen ändern",
    "Change contact assignments",
  ],
  contactReassignmentImpact: [
    "Betroffene Zuordnungen · Kurse {{courses}} · Standardkontakt für Aufträge {{defaults}}",
    "Affected assignments · Courses {{courses}} · Company default {{defaults}}",
  ],
  contactReplacement: ["Ersatzkontakt", "Replacement contact"],
  contactSelectReplacement: ["Auswahl treffen", "Choose an option"],
  contactClearOption: [
    "Zuordnungen ohne Ersatz entfernen",
    "Clear assignments without replacement",
  ],
  contactReplacementHelp: [
    "Aktive Kontakte dieses Unternehmens stehen als Ersatz zur Auswahl. Die Änderung der Zuordnungen und die Löschung werden getrennt bestätigt.",
    "You can choose an active contact from this company. Changing assignments and deleting the contact require separate confirmations.",
  ],
  contactConfirmReplacement: ["Zuordnungen übertragen", "Transfer assignments"],
  contactConfirmClear: ["Zuordnungen entfernen", "Clear assignments"],
  contactSearch: [
    "Aktive Kontakte nach Namen suchen",
    "Find active contacts by name",
  ],
  contactSearchAction: ["Kontakte suchen", "Search contacts"],
  contactShowFirst: ["Zur ersten Auswahl", "Back to first contact page"],
  contactShowMore: ["Weitere Kontakte anzeigen", "Show more contacts"],
  contactSearchEmpty: [
    "Keine passenden Kontakte gefunden.",
    "No matching contacts found.",
  ],
  contactSearchError: [
    "Die Kontakte konnten nicht geladen werden. Lade die Löschvorschau erneut.",
    "The contacts could not be loaded. Reload the deletion preview.",
  ],
  courseReferenceTitle: ["Verknüpfte Vorgänge", "Linked cases"],
  courseReferenceHelp: [
    "Prüfe die Kurszuordnung im jeweiligen Vorgang. Sobald sie dort entfernt wurde, lade die Löschvorschau erneut.",
    "Review the course link in each case. After removing the link there, reload the deletion preview.",
  ],
  courseReferenceSupport: ["Supportticket öffnen", "Open support ticket"],
  courseReferenceSupportNumber: [
    "Supportticket {{number}} öffnen",
    "Open support ticket {{number}}",
  ],
  courseReferenceEnquiry: ["Website-Anfrage öffnen", "Open website enquiry"],
  bulkCourseReviewEligible: [
    "Löschbare Kurse erneut prüfen ({{count}})",
    "Review eligible courses again ({{count}})",
  ],
  contactReassignmentSaving: [
    "Kontaktzuordnungen werden aktualisiert …",
    "Updating contact assignments…",
  ],
  contactReassignmentSaved: [
    "Kontaktzuordnungen aktualisiert · Kurse {{courses}} · Standardkontakt für Aufträge {{defaults}}. Prüfe den neuen Löschumfang.",
    "Contact assignments updated · Courses {{courses}} · Company default {{defaults}}. Review the new deletion impact.",
  ],
  contactReassignmentStale: [
    "Die Zuordnungen oder der Ersatzkontakt haben sich geändert. Lade eine neue Vorschau und prüfe sie.",
    "The assignments or replacement contact changed. Load and review a new preview.",
  ],
  contactReassignmentFailed: [
    "Die Änderung konnte nicht bestätigt werden. Lade eine neue Vorschau und prüfe den aktuellen Stand.",
    "The change could not be confirmed. Load a new preview and check the current status.",
  ],
  course_template: ["Kursvorlagen", "Course templates"],
  course_run: ["Kursdurchläufe", "Course runs"],
  course_session: ["Kurstermine", "Course sessions"],
  taxonomy: ["Themen und Werkzeuge", "Topics and tools"],
  topic: ["Themen", "Topics"],
  wiki_page: ["Wiki-Seiten", "Wiki pages"],
  knowledge_category: ["Wissenskategorien", "Knowledge categories"],
  forum_thread: ["Forenthemen", "Forum threads"],
  forum_post: ["Forenbeiträge", "Forum posts"],
  chat_room: ["Chaträume", "Chat rooms"],
  message: ["Nachrichten", "Messages"],
  resource_comment: ["Kommentare", "Comments"],
  course_review: ["Kursbewertungen", "Course reviews"],
  course_enrolment: ["Kurseinschreibungen", "Course enrolments"],
  announcement: ["Ankündigungen", "Announcements"],
  global_event: ["Globale Termine", "Global events"],
  contract: ["Verträge", "Contracts"],
  invoice: ["Rechnungen", "Invoices"],
  jobMatchingRequirements: [
    "Vermittlungsanforderungen",
    "Matching requirements",
  ],
  jobPublicationPlans: ["Veröffentlichungspläne", "Publication plans"],
  jobPublicationInvitees: ["Einladungen zu Aufträgen", "Job invitations"],
  jobPublicationRequests: [
    "Veröffentlichungsvorgänge",
    "Publication operations",
  ],
  jobCreatorDrafts: ["Auftragsentwürfe", "Job drafts"],
  assignmentDeliverySnapshots: [
    "Zuweisungsdetails",
    "Assignment delivery snapshots",
  ],
  assignmentRemovalAppeals: ["Einsprüche zur Zuweisung", "Assignment appeals"],
  partialTeachingReplacements: ["Teilvertretungen", "Partial replacements"],
  lecturerExpenses: ["Auslagen von Lehrkräften", "Lecturer expenses"],
  invoiceItems: ["Rechnungspositionen", "Invoice line items"],
  payment: ["Zahlungen", "Payments"],
  personal_event: ["Eigene Termine", "Personal events"],
  availability: ["Verfügbarkeit", "Availability"],
  saved_job_view: ["Gespeicherte Ansichten", "Saved views"],
};
for (const language of ["de", "en"] as const)
  i18n.addResourceBundle(
    language,
    "deletions",
    Object.fromEntries(
      Object.entries(pairs).map(([key, value]) => [
        key,
        value[language === "de" ? 0 : 1],
      ]),
    ),
    true,
    true,
  );
