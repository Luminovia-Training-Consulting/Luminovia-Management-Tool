/**
 * Maintains the reviewed, customer-neutral course catalogue and its deterministic
 * migration DML. Source PDF bytes stay outside the repository; their exact hashes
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
export function originalCatalogue() {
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
        file.startsWith("20261115155208_"),
    );
    if (!name) throw missing();
    const source = archived.get(name)?.toString("utf8") ??
        readFileSync(resolve(directory, name), "utf8");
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

/**
 * Emits deterministic seed DML, not a database operation. Existing identities and
 * authored template text are retained; only an unset default-template link is filled.
 * Callers review generated SQL and add a new migration rather than rewriting history.
 */
export function renderCatalogueSql(catalogue) {
    const json = JSON.stringify(catalogue);
    // Both levels quote generated SQL: source data must not close either the
    // inner JSON literal or the surrounding DO body, even in a future PDF.
    if (
        ["$course_catalogue$", "$course_import$"].some((marker) =>
            json.includes(marker),
        )
    )
        throw new Error(
            "SQL delimiter occurs in source; choose a reviewed alternative delimiter",
        );
    return `-- BEGIN GENERATED COURSE CATALOGUE\n-- Regenerate from reviewed source metadata with scripts/course-catalogue.mjs --sql.\ndo $course_import$\ndeclare catalogue jsonb := $course_catalogue$${json}$course_catalogue$::jsonb; block jsonb; source jsonb; primary_source uuid;\nbegin\n for block in select value from jsonb_array_elements(catalogue->'blocks') loop\n  insert into public.building_blocks(id,provider,code,title,description,syllabus,prerequisites,duration_days,duration_hours,theory_percent,practice_percent,notes) values((block->>'id')::uuid,block->>'provider',block->>'code',block->>'title',block->>'description',block->>'syllabus',block->>'prerequisites',(block->>'duration_days')::integer,(block->>'duration_hours')::numeric,(block->>'theory_percent')::integer,(block->>'practice_percent')::integer,block->>'notes') on conflict(id) do nothing;\n  for source in select value from jsonb_array_elements(block->'sources') loop\n   insert into public.building_block_sources(id,building_block_id,file_name,sha256,page_count,content_pages,created_on,revision_on,is_primary) values((source->>'id')::uuid,(block->>'id')::uuid,source->>'file_name',source->>'sha256',(source->>'page_count')::integer,array(select value::integer from jsonb_array_elements_text(source->'content_pages')),(source->>'created_on')::date,(source->>'revision_on')::date,(source->>'is_primary')::boolean) on conflict(id) do nothing;\n  end loop;\n  select id into primary_source from public.building_block_sources where building_block_id=(block->>'id')::uuid and is_primary;\n  insert into public.course_templates(id,title,description,syllabus,prerequisites,building_block_id,building_block_source_id) values((block->>'default_template_id')::uuid,(block->>'code')||' · '||(block->>'title'),block->>'description',block->>'syllabus',block->>'prerequisites',(block->>'id')::uuid,primary_source) on conflict(id) do nothing;\n  update public.building_blocks set default_template_id=(block->>'default_template_id')::uuid where id=(block->>'id')::uuid and default_template_id is null;\n end loop;\nend;$course_import$;\n-- END GENERATED COURSE CATALOGUE`;
}

/**
 * Emits the forward neutralisation transaction against the immutable original
 * catalogue. Exact original digests guard label replacements; used, saved, archived,
 * topic-bearing or content-edited templates are left intact. Source versions and
 * accepted commercial/session records are not rewritten. Hosted application still
 * requires the existing reviewed maintenance/writer-stop procedure.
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
    return `begin;

-- Catalogue namespaces describe curriculum, never a required customer. Actual
-- customer identity belongs to the organisation selected on each course run.
alter table public.building_blocks drop constraint building_blocks_provider_check;
alter table public.building_blocks add constraint building_blocks_provider_check
 check(provider=trim(provider) and length(provider) between 1 and 80);

-- Compare exact legacy values by their digests without republishing a customer
-- name. No source version, authored edit, job or accepted agreement is rewritten.
do $neutral_import$
declare rows jsonb := $neutral_rows$${json}$neutral_rows$::jsonb; entry jsonb;
begin
 for entry in select value from jsonb_array_elements(rows) loop
  update public.course_templates t set title=entry->>'title',description=entry->>'description'
  where t.id=(entry->>'template_id')::uuid
   and t.building_block_id=(entry->>'id')::uuid
   and t.building_block_source_id=(entry->>'source_id')::uuid
   and t.archived_at is null
   and encode(sha256(convert_to(t.title,'UTF8')),'hex')=entry->>'title_hash'
   and encode(sha256(convert_to(t.description,'UTF8')),'hex')=entry->>'description_hash'
   and encode(sha256(convert_to(t.syllabus,'UTF8')),'hex')=entry->>'syllabus_hash'
   and encode(sha256(convert_to(t.prerequisites,'UTF8')),'hex')=entry->>'prerequisites_hash'
   and not exists(select 1 from public.course_runs r where r.template_id=t.id)
   and not exists(select 1 from public.course_template_topics x where x.template_id=t.id)
   and not exists(select 1 from public.audit_events a where a.resource_id=t.id and a.action='course.template.saved');
  update public.building_blocks b set
   provider=case when encode(sha256(convert_to(b.provider,'UTF8')),'hex')=entry->>'provider_hash' then 'course-catalogue' else b.provider end,
   description=case when encode(sha256(convert_to(b.description,'UTF8')),'hex')=entry->>'description_hash' then entry->>'description' else b.description end,
   notes=case when encode(sha256(convert_to(b.notes,'UTF8')),'hex')=entry->>'notes_hash' then entry->>'notes' else b.notes end
  where b.id=(entry->>'id')::uuid;
 end loop;
end;$neutral_import$;

${renderCatalogueSql(catalogue)}

commit;`;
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
                "Source catalogue differs; inspect before --write and an additive migration",
            );
        console.log(
            `Verified ${catalogue.source_count} PDF source versions / ${catalogue.blocks.length} distinct course building blocks.`,
        );
    } else {
        const catalogue = JSON.parse(readFileSync(cataloguePath, "utf8"));
        if (args.includes("--migration-sql"))
            process.stdout.write(renderNeutralCatalogueMigration(catalogue) + "\n");
        else if (args.includes("--sql"))
            process.stdout.write(renderCatalogueSql(catalogue) + "\n");
        else
            console.log(
                `${catalogue.source_count} source versions / ${catalogue.blocks.length} course building blocks. Use --source-dir <local-folder> to verify the originals; --write explicitly updates the reviewed catalogue.`,
            );
    }
}