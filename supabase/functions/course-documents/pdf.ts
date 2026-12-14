/** Legacy projections for installations without native document rendering. */
import {printable} from "./pdf-render.ts";
import {passportLines} from "./passport.ts";
export {renderFactPdf, renderPackagedFactPdf} from "./pdf-render.ts";
type Facts = Record<string, unknown>;
const registerStatuses: Record<string, string> = {
    present: "Anwesend / Present",
    absent: "Abwesend / Absent",
    excused: "Entschuldigt / Excused",
};

/** Render a scoped assignment projection in the requested language or the legacy bilingual format. */
function assignmentConfirmationLines(data: Facts, hash: string, locale: unknown) {
    const label = (de: string, en: string) => locale === "de" ? de : locale === "en" ? en : de + " / " + en;
    const row = (de: string, en: string, value: unknown) => label(de, en) + ": " + printable(value);
    const amount = (value: unknown) => printable(value) + " " + printable(data.currency);
    const reference = [
        row("Auftragsreferenz", "Assignment reference", data.claim_id),
        row("Kurs", "Course", data.title),
        row("Auftraggeber", "Customer", data.customer_name),
        row("Dozierende Person", "Lecturer", data.lecturer_name),
        row("Bestätigt am", "Confirmed on", data.confirmed_at ?? data.accepted_at),
        row("Auftragsfassung", "Assignment version", data.assignment_version),
        row("Vertragsfassung", "Contract version", data.contract_version),
        row("Konditionenfassung", "Terms version", data.terms_version),
    ];
    const status = data.status === "confirmed" ? label("Bestätigt", "Confirmed")
        : data.status === "cancelled" ? label("Storniert", "Cancelled") : printable(data.status);
    const delivery = data.delivery_type === "onsite" ? label("Präsenz", "On-site")
        : data.delivery_type === "hybrid" ? label("Hybrid", "Hybrid")
        : data.delivery_type === "mixed" ? label("Gemischt", "Mixed")
        : data.delivery_type === "online" ? "Online" : null;
    const sessions = (Array.isArray(data.sessions) ? data.sessions : []) as Facts[];
    const details = [
        row("Status", "Status", status),
        ...(delivery ? [row("Durchführungsform", "Delivery format", delivery)] : []),
        ...(data.physical_location ? [row("Unterrichtsort", "Teaching location", data.physical_location)] : []),
        ...(data.planned_minutes != null ? [row("Geplante Stunden", "Scheduled hours", (Number(data.planned_minutes) / 60).toLocaleString(locale === "de" ? "de" : "en", {maximumFractionDigits: 2}))] : []),
    ];
    const teachingMinutes = Number(data.paid_teaching_minutes), unitMinutes = Number(data.teaching_unit_minutes);
    if (data.paid_teaching_minutes != null)
        details.push(row("Vergütete Unterrichtsminuten", "Paid teaching minutes", teachingMinutes));
    if (data.paid_teaching_minutes != null && unitMinutes > 0)
        details.push(row("Unterrichtseinheiten", "Teaching units",
            (teachingMinutes / unitMinutes).toLocaleString(locale === "de" ? "de" : "en", {maximumFractionDigits: 2})
            + " (" + unitMinutes + " min)"));
    if (data.total_amount != null) {
        details.push(row("Honorar", "Accepted rate", amount(data.amount) + " | " + printable(data.rate_unit)));
        details.push(row("Gesamthonorar", "Accepted total", amount(data.total_amount)));
        for (const item of (Array.isArray(data.additional_compensation) ? data.additional_compensation : []) as Facts[])
            details.push(row("Zusatzvergütung", "Additional compensation", printable(item.label || item.kind) + " · " + amount(item.amount)));
    }
    return [
        ...reference, ...details, "",
        ...sessions.map((session) => printable(session.starts_at) + " - " + printable(session.ends_at)
            + " | " + printable(data.time_zone) + (session.released_at ? " | " + label("Freigegeben", "Released") : "")),
        ...(data.instructions ? ["", row("Hinweise", "Instructions", data.instructions)] : []),
        ...(data.terms ? ["", row("Konditionen", "Terms", data.terms)] : []),
        "", row("Nachweis-Hash", "Record hash", hash),
    ];
}

export function factLines(kind: string, facts: Facts): string[] {
    if (kind === "qualification_passport") {
        if (Object.hasOwn(facts, "render_lines")) {
            if (!Array.isArray(facts.render_lines) ||
                !facts.render_lines.every((line) => typeof line === "string")) {
                throw new Error("invalid_document_facts");
            }
            return [...facts.render_lines];
        }
        return passportLines(facts);
    }
    if (kind === "completion") {
        return [
            `Teilnehmende Person / Participant: ${printable(facts.participant)}`,
            `Kurs / Course: ${printable(facts.course)}`,
            `Zeitraum / Period: ${printable(facts.starts_at)} - ${
                printable(facts.ends_at)
            }`,
            `Zeitzone / Time zone: ${printable(facts.time_zone)}`,
            `Geprüfte Anwesenheit / Verified attendance: ${
                printable(facts.verified_minutes)
            } Minuten / minutes`,
            `Quiznachweis / Quiz evidence: ${
                facts.quiz_passed
                    ? "Bestanden / Passed"
                    : facts.quiz_version === null || facts.quiz_version === undefined
                        ? "Nicht vorgesehen / Not required"
                        : "Nicht bestanden / Not passed"
            }`,
            `Ausgestellt / Issued: ${printable(facts.issued_at)}`,
            `Nachweis-ID / Record ID: ${printable(facts.id)}`,
            "Dieses Dokument bestätigt ausschließlich die gespeicherten Teilnahmefakten.",
            "This document records the stored participation facts only.",
            "Keine qualifizierte Signatur oder externe Zertifizierung. / No qualified signature or external certification.",
        ];
    }
    if (kind === "attendance") {
        const sessions = Array.isArray(facts.sessions)
            ? facts.sessions as Facts[]
            : [];
        const lines = [
            `Kurs / Course: ${printable(facts.course)}`,
            `Kurs-ID / Course ID: ${printable(facts.id)}`,
        ];
        const exact = facts.report_scope === "session";
        const startsBySession = new Map<unknown, unknown>();
        if (!exact) {
            for (const session of sessions) {
                const id = session.id;
                if (!startsBySession.has(id)) startsBySession.set(id, session.starts_at);
            }
        }
        const format = exact
            ? new Intl.DateTimeFormat("de-DE", {
                timeZone: String(facts.time_zone),
                day: "numeric", month: "short", year: "numeric",
                hour: "2-digit", minute: "2-digit", timeZoneName: "longOffset",
            })
            : null;
        const time = (value: unknown) =>
            value == null ? "-" : format?.format(new Date(String(value)));
        if (exact) {
            lines.push(
                `Termin-ID / Session ID: ${printable(sessions[0]?.id)}`,
                `Zeitzone / Time zone: ${printable(facts.time_zone)}`,
                `Termin / Session: ${time(sessions[0]?.starts_at)} - ${time(sessions[0]?.ends_at)}`,
            );
        }
        for (
            const person
            of (Array.isArray(facts.roster) ? facts.roster : []) as Facts[]
            ) {
            const participant = exact && !printable(person.name).trim()
                ? printable(person.user_id) : printable(person.name);
            lines.push(
                "",
                `Teilnehmende Person / Participant: ${participant}`,
            );
            for (
                const attendance
                of (Array.isArray(person.sessions) ? person.sessions : []) as Facts[]
                ) {
                if (exact) {
                    const status = registerStatuses[printable(attendance.status)]
                        ?? "Nicht erfasst / Not marked";
                    lines.push(`Status: ${status} | ${printable(attendance.minutes)} min`);
                    if (attendance.arrival_at || attendance.departure_at) {
                        lines.push(
                            `Ankunft / Arrival: ${time(attendance.arrival_at)}`,
                            `Ende / Departure: ${time(attendance.departure_at)}`,
                        );
                    }
                } else {
                    const startsAt = startsBySession.get(attendance.session_id);
                    lines.push(`${printable(startsAt)} | ${printable(attendance.state)} | ${printable(attendance.minutes)} min`);
                }
            }
        }
        lines.push(
            "",
            "Selbstmeldungen sind keine bestätigte Anwesenheit. / Self-reports are not verified attendance.",
        );
        return lines;
    }
    // Render the reviewed financial projection field by field. Its hash binds
    // original accepted currency/terms; arbitrary nested objects are not printed.
    const data = facts.data as Facts | undefined;
    if (data && typeof data === "object" && typeof facts.hash === "string") {
        if (kind === "assignment_confirmation") return assignmentConfirmationLines(data, facts.hash, facts.locale);
        const assignment = (item: Facts) => [
            `Kurs / Course: ${printable(item.title)}`,
            `Auftraggeber / Customer: ${printable(item.customer_name)}`,
            `Dozierende Person / Lecturer: ${printable(item.lecturer_name)}`,
            `Übernommen / Accepted: ${printable(item.accepted_at)} | ${
                printable(item.status)
            }`,
            `Honorar / Accepted rate: ${printable(item.amount)} ${
                printable(item.currency)
            } | ${printable(item.rate_unit)}`,
            `Gesamthonorar / Accepted total: ${printable(item.total_amount)} ${
                printable(item.currency)
            }`,
            ...(item.terms_version === undefined ? [] : [
                `Konditionenfassung / Terms version: ${printable(item.terms_version)}`,
            ]),
            ...((Array.isArray(item.sessions)
                ? item.sessions
                : item.starts_at
                    ? [{starts_at: item.starts_at, ends_at: item.ends_at}]
                    : []) as Facts[]).map(
                (session) =>
                    `${printable(session.starts_at)} - ${
                        printable(session.ends_at)
                    } | ${printable(item.time_zone ?? data.time_zone)}${
                        session.released_at ? " | freigegeben / released" : ""
                    }`,
            ),
        ];
        const lines = [
                `Konto / Account: ${printable(data.account_name)}`,
                `Zeitraum / Period: ${printable(data.from)} - ${
                    printable(data.until)
                } (Ende exklusiv / end exclusive)`,
                `Umfang / Scope: ${printable(data.scope)}`,
                ...((Array.isArray(data.claims) ? data.claims : []) as Facts[]).flatMap(
                    (item) => [
                        "",
                        ...assignment(item),
                        `Rechnungsstatus / Invoice state: ${
                            printable(item.invoice_status ?? item.stage)
                        }`,
                    ],
                ),
                "",
                ...((Array.isArray(data.totals) ? data.totals : []) as Facts[]).map(
                    (item) =>
                        `Währung / Currency: ${
                            printable(item.currency)
                        } | erwartet / expected: ${
                            printable(item.expected)
                        } | abgeschlossen / completed: ${
                            printable(item.completed)
                        } | abgerechnet / invoiced: ${
                            printable(item.invoiced)
                        } | bezahlt / paid: ${printable(item.paid)}`,
                ),
                ...((Array.isArray(data.approved_minutes)
                    ? data.approved_minutes
                    : []) as Facts[]).map((item) =>
                    `Auftrag / Assignment ${
                        printable(item.claim_id)
                    } | geprüfte Minuten / approved minutes: ${printable(item.minutes)}`
                ),
            ];
        return [
            ...lines,
            "",
            `Nachweis-Hash / Record hash: ${facts.hash}`,
            "Keine Steuerberechnung, Zahlung oder qualifizierte Signatur. / No tax calculation, payment or qualified signature.",
        ];
    }
    throw new Error("invalid_document_facts");
}
