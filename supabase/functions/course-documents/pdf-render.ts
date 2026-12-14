/** Render explicit reviewed fact projections using the pinned Unicode font/PDF
 * runtime. Unsupported characters fail visibly instead of changing names. */
import {fontkit, PDFDocument, rgb} from "./vendor/pdf-runtime.js";
import {academyPdfBrand} from "./brand.ts";

type Facts = Record<string, unknown>;
let packagedFont: Promise<Uint8Array> | undefined;

export async function renderPackagedFactPdf(kind: string, facts: Facts) {
    packagedFont ??= Deno.readFile(new URL("./assets/DejaVuSans.ttf", import.meta.url));
    return await renderFactPdf(kind, facts, await packagedFont);
}

const titles: Record<string, string> = {
    completion: "Teilnahmebestätigung / Completion record",
    attendance: "Anwesenheitsbericht / Attendance report",
    earnings_statement: "Honorarübersicht / Earnings statement",
    assignment_confirmation: "Auftragsbestätigung / Assignment confirmation",
    qualification_passport: "Qualifikationspass / Qualification passport",
};
export function printable(value: unknown): string {
    if (value === null || value === undefined) return "-";
    if (typeof value === "boolean") return value ? "Ja / Yes" : "Nein / No";
    return String(value).replace(/[\x00-\x08\x0b\x0c\x0e-\x1f\x7f]/g, "")
        .normalize("NFC");
}

export async function renderFactPdf(
    kind: string,
    facts: Facts,
    fontBytes: Uint8Array,
): Promise<Uint8Array> {
    const title = kind === "qualification_passport"
        ? ((facts.data as Facts | undefined)?.locale === "en" ? "Qualification passport" : "Qualifikationspass")
        : kind === "assignment_confirmation" && facts.locale === "de"
        ? "Auftragsbestätigung"
        : kind === "assignment_confirmation" && facts.locale === "en"
        ? "Assignment confirmation"
        : titles[kind];
    if (!title) throw new Error("invalid_document_kind");
    const brand = academyPdfBrand(kind, facts);
    let lines: string[];
    if (Object.hasOwn(facts, "render_lines")) {
        const rendered = facts.render_lines;
        if (!Array.isArray(rendered) || !rendered.length || !rendered.every(line => typeof line === "string")) {
            throw new Error("invalid_document_facts");
        }
        lines = rendered.map(line => line.normalize("NFC"));
    } else {
        lines = (await import("./pdf.ts")).factLines(kind, facts);
    }
    if (brand) lines.unshift('Herausgeber / Issuer: ' + brand.name);
    if (lines.length > 10000 || lines.some((line) => line.length > 20000)) {
        throw new Error("document_too_large");
    }
    const document = await PDFDocument.create();
    document.registerFontkit(fontkit);
    const font = await document.embedFont(fontBytes, {subset: true});
    const supported = new Set(font.getCharacterSet());
    for (const text of [title, ...(brand ? [brand.short_name] : []), ...lines]) {
        for (const char of text) {
            if (
                char !== "\n" && char !== "\r" && char !== "\t" &&
                !supported.has(char.codePointAt(0)!)
            ) throw new Error("unsupported_glyph");
        }
    }
    const issued = typeof facts.issued_at === "string"
        ? new Date(facts.issued_at)
        : new Date("2000-01-01T00:00:00Z");
    if (!Number.isFinite(issued.getTime())) {
        throw new Error("invalid_document_facts");
    }
    document.setCreationDate(issued);
    document.setModificationDate(issued);
    document.setAuthor(brand?.name ?? "Luminovia Training & Consulting");
    document.setCreator(brand?.name ?? "Luminovia Portal");
    document.setProducer(brand?.name ?? "Luminovia Portal");
    document.setTitle(title);
    const navy = rgb(0.075, 0.12, 0.24),
        cream = rgb(0.985, 0.977, 0.95);
    const accentHex = brand ? parseInt(brand.theme_color.slice(1), 16) : undefined;
    const accent = accentHex === undefined
        ? rgb(0.09, 0.28, 0.71)
        : rgb((accentHex >> 16) / 255, ((accentHex >> 8) & 255) / 255, (accentHex & 255) / 255);
    const heading = brand
        ? (font.widthOfTextAtSize(brand.name, 20) <= 506 ? brand.name : brand.short_name)
        : "LUMINOVIA";
    const footerName = brand?.short_name ?? "Luminovia Portal";
    let page = document.addPage([595.28, 841.89]);
    let y = 740;
    let pageNumber = 0;

    function header() {
        pageNumber++;
        page.drawRectangle({x: 0, y: 785, width: 596, height: 57, color: navy});
        page.drawText(heading, {
            x: 44,
            y: 806,
            size: 20,
            font,
            color: rgb(1, 1, 1),
        });
        page.drawRectangle({x: 0, y: 780, width: 596, height: 5, color: accent});
        page.drawRectangle({x: 32, y: 32, width: 531, height: 38, color: cream});
        page.drawText(`${footerName}  |  ${pageNumber}`, {
            x: 44,
            y: 47,
            size: 8,
            font,
            color: navy,
        });
        y = 750;
    }

    function line(text: string, size = 10) {
        if (y < 92) {
            page = document.addPage([595.28, 841.89]);
            header();
        }
        page.drawText(text, {x: 44, y, size, font, color: navy});
        y -= size + 7;
    }

    function wrap(text: string, size: number) {
        let current = "";
        for (const character of text.replace(/[\r\t]/g, " ")) {
            if (character === "\n") {
                line(current, size);
                current = "";
                continue;
            }
            if (font.widthOfTextAtSize(current + character, size) > 506 && current) {
                const boundary = current.lastIndexOf(" ");
                if (boundary > 0) {
                    line(current.slice(0, boundary), size);
                    current = current.slice(boundary + 1);
                } else {
                    line(current, size);
                    current = "";
                }
            }
            current += character;
        }
        line(current, size);
    }

    header();
    wrap(title, 16);
    y -= 15;
    for (const text of lines) wrap(printable(text), 10);
    return await document.save({useObjectStreams: true});
}
