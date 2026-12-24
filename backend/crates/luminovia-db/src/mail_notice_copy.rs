//! Static localized copy for notification mail. Composition and transport belong elsewhere.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Language {
    German,
    English,
}

impl Language {
    const fn index(self) -> usize {
        match self {
            Self::German => 0,
            Self::English => 1,
        }
    }
}

type LocalizedPair = [&'static str; 2];

const SCOPED_SUBJECTS: &[(&str, LocalizedPair)] = &[
    (
        "academy_course_enrolled",
        [
            "Du wurdest in einen Kurs eingeschrieben",
            "You were enrolled in a course",
        ],
    ),
    (
        "assignment_change",
        ["Änderung zu deinem Auftrag", "Update to your assignment"],
    ),
    (
        "assignment_withdrawal_requested",
        [
            "Rücktritt vom Auftrag angefragt",
            "Assignment withdrawal requested",
        ],
    ),
    (
        "assignment_withdrawal_approved",
        [
            "Rücktritt vom Auftrag genehmigt",
            "Assignment withdrawal approved",
        ],
    ),
    (
        "assignment_withdrawal_rejected",
        [
            "Rücktritt vom Auftrag abgelehnt",
            "Assignment withdrawal refused",
        ],
    ),
    (
        "assignment_withdrawal_withdrawn",
        [
            "Rücktrittsanfrage zurückgezogen",
            "Assignment withdrawal cancelled",
        ],
    ),
    (
        "calendar_invitation",
        ["Neue Kalendereinladung", "New calendar invitation"],
    ),
    ("chat_message", ["Neue Chatnachricht", "New chat message"]),
    (
        "claim_confirmed",
        [
            "Dein Kursauftrag ist bestätigt",
            "Your course assignment is confirmed",
        ],
    ),
    (
        "claim_cancelled",
        ["Ein Auftrag wurde abgesagt", "An assignment was cancelled"],
    ),
    (
        "contract_available",
        ["Ein Vertrag liegt vor", "A contract is available"],
    ),
    (
        "contract_expiring",
        ["Ein Vertrag läuft bald ab", "A contract is expiring"],
    ),
    (
        "course_schedule_changed",
        ["Kurstermine wurden geändert", "Course dates have changed"],
    ),
    (
        "course_resource_shared",
        ["Neue Kursunterlagen", "New course materials"],
    ),
    ("course_question", ["Neue Kursfrage", "New course question"]),
    (
        "course_answer",
        ["Antwort auf eine Kursfrage", "Reply to a course question"],
    ),
    (
        "course_offer_published",
        ["Neuer Kursauftrag", "New course assignment"],
    ),
    (
        "course_quiz_published",
        ["Neuer Kurstest", "New course quiz"],
    ),
    (
        "course_assignment_published",
        ["Neue Kursaufgabe", "New course task"],
    ),
    (
        "course_assignment_feedback",
        ["Feedback zu einer Kursaufgabe", "Course task feedback"],
    ),
    (
        "course_assignment_removal_appeal",
        [
            "Einspruch zu einer Kurszuweisung",
            "Course assignment removal appeal",
        ],
    ),
    (
        "course_weighted_grade_released",
        ["Kursnote freigegeben", "Course grade released"],
    ),
    (
        "course_text_exam_graded",
        ["Klausur bewertet", "Exam graded"],
    ),
    (
        "course_attendance_updated",
        ["Anwesenheit aktualisiert", "Attendance updated"],
    ),
    (
        "course_start_due",
        ["Ein Kurs startet bald", "A course starts soon"],
    ),
    (
        "course_start_escalated",
        [
            "Kursstart braucht Aufmerksamkeit",
            "Course start needs attention",
        ],
    ),
    (
        "course_start_lecturer_reminder",
        [
            "Dein Kurs startet in 3 Tagen — ist alles vorhanden?",
            "Your course starts in 3 days — is everything ready?",
        ],
    ),
    (
        "course_start_company_reminder",
        [
            "Ihr Kurs startet in 3 Tagen",
            "Your course starts in 3 days",
        ],
    ),
    (
        "course_completion_issued",
        ["Kursabschluss bestätigt", "Course completion issued"],
    ),
    (
        "course_completion_revoked",
        ["Kursabschluss widerrufen", "Course completion revoked"],
    ),
    (
        "course_preparation_updated",
        [
            "Kursvorbereitung aktualisiert",
            "Course preparation updated",
        ],
    ),
    (
        "delivery_submitted",
        [
            "Durchführung zur Prüfung eingereicht",
            "Course delivery submitted for review",
        ],
    ),
    (
        "delivery_confirmed",
        ["Durchführung bestätigt", "Course delivery confirmed"],
    ),
    (
        "delivery_disputed",
        ["Einwand zur Durchführung", "Course delivery disputed"],
    ),
    (
        "delivery_correction_requested",
        [
            "Korrektur der Durchführung angefragt",
            "Course delivery correction requested",
        ],
    ),
    (
        "delivery_customer_confirmed",
        [
            "Unternehmen hat die Durchführung bestätigt",
            "Company confirmed course delivery",
        ],
    ),
    ("forum_reply", ["Neue Antwort im Forum", "New forum reply"]),
    (
        "portal_announcement",
        ["Neue Ankündigung", "New announcement"],
    ),
    (
        "invoice_received_for_review",
        ["Neue Rechnung zur Prüfung", "New invoice to review"],
    ),
    (
        "invoice_review_requested",
        ["Rechnungsprüfung angefragt", "Invoice review requested"],
    ),
    (
        "invoice_submitted",
        ["Rechnung eingereicht", "Invoice submitted"],
    ),
    (
        "invoice_approved",
        ["Rechnung freigegeben", "Invoice approved"],
    ),
    ("invoice_paid", ["Rechnung bezahlt", "Invoice paid"]),
    (
        "invoice_fully_credited",
        [
            "Rechnung vollständig gutgeschrieben",
            "Invoice fully credited",
        ],
    ),
    (
        "invoice_rejected",
        ["Rechnung abgelehnt", "Invoice rejected"],
    ),
    (
        "invoice_cancelled",
        ["Rechnung storniert", "Invoice cancelled"],
    ),
    (
        "invoice_exception_available",
        [
            "Ausnahmerechnung freigegeben",
            "Exception invoice available",
        ],
    ),
    (
        "invoice_exception_revoked",
        [
            "Freigabe der Ausnahmerechnung widerrufen",
            "Exception invoice approval revoked",
        ],
    ),
    (
        "invoice_series_available",
        ["Rechnungsserie freigegeben", "Invoice series available"],
    ),
    (
        "invoice_series_revoked",
        [
            "Freigabe der Rechnungsserie widerrufen",
            "Invoice series approval revoked",
        ],
    ),
    (
        "invoice_correction_proposed",
        [
            "Rechnungskorrektur vorgeschlagen",
            "Invoice correction proposed",
        ],
    ),
    (
        "invoice_correction_acknowledged",
        [
            "Rechnungskorrektur bestätigt",
            "Invoice correction acknowledged",
        ],
    ),
    (
        "invoice_correction_disputed",
        [
            "Einwand zur Rechnungskorrektur",
            "Invoice correction disputed",
        ],
    ),
    (
        "invoice_correction_withdrawn",
        [
            "Rechnungskorrektur zurückgezogen",
            "Invoice correction withdrawn",
        ],
    ),
    (
        "invoice_correction_repayment_recorded",
        ["Rückzahlung erfasst", "Repayment recorded"],
    ),
    (
        "invoice_correction_repayment_voided",
        ["Rückzahlung storniert", "Repayment voided"],
    ),
    (
        "job_matching",
        [
            "Ein Kursauftrag passt zu deinem Profil",
            "A course assignment matches your profile",
        ],
    ),
    (
        "job_reopened",
        [
            "Kursauftrag wieder ausgeschrieben",
            "Course assignment reopened",
        ],
    ),
    (
        "job_waitlist_available",
        [
            "Auftrag von der Warteliste verfügbar",
            "Waitlisted assignment available",
        ],
    ),
    (
        "partial_teaching_replacement",
        [
            "Vertretung für Unterrichtstermine",
            "Substitute for teaching sessions",
        ],
    ),
    (
        "payment_received",
        ["Zahlung eingegangen", "Payment received"],
    ),
    (
        "qualification_expiring",
        [
            "Eine Qualifikation läuft bald ab",
            "A qualification is expiring",
        ],
    ),
    (
        "readiness_task",
        ["Aufgabe zur Kursvorbereitung", "Course readiness task"],
    ),
    (
        "replacement_available",
        [
            "Vertretungsauftrag verfügbar",
            "Substitute assignment available",
        ],
    ),
    (
        "replacement_completed",
        [
            "Vertretungsauftrag abgeschlossen",
            "Substitute assignment completed",
        ],
    ),
    (
        "session_reminder",
        ["Erinnerung an einen Kurstermin", "Course session reminder"],
    ),
    (
        "substitution_proposed",
        ["Neue Vertretung vorgeschlagen", "Substitute proposed"],
    ),
    (
        "substitution_closed",
        ["Vertretungsvorgang abgeschlossen", "Substitution closed"],
    ),
    (
        "support_update",
        ["Neue Meldung vom Support", "Support update"],
    ),
    (
        "task_assigned",
        ["Neue Aufgabe zugewiesen", "New task assigned"],
    ),
    ("task_due", ["Eine Aufgabe ist fällig", "A task is due"]),
    (
        "timesheet_reviewed",
        ["Stundennachweis geprüft", "Timesheet reviewed"],
    ),
    (
        "website_enquiry",
        ["Neue Anfrage über die Website", "New website enquiry"],
    ),
];

const SCOPED_INTROS: &[(&str, LocalizedPair)] = &[
    (
        "academy_course_enrolled",
        [
            "Du kannst den Kurs und seine Termine jetzt im Lernportal ansehen.",
            "You can now view the course and its schedule in the learning portal.",
        ],
    ),
    (
        "calendar_invitation",
        [
            "Du wurdest zu einem Termin eingeladen. Im Portal findest du die Zeiten und kannst reagieren.",
            "You have been invited to an event. Open the portal for the times and to respond.",
        ],
    ),
    (
        "chat_message",
        [
            "Du hast eine neue Chatnachricht erhalten. Öffne den Chat über dein Benachrichtigungsfach.",
            "You have received a new chat message. Open the conversation from your notification inbox.",
        ],
    ),
    (
        "course_schedule_changed",
        [
            "Der Kursplan wurde geändert. Die aktuellen Termine und Uhrzeiten findest du im Portal.",
            "The course schedule has changed. Open the portal to see the current dates and times.",
        ],
    ),
    (
        "course_start_lecturer_reminder",
        [
            "Dein bestätigter Kurs startet in 3 Tagen. Bitte prüfe in der Kursvorbereitung, ob alle Unterlagen, Zugänge, Raum- bzw. Meeting-Links und Kursdetails vollständig vorliegen.",
            "Your confirmed course starts in 3 days. Please check course readiness to confirm that all materials, access, room or meeting links, and details are in place.",
        ],
    ),
    (
        "course_start_company_reminder",
        [
            "Ihr gebuchter Kurs startet in 3 Tagen. Im Portal finden Sie die Kursdetails, die zugewiesenen Dozierenden sowie den Lebenslauf (CV) zum Herunterladen.",
            "Your booked course starts in 3 days. Open the portal to review the course details, assigned lecturers, and download the lecturer CV.",
        ],
    ),
    (
        "invoice_received_for_review",
        [
            "Eine Rechnung wartet auf deine Prüfung. Öffne die Benachrichtigung, um zur Rechnung zu gelangen.",
            "An invoice is ready for your review. Open the notification to access the invoice.",
        ],
    ),
];

const ASSIGNMENT_CHANGES: &[(&str, [LocalizedPair; 2])] = &[
    (
        "submitted",
        [
            [
                "Neuer Änderungsantrag zum Auftrag",
                "Ein Änderungsantrag wurde eingereicht.",
            ],
            [
                "New assignment change request",
                "An assignment change request has been submitted.",
            ],
        ],
    ),
    (
        "awaiting_response",
        [
            [
                "Auftragsänderung wartet auf Antwort",
                "Der Änderungsantrag wartet auf eine Rückmeldung.",
            ],
            [
                "Assignment change awaiting a response",
                "The assignment change request is awaiting a response.",
            ],
        ],
    ),
    (
        "accepted",
        [
            [
                "Auftragsänderung angenommen",
                "Der Änderungsantrag wurde angenommen.",
            ],
            [
                "Assignment change accepted",
                "The assignment change request has been accepted.",
            ],
        ],
    ),
    (
        "rejected",
        [
            [
                "Auftragsänderung abgelehnt",
                "Der Änderungsantrag wurde abgelehnt.",
            ],
            [
                "Assignment change rejected",
                "The assignment change request has been rejected.",
            ],
        ],
    ),
    (
        "withdrawn",
        [
            [
                "Auftragsänderung zurückgezogen",
                "Der Änderungsantrag wurde zurückgezogen.",
            ],
            [
                "Assignment change withdrawn",
                "The assignment change request has been withdrawn.",
            ],
        ],
    ),
    (
        "applied",
        [
            [
                "Auftragsänderung übernommen",
                "Die genehmigte Änderung wurde in den Auftrag übernommen.",
            ],
            [
                "Assignment change applied",
                "The approved change has been applied to the assignment.",
            ],
        ],
    ),
    (
        "rescheduled",
        [
            [
                "Kurstermine umgebucht",
                "Die Terminänderung wurde übernommen. Die neuen Unterrichtszeiten findest du im Portal.",
            ],
            [
                "Course rescheduled",
                "The schedule change has been applied. Open the portal for the new teaching times.",
            ],
        ],
    ),
    (
        "cancelled",
        [
            [
                "Kursauftrag abgesagt",
                "Der Auftrag wurde nach dem Änderungsantrag abgesagt.",
            ],
            [
                "Course assignment cancelled",
                "The assignment has been cancelled following the change request.",
            ],
        ],
    ),
];

const CUSTOMER_RECEIPTS: &[(&str, [(&str, &str); 2])] = &[
    (
        "customer_order_submitted",
        [
            (
                "Ihr Kursauftrag ist eingegangen",
                "Wir haben Ihren Kursauftrag erhalten. Den aktuellen Stand sehen Sie im Unternehmensportal.",
            ),
            (
                "We received your course order",
                "Your course order has been submitted. You can check its status in the company portal.",
            ),
        ],
    ),
    (
        "customer_order_lecturer_confirmed",
        [
            (
                "Ein Kursauftrag wurde übernommen",
                "Eine Lehrkraft hat einen Ihrer Kursaufträge übernommen. Im Unternehmensportal können Sie die Übernahme ansehen und bestätigen.",
            ),
            (
                "A lecturer accepted a course assignment",
                "A lecturer has accepted one of your course assignments. You can review and confirm the assignment in the company portal.",
            ),
        ],
    ),
];

/// Localized subject with the worker's academy/general fallback.
pub fn notice_subject(kind: &str, language: Language, academy: bool) -> &'static str {
    lookup(SCOPED_SUBJECTS, kind).unwrap_or(if academy {
        ["Neue Akademie-Benachrichtigung", "New academy notification"]
    } else {
        ["Neue Benachrichtigung", "New notification"]
    })[language.index()]
}

/// Localized intro, falling back to the selected notice subject.
pub fn notice_intro(kind: &str, language: Language, academy: bool) -> &'static str {
    lookup(SCOPED_INTROS, kind)
        .map(|pair| pair[language.index()])
        .unwrap_or_else(|| notice_subject(kind, language, academy))
}

/// Subject and intro for a recognized assignment-change state.
pub fn assignment_change(state: &str, language: Language) -> Option<(&'static str, &'static str)> {
    ASSIGNMENT_CHANGES
        .iter()
        .find(|(key, _)| *key == state)
        .map(|(_, copy)| {
            let pair = copy[language.index()];
            (pair[0], pair[1])
        })
}

/// Subject and body for a recognized customer order receipt.
pub fn customer_order_receipt(
    kind: &str,
    language: Language,
) -> Option<(&'static str, &'static str)> {
    CUSTOMER_RECEIPTS
        .iter()
        .find(|(key, _)| *key == kind)
        .map(|(_, copy)| copy[language.index()])
}

fn lookup(table: &'static [(&'static str, LocalizedPair)], key: &str) -> Option<LocalizedPair> {
    table
        .iter()
        .find(|(candidate, _)| *candidate == key)
        .map(|(_, pair)| *pair)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn course_start_reminder_copy_covers_de_and_en() {
        assert_eq!(
            notice_subject("course_start_lecturer_reminder", Language::German, false),
            "Dein Kurs startet in 3 Tagen — ist alles vorhanden?"
        );
        assert_eq!(
            notice_subject("course_start_lecturer_reminder", Language::English, false),
            "Your course starts in 3 days — is everything ready?"
        );
        let lecturer_de = notice_intro("course_start_lecturer_reminder", Language::German, false);
        assert!(lecturer_de.contains("Unterlagen") && lecturer_de.contains("Meeting-Links"));
        let lecturer_en = notice_intro("course_start_lecturer_reminder", Language::English, false);
        assert!(lecturer_en.contains("materials") && lecturer_en.contains("meeting links"));

        assert_eq!(
            notice_subject("course_start_company_reminder", Language::German, false),
            "Ihr Kurs startet in 3 Tagen"
        );
        assert_eq!(
            notice_subject("course_start_company_reminder", Language::English, false),
            "Your course starts in 3 days"
        );
        let company_de = notice_intro("course_start_company_reminder", Language::German, false);
        assert!(company_de.contains("Lebenslauf") && company_de.contains("3 Tagen"));
        let company_en = notice_intro("course_start_company_reminder", Language::English, false);
        assert!(company_en.contains("CV") && company_en.contains("3 days"));
    }
}
