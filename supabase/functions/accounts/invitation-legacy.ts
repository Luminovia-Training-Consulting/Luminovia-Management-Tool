import {type AccountCreation, roles, type AccountRole, type Invitation} from "./handler.ts";

// Validate an input UUID's format; a valid identifier grants no access.
const uuid = (value: unknown): value is string =>
    typeof value === "string" &&
    /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(value);

// Accept only JSON objects as payloads; arrays and null do not satisfy the field contract.
function object(value: unknown): value is Record<string, unknown> {
    return !!value && typeof value === "object" && !Array.isArray(value);
}

// Normalize the allowed invitation payload and bind client accounts to one valid organization.
export function parseInvitation(value: unknown): Invitation | null {
    if (
        !object(value) ||
        Object.keys(value).some(
            (key) =>
                ![
                    "email",
                    "display_name",
                    "role",
                    "organisation_id",
                    "idempotency_key",
                ].includes(key),
        )
    ) {
        return null;
    }
    const {
        email,
        display_name = "",
        role = "lecturer",
        organisation_id = null,
        idempotency_key,
    } = value;
    if (
        typeof email !== "string" ||
        email.trim().length > 254 ||
        !/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email.trim()) ||
        typeof display_name !== "string" ||
        display_name.length > 120 ||
        !roles.includes(role as AccountRole) ||
        !uuid(idempotency_key) ||
        (organisation_id !== null && !uuid(organisation_id)) ||
        (role !== "client" && organisation_id !== null)
    ) {
        return null;
    }
    return {
        email: email.trim().toLowerCase(),
        display_name: display_name.trim(),
        role: role as AccountRole,
        organisation_id: organisation_id as string | null,
        idempotency_key,
    };
}

/** Accept only the company-scoped participant invitation contract; role is fixed server-side. */
export function parseCompanyParticipantInvitation(
    value: unknown,
): (Invitation<"participant"> & {class_id?: string}) | null {
    if (
        !object(value) ||
        Object.keys(value).some(
            (key) =>
                !["email", "display_name", "organisation_id", "class_id", "idempotency_key"].includes(key),
        )
    )
        return null;
    const {email, display_name, organisation_id, class_id, idempotency_key} = value;
    if (
        typeof email !== "string" ||
        email.trim().length > 254 ||
        !/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email.trim()) ||
        typeof display_name !== "string" ||
        display_name.trim().length < 1 ||
        display_name.trim().length > 120 ||
        !uuid(organisation_id) ||
        (class_id !== undefined && !uuid(class_id)) ||
        !uuid(idempotency_key)
    )
        return null;
    return {
        email: email.trim().toLowerCase(),
        display_name: display_name.trim(),
        role: "participant",
        organisation_id,
        ...(class_id === undefined ? {} : {class_id}),
        idempotency_key,
    };
}

export function parseAccountCreation(input: Record<string, unknown>): AccountCreation | null {
    if (typeof input.role !== "string") return null;
    const {organisation_id, class_id, ...metadata} = input;
    const company = input.role === "participant" ? organisation_id ?? null : null;
    if ((company !== null && !uuid(company)) ||
        (class_id != null && (!uuid(class_id) || !company))) return null;
    const creation = parseInvitation({
        ...metadata,
        organisation_id: input.role === "participant" ? null : organisation_id,
    });
    if (!creation?.display_name || (creation.role === "client" && !creation.organisation_id)) return null;
    return {creation, participantCompany: company, class_id: class_id ?? null};
}
