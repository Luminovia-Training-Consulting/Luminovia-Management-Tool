/**
 * Maintains the reviewed, customer-neutral course catalogue and its deterministic
 * disposable seed DML. Source PDF bytes stay outside the repository; their exact hashes
 * and revision metadata retain provenance. This module never connects to a database.
 */
import {createRequire} from "node:module";
import {createHash} from "node:crypto";
import {existsSync, readdirSync, readFileSync, writeFileSync} from "node:fs";
import {basename, resolve} from "node:path";
import {fileURLToPath} from "node:url";
import {execFileSync} from "node:child_process";

/** Reviewed public curriculum artifact; customer organisations are configured on runs. */
export const cataloguePath = new URL(
    "../data/course-building-blocks.json",
    import.meta.url,
);
const hash = (value) => createHash("sha256").update(value).digest("hex");

// This immutable identity map is independent of the editable curriculum.
// It contains no original customer labels, source paths or lesson bodies.
// Source keys fingerprint the exact filename and PDF digest together.
const identities = JSON.parse(
    readFileSync(new URL("../data/course-catalogue-identities.json", import.meta.url), "utf8"),
);
if (hash(JSON.stringify(identities)) !==
    "38731a3bca468ea34593388ebc59428a06880cb84623ad8d175a9045b91652b2")
    throw new Error("Course catalogue identities differ from the reviewed provenance");
const originalBlocks = new Map(identities.blocks.map((block) => [block.id, block]));
const existingIds = new Map(
    identities.blocks.flatMap((block) => [
        [`block:${block.code}`, block.id],
        [`template:${block.code}`, block.template_id],
    ]),
);
const sourceIds = new Map(Object.entries(identities.source_ids));

/**
 * Explicit historical reference for upgrade rehearsals only. Neither normal
 * imports nor the CLI need the migration reader or the original SQL archive.
 * Only the original evidence can supply historic labels.
 */
function historicalCatalogueMigration(prefix) {
    const missing = () => new Error(
        "Original catalogue provenance is unavailable. Reading historical labels requires the reviewed migration history.",
    );
    if (!existsSync(new URL("./migration-history.mjs", import.meta.url))) throw missing();
    const {archivePath, migrationSources} = createRequire(import.meta.url)("./migration-history.mjs");
    const root = resolve(import.meta.dirname, "..");
    const directory = resolve(root, "supabase/migrations");
    if (!existsSync(resolve(root, archivePath)) && !existsSync(directory)) throw missing();
    const {archived, loose} = migrationSources(root);
    const name = [...archived.keys(), ...loose].find((file) =>
        file.startsWith(prefix),
    );
    if (!name) throw missing();
    return archived.get(name)?.toString("utf8") ??
        readFileSync(resolve(directory, name), "utf8");
}

export function originalCatalogue() {
    const source = historicalCatalogueMigration("20261115155208_");
    const match = /declare catalogue jsonb := (\$[a-z_]+\$)([^]*?)\1::jsonb/.exec(
        source,
    );
    if (!match) throw new Error("Original catalogue payload is missing");
    return JSON.parse(match[2]);
}

const continuationNotes =
    "LPC3/LPC4 sind die Bausteinnamen gemäß Kurzzeichen im Quelldokument. Die Dateinamen LPIC3/LPIC4 enthalten dieselben Bausteininhalte in einer neueren Layoutfassung. Die Einordnung folgt auf bereits absolvierte 101-500-Inhalte. Historische Titel und Inhalte bleiben als Quelle erkennbar.";

/** Retains original UUIDs and deterministically names previously unseen catalogue keys. */
export function stableCatalogueId(value) {
    if (existingIds.has(value)) return existingIds.get(value);
    if (typeof value === "string" && value.startsWith("source:")) {
        const source = sourceIds.get(hash(value));
        if (source) return source;
    }
    const hex = hash(`luminovia-course-catalogue:${value}`);
    return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-4${hex.slice(13, 16)}-a${hex.slice(17, 20)}-${hex.slice(20, 32)}`;
}

/** Converts the German source date notation into the catalogue's ISO date notation. */
const isoDate = (value) => value.split(".").reverse().join("-");
/** Normalises layout whitespace without translating or reordering authored content. */
const tidy = (value) => value.replace(/\s+/g, " ").trim();

// Only the curriculum section is imported. Names, book prices, ISBNs and room
// preparation are not course content, and page furniture is not a syllabus item.
/**
 * Parses one recognised text extraction into curriculum and exact source metadata.
 * The caller supplies the hash of the PDF bytes; the CLI computes it before parsing.
 * Incomplete sections or an invalid digest are rejected, never silently omitted.
 */
export function extractBuildingBlock(text, fileName, sha256) {
    const code = /Kurzzeichen:\s*([A-Z0-9]+)/.exec(text)?.[1];
    const title = tidy(
        text.split("Bausteinbezeichnung:")[1]?.split("Erstellt am:")[0] ?? "",
    );
    const duration = /Bausteindauer\s+(\d+)\s*Tage,\s*(\d+)\s*Std\./.exec(text);
    const contentStart =
        text.indexOf("Bausteininhalt:") + "Bausteininhalt:".length;
    const contentEnd = [
        text.indexOf("Als Dozent", contentStart),
        text.indexOf("Theorie/Praxis:", contentStart),
    ]
        .filter((value) => value >= 0)
        .sort((a, b) => a - b)[0];
    if (
        !code ||
        !title ||
        !duration ||
        contentStart < "Bausteininhalt:".length ||
        !contentEnd ||
        !/^[a-f0-9]{64}$/.test(sha256)
    )
        throw new Error(`Unrecognised building-block structure: ${fileName}`);
    const raw = text.slice(contentStart, contentEnd);
    const paragraphs = raw
        .replaceAll("\f", "\n")
        .split(/\n\s*\n/)
        .map((paragraph) => {
            const lines = paragraph
                .split("\n")
                .map(tidy)
                .filter(
                    (line) =>
                        line &&
                        !/^\d{2}\.\d{2}\.\d{4}\s+\d+$/.test(line) &&
                        !/^Beratung\s*[|·]/.test(line),
                );
            const result = [];
            for (const line of lines) {
                const bullet = /^-{1,2}\s*/.test(line) || /^\d+\./.test(line);
                const cleaned = line.replace(/^-{1,2}\s*/, "- ");
                if (result.at(-1) === cleaned) continue;
                if (!bullet && result.at(-1)?.startsWith("- "))
                    result[result.length - 1] += " " + cleaned;
                else result.push(cleaned);
            }
            return result.join("\n");
        })
        .filter(Boolean);
    const syllabus = paragraphs.join("\n\n").trim();
    const dates = [...text.matchAll(/\d{2}\.\d{2}\.\d{4}/g)].map((match) =>
        isoDate(match[0]),
    );
    const ratio = /Theorie\/Praxis:\s*(\d+)\s*:\s*(\d+)/.exec(text);
    const firstPage = text.slice(0, contentStart).split("\f").length;
    const lastPage = text.slice(0, contentEnd).split("\f").length;
    return {
        code,
        title,
        syllabus,
        duration_days: Number(duration[1]),
        duration_hours: Number(duration[2]),
        theory_percent: ratio ? Number(ratio[1]) : null,
        practice_percent: ratio ? Number(ratio[2]) : null,
        source: {
            id: stableCatalogueId(`source:${fileName}:${sha256}`),
            file_name: fileName,
            sha256,
            page_count: text.split("\f").length - (text.endsWith("\f") ? 1 : 0),
            content_pages: Array.from(
                {length: lastPage - firstPage + 1},
                (_, i) => firstPage + i,
            ),
            created_on: dates[0],
            revision_on: dates.at(-1),
            is_primary: false,
        },
    };
}

/**
 * Groups supplied revisions by their actual course code and rejects conflicting
 * content under one identity. Every PDF remains a separate hashed source; the most
 * recent document revision becomes primary without fabricating missing courses.
 */
export function buildCatalogue(files) {
    const grouped = new Map();
    for (const input of [...files].sort((a, b) =>
        a.file_name.localeCompare(b.file_name, "de"),
    )) {
        const row = extractBuildingBlock(input.text, input.file_name, input.sha256);
        const existing = grouped.get(row.code);
        if (existing) {
            // A filename alias is accepted only when its actual educational content
            // agrees. Different PDFs are retained as distinct byte-hashed sources.
            if (
                existing.title !== row.title ||
                existing.syllabus !== row.syllabus ||
                existing.duration_days !== row.duration_days ||
                existing.duration_hours !== row.duration_hours
            )
                throw new Error(
                    `Conflicting sources for ${row.code}; manual version review required`,
                );
            existing.sources.push(row.source);
            continue;
        }
        const {source, ...content} = row;
        // The reviewed continuation requirement is a project decision, not a claim
        // that an historical source title proves current external exam coverage.
        const linuxContinuation = ["LPC3", "LPC4"].includes(row.code);
        grouped.set(row.code, {
            id: stableCatalogueId(`block:${row.code}`),
            provider: "course-catalogue",
            ...content,
            description: `Kursbaustein ${row.code}: ${row.title}. Dauer laut Bausteinbeschreibung: ${row.duration_days} Tage, ${row.duration_hours} Std.`,
            prerequisites: linuxContinuation
                ? "Die Inhalte der LPIC-1-Prüfung 101-500 wurden bereits absolviert. LPC3 und LPC4 bereiten gemeinsam auf die Prüfung 102-500 vor; LPC4 schließt an LPC3 an."
                : "",
            notes: linuxContinuation
                ? continuationNotes
                : "Historischer Bausteininhalt gemäß referenziertem Quelldokument. Genannte Prüfungskennungen sind keine Bestätigung aktueller Zertifizierungsanforderungen.",
            default_template_id: stableCatalogueId(`template:${row.code}`),
            sources: [source],
        });
    }
    const blocks = [...grouped.values()].sort((a, b) =>
        a.code.localeCompare(b.code, "de"),
    );
    for (const block of blocks) {
        block.sources.sort(
            (a, b) =>
                b.revision_on.localeCompare(a.revision_on) ||
                a.file_name.localeCompare(b.file_name, "de"),
        );
        block.sources[0].is_primary = true;
    }
    return {
        schema_version: 1,
        provider: "course-catalogue",
        source_count: files.length,
        blocks,
    };
}

// The disposable candidate runner consumes this over psql stdin. All names
// and column lists below are constants. No SQL fragment comes from a PDF.
function literal(value) {
    if (value === null) return "null";
    if (typeof value === "boolean" || Number.isSafeInteger(value)) return String(value);
    if (typeof value !== "string" || value.includes("\0") || !value.isWellFormed())
        throw new Error("Invalid catalogue value");
    return "E'" + value.replaceAll("\\", "\\\\").replaceAll("'", "''")
        .replaceAll("\n", "\\n").replaceAll("\r", "\\r") + "'";
}

function tuple(...fields) {
    return "(" + fields.map(literal).join(",") + ")";
}

function insert(table, columns, rows) {
    return "insert into public." + table + "(" + columns + ") values\n" +
        rows.join(",\n") + "\non conflict(id) do nothing;";
}

export function renderCatalogueSql(catalogue) {
    const json = JSON.stringify(catalogue);
    if (/\$course_(catalogue|import)\$/.test(json))
        throw new Error("SQL delimiter occurs in source");
    if (catalogue.schema_version !== 1 || catalogue.provider !== "course-catalogue" ||
        !Array.isArray(catalogue.blocks) || !catalogue.blocks.length)
        throw new Error("Invalid course catalogue");
    const ids = new Set();
    function identity(value, key) {
        if (ids.has(value) || value !== stableCatalogueId(key))
            throw new Error("Unrecognised or repeated catalogue identity");
        ids.add(value);
    }
    const blocks = [], sources = [], templates = [], links = [];
    for (const b of catalogue.blocks) {
        identity(b.id, "block:" + b.code);
        identity(b.default_template_id, "template:" + b.code);
        const primary = b.sources.filter((s) => s.is_primary === true);
        if (primary.length !== 1 || b.provider !== catalogue.provider)
            throw new Error("Each block requires one primary source and the catalogue namespace");
        blocks.push(tuple(b.id, b.provider, b.code, b.title, b.description, b.syllabus,
            b.prerequisites, b.duration_days, b.duration_hours, b.theory_percent,
            b.practice_percent, b.notes));
        for (const s of b.sources) {
            identity(s.id, "source:" + s.file_name + ":" + s.sha256);
            if (!Array.isArray(s.content_pages) || !s.content_pages.length ||
                !s.content_pages.every((p) => Number.isSafeInteger(p) && p > 0 && p <= s.page_count) ||
                typeof s.is_primary !== "boolean")
                throw new Error("Invalid catalogue source");
            sources.push(tuple(s.id, b.id, s.file_name, s.sha256, s.page_count,
                "{" + s.content_pages.join(",") + "}", s.created_on, s.revision_on, s.is_primary));
        }
        templates.push(tuple(b.default_template_id, b.code + " · " + b.title,
            b.description, b.syllabus, b.prerequisites, b.id, primary[0].id));
        links.push(tuple(b.id, b.default_template_id));
    }
    if (catalogue.source_count !== sources.length) throw new Error("Catalogue source count mismatch");
    return [
        "-- BEGIN GENERATED COURSE CATALOGUE",
        "begin;",
        "set local search_path=pg_catalog;",
        insert("building_blocks",
            "id,provider,code,title,description,syllabus,prerequisites,duration_days,duration_hours,theory_percent,practice_percent,notes", blocks),
        insert("building_block_sources",
            "id,building_block_id,file_name,sha256,page_count,content_pages,created_on,revision_on,is_primary", sources),
        insert("course_templates",
            "id,title,description,syllabus,prerequisites,building_block_id,building_block_source_id", templates),
        "update public.building_blocks b set default_template_id=t.id from (values",
        links.join(",\n"),
        ") v(block_id,template_id) join public.course_templates t on t.id=v.template_id::uuid",
        "where b.id=v.block_id::uuid and t.building_block_id=b.id and b.default_template_id is null;",
        "commit;",
        "-- END GENERATED COURSE CATALOGUE",
    ].join("\n");
}

/**
 * Offline provenance only. The historical migration is sealed, so a new
 * curriculum cannot accidentally be used to repeat the old label rewrite.
 */
export function renderNeutralCatalogueMigration(catalogue) {
    // Retain only original value fingerprints in the new migration. A missing
    // identity needs a separate edition review, not an assumed historical match.
    const rows = catalogue.blocks.map((block) => {
        const prior = originalBlocks.get(block.id);
        if (!prior)
            throw new Error("Neutralisation requires a reviewed original block");
        return {
            id: block.id,
            template_id: block.default_template_id,
            source_id: prior.source_id,
            provider_hash: identities.provider_hash,
            title_hash: prior.title_hash,
            description_hash: prior.description_hash,
            syllabus_hash: prior.syllabus_hash,
            prerequisites_hash: prior.prerequisites_hash,
            notes_hash: prior.notes_hash,
            title: `${block.code} · ${block.title}`,
            description: block.description,
            notes: block.notes,
        };
    });
    const json = JSON.stringify(rows);
    if (
        ["$neutral_rows$", "$neutral_import$"].some((marker) =>
            json.includes(marker),
        )
    )
        throw new Error(
            "SQL delimiter occurs in source; choose a reviewed alternative delimiter",
        );
    const archived = historicalCatalogueMigration("20261116032005_");
    if (hash(archived) !== "27f64eaa6b79778cf7c94add760fe6d98c9d0bbbcd34a3c98fadd37de4c026ef" ||
        !archived.includes("$neutral_rows$" + json + "$neutral_rows$") ||
        !archived.includes("$course_catalogue$" + JSON.stringify(catalogue) + "$course_catalogue$"))
        throw new Error("Catalogue differs from the sealed neutralisation release");
    return archived.trimEnd();
}

// Only direct CLI invocation may verify local PDFs or explicitly
// replace the reviewed JSON artifact; no CLI branch applies SQL or changes a PDF.
if (
    process.argv[1] &&
    resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
    const args = process.argv.slice(2);
    if (args.includes("--source-dir")) {
        const folder = args[args.indexOf("--source-dir") + 1];
        if (!folder) throw new Error("--source-dir requires a local directory");
        const files = readdirSync(folder)
            .filter((name) => name.toLowerCase().endsWith(".pdf"))
            .sort()
            .map((file_name) => ({
                file_name: basename(file_name),
                sha256: hash(readFileSync(resolve(folder, file_name))),
                text: execFileSync(
                    "pdftotext",
                    ["-layout", resolve(folder, file_name), "-"],
                    {encoding: "utf8"},
                ),
            }));
        const catalogue = buildCatalogue(files);
        if (args.includes("--write"))
            writeFileSync(cataloguePath, JSON.stringify(catalogue, null, 2) + "\n");
        else if (
            JSON.stringify(catalogue) !==
            JSON.stringify(JSON.parse(readFileSync(cataloguePath, "utf8")))
        )
            throw new Error(
                "Source catalogue differs; inspect before --write",
            );
        console.log(
            `Verified ${catalogue.source_count} PDF source versions / ${catalogue.blocks.length} distinct course building blocks.`,
        );
    } else {
        const catalogue = JSON.parse(readFileSync(cataloguePath, "utf8"));
        if (args.includes("--migration-sql"))
            throw new Error("The catalogue migration is sealed. Use --sql for disposable seed data.");
        else if (args.includes("--sql"))
            process.stdout.write(renderCatalogueSql(catalogue) + "\n");
        else
            console.log(
                `${catalogue.source_count} source versions / ${catalogue.blocks.length} course building blocks. Use --source-dir <local-folder> to verify the originals; --write explicitly updates the reviewed catalogue.`,
            );
    }
}