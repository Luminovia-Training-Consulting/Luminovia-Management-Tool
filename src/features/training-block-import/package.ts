import { Uint8ArrayReader, ZipReader, type FileEntry } from "@zip.js/zip.js";
import { DateTime } from "luxon";
import { z } from "zod";
import {
  consumePackageEntry,
  coursePackageDigest,
} from "../learning/course-package-archive";

const timeZone = "Europe/Berlin";
const sourceKey = "training-blocks-2027";
const archiveLimit = 32 * 1024 * 1024;
const jsonLimit = 4 * 1024 * 1024;
const documentLimit = 8 * 1024 * 1024;
const decoder = new TextDecoder("utf-8", { fatal: true });
const isoDay = /^\d{4}-\d{2}-\d{2}$/;
const offsetTime = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:Z|[+-]\d{2}:\d{2})$/;
const documentPath = /^Building Blocks\/[^/\\\p{Cc}<>:"|?*]+\.pdf$/iu;

const text = (length: number) => z.string().trim().min(1).max(length);
const optionalText = (length: number) => text(length).nullish();
const cents = z.number().int().min(0).max(100_000_000).nullish();
const day = z.string().regex(isoDay);
const sessions = z
  .array(
    z.object({
      start_at: z.string().regex(offsetTime),
      end_at: z.string().regex(offsetTime),
      scheduled_minutes: z.number().int().positive().optional(),
    }),
  )
  .min(1)
  .max(80);
const document = z.object({
  archive_path: z.string().max(200).regex(documentPath),
  sha256: z.string().regex(/^[0-9a-f]{64}$/),
  bytes: z.number().int().min(5).max(documentLimit),
  access: z.literal("admin_only_until_rights_and_release_confirmed"),
  download_status: text(120),
  current_version_verified: z.boolean(),
});
const source = z.object({
  schema_version: z.literal(2),
  snapshot_date: day,
  source_count: z.number().int().positive().max(250),
  session_count: z.number().int().positive().max(5000),
  jobs: z
    .array(
      z.object({
        source_key: z.string().regex(/^[A-Za-z0-9._:-]{1,88}$/),
        calendar_title_at_intake: text(250),
        module_code: optionalText(80),
        provisional_calendar_code: optionalText(80),
        title: text(200),
        category: z.enum(["it", "wirtschaft", "sap_hfi", "offen"]),
        first_teaching_date: day,
        last_teaching_date: day,
        timezone: z.literal(timeZone),
        teaching_days: z.number().int().positive(),
        scheduled_minutes: z.number().int().positive(),
        sessions,
        planning_status: z.enum(["planned", "conditional"]),
        condition_internal: optionalText(2000),
        instructor_assignment: z.null(),
        publication_state: z.literal("draft"),
        delivery_mode: optionalText(100),
        location: optionalText(250),
        content: z.object({
          source_status: text(100),
          official_description_provenance: z
            .object({
              code: text(80),
              title: text(250),
              archive_file: text(200),
              sha256: z.string().regex(/^[0-9a-f]{64}$/),
              document_date: text(80),
              nominal_duration_label: text(150),
            })
            .nullish(),
          derived_notes: z.array(text(2000)).max(30),
          notes_kind: text(100),
          editorial_review_note: optionalText(2000),
          release_requires_current_cbw_outline: z.boolean(),
          download: document.nullish(),
          portal_description_draft: optionalText(12000),
          description_status: text(150),
          title_change: z
            .object({
              calendar_legacy: text(250),
              portal_title: text(250),
              blocked_if_not_confirmed: z.boolean(),
            })
            .nullish(),
        }),
        commercial_internal: z.object({
          currency: z.literal("EUR"),
          planned_client_revenue_cents: cents,
          target_contribution_cents: cents,
          derived_instructor_budget_cents: cents,
          approved_instructor_offer_cents: z.null(),
          unclassified_condition_amount_cents: cents,
          standard_trainer_fee_per_module_cents: cents,
          standard_fee_basis: text(120),
          exception_review_required: z.boolean(),
        }),
        staffing: z.object({
          assigned_trainer: z.null(),
          course_assistant: z.null(),
          contact_role: text(150),
          client_coordination_internal: optionalText(250),
        }),
      }),
    )
    .min(1)
    .max(250),
  internal_schedule_2027: z
    .array(
      z.object({
        title: text(200),
        calendar_title_original: text(250),
        module_code: optionalText(80),
        provisional_calendar_code: optionalText(80),
        role: text(80),
        first_date: day,
        last_date: day,
        teaching_days: z.number().int().positive(),
        sessions,
        building_block_download: document.nullish(),
        source_gap: optionalText(2000),
        is_external_listing: z.boolean(),
        publish_initially: z.literal(false),
      }),
    )
    .max(500),
});

export type TrainingBlockDocument = {
  name: string;
  path: string;
  bytes: number;
  sha256: string;
  file_version_id?: string;
};
type Session = { starts_at: string; ends_at: string };

export class TrainingBlockPackageError extends Error {
  constructor(
    public readonly code:
      | "invalid_package"
      | "invalid_sessions"
      | "duplicate_block"
      | "invalid_archive"
      | "invalid_document",
  ) {
    super(code);
    this.name = "TrainingBlockPackageError";
  }
}

function normalizeSessions(
  rows: z.infer<typeof sessions>,
  first: string,
  last: string,
  days: number,
  declaredMinutes?: number,
) {
  let total = 0;
  let previousEnd = -Infinity;
  const dates = new Set<string>();
  const entries: Session[] = rows.map((row) => {
    const start = DateTime.fromISO(row.start_at, { setZone: true });
    const end = DateTime.fromISO(row.end_at, { setZone: true });
    const localStart = start.setZone(timeZone);
    const localEnd = end.setZone(timeZone);
    const date = localStart.toISODate() ?? "";
    const minutes = end.diff(start, "minutes").minutes;
    if (
      !start.isValid ||
      !end.isValid ||
      start.offset !== localStart.offset ||
      end.offset !== localEnd.offset ||
      localEnd.toISODate() !== date ||
      !date.startsWith("2027-") ||
      !(start.toMillis() >= previousEnd) ||
      !(minutes > 0) ||
      !Number.isInteger(minutes) ||
      (row.scheduled_minutes !== undefined && row.scheduled_minutes !== minutes)
    )
      throw new TrainingBlockPackageError("invalid_sessions");
    previousEnd = end.toMillis();
    total += minutes;
    dates.add(date);
    return { starts_at: row.start_at, ends_at: row.end_at };
  });
  const calendarDays = [...dates];
  if (
    calendarDays.length !== days ||
    calendarDays[0] !== first ||
    calendarDays.at(-1) !== last ||
    (declaredMinutes !== undefined && declaredMinutes !== total)
  )
    throw new TrainingBlockPackageError("invalid_sessions");
  return entries;
}

function reference(doc: z.infer<typeof document>): TrainingBlockDocument {
  return {
    name: doc.archive_path.slice("Building Blocks/".length),
    path: doc.archive_path,
    sha256: doc.sha256,
    bytes: doc.bytes,
  };
}

function sessionKey(title: string, rows: Session[]) {
  return JSON.stringify([
    title,
    ...rows.map(({ starts_at, ends_at }) => [starts_at, ends_at]),
  ]);
}

export function parseTrainingBlockPackage(input: unknown) {
  const validated = source.safeParse(input);
  if (!validated.success)
    throw new TrainingBlockPackageError("invalid_package");
  const data = validated.data;
  if (
    !DateTime.fromISO(data.snapshot_date, { zone: timeZone }).isValid ||
    data.jobs.length !== data.source_count ||
    data.jobs.reduce((count, row) => count + row.sessions.length, 0) !==
      data.session_count
  )
    throw new TrainingBlockPackageError("invalid_package");

  const ids = new Set<string>();
  const jobs = data.jobs.map((job) => {
    if (ids.has(job.source_key))
      throw new TrainingBlockPackageError("duplicate_block");
    ids.add(job.source_key);
    const content = job.content;
    const commercial = job.commercial_internal;
    const documents = content.download ? [reference(content.download)] : [];
    const reviewFlags: string[] = [];
    if (!job.module_code) reviewFlags.push("module_code_unconfirmed");
    if (content.release_requires_current_cbw_outline)
      reviewFlags.push("outline_requires_review");
    if (content.title_change?.blocked_if_not_confirmed)
      reviewFlags.push("title_requires_review");
    if (!content.download) reviewFlags.push("document_missing");
    else if (!content.download.current_version_verified)
      reviewFlags.push("document_version_unconfirmed");
    if (commercial.exception_review_required) reviewFlags.push("fee_exception");
    if (commercial.planned_client_revenue_cents == null)
      reviewFlags.push("customer_fee_open");
    if (commercial.unclassified_condition_amount_cents != null)
      reviewFlags.push("amount_unclassified");
    return {
      external_id: job.source_key,
      module_key: job.module_code ?? "unconfirmed:" + job.source_key,
      title: job.title,
      code: job.module_code ?? null,
      provisional_code: job.provisional_calendar_code ?? null,
      description: content.portal_description_draft ?? null,
      department: job.category,
      provisional: job.planning_status === "conditional",
      document_status: content.source_status,
      documents,
      review_flags: reviewFlags,
      customer_fee_cents: commercial.planned_client_revenue_cents ?? null,
      target_margin_cents: commercial.target_contribution_cents ?? null,
      lecturer_budget_cents: commercial.derived_instructor_budget_cents ?? null,
      standard_fee_cents:
        commercial.standard_trainer_fee_per_module_cents ?? null,
      source_notes: {
        calendar_title: job.calendar_title_at_intake,
        condition: job.condition_internal ?? null,
        source_status: content.source_status,
        description_status: content.description_status,
        description_provenance: content.official_description_provenance ?? null,
        notes_kind: content.notes_kind,
        notes: content.derived_notes,
        review_note: content.editorial_review_note ?? null,
        title_change: content.title_change ?? null,
        source_document_version_verified:
          content.download?.current_version_verified ?? false,
        unclassified_condition_amount_cents:
          commercial.unclassified_condition_amount_cents ?? null,
        standard_fee_basis: commercial.standard_fee_basis,
        exception_review_required: commercial.exception_review_required,
        delivery_mode: job.delivery_mode ?? null,
        location: job.location ?? null,
        contact_role: job.staffing.contact_role,
        client_coordination: job.staffing.client_coordination_internal ?? null,
      },
      sessions: normalizeSessions(
        job.sessions,
        job.first_teaching_date,
        job.last_teaching_date,
        job.teaching_days,
        job.scheduled_minutes,
      ),
    };
  });

  const externalIds = new Map(
    jobs.map((job) => [sessionKey(job.title, job.sessions), job.external_id]),
  );
  const externalRows = new Set<string>();
  const internal_schedule = data.internal_schedule_2027.map((row, index) => {
    const rows = normalizeSessions(
      row.sessions,
      row.first_date,
      row.last_date,
      row.teaching_days,
    );
    const matched = row.is_external_listing
      ? externalIds.get(sessionKey(row.title, rows))
      : undefined;
    if (row.is_external_listing) {
      if (!matched || externalRows.has(matched))
        throw new TrainingBlockPackageError("invalid_package");
      externalRows.add(matched);
    }
    return {
      external_id:
        matched ?? "planning:" + row.first_date + ":" + String(index + 1),
      title: row.title,
      code: row.module_code ?? null,
      provisional_code: row.provisional_calendar_code ?? null,
      role: row.role,
      first_date: row.first_date,
      last_date: row.last_date,
      sessions: rows,
      documents: row.building_block_download
        ? [reference(row.building_block_download)]
        : [],
      source_gap: row.source_gap ?? null,
      calendar_title: row.calendar_title_original,
      is_external_listing: row.is_external_listing,
    };
  });
  if (internal_schedule.length > 0 && externalRows.size !== jobs.length)
    throw new TrainingBlockPackageError("invalid_package");

  const result = {
    schema_version: 2 as const,
    source_key: sourceKey,
    source_version: "v2:" + data.snapshot_date,
    jobs,
    internal_schedule,
  };
  documentIndex(result);
  return result;
}

export type TrainingBlockPackage = ReturnType<typeof parseTrainingBlockPackage>;

function documentIndex(payload: TrainingBlockPackage) {
  const byPath = new Map<string, TrainingBlockDocument>();
  const byDigest = new Map<string, number>();
  const refs = [
    ...payload.jobs.flatMap((job) => job.documents),
    ...payload.internal_schedule.flatMap((row) => row.documents),
  ];
  for (const ref of refs) {
    const known = byPath.get(ref.path);
    const bytes = byDigest.get(ref.sha256);
    if (
      (known && (known.sha256 !== ref.sha256 || known.bytes !== ref.bytes)) ||
      (bytes !== undefined && bytes !== ref.bytes)
    )
      throw new TrainingBlockPackageError("invalid_document");
    byPath.set(ref.path, ref);
    byDigest.set(ref.sha256, ref.bytes);
  }
  if (
    [...byDigest.values()].reduce((total, size) => total + size, 0) >
    archiveLimit
  )
    throw new TrainingBlockPackageError("invalid_document");
  return byPath;
}

async function verifyFile(file: File, ref: TrainingBlockDocument) {
  if (file.name !== ref.name || file.size !== ref.bytes)
    throw new TrainingBlockPackageError("invalid_document");
  const bytes = await file.arrayBuffer();
  const header = new Uint8Array(bytes, 0, 5);
  if (
    !header.every((byte, i) => byte === "%PDF-".charCodeAt(i)) ||
    (await coursePackageDigest(bytes)) !== ref.sha256
  )
    throw new TrainingBlockPackageError("invalid_document");
  return new File([bytes], file.name, { type: "application/pdf" });
}

export async function verifyTrainingBlockFiles(
  payload: TrainingBlockPackage,
  files: Iterable<File>,
) {
  const expected = documentIndex(payload);
  const verified = new Map<string, File>();
  const selected = new Set<string>();
  for (const file of files) {
    const path = "Building Blocks/" + file.name;
    const ref = expected.get(path);
    if (
      !ref ||
      selected.has(path) ||
      (file.webkitRelativePath && file.webkitRelativePath !== path)
    )
      throw new TrainingBlockPackageError("invalid_document");
    selected.add(path);
    verified.set(ref.sha256, await verifyFile(file, ref));
  }
  return verified;
}

async function extractEntry(entry: FileEntry, limit: number) {
  if (
    entry.encrypted ||
    ![0, 8].includes(entry.compressionMethod) ||
    !Number.isSafeInteger(entry.uncompressedSize) ||
    entry.uncompressedSize < 1 ||
    entry.uncompressedSize > limit
  )
    throw new TrainingBlockPackageError("invalid_archive");
  const buffer = new ArrayBuffer(entry.uncompressedSize);
  await consumePackageEntry(entry, new Uint8Array(buffer));
  return buffer;
}

function parseBytes(bytes: ArrayBuffer) {
  let value: unknown;
  try {
    value = JSON.parse(decoder.decode(bytes));
  } catch {
    throw new TrainingBlockPackageError("invalid_package");
  }
  return parseTrainingBlockPackage(value);
}

export async function readTrainingBlockPackage(file: File): Promise<{
  payload: TrainingBlockPackage;
  manifest: Blob;
  files: Map<string, File>;
}> {
  if (file.name.toLowerCase().endsWith(".json")) {
    if (file.size < 2 || file.size > jsonLimit)
      throw new TrainingBlockPackageError("invalid_package");
    const bytes = await file.arrayBuffer();
    return {
      payload: parseBytes(bytes),
      manifest: new Blob([bytes], { type: "application/json" }),
      files: new Map(),
    };
  }
  if (
    !file.name.toLowerCase().endsWith(".zip") ||
    file.size < 4 ||
    file.size > archiveLimit
  )
    throw new TrainingBlockPackageError("invalid_archive");
  const zip = new ZipReader(
    new Uint8ArrayReader(new Uint8Array(await file.arrayBuffer())),
    {
      useWebWorkers: false,
    },
  );
  try {
    const paths = new Set<string>();
    const entries = new Map<string, FileEntry>();
    const jsonEntries: FileEntry[] = [];
    let count = 0;
    for await (const entry of zip.getEntriesGenerator()) {
      if (++count > 300) throw new TrainingBlockPackageError("invalid_archive");
      if (entry.directory) continue;
      const path = entry.filename;
      const folded = path.normalize("NFC").toLowerCase();
      if (paths.has(folded))
        throw new TrainingBlockPackageError("invalid_archive");
      paths.add(folded);
      if (/^[^/\\]+\.json$/i.test(path)) jsonEntries.push(entry);
      if (documentPath.test(path)) entries.set(path, entry);
    }
    if (jsonEntries.length !== 1)
      throw new TrainingBlockPackageError("invalid_archive");
    const manifestBytes = await extractEntry(jsonEntries[0], jsonLimit);
    const payload = parseBytes(manifestBytes);
    const files = new Map<string, File>();
    const expected = documentIndex(payload);
    if (entries.size !== expected.size)
      throw new TrainingBlockPackageError("invalid_document");
    let extracted = 0;
    for (const ref of expected.values()) {
      const entry = entries.get(ref.path);
      if (
        !entry ||
        entry.uncompressedSize !== ref.bytes ||
        extracted + ref.bytes > archiveLimit
      )
        throw new TrainingBlockPackageError("invalid_document");
      const bytes = await extractEntry(entry, documentLimit);
      extracted += bytes.byteLength;
      files.set(ref.sha256, await verifyFile(new File([bytes], ref.name), ref));
    }
    return {
      payload,
      files,
      manifest: new Blob([manifestBytes], { type: "application/json" }),
    };
  } catch (error) {
    if (error instanceof TrainingBlockPackageError) throw error;
    throw new TrainingBlockPackageError("invalid_archive");
  } finally {
    await zip.close();
  }
}
