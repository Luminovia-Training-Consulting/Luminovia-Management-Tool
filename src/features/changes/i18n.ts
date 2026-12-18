/** Interface-only German/English resources for contractual amendments. Authored
 * reasons, scope and terms remain in their original language. */
import i18n from "../../lib/i18n";
const de = {
  fixedSchedule:
    "Die vereinbarten Termine bleiben fest. Kursweite Terminänderungen koordiniert das Management.",
  linkedSessionCount:
    "Beim Verschieben bleiben die vorhandenen Kurstermine und ihre Anzahl erhalten.",
  title: "Änderungsanträge",
  deskIntro:
    "Auftragsänderungen, Rücktritte, Krankmeldungen und Vertretungen im Zusammenhang mit dem jeweiligen Auftrag.",
  caseViews: "Vorgangsansicht",
  openCases: "Offene Vorgänge",
  caseHistory: "Verlauf",
  caseActions: "Auftragsaktionen",
  case_withdraw: "Rücktritt melden",
  withdrawalType: "Rücktritt",
  cancellationType: "Stornierung",
  startCancellation: "Stornierung beantragen",
  case_sick: "Krankmeldung erfassen",
  case_cover: "Übergabe oder Vertretung organisieren",
  openHandover: "Besetzung am Auftrag öffnen",
  openCourses: "Kurse und Aufträge öffnen",
  openCalendar: "Kalender öffnen",
  noCaseAssignments:
    "Hier sind keine passenden Aufträge verfügbar. Weitere Aufträge findest du im Kalender oder in der Kursliste.",
  withdrawalQueue: "Rücktritte zur Prüfung",
  closedCaseLog: "Abgeschlossene Rücktritte, Krankmeldungen und Übergaben",
  noPastAmendments: "Keine abgeschlossenen Änderungsanträge vorhanden.",
  noCases: "Keine passenden Vorgänge vorhanden.",
  reviewWithdrawal: "Rücktritt am Auftrag prüfen",
  event_cancelled: "Auftrag storniert",
  event_substituted_out: "Auftrag übergeben",
  event_emergency_day_released:
    "Krankmeldung erfasst · Unterrichtstag freigegeben",
  newerEvents: "Neuere Einträge",
  olderEvents: "Ältere Einträge",
  casePages: "Änderungsanträge durchblättern",
  newerRequests: "Neuere Änderungsanträge",
  olderRequests: "Ältere Änderungsanträge",
  moreWithdrawals: "Weitere Rücktritte laden",
  classLog: "Klassenbuch",
  intro:
    "Bestätigte Aufträge gemeinsam ändern: Original und Änderung bleiben nachvollziehbar erhalten.",
  scopeHint:
    "Einzelaufträge sind vor Beginn änderbar. Bei gemeinsamen Kursen können berechtigte Personen noch ausstehende Termine ändern, sofern alle bestätigten Lehrkräfte zustimmen und keine Rechnung vorliegt.",
  sharedScheduleHelp:
    "Beim Einreichen erhält jede betroffene Lehrkraft einen eigenen Antrag mit denselben Terminen.",
  customerSharedScheduleHelp:
    "Schlage neue Termine für den gemeinsamen Kurs vor. Das Management prüft den Vorschlag und holt bei jeder betroffenen Lehrkraft die Zustimmung ein.",
  sharedCommercialHelp:
    "Bedingungen und Vergütung gelten nur für den ausgewählten Auftrag. Die übrigen Aufträge erhalten ausschließlich die neuen Termine.",
  awaitingCoordination: "Das Management prüft die vorgeschlagenen Termine.",
  coordinationStatus: "In Prüfung",
  coordinateConsent:
    "Ich habe den Antrag des Unternehmens geprüft und möchte die betroffenen Lehrkräfte um ihre Zustimmung bitten.",
  submitForCoordination: "Zur Prüfung einreichen",
  coordinate: "Zustimmungen einholen",
  sharedSessionCount:
    "Du kannst Termine hinzufügen oder entfernen. Wenn sich die Anzahl ändert, bleiben Einträge mit Terminen verbunden, deren Datum und Uhrzeit gleich bleiben.",
  sharedStartedSessions:
    "Begonnene Termine und ihre Nachweise bleiben erhalten. Bearbeite die noch ausstehenden Termine.",
  sharedUnavailable:
    "Für diesen Kurs ist derzeit keine gemeinsame Terminänderung möglich. Prüfe den Kurs und seine Aufträge, bevor du einen neuen Antrag erstellst.",
  sharedQuantity:
    "Die vereinbarte Unterrichtsdauer oder Anzahl abrechenbarer Tage muss erhalten bleiben. Prüfe die Termine und die vereinbarte Vergütung.",
  sharedClaimDeadline:
    "Der erste neue Termin darf frühestens mit Ablauf der Annahmefrist für freie Plätze beginnen.",
  sharedLecturer: "Lehrkraft für diese Zustimmung: {{name}}",
  sharedProgress:
    "Gemeinsame Termine: {{accepted}} von {{required}} Aufträgen bestätigt.",
  "sharedState.awaiting_consent": "Weitere Zustimmungen stehen aus.",
  "sharedState.ready": "Das Management kann alle Termine gemeinsam anwenden.",
  "sharedState.blocked":
    "Die gemeinsame Änderung kann nicht angewendet werden. Prüfe das Antragsprotokoll und die aktuelle Besetzung.",
  "sharedState.applied": "Die Termine wurden gemeinsam angewendet.",
  sharedConflict:
    "Prüfe die Zustimmungen, die betroffenen Aufträge, vorhandene Nachweise und die Abmeldefrist.",
  new: "Änderungsantrag erstellen",
  newCorrection: "Auftrag korrigieren",
  correctionIntro:
    "Korrigiere Termine oder Vergütung. Prüfe danach den bisherigen und den neuen Stand, bevor du die Korrektur direkt anwendest.",
  edit: "Entwurf bearbeiten",
  overview: "Alle Änderungsanträge",
  refresh: "Aktualisieren",
  empty: "Keine Änderungsanträge vorhanden.",
  noAssignments: "Keine bestätigten Aufträge für eine Änderung verfügbar.",
  assignment: "Bestätigter Auftrag",
  selectAssignment: "Auftrag auswählen",
  assignmentUnavailable:
    "Der ursprünglich ausgewählte Auftrag ist für Änderungen nicht verfügbar. Wähle einen verfügbaren Auftrag aus.",
  reason: "Begründung",
  reasonLength: "Gib eine Begründung mit 5 bis 2.000 Zeichen ein.",
  location: "Ort oder Meeting-Link",
  locationHidden:
    "Ort und Meeting-Link werden bei der Freigabe der Unternehmensangaben sichtbar.",
  locationConsentHidden:
    "Du kannst dem neuen Ort zustimmen, sobald die Unternehmensangaben freigegeben sind.",
  scope: "Leistungsumfang",
  terms: "Auftragsbedingungen",
  amount: "Vergütung pro Einheit",
  total_amount: "Gesamte Vergütung",
  rate_unit: "Vergütungseinheit",
  currency: "Originalwährung",
  sessions: "Vorgeschlagene Unterrichtstermine",
  start: "Beginn",
  end: "Ende",
  addSession: "Termin hinzufügen",
  removeSession: "Termin entfernen",
  changeType: "Art der Änderung",
  generalChange: "Auftrag ändern",
  retirement: "Einzelnen zukünftigen Termin streichen",
  retirementSession: "Zu streichender Unterrichtstermin",
  retirementSelect: "Unterrichtstermin auswählen",
  retirementUnavailable:
    "Für diesen Auftrag ist aktuell kein einzelner Termin zur Streichung verfügbar.",
  retirementAgreement:
    "Die Beträge beziehen sich auf die Vereinbarung mit der Lehrkraft.",
  retirementCurrentTotal: "Bisherige Gesamtvergütung",
  retirementProposedTotal: "Vorgeschlagene Gesamtvergütung",
  retirementCurrentRate: "Vereinbarter Satz",
  feeCorrection: "Vergütung direkt korrigieren",
  scheduleCorrection: "Unterrichtstermine direkt korrigieren",
  correctionSessionCount:
    "Die Anzahl der Termine bleibt bei dieser Korrektur gleich.",
  feeCorrectedRate: "Vorgeschlagener Satz",
  feeCalculateTotal: "Gesamtbetrag aus Terminen berechnen",
  feeCorrectedTotal: "Vorgeschlagene Gesamtvergütung",
  retirementManagerConsent:
    "Ich habe den Termin und die vorgeschlagene Vergütung geprüft.",
  directCorrection: "Direkte Verwaltungskorrektur",
  directCorrectionReason: "Begründung für die direkte Korrektur",
  directCorrectionConfirm:
    "Ich habe den bisherigen und den vorgeschlagenen Stand geprüft.",
  directCorrectionApply: "Korrektur direkt anwenden",
  appliedAsCorrection: "Als Verwaltungskorrektur angewendet.",
  cancelCourse: "Vollständigen Auftrag stornieren",
  cancelHint:
    "Eine Stornierung braucht ebenfalls die Zustimmung von Management und Dozent:in. Sie setzt Vergütungen weder auf null noch erlässt sie Zahlungen; eine finanzielle Einigung wird gesondert dokumentiert.",
  commissioned:
    "Die persönliche Nettovergütung kann mit einem ausdrücklichen Nachtrag geändert werden. Der vereinbarte Auftragspreis bleibt unverändert; die Finanzverantwortlichen prüfen und bestätigen die neue Aufteilung gemeinsam mit der Lehrkraft.",
  customerScope:
    "Du schlägst nur Termine, Ort oder Leistungsumfang für deinen eigenen Unternehmensauftrag vor. Vertrauliche Vergütung und Vertragsbedingungen bleiben verborgen. Management und Lehrkraft müssen unabhängig zustimmen; du kannst die Änderung nicht selbst anwenden.",
  dateHint:
    "Alle Eingaben gelten in {{zone}}. Mehrdeutige Sommerzeitangaben werden abgelehnt.",
  save: "Entwurf online speichern",
  reviewCorrection: "Korrektur prüfen",
  savingDraft: "Entwurf wird gespeichert …",
  cancel: "Abbrechen",
  draft: "Entwurf",
  submitted: "Eingereicht",
  awaiting_response: "Antwort ausstehend",
  accepted: "Angenommen",
  rejected: "Abgelehnt",
  withdrawn: "Zurückgezogen",
  applied: "Angewendet",
  submit: "Zur Zustimmung einreichen",
  accept: "Dieser Änderung zustimmen",
  reject: "Änderung ablehnen",
  withdraw: "Antrag zurückziehen",
  apply: "Angenommene Änderung anwenden",
  consent:
    "Ich habe Original und vorgeschlagene Änderung dieser Version geprüft und stimme zu.",
  note: "Begründung für Ablehnung oder Rücknahme",
  managerApproval: "Zustimmung Management",
  lecturerApproval: "Zustimmung Dozent:in",
  yes: "Erteilt",
  no: "Ausstehend",
  original: "Bisheriger Stand",
  proposed: "Vorgeschlagener Stand",
  comparison: "Versionsvergleich",
  field: "Angabe",
  history: "Vollständiger Verlauf",
  saved: "Der Server hat die Änderung bestätigt.",
  error:
    "Die Änderung wurde nicht bestätigt. Prüfe den aktuellen Stand und versuche es erneut.",
  conflict:
    "Die Termine kollidieren mit einer aktuellen Verpflichtung. Es wurde nichts angewendet.",
  stale:
    "Antrag oder Originalauftrag wurden geändert. Lade den aktuellen Stand; eine veraltete Zustimmung wird nicht angewendet.",
  unsupported:
    "Dieser Antrag erfüllt die Voraussetzungen nicht. Prüfe Termine und Angaben sowie bei Vergütungsentscheidungen den Auftragspreis und die ursprüngliche Einheit. Bereits geleistete oder abgerechnete Aufträge benötigen eine gesonderte Prüfung.",
  offline: "Offline: Änderungen erfordern eine bestätigte Serverantwort.",
  notVisible: "Vertraulich",
  open: "Antrag öffnen",
  source: "Verknüpfter Auftrag",
  amendmentHint:
    "Zustimmungen sind Portal-Nachweise für diesen Nachtrag. Sie ersetzen keine rechtlich erforderliche Vertragsunterzeichnung.",
  per_day: "Pro Tag",
  per_hour: "Pro Stunde",
  per_teaching_unit: "Pro Unterrichtseinheit",
  fixed_total: "Pauschal",
  action_saved: "Entwurf gespeichert",
  action_submit: "Eingereicht",
  action_coordinate: "Zustimmungen angefragt",
  action_accept: "Zugestimmt",
  action_reject: "Abgelehnt",
  action_withdraw: "Zurückgezogen",
  action_apply: "Angewendet",
  action_apply_direct_correction: "Als Verwaltungskorrektur angewendet",
  action_apply_staff_direct: "Direkt durch Verwaltung geändert",
  companyReviewDescription:
    "Das Management entscheidet über den Unternehmensantrag. Eine Freigabe übernimmt die geprüften Angaben direkt in den Auftrag.",
  companyRequest: "Unternehmensantrag",
  assignmentTitle: "Auftragstitel",
  companyPricing: "Auftragspreis des Unternehmens",
  notProvided: "Nicht hinterlegt",
  companyAction_submitted: "Unternehmensantrag eingereicht",
  companyAction_approved: "Vom Management freigegeben und übernommen",
  companyAction_rejected: "Vom Management abgelehnt",
};
const en = {
  fixedSchedule:
    "Agreed dates stay fixed. Management coordinates changes to the course schedule.",
  linkedSessionCount:
    "Rescheduling keeps the existing course sessions and their count.",
  title: "Change requests",
  deskIntro:
    "Assignment amendments, withdrawals, sickness reports and teaching cover organised around the relevant assignment.",
  caseViews: "Case view",
  openCases: "Open cases",
  caseHistory: "History",
  caseActions: "Assignment actions",
  case_withdraw: "Report a withdrawal",
  withdrawalType: "Withdrawal",
  cancellationType: "Cancellation",
  startCancellation: "Request cancellation",
  case_sick: "Report a sick day",
  case_cover: "Arrange a handover or cover",
  openHandover: "Open assignment staffing",
  openCourses: "Open courses and assignments",
  openCalendar: "Open calendar",
  noCaseAssignments:
    "No matching assignments are available here. Find further assignments in your calendar or the course list.",
  withdrawalQueue: "Withdrawals awaiting review",
  closedCaseLog: "Completed withdrawals, sickness reports and handovers",
  noPastAmendments: "No completed amendments.",
  noCases: "No matching cases.",
  reviewWithdrawal: "Review withdrawal on the assignment",
  event_cancelled: "Assignment cancelled",
  event_substituted_out: "Assignment handed over",
  event_emergency_day_released: "Sickness reported · teaching day released",
  newerEvents: "Newer entries",
  olderEvents: "Older entries",
  casePages: "Browse change requests",
  newerRequests: "Newer change requests",
  olderRequests: "Older change requests",
  moreWithdrawals: "Load more withdrawals",
  classLog: "Class log",
  intro:
    "Agree changes to confirmed assignments while retaining the original and its amendment history.",
  scopeHint:
    "Individual assignments can change before work starts. For shared courses, authorised staff can amend future sessions before invoicing with consent from every confirmed lecturer.",
  sharedScheduleHelp:
    "Submitting sends each affected lecturer a separate request with the same dates.",
  customerSharedScheduleHelp:
    "Propose new dates for the shared course. Management reviews the request and asks each affected lecturer to consent.",
  sharedCommercialHelp:
    "Terms and compensation apply to the selected assignment. The other assignments receive only the new dates.",
  awaitingCoordination: "Management is reviewing the proposed dates.",
  coordinationStatus: "Under review",
  coordinateConsent:
    "I have reviewed the company request and want to ask the affected lecturers to consent.",
  submitForCoordination: "Submit for review",
  coordinate: "Request consent",
  sharedSessionCount:
    "You can add or remove sessions. When the session count changes, existing records stay linked to sessions with the exact same dates and times.",
  sharedStartedSessions:
    "Sessions already started and their evidence stay in place. Edit the remaining sessions.",
  sharedUnavailable:
    "A shared schedule change is currently unavailable for this course. Check the course and its assignments before creating another request.",
  sharedQuantity:
    "The agreed teaching duration or number of billable days must be preserved. Check the dates and the agreed compensation.",
  sharedClaimDeadline:
    "The first new session cannot start before the claim deadline for open positions.",
  sharedLecturer: "Lecturer for this approval: {{name}}",
  sharedProgress:
    "Shared dates: {{accepted}} of {{required}} assignments approved.",
  "sharedState.awaiting_consent": "More approvals are pending.",
  "sharedState.ready": "Management can apply all dates together.",
  "sharedState.blocked":
    "The shared change cannot be applied. Check the request history and current staffing.",
  "sharedState.applied": "The dates were applied together.",
  sharedConflict:
    "Check the approvals, affected assignments, existing evidence and the enrolment withdrawal deadline.",
  new: "Create change request",
  newCorrection: "Correct assignment",
  correctionIntro:
    "Correct dates or fees. Review the current and proposed details before applying the correction directly.",
  edit: "Edit draft",
  overview: "All change requests",
  refresh: "Refresh",
  empty: "No change requests yet.",
  noAssignments: "No confirmed assignments are available for changes.",
  assignment: "Confirmed assignment",
  selectAssignment: "Select an assignment",
  assignmentUnavailable:
    "The originally selected assignment is unavailable for changes. Select an available assignment.",
  reason: "Reason",
  reasonLength: "Enter a reason of 5 to 2,000 characters.",
  location: "Location or meeting link",
  locationHidden:
    "The location and meeting link appear when the company details are disclosed.",
  locationConsentHidden:
    "You can accept the new location when the company details are disclosed.",
  scope: "Scope of work",
  terms: "Assignment terms",
  amount: "Compensation per unit",
  total_amount: "Total compensation",
  rate_unit: "Compensation unit",
  currency: "Original currency",
  sessions: "Proposed teaching sessions",
  start: "Start",
  end: "Finish",
  addSession: "Add session",
  removeSession: "Remove session",
  changeType: "Type of change",
  generalChange: "Amend assignment",
  retirement: "Remove one future session",
  retirementSession: "Teaching session to remove",
  retirementSelect: "Select a teaching session",
  retirementUnavailable:
    "No individual session can currently be removed from this assignment.",
  retirementAgreement:
    "These amounts refer to the agreement with the lecturer.",
  retirementCurrentTotal: "Current total compensation",
  retirementProposedTotal: "Proposed total compensation",
  retirementCurrentRate: "Agreed rate",
  feeCorrection: "Correct compensation directly",
  scheduleCorrection: "Correct teaching dates directly",
  correctionSessionCount:
    "The number of sessions stays the same in this correction.",
  feeCorrectedRate: "Proposed rate",
  feeCalculateTotal: "Calculate total from scheduled sessions",
  feeCorrectedTotal: "Proposed total compensation",
  retirementManagerConsent:
    "I have reviewed the session and proposed compensation.",
  directCorrection: "Direct management correction",
  directCorrectionReason: "Reason for the direct correction",
  directCorrectionConfirm: "I have reviewed the current and proposed details.",
  directCorrectionApply: "Apply correction directly",
  appliedAsCorrection: "Applied as a management correction.",
  cancelCourse: "Cancel the complete assignment",
  cancelHint:
    "Cancellation also requires management and lecturer consent. It does not set compensation to zero or waive payment; any financial settlement is documented separately.",
  commissioned:
    "Personal net compensation can change through an explicit amendment. The agreed contract charge stays unchanged; authorised finance staff review and confirm the revised allocation together with the lecturer.",
  customerScope:
    "Propose dates, location or scope for your own company assignment. Private compensation and contract terms remain hidden. Management and the lecturer must consent independently; you cannot apply the change yourself.",
  dateHint:
    "All entries use {{zone}}. Ambiguous daylight-saving times are rejected.",
  save: "Save draft online",
  reviewCorrection: "Review correction",
  savingDraft: "Saving draft…",
  cancel: "Cancel",
  draft: "Draft",
  submitted: "Submitted",
  awaiting_response: "Awaiting response",
  accepted: "Accepted",
  rejected: "Rejected",
  withdrawn: "Withdrawn",
  applied: "Applied",
  submit: "Submit for consent",
  accept: "Accept this amendment",
  reject: "Reject amendment",
  withdraw: "Withdraw request",
  apply: "Apply accepted amendment",
  consent:
    "I have reviewed the original and proposed changes in this version and accept them.",
  note: "Reason for rejection or withdrawal",
  managerApproval: "Management approval",
  lecturerApproval: "Lecturer approval",
  yes: "Granted",
  no: "Pending",
  original: "Original version",
  proposed: "Proposed version",
  comparison: "Version comparison",
  field: "Field",
  history: "Complete history",
  saved: "The server confirmed the change.",
  error: "The change was not confirmed. Check current records and try again.",
  conflict:
    "The proposed sessions conflict with a current commitment. Nothing was applied.",
  stale:
    "The request or original assignment has changed. Load current records; stale consent cannot be applied.",
  unsupported:
    "This request does not meet the prerequisites. Check dates and values and, for compensation decisions, the contract charge and original unit. Delivered or invoiced assignments require separate review.",
  offline: "Offline: changes require a confirmed server response.",
  notVisible: "Confidential",
  open: "Open request",
  source: "Linked assignment",
  amendmentHint:
    "Portal consents record agreement to this amendment. They do not replace any legally required contract signature.",
  per_day: "Per day",
  per_hour: "Per hour",
  per_teaching_unit: "Per teaching unit",
  fixed_total: "Fixed total",
  action_saved: "Draft saved",
  action_submit: "Submitted",
  action_coordinate: "Consent requested",
  action_accept: "Accepted",
  action_reject: "Rejected",
  action_withdraw: "Withdrawn",
  action_apply: "Applied",
  action_apply_direct_correction: "Applied as a management correction",
  action_apply_staff_direct: "Updated directly by management",
  companyReviewDescription:
    "Management decides on the company request. Approval applies the reviewed details directly to the assignment.",
  companyRequest: "Company request",
  assignmentTitle: "Assignment title",
  companyPricing: "Company assignment price",
  notProvided: "Unavailable",
  companyAction_submitted: "Company request submitted",
  companyAction_approved: "Approved and applied by management",
  companyAction_rejected: "Rejected by management",
};
i18n.addResourceBundle("de", "changes", de, true, true);
i18n.addResourceBundle("en", "changes", en, true, true);
