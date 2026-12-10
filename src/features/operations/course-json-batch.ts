/** Review portable course packages together while retaining one native transaction and receipt per file. */
import { z } from "zod";
import {
  companyCourseJsonRejection,
  courseJsonSha256,
  isCourseJsonJobFile,
  readCourseJsonPackage,
  type CourseJsonPackage,
} from "./course-json-package";

export const maxCourseJsonBatchFiles = 120;
export const maxCourseJsonBatchBytes = 128 * 1024 * 1024;

type BatchFile = { key: string; name: string };

export type CourseJsonBatchReadyEntry = BatchFile & {
  status: "ready";
  packageData: CourseJsonPackage;
};

export type CourseJsonBatchEntry =
  | CourseJsonBatchReadyEntry
  | (BatchFile & { status: "invalid"; error: unknown })
  | (BatchFile & { status: "duplicate"; firstFilename: string });

type BatchDestination = {
  organisationId: string | null;
  publish: boolean;
  assign: boolean;
};

type BatchScope = "staff" | "company";

export type CourseJsonBatchSelection = BatchDestination & {
  entry: CourseJsonBatchReadyEntry;
  createCopy?: boolean;
};

export type CourseJsonBatchAttempt = Readonly<
  BatchFile &
    BatchDestination & {
      packageData: CourseJsonPackage;
      requestId: string;
      createCopy?: boolean;
    }
>;

export type CourseJsonBatchOutcome<T> =
  | (BatchFile & { status: "imported"; receipt: T })
  | (BatchFile & { status: "failed"; error: unknown });

/** Hash the validated package and normalize empty optional sections. Filenames are labels only. */
function normalizedCourseJson({
  organisation_name = null,
  run = null,
  offer = null,
  materials = [],
  ...course
}: CourseJsonPackage): CourseJsonPackage {
  return { ...course, organisation_name, run, offer, materials };
}

/** Use the custom UUID variant for the same reviewed command across selections and devices. */
async function batchRequestId(
  actor: string,
  scope: BatchScope,
  destination: BatchDestination,
  packageHash: string,
  createCopy: boolean,
) {
  const { organisationId, publish, assign } = destination;
  const encoded = new TextEncoder().encode(
    JSON.stringify([
      "luminovia-course-json-batch-v1",
      actor.toLowerCase(),
      scope,
      organisationId,
      publish,
      assign,
      packageHash,
      ...(createCopy ? [crypto.randomUUID()] : []),
    ]),
  );
  const hash = await courseJsonSha256(encoded);
  const variant = ((parseInt(hash[16], 16) & 3) | 8).toString(16);
  return `${hash.slice(0, 8)}-${hash.slice(8, 12)}-8${hash.slice(13, 16)}-${variant}${hash.slice(17, 20)}-${hash.slice(20, 32)}`;
}

/** Read and verify every file before exposing any selections for import. */
export async function readCourseJsonBatch(
  files: readonly File[],
  signal?: AbortSignal,
): Promise<CourseJsonBatchEntry[]> {
  signal?.throwIfAborted();
  if (files.length > maxCourseJsonBatchFiles)
    throw new Error("course_json_batch_file_count");
  if (
    files.reduce((bytes, file) => bytes + file.size, 0) >
    maxCourseJsonBatchBytes
  )
    throw new Error("course_json_batch_bytes");

  const firstFiles = new Map<string, string>();
  const entries: CourseJsonBatchEntry[] = [];
  const encoder = new TextEncoder();
  for (const [index, file] of files.entries()) {
    signal?.throwIfAborted();
    const identity = { key: String(index), name: file.name };
    try {
      const packageData = await readCourseJsonPackage(file);
      const hash = await courseJsonSha256(
        encoder.encode(JSON.stringify(normalizedCourseJson(packageData))),
      );
      const firstFilename = firstFiles.get(hash);
      if (firstFilename !== undefined) {
        entries.push({ ...identity, status: "duplicate", firstFilename });
      } else {
        firstFiles.set(hash, file.name);
        entries.push({ ...identity, status: "ready", packageData });
      }
    } catch (error) {
      entries.push({ ...identity, status: "invalid", error });
    }
  }
  signal?.throwIfAborted();
  return entries;
}

const organisation = z.uuid().nullable();

function checkSelection(
  { entry, organisationId, publish, assign }: CourseJsonBatchSelection,
  scope: BatchScope,
) {
  const { offer, run, materials } = entry.packageData;
  if (
    scope === "company" &&
    (!organisationId ||
      publish ||
      assign ||
      companyCourseJsonRejection(entry.packageData))
  )
    throw new Error("company_course_json_package");
  if (
    !organisation.safeParse(organisationId).success ||
    (!organisationId &&
      (offer ||
        run?.delivery?.defaults.venue_name ||
        run?.delivery?.overrides?.some(({ config }) => config.venue_name) ||
        materials?.some(({ audience }) => !isCourseJsonJobFile(audience))))
  )
    throw new Error("course_json_batch_destination");
  if (publish && !offer) throw new Error("course_json_offer_required");
  if (assign && (!publish || !offer?.assignee))
    throw new Error("course_json_assignment_requires_publication");
}

/** The native receipt binds a stable per-account request ID to the reviewed file and destination. */
export async function createCourseJsonBatchPlan(
  selections: readonly CourseJsonBatchSelection[],
  actor: string,
  scope: BatchScope = "staff",
): Promise<CourseJsonBatchAttempt[]> {
  if (!actor) throw new Error("course_json_batch_actor");
  const selectedKeys = new Set<string>();
  const selectedPackages = new Set<string>();
  const attempts: CourseJsonBatchAttempt[] = [];
  const encoder = new TextEncoder();
  for (const selection of selections) {
    checkSelection(selection, scope);
    const {
      entry,
      organisationId,
      publish,
      assign,
      createCopy = false,
    } = selection;
    const packageData = structuredClone(
      normalizedCourseJson(entry.packageData),
    );
    const hash = await courseJsonSha256(
      encoder.encode(JSON.stringify(packageData)),
    );
    if (selectedKeys.has(entry.key) || selectedPackages.has(hash))
      throw new Error("course_json_batch_duplicate_selection");
    selectedKeys.add(entry.key);
    selectedPackages.add(hash);
    const destination = {
      organisationId: organisationId?.toLowerCase() ?? null,
      publish,
      assign,
    };
    attempts.push(
      Object.freeze({
        key: entry.key,
        name: entry.name,
        packageData,
        ...destination,
        createCopy,
        requestId: await batchRequestId(
          actor,
          scope,
          destination,
          hash,
          createCopy,
        ),
      }),
    );
  }
  return attempts;
}

/** Keep scans and assignment locks bounded. Possession of a plan confers no native write permission. */
export async function applyCourseJsonBatch<T>(
  attempts: readonly CourseJsonBatchAttempt[],
  importer: (
    attempt: CourseJsonBatchAttempt,
    signal?: AbortSignal,
  ) => Promise<T>,
  options?: {
    signal?: AbortSignal;
    onOutcome?: (outcome: CourseJsonBatchOutcome<T>) => void;
  },
): Promise<CourseJsonBatchOutcome<T>[]> {
  if (
    new Set(attempts.map(({ requestId }) => requestId)).size !== attempts.length
  )
    throw new Error("course_json_batch_duplicate_attempt");
  const outcomes: CourseJsonBatchOutcome<T>[] = [];
  for (const attempt of attempts) {
    if (options?.signal?.aborted) break;
    const { key, name } = attempt;
    let outcome: CourseJsonBatchOutcome<T>;
    try {
      const receipt = await importer(attempt, options?.signal);
      outcome = { key, name, status: "imported", receipt };
    } catch (error) {
      outcome = { key, name, status: "failed", error };
    }
    outcomes.push(outcome);
    options?.onOutcome?.(outcome);
    if (
      outcome.status === "failed" &&
      outcome.error instanceof Error &&
      ["offline", "account_changed"].includes(outcome.error.message)
    )
      break;
  }
  return outcomes;
}
