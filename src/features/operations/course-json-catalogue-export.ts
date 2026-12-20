/** Role-isolated filtering and fresh-authorized export of configurable course JSON archives. */
import { courseJsonFailure } from "./course-json-context";
import type { Session } from "@supabase/supabase-js";
import { z } from "zod";
import { nativeRead } from "../../lib/native-read";
import { checkedMutationSession } from "../auth/mutation-session";
import { downloadDocument } from "../files/api";
import { readPortalDocument } from "../learning/api";
import {
  scheduledCourseSummary,
  type CoursePhase,
  type CoursePhaseSelection,
} from "../learning/course-phase";
import { getCourseJsonRejection } from "./course-json-import-review";
import {
  courseJsonExportResponseSchema,
  courseJsonLocationSchema,
  courseJsonPackageSchema,
  courseJsonSha256,
  encodeCourseJsonBytes,
  isCourseJsonJobFile,
  type CourseJsonPackage,
} from "./course-json-package";
import { downloadCourseJson } from "./course-json-save";
import {
  classifyCourseOffer,
  type CourseOfferGroup,
} from "./course-offer-status";
import type { CourseRun, Template } from "./data";

export type CourseCatalogueExportRole =
  "management" | "company" | "lecturer" | "mixed";

export type CourseCatalogueStatusFilter =
  | "all"
  | "allWithArchived"
  | "unpublished"
  | "openOffer"
  | "filledOffer"
  | "published"
  | "closedOffer"
  | "archivedRun";

export type CourseCatalogueExportFilters = {
  selectionMode: "filtered" | "manual";
  status: CourseCatalogueStatusFilter;
  phase: CoursePhaseSelection;
  companyId: string;
  lecturerId: string;
  search: string;
  includeCourses: boolean;
  includeTemplates: boolean;
  includeOffers: boolean;
  includeAssignee: boolean;
  includeBudget: boolean;
  includeMaterials: boolean;
  selectedRunIds: string[];
  selectedTemplateIds: string[];
};

export type CourseCatalogueScope = {
  role: CourseCatalogueExportRole;
  actor: string;
  allowedCompanyIds: readonly string[];
  runs: readonly CourseRun[];
  templates: readonly Template[];
};

export type CourseCatalogueExportResult = {
  courseCount: number;
  templateCount: number;
  skippedCount: number;
  filename: string;
};

type ExportInput = {
  session: Session;
  role: CourseCatalogueExportRole;
  portalInternalEdition: boolean;
  canPrepareOffer: boolean;
  allowedCompanyIds: readonly string[];
  organisations?: readonly { id: string; name: string }[];
  runs: readonly CourseRun[];
  templates: readonly Template[];
  filters: CourseCatalogueExportFilters;
  now?: number;
  signal?: AbortSignal;
  onProgress?: (progress: { current: number; total: number }) => void;
};

const maximumTotalMaterialBytes = 24 * 1024 * 1024;
const unpublishedGroups: readonly CourseOfferGroup[] = [
  "noOffer",
  "draftOffer",
];
const publishedGroups: readonly CourseOfferGroup[] = [
  "openOffer",
  "filledOffer",
  "closedOffer",
];

const companyDirectorySchema = z.array(
  z.object({ id: z.uuid(), name: z.string() }),
);

const companyTemplateSelect =
  "title,description,syllabus,prerequisites,exam_required,course_template_topics(topics(kind,label_de,label_en))";

const companyTemplateFieldsSchema = z
  .object({
    title: z.string(),
    description: z.string(),
    syllabus: z.string(),
    prerequisites: z.string(),
    exam_required: z.boolean(),
    course_template_topics: z.array(
      z.object({
        topics: z.object({
          kind: z.string(),
          label_de: z.string(),
          label_en: z.string(),
        }),
      }),
    ),
  })
  .transform(({ course_template_topics, ...template }) => ({
    ...template,
    topics: course_template_topics.map(({ topics }) => topics),
  }));

const companyRunFieldsSchema = z.object({
  id: z.uuid(),
  organisation_id: z.uuid(),
  archived_at: z.string().nullable().optional(),
  time_zone: z.string(),
  delivery_type: z.enum(["online", "onsite"]),
  venue: z.string(),
  teaching_language: z.enum(["de", "en"]).nullable(),
  exam_required: z.boolean().optional(),
  course_templates: companyTemplateFieldsSchema,
  course_sessions: z.array(
    z.object({ starts_at: z.string(), ends_at: z.string() }),
  ),
});

const lecturerOwnRunCheckSchema = z.array(
  z.object({
    id: z.uuid(),
    archived_at: z.string().nullable().optional(),
    jobs: z
      .array(
        z.object({
          id: z.uuid().optional(),
          own_claim: z.array(z.object({ lecturer_id: z.string() })).default([]),
        }),
      )
      .default([]),
  }),
);

// Parse raw course_workspace output with non-strict object schemas to strip
// meeting links, contacts, roster, quizzes and attendance entries.
const lecturerCourseViewInputSchema = z.object({
  id: z.uuid(),
  title: z.string(),
  description: z.string(),
  syllabus: z.string(),
  time_zone: z.string(),
  delivery_type: z.enum(["online", "onsite"]),
  ended: z.boolean(),
  sessions: z.array(z.object({ starts_at: z.string(), ends_at: z.string() })),
});

const lecturerCourseViewSchema = z.strictObject({
  id: z.uuid(),
  title: z.string(),
  description: z.string(),
  syllabus: z.string(),
  time_zone: z.string(),
  delivery_type: z.enum(["online", "onsite"]),
  ended: z.boolean(),
  sessions: z.array(
    z.strictObject({
      starts_at: z.string(),
      ends_at: z.string(),
    }),
  ),
});

const exportedOfferSchema = z.strictObject({
  job_id: z.uuid(),
  title: z.string(),
  status: z.string(),
  company_internal: z.boolean().optional(),
  export_note: z
    .enum(["splitScheduleExport", "companyPricingExport"])
    .optional(),
  package: courseJsonPackageSchema.optional(),
});

const exportedLinkedJobSchema = z.strictObject({
  id: z.uuid(),
  title: z.string(),
  status: z.string(),
  company_internal: z.boolean().optional(),
});

const exportedManagementCourseSchema = z.strictObject({
  kind: z.literal("course_run"),
  id: z.uuid(),
  template_id: z.uuid(),
  organisation_id: z.uuid().nullable(),
  organisation_name: z.string().nullable(),
  status: z.enum(["draft", "published", "archived"]),
  offer_status: z.enum([
    "noOffer",
    "draftOffer",
    "openOffer",
    "filledOffer",
    "closedOffer",
    "archivedRun",
  ]),
  phase: z.enum(["current", "upcoming", "completed", "unscheduled"]),
  scheduled: z.boolean(),
  package: courseJsonPackageSchema.optional(),
  draft: z
    .strictObject({
      course: courseJsonPackageSchema.shape.course,
      run: z.strictObject({
        time_zone: z.string(),
        delivery_type: z.enum(["online", "onsite"]),
        venue: courseJsonLocationSchema.optional(),
        teaching_language: z.enum(["de", "en"]).nullable().optional(),
        exam_required: z.boolean().optional(),
        sessions: z.array(z.never()).max(0),
      }),
      linked_jobs: z.array(exportedLinkedJobSchema),
    })
    .optional(),
  offers: z.array(exportedOfferSchema).optional(),
});

const exportedCompanyCourseSchema = z.strictObject({
  kind: z.literal("course_run"),
  id: z.uuid(),
  organisation_name: z.string(),
  scheduled: z.boolean(),
  package: courseJsonPackageSchema.optional(),
  draft: z
    .strictObject({
      course: courseJsonPackageSchema.shape.course,
      run: z.strictObject({
        time_zone: z.string(),
        delivery_type: z.enum(["online", "onsite"]),
        venue: courseJsonLocationSchema.optional(),
        teaching_language: z.enum(["de", "en"]).nullable().optional(),
        exam_required: z.boolean().optional(),
        sessions: z.array(z.never()).max(0),
      }),
    })
    .optional(),
});

const exportedLecturerCourseSchema = z.strictObject({
  kind: z.literal("course_view"),
  id: z.uuid(),
  view: lecturerCourseViewSchema,
});

const exportedTemplateSchema = z.strictObject({
  kind: z.literal("course_template"),
  id: z.uuid(),
  archived: z.boolean().optional(),
  package: courseJsonPackageSchema,
});

export const courseCatalogueExportDocumentSchema = z.strictObject({
  format: z.literal("luminovia.course.export"),
  version: z.literal(1),
  exported_at: z.iso.datetime({ offset: true }),
  scope: z.enum(["management", "company", "lecturer", "mixed"]),
  filters: z.strictObject({
    selection_mode: z.enum(["filtered", "manual"]),
    status: z.enum([
      "all",
      "allWithArchived",
      "unpublished",
      "openOffer",
      "filledOffer",
      "published",
      "closedOffer",
      "archivedRun",
    ]),
    phase: z.enum(["all", "current", "upcoming", "completed", "unscheduled"]),
    company_id: z.string().nullable(),
    lecturer_id: z.string().nullable(),
    search: z.string().nullable(),
  }),
  options: z.strictObject({
    include_courses: z.boolean(),
    include_templates: z.boolean(),
    include_offers: z.boolean(),
    include_assignee: z.boolean(),
    include_budget: z.boolean(),
    include_materials: z.boolean(),
  }),
  summary: z.strictObject({
    course_count: z.number().int().nonnegative(),
    template_count: z.number().int().nonnegative(),
    skipped_count: z.number().int().nonnegative(),
  }),
  courses: z.array(
    z.union([
      exportedManagementCourseSchema,
      exportedCompanyCourseSchema,
      exportedLecturerCourseSchema,
    ]),
  ),
  templates: z.array(exportedTemplateSchema),
});

/** Publish the JSON Schema for configurable course catalogue export documents. */
export function courseCatalogueExportJsonSchema() {
  return {
    ...z.toJSONSchema(courseCatalogueExportDocumentSchema),
    title: "Luminovia course catalogue export v1",
    description:
      "Role-scoped export of courses, unscheduled drafts, templates and optional assignments.",
  };
}

type ExportedCourseEntry = z.infer<
  typeof courseCatalogueExportDocumentSchema
>["courses"][number];
type ExportedTemplateEntry = z.infer<typeof exportedTemplateSchema>;

function hasOwnClaimForActor(run: CourseRun, actor: string) {
  return (
    run.jobs?.some(
      (job) =>
        job.own_claim?.some(({ lecturer_id }) => lecturer_id === actor) ===
          true ||
        job.job_claims?.some(
          ({ lecturer_id, status }) =>
            lecturer_id === actor && status === "confirmed",
        ) === true,
    ) === true
  );
}

function hasConfirmedLecturer(run: CourseRun, lecturerId: string) {
  return (
    run.jobs?.some(
      (job) =>
        job.job_claims?.some(
          (claim) =>
            claim.status === "confirmed" && claim.lecturer_id === lecturerId,
        ) === true,
    ) === true
  );
}

function confirmedLecturerNames(run: CourseRun) {
  const names: string[] = [];
  for (const job of run.jobs ?? []) {
    for (const claim of job.job_claims ?? []) {
      if (claim.status === "confirmed" && claim.profiles?.display_name)
        names.push(claim.profiles.display_name);
    }
  }
  return names;
}

function runTemplateMetadata(
  run: CourseRun,
  templatesById: ReadonlyMap<string, Template>,
) {
  return (
    run.course_templates ??
    run.course_template_summary ??
    templatesById.get(run.template_id)
  );
}

function runStatusLabel(run: CourseRun): "draft" | "published" | "archived" {
  if (run.archived_at) return "archived";
  if (
    run.published ||
    run.jobs?.some(
      (job) =>
        job.status === "published" ||
        job.status === "filled" ||
        (job.status !== "draft" &&
          (job.own_claim?.length ||
            job.job_claims?.some(({ status }) => status === "confirmed"))),
    )
  )
    return "published";
  return "draft";
}

function matchesStatusFilter(
  role: CourseCatalogueExportRole,
  status: CourseCatalogueStatusFilter,
  group: CourseOfferGroup,
  isCompanyOwned: boolean,
) {
  if (role === "management") {
    if (status === "all") return group !== "archivedRun";
    if (status === "allWithArchived") return true;
    if (status === "unpublished") return unpublishedGroups.includes(group);
    if (status === "published") return publishedGroups.includes(group);
    return group === status;
  }
  if (group === "archivedRun" || status === "archivedRun") return false;
  if (status === "all" || status === "allWithArchived") return true;
  if (status === "unpublished") {
    if (role === "lecturer") return false;
    if (role === "mixed" && !isCompanyOwned) return false;
    return unpublishedGroups.includes(group);
  }
  if (status === "published") return publishedGroups.includes(group);
  return group === status;
}

function errorCode(error: unknown): string | undefined {
  if (typeof error === "object" && error && "code" in error) {
    return typeof error.code === "string" ? error.code : undefined;
  }
  return undefined;
}

function sanitizeFilenamePart(raw: string) {
  return raw
    .replace(/[\\/:*?"<>|\p{Cc}]/gu, "-")
    .replace(/\s+/g, " ")
    .trim()
    .slice(0, 80);
}

/** Narrow candidate runs and templates strictly to the caller's role boundary. */
export function scopeExportCandidates({
  role,
  actor,
  allowedCompanyIds,
  runs,
  templates,
}: CourseCatalogueScope): { runs: CourseRun[]; templates: Template[] } {
  const companies = new Set(allowedCompanyIds);
  if (role === "management") {
    return { runs: [...runs], templates: [...templates] };
  }
  if (role === "company") {
    return {
      runs: runs.filter(
        (run) =>
          !run.archived_at &&
          Boolean(run.organisation_id && companies.has(run.organisation_id)),
      ),
      templates: templates.filter(
        (template) =>
          !template.archived_at &&
          Boolean(
            template.owner_organisation_id &&
            companies.has(template.owner_organisation_id),
          ),
      ),
    };
  }
  if (role === "lecturer") {
    return {
      runs: runs.filter(
        (run) => !run.archived_at && hasOwnClaimForActor(run, actor),
      ),
      templates: [],
    };
  }
  return {
    runs: runs.filter(
      (run) =>
        !run.archived_at &&
        (Boolean(run.organisation_id && companies.has(run.organisation_id)) ||
          hasOwnClaimForActor(run, actor)),
    ),
    templates: templates.filter(
      (template) =>
        !template.archived_at &&
        Boolean(
          template.owner_organisation_id &&
          companies.has(template.owner_organisation_id),
        ),
    ),
  };
}

/** Return the role-authorized courses matching the selected export filters or manual IDs. */
export function filterExportCourses(
  scope: CourseCatalogueScope,
  filters: CourseCatalogueExportFilters,
  options?: {
    now?: number;
    organisationNames?: ReadonlyMap<string, string>;
  },
): CourseRun[] {
  if (!filters.includeCourses) return [];
  const { role, allowedCompanyIds } = scope;
  const scoped = scopeExportCandidates(scope).runs;
  const companies = new Set(allowedCompanyIds);
  if (filters.selectionMode === "manual") {
    const selected = new Set(filters.selectedRunIds);
    return scoped.filter((run) => selected.has(run.id));
  }
  const now = options?.now ?? Date.now();
  const templatesById = new Map(scope.templates.map((t) => [t.id, t]));
  const needle = filters.search.trim().toLowerCase();
  return scoped.filter((run) => {
    const isCompanyOwned = Boolean(
      run.organisation_id && companies.has(run.organisation_id),
    );
    const offerGroup = classifyCourseOffer(run, now);
    if (!matchesStatusFilter(role, filters.status, offerGroup, isCompanyOwned))
      return false;
    if (filters.phase !== "all") {
      const phase: CoursePhase = scheduledCourseSummary(
        run.course_sessions,
        now,
      ).phase;
      if (phase !== filters.phase) return false;
    }
    if (role === "management") {
      if (filters.companyId && run.organisation_id !== filters.companyId)
        return false;
      if (filters.lecturerId && !hasConfirmedLecturer(run, filters.lecturerId))
        return false;
    } else if (role === "company" || role === "mixed") {
      if (
        filters.companyId &&
        (!companies.has(filters.companyId) ||
          run.organisation_id !== filters.companyId)
      )
        return false;
      if (filters.lecturerId && !hasConfirmedLecturer(run, filters.lecturerId))
        return false;
    }
    if (needle) {
      const template = runTemplateMetadata(run, templatesById);
      const orgName =
        (run.organisation_id
          ? options?.organisationNames?.get(run.organisation_id)
          : undefined) ?? run.organisations?.name;
      const lecturers = role === "lecturer" ? [] : confirmedLecturerNames(run);
      const haystack = [
        template?.title,
        template?.description,
        orgName,
        run.venue,
        ...lecturers,
      ]
        .filter(Boolean)
        .join(" ")
        .toLowerCase();
      if (!haystack.includes(needle)) return false;
    }
    return true;
  });
}

/** Return the role-authorized templates matching the selected export filters or manual IDs. */
export function filterExportTemplates(
  scope: CourseCatalogueScope,
  filters: CourseCatalogueExportFilters,
): Template[] {
  if (!filters.includeTemplates || scope.role === "lecturer") return [];
  const { role, allowedCompanyIds } = scope;
  const scoped = scopeExportCandidates(scope).templates;
  const companies = new Set(allowedCompanyIds);
  if (filters.selectionMode === "manual") {
    const selected = new Set(filters.selectedTemplateIds);
    return scoped.filter((template) => selected.has(template.id));
  }
  const needle = filters.search.trim().toLowerCase();
  return scoped.filter((template) => {
    if (role === "management") {
      if (filters.status === "archivedRun" && !template.archived_at)
        return false;
      if (
        filters.status !== "allWithArchived" &&
        filters.status !== "archivedRun" &&
        template.archived_at
      )
        return false;
      if (
        filters.companyId &&
        template.owner_organisation_id !== filters.companyId
      )
        return false;
    } else {
      if (
        filters.companyId &&
        (!companies.has(filters.companyId) ||
          template.owner_organisation_id !== filters.companyId)
      )
        return false;
    }
    if (needle) {
      const haystack = [template.title, template.description, template.syllabus]
        .filter(Boolean)
        .join(" ")
        .toLowerCase();
      if (!haystack.includes(needle)) return false;
    }
    return true;
  });
}

function assertCleanCompanyPackage(pkg: CourseJsonPackage) {
  if (
    pkg.offer ||
    pkg.course.planning_budget !== undefined ||
    (pkg.materials && pkg.materials.length > 0)
  ) {
    throw new Error("course_json_export_scope_violation");
  }
  return pkg;
}

function sanitizedVenue(venue: string, deliveryType: "online" | "onsite") {
  if (deliveryType !== "onsite") return undefined;
  const parsed = courseJsonLocationSchema.safeParse(venue);
  return parsed.success && parsed.data ? parsed.data : undefined;
}

/** Export the authorized course selection using fresh session-bound server reads. */
export async function exportCourseCatalogueJson(
  input: ExportInput,
): Promise<CourseCatalogueExportResult> {
  const {
    session: initial,
    role,
    portalInternalEdition,
    canPrepareOffer,
    allowedCompanyIds,
    organisations = [],
    runs,
    templates,
    filters,
    signal,
    onProgress,
  } = input;
  const now = input.now ?? Date.now();
  const actor = initial.user.id;
  if (role === "management" && !portalInternalEdition) {
    throw new Error("course_json_export_unavailable");
  }

  const orgNames = new Map(organisations.map(({ id, name }) => [id, name]));
  const scope: CourseCatalogueScope = {
    role,
    actor,
    allowedCompanyIds,
    runs,
    templates,
  };
  const selectedRuns = filterExportCourses(scope, filters, {
    now,
    organisationNames: orgNames,
  });
  const selectedTemplates = filterExportTemplates(scope, filters);

  // Enforce role-restricted options regardless of caller-provided flags.
  const effectiveOptions = {
    includeCourses: filters.includeCourses,
    includeTemplates: role === "lecturer" ? false : filters.includeTemplates,
    includeOffers:
      role === "management" && canPrepareOffer ? filters.includeOffers : false,
    includeAssignee:
      role === "management" && canPrepareOffer && filters.includeOffers
        ? filters.includeAssignee
        : false,
    includeBudget: role === "management" ? filters.includeBudget : false,
    includeMaterials: role === "management" ? filters.includeMaterials : false,
  };

  const effectiveStatus: CourseCatalogueStatusFilter =
    role === "management"
      ? filters.status
      : filters.status === "allWithArchived"
        ? "all"
        : filters.status;

  const { client, session } = await checkedMutationSession(actor, initial);
  const authorization = `Bearer ${session.access_token}`;
  signal?.throwIfAborted();

  let skippedCount = 0;
  let remainingMaterialBytes = maximumTotalMaterialBytes;
  const exportedCourses: ExportedCourseEntry[] = [];
  const exportedTemplates: ExportedTemplateEntry[] = [];
  const totalItems = selectedRuns.length + selectedTemplates.length;
  let processed = 0;

  const reportProgress = () => {
    processed++;
    onProgress?.({ current: processed, total: totalItems });
  };

  async function fetchManagementPackage(args: {
    templateId?: string | null;
    runId?: string | null;
    jobId?: string | null;
    includeBudget: boolean;
    includeMaterials: boolean;
    includeAssignee: boolean;
  }) {
    signal?.throwIfAborted();
    const request = client
      .rpc("course_json_export", {
        p_template_id: args.templateId ?? null,
        p_run_id: args.runId ?? null,
        p_job_id: args.jobId ?? null,
        p_include_budget: args.includeBudget,
        p_include_materials: args.includeMaterials,
        p_include_assignee: args.includeAssignee,
      })
      .setHeader("Authorization", authorization);
    const { data, error } = await (signal
      ? request.abortSignal(signal)
      : request);
    if (error) throw error;
    const { materials: manifest = [], ...json } =
      courseJsonExportResponseSchema.parse(data);
    const manifestBytes = manifest.reduce(
      (total, file) => total + file.size_bytes,
      0,
    );
    if (manifestBytes > remainingMaterialBytes) {
      throw new Error("course_json_material_limit");
    }
    const materials: unknown[] = [];
    for (const { id, version_id, ...file } of manifest) {
      try {
        signal?.throwIfAborted();
        const blob = isCourseJsonJobFile(file.audience)
          ? await downloadDocument(id, version_id, signal, initial)
          : await readPortalDocument(
              { kind: "resource", id },
              signal,
              actor,
              initial,
            );
        if (blob.size !== file.size_bytes) {
          throw new Error("course_json_material_changed");
        }
        const bytes = new Uint8Array(await blob.arrayBuffer());
        if ((await courseJsonSha256(bytes)) !== file.sha256) {
          throw new Error("course_json_material_changed");
        }
        remainingMaterialBytes -= file.size_bytes;
        materials.push({
          ...file,
          mime_type: blob.type.split(";", 1)[0].trim(),
          content_base64: encodeCourseJsonBytes(bytes),
        });
      } catch (error) {
        courseJsonFailure(error, { material: materials.length + 1 });
      }
    }
    return courseJsonPackageSchema.parse({ ...json, materials });
  }

  let freshCompanies = new Map<string, { id: string; name: string }>();
  if (role === "company" || role === "mixed") {
    const allowedSet = new Set(allowedCompanyIds);
    const directoryReq = client
      .rpc("client_organisations")
      .setHeader("Authorization", authorization);
    const directory = await (signal
      ? directoryReq.abortSignal(signal)
      : directoryReq);
    signal?.throwIfAborted();
    if (directory.error) throw directory.error;
    freshCompanies = new Map(
      companyDirectorySchema
        .parse(directory.data)
        .filter((org) => allowedSet.has(org.id))
        .map((org) => [org.id, org]),
    );
  }

  async function fetchCompanyRun(
    run: CourseRun,
    org: { id: string; name: string },
  ): Promise<z.infer<typeof exportedCompanyCourseSchema> | null> {
    if (run.archived_at || run.course_sessions.length > 60) return null;
    if (run.course_sessions.length >= 1) {
      let exported: unknown;
      try {
        exported = await nativeRead<unknown>(
          "course_library",
          {
            p_lookup: "export",
            company: org.id,
            run: run.id,
          },
          signal,
          session.access_token,
        );
      } catch (error) {
        const code = errorCode(error);
        if (code === "42501" || code === "PGRST116") return null;
        throw error;
      }
      if (import.meta.env.PORTAL_STORAGE_ONLY || exported !== undefined) {
        const pkg = assertCleanCompanyPackage(
          courseJsonPackageSchema.parse(exported),
        );
        if (!pkg.run) return null;
        return {
          kind: "course_run",
          id: run.id,
          organisation_name: org.name,
          scheduled: true,
          package: pkg,
        };
      }
    }
    const query = client
      .from("course_runs")
      .select(
        `id,organisation_id,archived_at,time_zone,delivery_type,venue,teaching_language,exam_required,course_templates(${companyTemplateSelect}),course_sessions(starts_at,ends_at)`,
      )
      .eq("id", run.id)
      .eq("organisation_id", org.id)
      .is("archived_at", null)
      .order("starts_at", { referencedTable: "course_sessions" })
      .limit(61, { referencedTable: "course_sessions" })
      .limit(51, {
        referencedTable: "course_templates.course_template_topics",
      })
      .setHeader("Authorization", authorization);
    const { data, error } = await (
      signal ? query.abortSignal(signal) : query
    ).single();
    if (error) {
      const code = errorCode(error);
      if (code === "42501" || code === "PGRST116") return null;
      throw error;
    }
    const source = companyRunFieldsSchema.parse(data);
    if (
      source.id !== run.id ||
      source.organisation_id !== org.id ||
      source.archived_at
    ) {
      return null;
    }
    const venue = sanitizedVenue(source.venue, source.delivery_type);
    const examRequired =
      source.exam_required !== undefined
        ? { exam_required: source.exam_required }
        : {};
    if (source.course_sessions.length >= 1) {
      if (source.course_sessions.length > 60) return null;
      const pkg = courseJsonPackageSchema.parse({
        format: "luminovia.course",
        version: 1,
        organisation_name: org.name,
        course: source.course_templates,
        run: {
          time_zone: source.time_zone,
          delivery_type: source.delivery_type,
          teaching_language: source.teaching_language,
          ...examRequired,
          ...(venue ? { venue } : {}),
          sessions: source.course_sessions,
        },
      });
      return {
        kind: "course_run",
        id: source.id,
        organisation_name: org.name,
        scheduled: true,
        package: pkg,
      };
    }
    return {
      kind: "course_run",
      id: source.id,
      organisation_name: org.name,
      scheduled: false,
      draft: {
        course: source.course_templates,
        run: {
          time_zone: source.time_zone,
          delivery_type: source.delivery_type,
          ...(venue ? { venue } : {}),
          teaching_language: source.teaching_language,
          ...examRequired,
          sessions: [],
        },
      },
    };
  }

  async function fetchCompanyTemplate(
    template: Template,
    org: { id: string; name: string },
  ): Promise<ExportedTemplateEntry | null> {
    if (template.archived_at) return null;
    let exported: unknown;
    try {
      exported = await nativeRead<unknown>(
        "course_library",
        {
          p_lookup: "export",
          company: org.id,
          template: template.id,
        },
        signal,
        session.access_token,
      );
    } catch (error) {
      const code = errorCode(error);
      if (code === "42501" || code === "PGRST116") return null;
      throw error;
    }
    if (import.meta.env.PORTAL_STORAGE_ONLY || exported !== undefined) {
      const pkg = assertCleanCompanyPackage(
        courseJsonPackageSchema.parse(exported),
      );
      if (pkg.run) return null;
      return { kind: "course_template", id: template.id, package: pkg };
    }
    const query = client
      .from("course_templates")
      .select(companyTemplateSelect)
      .eq("id", template.id)
      .eq("owner_organisation_id", org.id)
      .is("archived_at", null)
      .limit(51, { referencedTable: "course_template_topics" })
      .setHeader("Authorization", authorization);
    const { data, error } = await (
      signal ? query.abortSignal(signal) : query
    ).single();
    if (error) {
      const code = errorCode(error);
      if (code === "42501" || code === "PGRST116") return null;
      throw error;
    }
    const pkg = courseJsonPackageSchema.parse({
      format: "luminovia.course",
      version: 1,
      organisation_name: org.name,
      course: companyTemplateFieldsSchema.parse(data),
    });
    return { kind: "course_template", id: template.id, package: pkg };
  }

  async function fetchLecturerRun(
    runId: string,
  ): Promise<z.infer<typeof exportedLecturerCourseSchema> | null> {
    let runCheck: unknown;
    try {
      runCheck = await nativeRead<unknown>(
        "course_library",
        {
          p_lookup: "runs",
          actor,
          run: runId,
          assignments: false,
          metadata: false,
          own: true,
          internal: false,
        },
        signal,
        session.access_token,
      );
    } catch (error) {
      if (errorCode(error) === "42501") return null;
      throw error;
    }
    let confirmed = false;
    if (import.meta.env.PORTAL_STORAGE_ONLY || runCheck !== undefined) {
      const parsed = lecturerOwnRunCheckSchema.safeParse(runCheck);
      if (parsed.success) {
        confirmed = parsed.data.some(
          (row) =>
            row.id === runId &&
            !row.archived_at &&
            row.jobs.some((job) =>
              job.own_claim.some((claim) => claim.lecturer_id === actor),
            ),
        );
      }
    } else {
      const query = client
        .from("course_runs")
        .select(
          "id,archived_at,jobs!inner(id,own_claim:job_claims!inner(lecturer_id,status))",
        )
        .eq("id", runId)
        .eq("jobs.own_claim.lecturer_id", actor)
        .eq("jobs.own_claim.status", "confirmed")
        .is("archived_at", null)
        .setHeader("Authorization", authorization);
      const { data, error } = await (
        signal ? query.abortSignal(signal) : query
      ).maybeSingle();
      if (error) {
        if (errorCode(error) === "42501") return null;
        throw error;
      }
      confirmed = Boolean(data && (data as { id?: string }).id === runId);
    }
    if (!confirmed) return null;

    const workspaceReq = client
      .rpc("course_workspace", {
        p_run_id: runId,
        p_projection: "browser_compact",
      })
      .setHeader("Authorization", authorization);
    const { data, error } = await (signal
      ? workspaceReq.abortSignal(signal)
      : workspaceReq);
    if (error) {
      if (errorCode(error) === "42501") return null;
      throw error;
    }
    const view = lecturerCourseViewInputSchema.parse(data);
    if (view.id !== runId) return null;
    return {
      kind: "course_view",
      id: view.id,
      view: lecturerCourseViewSchema.parse(view),
    };
  }

  for (const run of selectedRuns) {
    signal?.throwIfAborted();
    if (role === "management") {
      const offerGroup = classifyCourseOffer(run, now);
      const phase = scheduledCourseSummary(run.course_sessions, now).phase;
      const nonArchivedJobs = (run.jobs ?? []).filter(
        (job) => job.status !== "archived",
      );
      if (run.course_sessions.length === 0) {
        const templatePkg = await fetchManagementPackage({
          templateId: run.template_id,
          includeBudget: effectiveOptions.includeBudget,
          includeMaterials: false,
          includeAssignee: false,
        });
        const venue = sanitizedVenue(run.venue, run.delivery_type);
        exportedCourses.push({
          kind: "course_run",
          id: run.id,
          template_id: run.template_id,
          organisation_id: run.organisation_id,
          organisation_name:
            (run.organisation_id ? orgNames.get(run.organisation_id) : null) ??
            run.organisations?.name ??
            templatePkg.organisation_name ??
            null,
          status: runStatusLabel(run),
          offer_status: offerGroup,
          phase,
          scheduled: false,
          draft: {
            course: templatePkg.course,
            run: {
              time_zone: run.time_zone,
              delivery_type: run.delivery_type,
              ...(venue ? { venue } : {}),
              teaching_language: run.teaching_language ?? null,
              ...(typeof run.exam_required === "boolean"
                ? { exam_required: run.exam_required }
                : {}),
              sessions: [],
            },
            linked_jobs: nonArchivedJobs.map((job) => ({
              id: job.id,
              title: job.title,
              status: job.status,
              ...(job.company_internal !== undefined
                ? { company_internal: job.company_internal }
                : {}),
            })),
          },
        });
      } else {
        const offers: z.infer<typeof exportedOfferSchema>[] = [];
        let hasOfferPackage = false;
        let runMaterialsEmbedded = false;
        if (effectiveOptions.includeOffers && nonArchivedJobs.length > 0) {
          for (const job of nonArchivedJobs) {
            signal?.throwIfAborted();
            try {
              const offerPkg = await fetchManagementPackage({
                jobId: job.id,
                includeBudget: effectiveOptions.includeBudget,
                includeMaterials:
                  effectiveOptions.includeMaterials && !runMaterialsEmbedded,
                includeAssignee: effectiveOptions.includeAssignee,
              });
              hasOfferPackage = true;
              if (effectiveOptions.includeMaterials)
                runMaterialsEmbedded = true;
              offers.push({
                job_id: job.id,
                title: job.title,
                status: job.status,
                ...(job.company_internal !== undefined
                  ? { company_internal: job.company_internal }
                  : {}),
                package: offerPkg,
              });
            } catch (error) {
              const rejection = getCourseJsonRejection(error);
              if (
                rejection === "splitScheduleExport" ||
                rejection === "companyPricingExport"
              ) {
                offers.push({
                  job_id: job.id,
                  title: job.title,
                  status: job.status,
                  ...(job.company_internal !== undefined
                    ? { company_internal: job.company_internal }
                    : {}),
                  export_note: rejection,
                });
              } else {
                throw error;
              }
            }
          }
        }
        const runPkg = await fetchManagementPackage({
          runId: run.id,
          includeBudget: effectiveOptions.includeBudget,
          includeMaterials:
            effectiveOptions.includeMaterials &&
            !hasOfferPackage &&
            !runMaterialsEmbedded,
          includeAssignee: false,
        });
        exportedCourses.push({
          kind: "course_run",
          id: run.id,
          template_id: run.template_id,
          organisation_id: run.organisation_id,
          organisation_name:
            (run.organisation_id ? orgNames.get(run.organisation_id) : null) ??
            run.organisations?.name ??
            runPkg.organisation_name ??
            null,
          status: runStatusLabel(run),
          offer_status: offerGroup,
          phase,
          scheduled: true,
          package: runPkg,
          ...(offers.length > 0 ? { offers } : {}),
        });
      }
    } else if (role === "company") {
      const org = run.organisation_id
        ? freshCompanies.get(run.organisation_id)
        : undefined;
      if (!org) {
        skippedCount++;
        reportProgress();
        continue;
      }
      const entry = await fetchCompanyRun(run, org);
      if (entry) exportedCourses.push(entry);
      else skippedCount++;
    } else if (role === "lecturer") {
      const entry = await fetchLecturerRun(run.id);
      if (entry) exportedCourses.push(entry);
      else skippedCount++;
    } else {
      const org = run.organisation_id
        ? freshCompanies.get(run.organisation_id)
        : undefined;
      if (org) {
        const entry = await fetchCompanyRun(run, org);
        if (entry) exportedCourses.push(entry);
        else skippedCount++;
      } else if (hasOwnClaimForActor(run, actor)) {
        const entry = await fetchLecturerRun(run.id);
        if (entry) exportedCourses.push(entry);
        else skippedCount++;
      } else {
        skippedCount++;
      }
    }
    reportProgress();
  }

  for (const template of selectedTemplates) {
    signal?.throwIfAborted();
    if (role === "management") {
      const pkg = await fetchManagementPackage({
        templateId: template.id,
        includeBudget: effectiveOptions.includeBudget,
        includeMaterials: false,
        includeAssignee: false,
      });
      exportedTemplates.push({
        kind: "course_template",
        id: template.id,
        archived: Boolean(template.archived_at),
        package: pkg,
      });
    } else if (role === "company" || role === "mixed") {
      const org = template.owner_organisation_id
        ? freshCompanies.get(template.owner_organisation_id)
        : undefined;
      if (!org) {
        skippedCount++;
        reportProgress();
        continue;
      }
      const entry = await fetchCompanyTemplate(template, org);
      if (entry) exportedTemplates.push(entry);
      else skippedCount++;
    }
    reportProgress();
  }

  signal?.throwIfAborted();
  await checkedMutationSession(actor, initial);
  signal?.throwIfAborted();

  if (exportedCourses.length === 0 && exportedTemplates.length === 0) {
    throw new Error("course_json_export_empty");
  }

  const singleTitle =
    exportedCourses.length === 1 && exportedTemplates.length === 0
      ? exportedCourses[0].kind === "course_view"
        ? exportedCourses[0].view.title
        : (exportedCourses[0].package?.offer?.title ??
          exportedCourses[0].package?.course.title ??
          exportedCourses[0].draft?.course.title ??
          "luminovia-kurs")
      : exportedCourses.length === 0 && exportedTemplates.length === 1
        ? exportedTemplates[0].package.course.title
        : null;
  const dateStamp = new Date(now).toISOString().slice(0, 10);
  const filename = singleTitle
    ? `${sanitizeFilenamePart(singleTitle) || "luminovia-kurs"}-export.json`
    : `luminovia-kurse-export-${dateStamp}.json`;

  const document = courseCatalogueExportDocumentSchema.parse({
    format: "luminovia.course.export",
    version: 1,
    exported_at: new Date(now).toISOString(),
    scope: role,
    filters: {
      selection_mode: filters.selectionMode,
      status: effectiveStatus,
      phase: filters.phase,
      company_id: role === "lecturer" ? null : filters.companyId || null,
      lecturer_id: role === "lecturer" ? null : filters.lecturerId || null,
      search: filters.search.trim() || null,
    },
    options: {
      include_courses: effectiveOptions.includeCourses,
      include_templates: effectiveOptions.includeTemplates,
      include_offers: effectiveOptions.includeOffers,
      include_assignee: effectiveOptions.includeAssignee,
      include_budget: effectiveOptions.includeBudget,
      include_materials: effectiveOptions.includeMaterials,
    },
    summary: {
      course_count: exportedCourses.length,
      template_count: exportedTemplates.length,
      skipped_count: skippedCount,
    },
    courses: exportedCourses,
    templates: exportedTemplates,
  });

  downloadCourseJson(document, filename);
  return {
    courseCount: exportedCourses.length,
    templateCount: exportedTemplates.length,
    skippedCount,
    filename,
  };
}
