// Legacy TypeScript validation and normalization for the SQL RPC path.
export function validatedInput(
    uuid: RegExp,
    value: unknown,
): { submission: string; payload: Record<string, unknown> } | null {
    if (!value || typeof value !== "object" || Array.isArray(value)) return null;
    const input = value as Record<string, unknown>;
    const fields = [
        "company_name",
        "contact_name",
        "email",
        "phone",
        "topic",
        "message",
        "preferred_dates",
        "duration",
        "delivery_type",
        "time_zone",
        "locale",
        "privacy_notice_version",
    ];
    if (
        Object.keys(input).some(
            (key) =>
                ![...fields, "submission_id", "consent", "website"].includes(key),
        ) ||
        fields.some((key) => typeof input[key] !== "string") ||
        typeof input.submission_id !== "string" ||
        !uuid.test(input.submission_id) ||
        input.consent !== true ||
        (input.website !== undefined && input.website !== "")
    )
        return null;
    const text = Object.fromEntries(
        fields.map((key) => [key, (input[key] as string).trim()]),
    );
    if (
        !text.company_name ||
        text.company_name.length > 200 ||
        !text.contact_name ||
        text.contact_name.length > 120 ||
        text.email.length > 254 ||
        !/^(?:[A-Za-z0-9_+'-]+\.)*[A-Za-z0-9_+'-]*[A-Za-z0-9_+-]@(?:[A-Za-z0-9][A-Za-z0-9-]*\.)+[A-Za-z]{2,}$/.test(
            text.email,
        ) ||
        text.phone.length > 60 ||
        /[\u0000-\u001f\u007f]/.test(text.phone) ||
        !text.topic ||
        text.topic.length > 200 ||
        !text.message ||
        text.message.length > 12000 ||
        text.preferred_dates.length > 1000 ||
        text.duration.length > 200 ||
        !["online", "onsite", "flexible"].includes(text.delivery_type) ||
        !["de", "en"].includes(text.locale) ||
        !text.privacy_notice_version ||
        text.privacy_notice_version.length > 120
    )
        return null;
    try {
        new Intl.DateTimeFormat("en", {timeZone: text.time_zone});
    } catch {
        return null;
    }
    return {
        submission: input.submission_id,
        payload: {...text, email: text.email.toLowerCase(), consent: true},
    };
}
