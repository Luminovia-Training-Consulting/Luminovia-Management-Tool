import {workerRequest} from "../_shared/native.ts";
import {academyPdfBrand} from "./brand.ts";

const maxPdfBytes = 5 * 1024 * 1024;

/** Render only the authorized line projection and presentation metadata. */
export async function renderNativePdf(
    kind: string,
    facts: Record<string, unknown>,
): Promise<Uint8Array> {
    const lines = facts.render_lines;
    if (!Array.isArray(lines) || !lines.length || !lines.every((line) => typeof line === "string")) {
        throw new Error("document_unavailable");
    }

    const payload: Record<string, unknown> = {kind, render_lines: lines};
    let issued = facts.issued_at;
    if (kind === "qualification_passport") {
        const data = facts.data;
        const locale = data && typeof data === "object" && !Array.isArray(data)
            ? (data as Record<string, unknown>).locale : undefined;
        if (locale !== "en" && locale !== "de") throw new Error("document_unavailable");
        payload.locale = locale;
        issued ??= (data as Record<string, unknown>).issued_at;
    } else if (kind === "assignment_confirmation" && (facts.locale === "en" || facts.locale === "de")) {
        payload.locale = facts.locale;
    }

    const brand = academyPdfBrand(kind, facts);
    if (brand) payload.academy_pdf_brand = brand;

    if (issued !== undefined) {
        if (typeof issued !== "string") throw new Error("document_unavailable");
        payload.issued_at = issued;
    }

    const response = await workerRequest<string | {error: string}>("files", "render_pdf", JSON.stringify(payload));
    if (!response.error && typeof response.data === "object" && response.data?.error === "unsupported_glyph") {
        throw new Error("unsupported_glyph");
    }
    if (response.error || typeof response.data !== "string") throw new Error("document_unavailable");
    const encoded = response.data;
    if (encoded.length > Math.ceil(maxPdfBytes / 3) * 4 || encoded.length % 4 !== 0 ||
        !/^[A-Za-z0-9+/]+={0,2}$/.test(encoded)) {
        throw new Error("document_unavailable");
    }
    let binary: string;
    try {
        binary = atob(encoded);
    } catch {
        throw new Error("document_unavailable");
    }
    if (binary.length < 5 || binary.length > maxPdfBytes ||
        binary.charCodeAt(0) !== 0x25 || binary.charCodeAt(1) !== 0x50 ||
        binary.charCodeAt(2) !== 0x44 || binary.charCodeAt(3) !== 0x46 ||
        binary.charCodeAt(4) !== 0x2d) {
        throw new Error("document_unavailable");
    }
    const bytes = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
    return bytes;
}
