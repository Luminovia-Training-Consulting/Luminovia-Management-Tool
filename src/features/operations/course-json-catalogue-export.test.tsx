/** Verify configurable course JSON export filtering, RBAC isolation, fresh server checks, and dialog controls. */
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { Session } from "@supabase/supabase-js";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import {
  courseCatalogueExportDocumentSchema,
  courseCatalogueExportJsonSchema,
  exportCourseCatalogueJson,
  filterExportCourses,
  filterExportTemplates,
  scopeExportCandidates,
  type CourseCatalogueExportFilters,
} from "./course-json-catalogue-export";
import { CourseJsonCatalogueExportTool } from "./course-json-catalogue-export-dialog";
import { courseJsonSha256 } from "./course-json-package";
import type { CourseRun, Template } from "./data";

const mocks = vi.hoisted(() => ({
  checked: vi.fn(),
  rpc: vi.fn(),
  from: vi.fn(),
  nativeRead: vi.fn(),
  download: vi.fn(),
  downloadDocument: vi.fn(),
  readPortalDocument: vi.fn(),
  online: true,
}));

vi.mock("../auth/mutation-session", () => ({
  checkedMutationSession: mocks.checked,
}));
vi.mock("../../lib/native-read", () => ({
  nativeRead: mocks.nativeRead,
}));
vi.mock("./course-json-save", () => ({
  downloadCourseJson: mocks.download,
  sessionKey: (session: Session) => `${session.user.id}:test`,
}));
vi.mock("../files/api", () => ({
  downloadDocument: mocks.downloadDocument,
}));
vi.mock("../learning/api", () => ({
  readPortalDocument: mocks.readPortalDocument,
}));
vi.mock("../../lib/online", () => ({
  useOnline: () => mocks.online,
  requireOnline: () => {
    if (!mocks.online) throw new Error("offline");
  },
}));

const NOW = Date.parse("2030-06-15T12:00:00Z");
const actorId = "10000000-0000-4000-8000-000000000001";
const otherLecturerId = "10000000-0000-4000-8000-000000000002";
const orgA = "20000000-0000-4000-8000-000000000001";
const orgB = "20000000-0000-4000-8000-000000000002";
const tplA = "30000000-0000-4000-8000-000000000001";
const tplB = "30000000-0000-4000-8000-000000000002";
const tplArchived = "30000000-0000-4000-8000-000000000003";
const runBookedA = "40000000-0000-4000-8000-000000000001";
const runOpenA = "40000000-0000-4000-8000-000000000002";
const runDraftZeroA = "40000000-0000-4000-8000-000000000003";
const runArchivedA = "40000000-0000-4000-8000-000000000004";
const runOtherB = "40000000-0000-4000-8000-000000000005";
const runTaughtB = "40000000-0000-4000-8000-000000000006";
const jobBookedA = "50000000-0000-4000-8000-000000000001";
const jobOpenA = "50000000-0000-4000-8000-000000000002";
const jobOtherB = "50000000-0000-4000-8000-000000000003";
const jobTaughtB = "50000000-0000-4000-8000-000000000004";
const resourceId = "60000000-0000-4000-8000-000000000001";
const jobFileId = "60000000-0000-4000-8000-000000000002";
const jobFileVersionId = "60000000-0000-4000-8000-000000000003";

const fakeSession = {
  user: { id: actorId },
  access_token: "fictional-token",
} as Session;

const organisations = [
  { id: orgA, name: "Alpha Training GmbH" },
  { id: orgB, name: "Beta Learning AG" },
];

const templates: Template[] = [
  {
    id: tplA,
    owner_organisation_id: orgA,
    title: "TypeScript Foundations",
    description: "Types and tooling",
    syllabus: "Generics and narrowing",
    prerequisites: "JavaScript",
    exam_required: false,
    archived_at: null,
    building_block_id: null,
    building_block_source_id: null,
    course_template_topics: [],
  },
  {
    id: tplB,
    owner_organisation_id: orgB,
    title: "Kubernetes Operations",
    description: "Cluster operations",
    syllabus: "Pods and services",
    prerequisites: "Linux",
    exam_required: true,
    archived_at: null,
    building_block_id: null,
    building_block_source_id: null,
    course_template_topics: [],
  },
  {
    id: tplArchived,
    owner_organisation_id: orgA,
    title: "Legacy Archive Course",
    description: "Old curriculum",
    syllabus: "Legacy",
    prerequisites: "",
    exam_required: false,
    archived_at: "2029-01-01T00:00:00Z",
    building_block_id: null,
    building_block_source_id: null,
    course_template_topics: [],
  },
];

const futureSession = {
  id: "70000000-0000-4000-8000-000000000001",
  starts_at: "2030-07-01T08:00:00Z",
  ends_at: "2030-07-01T12:00:00Z",
};
const pastSession = {
  id: "70000000-0000-4000-8000-000000000002",
  starts_at: "2030-05-01T08:00:00Z",
  ends_at: "2030-05-01T12:00:00Z",
};

const allRuns: CourseRun[] = [
  {
    id: runBookedA,
    template_id: tplA,
    organisation_id: orgA,
    time_zone: "Europe/Berlin",
    delivery_type: "onsite",
    venue: "Room 101",
    published: true,
    teaching_language: "de",
    archived_at: null,
    course_sessions: [futureSession],
    course_templates: templates[0],
    organisations: { name: "Alpha Training GmbH" },
    jobs: [
      {
        id: jobBookedA,
        title: "TypeScript Foundations Offer",
        status: "filled",
        company_internal: false,
        capacity: 1,
        first_session: [{ starts_at: futureSession.starts_at }],
        job_claims: [
          {
            status: "confirmed",
            lecturer_id: actorId,
            profiles: { display_name: "Ada Example" },
          },
        ],
      },
    ],
  },
  {
    id: runOpenA,
    template_id: tplA,
    organisation_id: orgA,
    time_zone: "Europe/Berlin",
    delivery_type: "online",
    venue: "",
    published: true,
    teaching_language: "en",
    archived_at: null,
    course_sessions: [futureSession],
    course_templates: templates[0],
    organisations: { name: "Alpha Training GmbH" },
    jobs: [
      {
        id: jobOpenA,
        title: "Open TS Offer",
        status: "published",
        company_internal: false,
        capacity: 1,
        claim_deadline: "2030-06-30T18:00:00Z",
        first_session: [{ starts_at: futureSession.starts_at }],
        job_claims: [],
      },
    ],
  },
  {
    id: runDraftZeroA,
    template_id: tplA,
    organisation_id: orgA,
    time_zone: "Europe/Berlin",
    delivery_type: "onsite",
    venue: "https://meet.example.invalid/secret-code",
    published: false,
    teaching_language: "de",
    archived_at: null,
    course_sessions: [],
    course_templates: templates[0],
    organisations: { name: "Alpha Training GmbH" },
    jobs: [],
  },
  {
    id: runArchivedA,
    template_id: tplArchived,
    organisation_id: orgA,
    time_zone: "Europe/Berlin",
    delivery_type: "online",
    venue: "",
    published: false,
    archived_at: "2029-12-01T00:00:00Z",
    course_sessions: [pastSession],
    course_templates: templates[2],
    organisations: { name: "Alpha Training GmbH" },
    jobs: [],
  },
  {
    id: runOtherB,
    template_id: tplB,
    organisation_id: orgB,
    time_zone: "Europe/Berlin",
    delivery_type: "online",
    venue: "",
    published: true,
    archived_at: null,
    course_sessions: [pastSession],
    course_templates: templates[1],
    organisations: { name: "Beta Learning AG" },
    jobs: [
      {
        id: jobOtherB,
        title: "Beta K8s Offer",
        status: "filled",
        capacity: 1,
        job_claims: [
          {
            status: "confirmed",
            lecturer_id: otherLecturerId,
            profiles: { display_name: "Other Lecturer" },
          },
        ],
      },
    ],
  },
  {
    id: runTaughtB,
    template_id: tplB,
    organisation_id: orgB,
    time_zone: "Europe/Berlin",
    delivery_type: "online",
    venue: "",
    published: true,
    archived_at: null,
    course_sessions: [futureSession],
    course_templates: templates[1],
    organisations: { name: "Beta Learning AG" },
    jobs: [
      {
        id: jobTaughtB,
        title: "Guest K8s Offer",
        status: "filled",
        capacity: 1,
        own_claim: [{ lecturer_id: actorId }],
      },
    ],
  },
];

function makeFilters(
  overrides: Partial<CourseCatalogueExportFilters> = {},
): CourseCatalogueExportFilters {
  return {
    selectionMode: "filtered",
    status: "all",
    phase: "all",
    companyId: "",
    lecturerId: "",
    search: "",
    includeCourses: true,
    includeTemplates: false,
    includeOffers: false,
    includeAssignee: false,
    includeBudget: false,
    includeMaterials: false,
    selectedRunIds: [],
    selectedTemplateIds: [],
    ...overrides,
  };
}

function chainableResponse(result: unknown) {
  const promise = Promise.resolve(result);
  const chain: Record<string, unknown> = {
    then: promise.then.bind(promise),
    catch: promise.catch.bind(promise),
    finally: promise.finally.bind(promise),
    setHeader: () => chain,
    abortSignal: () => chain,
    select: () => chain,
    eq: () => chain,
    is: () => chain,
    order: () => chain,
    limit: () => chain,
    single: () => promise,
    maybeSingle: () => promise,
  };
  return chain;
}

function makeCoursePackage(title: string, extra: Record<string, unknown> = {}) {
  return {
    format: "luminovia.course",
    version: 1,
    organisation_name: "Alpha Training GmbH",
    course: {
      title,
      description: "Desc",
      syllabus: "Syllabus",
      prerequisites: "None",
      exam_required: false,
      topics: [],
    },
    run: {
      time_zone: "Europe/Berlin",
      delivery_type: "online",
      sessions: [
        {
          starts_at: futureSession.starts_at,
          ends_at: futureSession.ends_at,
        },
      ],
    },
    ...extra,
  };
}

function makeTemplatePackage(
  title: string,
  extra: Record<string, unknown> = {},
) {
  return {
    format: "luminovia.course",
    version: 1,
    organisation_name: "Alpha Training GmbH",
    course: {
      title,
      description: "Desc",
      syllabus: "Syllabus",
      prerequisites: "None",
      exam_required: false,
      topics: [],
    },
    ...extra,
  };
}

function renderDialog(
  overrides: Partial<Parameters<typeof CourseJsonCatalogueExportTool>[0]> = {},
) {
  const client = new QueryClient();
  return render(
    <QueryClientProvider client={client}>
      <CourseJsonCatalogueExportTool
        session={fakeSession}
        role="management"
        canPrepareOffer
        allowedCompanyIds={[]}
        organisations={organisations}
        runs={allRuns}
        templates={templates}
        pageFilters={{
          search: "",
          phase: "all",
          status: "all",
          companyId: "",
          lecturerId: "",
        }}
        {...overrides}
      />
    </QueryClientProvider>,
  );
}

beforeEach(async () => {
  vi.resetAllMocks();
  mocks.online = true;
  await i18n.changeLanguage("de");
  mocks.checked.mockResolvedValue({
    client: { rpc: mocks.rpc, from: mocks.from },
    session: { access_token: "fictional-token", user: { id: actorId } },
  });
});

afterEach(cleanup);

describe("scopeExportCandidates & filters", () => {
  it("supports management status, archive, phase, company, lecturer, search and manual filtering", () => {
    const scope = {
      role: "management" as const,
      actor: actorId,
      allowedCompanyIds: [],
      runs: allRuns,
      templates,
    };
    const orgNames = new Map(organisations.map((o) => [o.id, o.name]));
    expect(
      filterExportCourses(scope, makeFilters(), {
        now: NOW,
        organisationNames: orgNames,
      }).map((r) => r.id),
    ).toEqual([runBookedA, runOpenA, runDraftZeroA, runOtherB, runTaughtB]);
    expect(
      filterExportCourses(scope, makeFilters({ status: "allWithArchived" }), {
        now: NOW,
      }).map((r) => r.id),
    ).toContain(runArchivedA);
    expect(
      filterExportCourses(scope, makeFilters({ status: "archivedRun" }), {
        now: NOW,
      }).map((r) => r.id),
    ).toEqual([runArchivedA]);
    expect(
      filterExportCourses(scope, makeFilters({ status: "unpublished" }), {
        now: NOW,
      }).map((r) => r.id),
    ).toEqual([runDraftZeroA]);
    expect(
      filterExportCourses(scope, makeFilters({ status: "openOffer" }), {
        now: NOW,
      }).map((r) => r.id),
    ).toEqual([runOpenA]);
    expect(
      filterExportCourses(scope, makeFilters({ status: "filledOffer" }), {
        now: NOW,
      }).map((r) => r.id),
    ).toEqual([runBookedA, runOtherB, runTaughtB]);
    expect(
      filterExportCourses(scope, makeFilters({ phase: "unscheduled" }), {
        now: NOW,
      }).map((r) => r.id),
    ).toEqual([runDraftZeroA]);
    expect(
      filterExportCourses(scope, makeFilters({ phase: "completed" }), {
        now: NOW,
      }).map((r) => r.id),
    ).toEqual([runOtherB]);
    expect(
      filterExportCourses(
        scope,
        makeFilters({ companyId: orgA, lecturerId: actorId }),
        { now: NOW },
      ).map((r) => r.id),
    ).toEqual([runBookedA]);
    expect(
      filterExportCourses(scope, makeFilters({ search: "other lecturer" }), {
        now: NOW,
        organisationNames: orgNames,
      }).map((r) => r.id),
    ).toEqual([runOtherB]);
    expect(
      filterExportCourses(
        scope,
        makeFilters({
          selectionMode: "manual",
          selectedRunIds: [runOpenA, runDraftZeroA],
        }),
        { now: NOW },
      ).map((r) => r.id),
    ).toEqual([runOpenA, runDraftZeroA]);
    expect(
      filterExportTemplates(scope, makeFilters({ includeTemplates: true })).map(
        (t) => t.id,
      ),
    ).toEqual([tplA, tplB]);
    expect(
      filterExportTemplates(
        scope,
        makeFilters({ includeTemplates: true, status: "archivedRun" }),
      ).map((t) => t.id),
    ).toEqual([tplArchived]);
  });

  it("strictly isolates company candidates from archived and foreign records", () => {
    const scope = {
      role: "company" as const,
      actor: actorId,
      allowedCompanyIds: [orgA],
      runs: allRuns,
      templates,
    };
    const scoped = scopeExportCandidates(scope);
    expect(scoped.runs.map((r) => r.id)).toEqual([
      runBookedA,
      runOpenA,
      runDraftZeroA,
    ]);
    expect(scoped.templates.map((t) => t.id)).toEqual([tplA]);
    expect(
      filterExportCourses(scope, makeFilters({ companyId: orgB }), {
        now: NOW,
      }),
    ).toEqual([]);
    expect(
      filterExportCourses(scope, makeFilters({ status: "archivedRun" }), {
        now: NOW,
      }),
    ).toEqual([]);
    expect(
      filterExportCourses(scope, makeFilters({ status: "allWithArchived" }), {
        now: NOW,
      }).map((r) => r.id),
    ).not.toContain(runArchivedA);
    expect(
      filterExportCourses(
        scope,
        makeFilters({
          selectionMode: "manual",
          selectedRunIds: [runOtherB, runBookedA],
        }),
        { now: NOW },
      ).map((r) => r.id),
    ).toEqual([runBookedA]);
  });

  it("strictly isolates lecturer candidates and ignores company, lecturer, draft, archive and template filters", () => {
    const scope = {
      role: "lecturer" as const,
      actor: actorId,
      allowedCompanyIds: [orgA],
      runs: allRuns,
      templates,
    };
    const scoped = scopeExportCandidates(scope);
    expect(scoped.runs.map((r) => r.id)).toEqual([runBookedA, runTaughtB]);
    expect(scoped.templates).toEqual([]);
    expect(
      filterExportTemplates(scope, makeFilters({ includeTemplates: true })),
    ).toEqual([]);
    expect(
      filterExportCourses(
        scope,
        makeFilters({ companyId: orgB, lecturerId: otherLecturerId }),
        { now: NOW },
      ).map((r) => r.id),
    ).toEqual([runBookedA, runTaughtB]);
    expect(
      filterExportCourses(scope, makeFilters({ status: "unpublished" }), {
        now: NOW,
      }),
    ).toEqual([]);
    expect(
      filterExportCourses(scope, makeFilters({ status: "archivedRun" }), {
        now: NOW,
      }),
    ).toEqual([]);
    expect(
      filterExportCourses(
        scope,
        makeFilters({
          selectionMode: "manual",
          selectedRunIds: [runDraftZeroA, runOtherB, runTaughtB],
        }),
        { now: NOW },
      ).map((r) => r.id),
    ).toEqual([runTaughtB]);
  });

  it("scopes mixed role to own-company or taught non-archived runs and own-company templates only", () => {
    const scope = {
      role: "mixed" as const,
      actor: actorId,
      allowedCompanyIds: [orgA],
      runs: allRuns,
      templates,
    };
    const scoped = scopeExportCandidates(scope);
    expect(scoped.runs.map((r) => r.id)).toEqual([
      runBookedA,
      runOpenA,
      runDraftZeroA,
      runTaughtB,
    ]);
    expect(scoped.templates.map((t) => t.id)).toEqual([tplA]);
  });
});

describe("exportCourseCatalogueJson", () => {
  it("exports management runs with offers, materials (deduplicated + SHA-256 verified), drafts, templates, and historical offer fallback", async () => {
    const bytes = new TextEncoder().encode("Fictional handout content");
    const hash = await courseJsonSha256(bytes);
    mocks.downloadDocument.mockResolvedValue(
      new Blob([bytes], { type: "text/plain" }),
    );
    mocks.readPortalDocument.mockResolvedValue(
      new Blob([bytes], { type: "text/plain" }),
    );
    mocks.rpc.mockImplementation(
      (name: string, args: Record<string, unknown>) => {
        if (name !== "course_json_export")
          throw new Error(`Unexpected RPC ${name}`);
        if (args.p_job_id === jobBookedA) {
          return chainableResponse({
            data: makeCoursePackage("Booked Offer", {
              offer: {
                linked_course: true,
                title: "Booked Offer",
                audience: "marketplace",
                terms: "Standard terms",
                publication: "published",
                assignee: { display_name: "Ada Example" },
                pricing: {
                  basis: "gross",
                  amount: 1000,
                  total_amount: 1000,
                  currency: "EUR",
                  rate_unit: "fixed_total",
                },
              },
              materials: [
                {
                  id: jobFileId,
                  version_id: jobFileVersionId,
                  audience: "job_after",
                  category: "material",
                  name: "brief.txt",
                  sha256: hash,
                  size_bytes: bytes.byteLength,
                },
                {
                  id: resourceId,
                  audience: "staff",
                  category: "material",
                  name: "slides.txt",
                  sha256: hash,
                  size_bytes: bytes.byteLength,
                },
              ],
            }),
            error: null,
          });
        }
        if (args.p_job_id === jobOpenA) {
          return chainableResponse({
            data: null,
            error: {
              code: "22023",
              message: "course_json_offer_split_schedule_unsupported",
            },
          });
        }
        if (args.p_run_id === runBookedA) {
          expect(args.p_include_materials).toBe(false);
          return chainableResponse({
            data: makeCoursePackage("TypeScript Foundations"),
            error: null,
          });
        }
        if (args.p_run_id === runOpenA) {
          expect(args.p_include_materials).toBe(true);
          return chainableResponse({
            data: makeCoursePackage("TypeScript Foundations Open"),
            error: null,
          });
        }
        return chainableResponse({
          data: makeTemplatePackage("TypeScript Foundations", {
            course: {
              title: "TypeScript Foundations",
              description: "Types and tooling",
              syllabus: "Generics",
              prerequisites: "JS",
              exam_required: false,
              topics: [],
              planning_budget: {
                amount: 1200,
                currency: "EUR",
                rate_unit: "fixed_total",
              },
            },
          }),
          error: null,
        });
      },
    );

    const result = await exportCourseCatalogueJson({
      session: fakeSession,
      role: "management",
      portalInternalEdition: true,
      canPrepareOffer: true,
      allowedCompanyIds: [],
      organisations,
      runs: allRuns,
      templates,
      now: NOW,
      filters: makeFilters({
        selectionMode: "manual",
        selectedRunIds: [runBookedA, runOpenA, runDraftZeroA],
        selectedTemplateIds: [tplA],
        includeTemplates: true,
        includeOffers: true,
        includeAssignee: true,
        includeBudget: true,
        includeMaterials: true,
      }),
    });

    expect(result).toEqual({
      courseCount: 3,
      templateCount: 1,
      skippedCount: 0,
      filename: "luminovia-kurse-export-2030-06-15.json",
    });
    expect(mocks.download).toHaveBeenCalledOnce();
    const [[doc, filename]] = mocks.download.mock.calls;
    expect(filename).toBe("luminovia-kurse-export-2030-06-15.json");
    const parsed = courseCatalogueExportDocumentSchema.parse(doc);
    expect(parsed.courses).toHaveLength(3);
    const booked = parsed.courses[0];
    expect(booked.kind).toBe("course_run");
    if (booked.kind === "course_run" && "offers" in booked) {
      expect(booked.offers?.[0]?.package?.materials).toHaveLength(2);
    }
    const open = parsed.courses[1];
    if (open.kind === "course_run" && "offers" in open) {
      expect(open.offers?.[0]?.export_note).toBe("splitScheduleExport");
    }
    const draft = parsed.courses[2];
    if (draft.kind === "course_run" && "draft" in draft) {
      expect(draft.scheduled).toBe(false);
      expect(draft.draft?.run.sessions).toEqual([]);
      expect(draft.draft?.run.venue).toBeUndefined();
    }
    expect(parsed.templates).toHaveLength(1);
    expect(mocks.downloadDocument).toHaveBeenCalledOnce();
    expect(mocks.readPortalDocument).toHaveBeenCalledOnce();
  });

  it("never swallows 42501 errors during management offer export", async () => {
    mocks.rpc.mockReturnValue(
      chainableResponse({
        data: null,
        error: { code: "42501", message: "permission denied" },
      }),
    );
    await expect(
      exportCourseCatalogueJson({
        session: fakeSession,
        role: "management",
        portalInternalEdition: true,
        canPrepareOffer: true,
        allowedCompanyIds: [],
        organisations,
        runs: [allRuns[0]],
        templates: [],
        now: NOW,
        filters: makeFilters({ includeOffers: true }),
      }),
    ).rejects.toMatchObject({ code: "42501" });
    expect(mocks.download).not.toHaveBeenCalled();
  });

  it("enforces the cumulative 24 MiB material byte budget across the batch", async () => {
    const nineMiB = 9 * 1024 * 1024;
    const bytes = new Uint8Array(nineMiB);
    const hash = await courseJsonSha256(bytes);
    mocks.readPortalDocument.mockResolvedValue({
      size: nineMiB,
      type: "application/pdf",
      arrayBuffer: async () => bytes.buffer,
    });
    mocks.rpc.mockImplementation(
      (_name: string, args: Record<string, unknown>) => {
        if (args.p_run_id === runBookedA) {
          return chainableResponse({
            data: makeCoursePackage("Run 1", {
              materials: [
                {
                  id: resourceId,
                  audience: "staff",
                  category: "material",
                  name: "part1.pdf",
                  sha256: hash,
                  size_bytes: nineMiB,
                },
                {
                  id: jobFileId,
                  audience: "staff",
                  category: "material",
                  name: "part2.pdf",
                  sha256: hash,
                  size_bytes: nineMiB,
                },
              ],
            }),
            error: null,
          });
        }
        return chainableResponse({
          data: makeCoursePackage("Run 2", {
            materials: [
              {
                id: resourceId,
                audience: "staff",
                category: "material",
                name: "part3.pdf",
                sha256: hash,
                size_bytes: nineMiB,
              },
            ],
          }),
          error: null,
        });
      },
    );
    await expect(
      exportCourseCatalogueJson({
        session: fakeSession,
        role: "management",
        portalInternalEdition: true,
        canPrepareOffer: true,
        allowedCompanyIds: [],
        organisations,
        runs: [allRuns[0], allRuns[1]],
        templates: [],
        now: NOW,
        filters: makeFilters({ includeMaterials: true }),
      }),
    ).rejects.toThrow("course_json_material_limit");
    expect(mocks.download).not.toHaveBeenCalled();
  });

  it("aborts download when session changes before saving", async () => {
    mocks.rpc.mockReturnValue(
      chainableResponse({
        data: makeCoursePackage("Single Course"),
        error: null,
      }),
    );
    mocks.checked
      .mockResolvedValueOnce({
        client: { rpc: mocks.rpc, from: mocks.from },
        session: { access_token: "fictional-token", user: { id: actorId } },
      })
      .mockRejectedValueOnce(new Error("account_changed"));
    await expect(
      exportCourseCatalogueJson({
        session: fakeSession,
        role: "management",
        portalInternalEdition: true,
        canPrepareOffer: false,
        allowedCompanyIds: [],
        organisations,
        runs: [allRuns[0]],
        templates: [],
        now: NOW,
        filters: makeFilters(),
      }),
    ).rejects.toThrow("account_changed");
    expect(mocks.download).not.toHaveBeenCalled();
  });

  it("isolates company exports after fresh client_organisations check and ignores tampered options", async () => {
    mocks.rpc.mockImplementation((name: string) => {
      if (name === "client_organisations") {
        return chainableResponse({
          data: [{ id: orgA, name: "Alpha Training GmbH" }],
          error: null,
        });
      }
      throw new Error(`Forbidden RPC ${name}`);
    });
    mocks.nativeRead.mockImplementation(
      async (_route: string, args: Record<string, unknown>) => {
        if (args.run === runBookedA)
          return makeCoursePackage("Alpha Booked Course");
        if (args.template === tplA)
          return makeTemplatePackage("Alpha Template");
        throw new Error(`Unexpected nativeRead ${JSON.stringify(args)}`);
      },
    );
    mocks.from.mockImplementation((table: string) => {
      if (table === "course_runs") {
        return chainableResponse({
          data: {
            id: runDraftZeroA,
            organisation_id: orgA,
            archived_at: null,
            time_zone: "Europe/Berlin",
            delivery_type: "onsite",
            venue: "https://meet.example.invalid/private",
            teaching_language: "de",
            course_templates: {
              title: "Alpha Zero Draft",
              description: "Draft description",
              syllabus: "Outline",
              prerequisites: "None",
              exam_required: false,
              course_template_topics: [],
            },
            course_sessions: [],
          },
          error: null,
        });
      }
      throw new Error(`Unexpected table ${table}`);
    });

    const result = await exportCourseCatalogueJson({
      session: fakeSession,
      role: "company",
      portalInternalEdition: true,
      canPrepareOffer: false,
      allowedCompanyIds: [orgA, orgB], // orgB is stale — fresh client_organisations only returns orgA!
      organisations,
      runs: [allRuns[0], allRuns[2], allRuns[4]], // includes orgB run!
      templates: [templates[0], templates[1]], // includes orgB template!
      now: NOW,
      filters: makeFilters({
        selectionMode: "manual",
        selectedRunIds: [runBookedA, runDraftZeroA, runOtherB],
        selectedTemplateIds: [tplA, tplB],
        includeTemplates: true,
        includeOffers: true,
        includeAssignee: true,
        includeBudget: true,
        includeMaterials: true,
      }),
    });

    expect(result.courseCount).toBe(2);
    expect(result.templateCount).toBe(1);
    expect(result.skippedCount).toBe(2); // orgB run + orgB template dropped!
    expect(mocks.rpc).not.toHaveBeenCalledWith(
      "course_json_export",
      expect.anything(),
    );
    const [[doc]] = mocks.download.mock.calls;
    const serialized = JSON.stringify(doc);
    expect(serialized).not.toContain("planning_budget");
    expect(serialized).not.toContain("pricing");
    expect(serialized).not.toContain("platform_percent");
    expect(serialized).not.toContain("secret");
    expect(serialized).not.toContain("meet.example.invalid");
    expect(doc.options).toEqual({
      include_courses: true,
      include_templates: true,
      include_offers: false,
      include_assignee: false,
      include_budget: false,
      include_materials: false,
    });
  });

  it("isolates lecturer exports with fresh server own-claim check and strict redaction", async () => {
    mocks.nativeRead.mockImplementation(
      async (_route: string, args: Record<string, unknown>) => {
        expect(args).toMatchObject({
          p_lookup: "runs",
          actor: actorId,
          assignments: false,
          metadata: false,
          own: true,
          internal: false,
        });
        if (args.run === runBookedA) {
          return [
            {
              id: runBookedA,
              archived_at: null,
              jobs: [{ id: jobBookedA, own_claim: [{ lecturer_id: actorId }] }],
            },
          ];
        }
        // Simulate server revoking claim on runTaughtB
        return [];
      },
    );
    mocks.rpc.mockImplementation(
      (name: string, args: Record<string, unknown>) => {
        if (name === "course_workspace" && args.p_run_id === runBookedA) {
          return chainableResponse({
            data: {
              id: runBookedA,
              title: "My Redacted Course",
              description: "Summary",
              syllabus: "Topics",
              time_zone: "Europe/Berlin",
              delivery_type: "onsite",
              ended: false,
              meeting_link: { url: "https://example.invalid/secret-link" },
              contact: { phone: "99999" },
              roster: [{ name: "Learner" }],
              quiz: { answers: ["secret"] },
              sessions: [
                {
                  starts_at: futureSession.starts_at,
                  ends_at: futureSession.ends_at,
                  attendance: "present",
                },
              ],
            },
            error: null,
          });
        }
        throw new Error(`Forbidden RPC ${name}`);
      },
    );

    const result = await exportCourseCatalogueJson({
      session: fakeSession,
      role: "lecturer",
      portalInternalEdition: true,
      canPrepareOffer: false,
      allowedCompanyIds: [orgA],
      organisations,
      runs: allRuns,
      templates,
      now: NOW,
      filters: makeFilters({
        selectionMode: "manual",
        selectedRunIds: [runBookedA, runTaughtB, runOtherB, runDraftZeroA],
        companyId: orgB,
        lecturerId: otherLecturerId,
        includeTemplates: true,
        includeOffers: true,
        includeAssignee: true,
        includeBudget: true,
        includeMaterials: true,
      }),
    });

    expect(result).toEqual({
      courseCount: 1,
      templateCount: 0,
      skippedCount: 1,
      filename: "My Redacted Course-export.json",
    });
    expect(mocks.rpc).not.toHaveBeenCalledWith(
      "course_json_export",
      expect.anything(),
    );
    expect(mocks.rpc).not.toHaveBeenCalledWith(
      "client_organisations",
      expect.anything(),
    );
    const [[doc]] = mocks.download.mock.calls;
    const serialized = JSON.stringify(doc);
    expect(serialized).not.toContain("secret-link");
    expect(serialized).not.toContain("99999");
    expect(serialized).not.toContain("attendance");
    expect(serialized).not.toContain("roster");
    expect(doc.filters.company_id).toBeNull();
    expect(doc.filters.lecturer_id).toBeNull();
    expect(doc.options).toEqual({
      include_courses: true,
      include_templates: false,
      include_offers: false,
      include_assignee: false,
      include_budget: false,
      include_materials: false,
    });
    expect(doc.courses).toEqual([
      {
        kind: "course_view",
        id: runBookedA,
        view: {
          id: runBookedA,
          title: "My Redacted Course",
          description: "Summary",
          syllabus: "Topics",
          time_zone: "Europe/Berlin",
          delivery_type: "onsite",
          ended: false,
          sessions: [
            {
              starts_at: futureSession.starts_at,
              ends_at: futureSession.ends_at,
            },
          ],
        },
      },
    ]);
  });

  it("supports mixed role exporting own-company packages and redacted lecturer views", async () => {
    mocks.rpc.mockImplementation(
      (name: string, args: Record<string, unknown>) => {
        if (name === "client_organisations") {
          return chainableResponse({
            data: [{ id: orgA, name: "Alpha Training GmbH" }],
            error: null,
          });
        }
        if (name === "course_workspace" && args.p_run_id === runTaughtB) {
          return chainableResponse({
            data: {
              id: runTaughtB,
              title: "Guest K8s",
              description: "Overview",
              syllabus: "Pods",
              time_zone: "Europe/Berlin",
              delivery_type: "online",
              ended: false,
              meeting_link: { url: "https://secret.example.invalid" },
              sessions: [
                {
                  starts_at: futureSession.starts_at,
                  ends_at: futureSession.ends_at,
                },
              ],
            },
            error: null,
          });
        }
        throw new Error(`Forbidden RPC ${name}`);
      },
    );
    mocks.nativeRead.mockImplementation(
      async (_route: string, args: Record<string, unknown>) => {
        if (args.p_lookup === "export" && args.run === runBookedA) {
          return makeCoursePackage("Alpha Booked Course");
        }
        if (args.p_lookup === "export" && args.template === tplA) {
          return makeTemplatePackage("Alpha Template");
        }
        if (args.p_lookup === "runs" && args.run === runTaughtB) {
          return [
            {
              id: runTaughtB,
              archived_at: null,
              jobs: [{ id: jobTaughtB, own_claim: [{ lecturer_id: actorId }] }],
            },
          ];
        }
        throw new Error(`Unexpected nativeRead ${JSON.stringify(args)}`);
      },
    );

    const result = await exportCourseCatalogueJson({
      session: fakeSession,
      role: "mixed",
      portalInternalEdition: true,
      canPrepareOffer: false,
      allowedCompanyIds: [orgA],
      organisations,
      runs: [allRuns[0], allRuns[5], allRuns[4]],
      templates,
      now: NOW,
      filters: makeFilters({
        includeTemplates: true,
        includeOffers: true,
        includeBudget: true,
      }),
    });

    expect(result.courseCount).toBe(2);
    expect(result.templateCount).toBe(1);
    expect(mocks.rpc).not.toHaveBeenCalledWith(
      "course_json_export",
      expect.anything(),
    );
    const [[doc]] = mocks.download.mock.calls;
    expect(doc.courses.map((c: { kind: string }) => c.kind)).toEqual([
      "course_run",
      "course_view",
    ]);
    expect(JSON.stringify(doc)).not.toContain("secret.example.invalid");
  });
});

describe("CourseJsonCatalogueExportTool dialog", () => {
  it("supports management page-filter import, manual selection, and abort on close", async () => {
    const user = userEvent.setup();
    renderDialog({
      pageFilters: {
        search: "Alpha",
        phase: "upcoming",
        status: "filledOffer",
        companyId: orgA,
        lecturerId: actorId,
      },
    });
    await user.click(screen.getByRole("button", { name: "JSON exportieren" }));
    const dialog = await screen.findByRole("dialog", {
      name: "Kurse als JSON exportieren",
    });
    expect(
      within(dialog).getByLabelText(/^Auftragsdaten einschließen/),
    ).toBeVisible();
    expect(
      within(dialog).getByLabelText("Planungsbudget einschließen"),
    ).toBeVisible();
    await user.click(
      within(dialog).getByRole("button", {
        name: "Aktuelle Seitenfilter übernehmen",
      }),
    );
    expect(
      within(dialog).getByText("Auswahl: 1 Kurse · 0 Vorlagen"),
    ).toBeVisible();

    await user.click(
      within(dialog).getByRole("button", { name: "Einzelne Kurse auswählen" }),
    );
    expect(
      within(dialog).getByRole("button", { name: "Export starten" }),
    ).toBeDisabled();
    await user.click(
      within(dialog).getByRole("button", { name: "Sichtbare auswählen" }),
    );
    expect(
      within(dialog).getByRole("button", { name: "Export starten" }),
    ).toBeEnabled();
    await user.click(
      within(dialog).getByRole("button", { name: "Auswahl leeren" }),
    );
    expect(
      within(dialog).getByRole("button", { name: "Export starten" }),
    ).toBeDisabled();

    // Check abort on close while export is pending
    let capturedSignal: AbortSignal | undefined;
    mocks.rpc.mockImplementation(() => ({
      setHeader: () => ({
        abortSignal: (signal: AbortSignal) => {
          capturedSignal = signal;
          return new Promise(() => {
            /* intentionally pending */
          });
        },
      }),
    }));
    await user.click(
      within(dialog).getByRole("button", { name: "Nach Filtern auswählen" }),
    );
    await user.click(
      within(dialog).getByRole("button", { name: "Export starten" }),
    );
    await waitFor(() => expect(capturedSignal).toBeDefined());
    expect(capturedSignal!.aborted).toBe(false);
    fireEvent.click(within(dialog).getByRole("button", { name: "Schließen" }));
    await waitFor(() => expect(capturedSignal!.aborted).toBe(true));
  });

  it("hides restricted filters and options for single-company clients and lecturers", async () => {
    const user = userEvent.setup();
    const { unmount } = renderDialog({
      role: "company",
      canPrepareOffer: false,
      allowedCompanyIds: [orgA],
      organisations: [organisations[0]],
    });
    await user.click(screen.getByRole("button", { name: "JSON exportieren" }));
    const companyDialog = await screen.findByRole("dialog", {
      name: "Kurse als JSON exportieren",
    });
    expect(within(companyDialog).queryByLabelText("Unternehmen")).toBeNull();
    expect(
      within(companyDialog).queryByLabelText(/^Auftragsdaten einschließen/),
    ).toBeNull();
    expect(
      within(companyDialog).queryByLabelText("Planungsbudget einschließen"),
    ).toBeNull();
    expect(
      within(companyDialog).queryByRole("option", {
        name: "Nur archivierte Kurse",
      }),
    ).toBeNull();
    unmount();

    renderDialog({
      role: "lecturer",
      canPrepareOffer: false,
      allowedCompanyIds: [],
      organisations: [],
    });
    await user.click(screen.getByRole("button", { name: "JSON exportieren" }));
    const lecturerDialog = await screen.findByRole("dialog", {
      name: "Kurse als JSON exportieren",
    });
    expect(within(lecturerDialog).queryByLabelText("Unternehmen")).toBeNull();
    expect(within(lecturerDialog).queryByLabelText("Dozierende")).toBeNull();
    expect(
      within(lecturerDialog).queryByLabelText("Kursvorlagen einschließen"),
    ).toBeNull();
    expect(
      within(lecturerDialog).queryByRole("option", {
        name: "Entwürfe und unveröffentlicht",
      }),
    ).toBeNull();
    expect(
      within(lecturerDialog).queryByRole("option", {
        name: "Alle inkl. Archiv",
      }),
    ).toBeNull();
  });

  it("shows error notice and retry action when export fails", async () => {
    const user = userEvent.setup();
    mocks.rpc.mockReturnValue(
      chainableResponse({
        data: null,
        error: { code: "50000", message: "boom" },
      }),
    );
    renderDialog({ runs: [allRuns[0]] });
    await user.click(screen.getByRole("button", { name: "JSON exportieren" }));
    const dialog = await screen.findByRole("dialog", {
      name: "Kurse als JSON exportieren",
    });
    await user.click(
      within(dialog).getByRole("button", { name: "Export starten" }),
    );
    expect(await within(dialog).findByRole("alert")).toBeVisible();
    expect(
      within(dialog).getByRole("button", { name: "Erneut versuchen" }),
    ).toBeVisible();
  });

  it("downloads the catalogue export JSON Schema from the dialog", async () => {
    const user = userEvent.setup();
    renderDialog({ runs: [allRuns[0]] });
    await user.click(screen.getByRole("button", { name: "JSON exportieren" }));
    const dialog = await screen.findByRole("dialog", {
      name: "Kurse als JSON exportieren",
    });
    await user.click(
      within(dialog).getByRole("button", { name: "JSON-Schema" }),
    );
    expect(mocks.download).toHaveBeenCalledWith(
      courseCatalogueExportJsonSchema(),
      "luminovia-kurse-export-v1.schema.json",
    );
  });

  it("maps unavailable, scope violation, and material changed errors to specific messages", async () => {
    const user = userEvent.setup();
    for (const [message, expected] of [
      [
        "course_json_export_unavailable",
        "Der Katalogexport ist in dieser Edition nicht verfügbar.",
      ],
      [
        "course_json_export_scope_violation",
        "Der Export wurde wegen einer Bereichsverletzung abgebrochen.",
      ],
      [
        "course_json_material_changed",
        "Eine eingebettete Datei hat sich während des Exports geändert. Starte den Export erneut.",
      ],
    ] as const) {
      mocks.rpc.mockReturnValueOnce(
        chainableResponse({
          data: null,
          error: new Error(message),
        }),
      );
      const { unmount } = renderDialog({ runs: [allRuns[0]] });
      await user.click(
        screen.getByRole("button", { name: "JSON exportieren" }),
      );
      const dialog = await screen.findByRole("dialog", {
        name: "Kurse als JSON exportieren",
      });
      await user.click(
        within(dialog).getByRole("button", { name: "Export starten" }),
      );
      expect(await within(dialog).findByText(expected)).toBeVisible();
      unmount();
    }
  });
});

describe("exportCourseCatalogueJson multi-job material dedup and exam_required", () => {
  it("requests and embeds course materials only once per run across multiple jobs", async () => {
    const bytes = new TextEncoder().encode("Shared material");
    const hash = await courseJsonSha256(bytes);
    const secondJobId = "50000000-0000-4000-8000-000000000099";
    const multiJobRun: CourseRun = {
      ...allRuns[0],
      jobs: [
        ...allRuns[0].jobs!,
        {
          id: secondJobId,
          title: "Second Offer",
          status: "published",
          company_internal: false,
          capacity: 1,
          first_session: [{ starts_at: futureSession.starts_at }],
          job_claims: [],
        },
      ],
    };
    mocks.readPortalDocument.mockResolvedValue({
      size: bytes.byteLength,
      type: "text/plain",
      arrayBuffer: async () => bytes.buffer,
    });
    const materialFlags: Record<string, boolean> = {};
    mocks.rpc.mockImplementation(
      (_name: string, args: Record<string, unknown>) => {
        if (args.p_job_id) {
          materialFlags[String(args.p_job_id)] = Boolean(
            args.p_include_materials,
          );
          return chainableResponse({
            data: makeCoursePackage("Multi-job Course", {
              materials: args.p_include_materials
                ? [
                    {
                      id: resourceId,
                      audience: "staff",
                      category: "material",
                      name: "shared.txt",
                      sha256: hash,
                      size_bytes: bytes.byteLength,
                    },
                  ]
                : [],
            }),
            error: null,
          });
        }
        materialFlags[`run:${String(args.p_run_id)}`] = Boolean(
          args.p_include_materials,
        );
        return chainableResponse({
          data: makeCoursePackage("Multi-job Course"),
          error: null,
        });
      },
    );

    await exportCourseCatalogueJson({
      session: fakeSession,
      role: "management",
      portalInternalEdition: true,
      canPrepareOffer: true,
      allowedCompanyIds: [],
      organisations,
      runs: [multiJobRun],
      templates: [],
      now: NOW,
      filters: makeFilters({ includeOffers: true, includeMaterials: true }),
    });

    expect(materialFlags[jobBookedA]).toBe(true);
    expect(materialFlags[secondJobId]).toBe(false);
    expect(materialFlags[`run:${runBookedA}`]).toBe(false);
    expect(mocks.readPortalDocument).toHaveBeenCalledOnce();
  });

  it("preserves exam_required on management and company unscheduled draft runs", async () => {
    mocks.rpc.mockImplementation((name: string) => {
      if (name === "client_organisations") {
        return chainableResponse({
          data: [{ id: orgA, name: "Alpha Training GmbH" }],
          error: null,
        });
      }
      return chainableResponse({
        data: makeTemplatePackage("Exam Draft"),
        error: null,
      });
    });
    const draftWithExam: CourseRun = {
      ...allRuns[2],
      exam_required: true,
    };
    await exportCourseCatalogueJson({
      session: fakeSession,
      role: "management",
      portalInternalEdition: true,
      canPrepareOffer: false,
      allowedCompanyIds: [],
      organisations,
      runs: [draftWithExam],
      templates: [],
      now: NOW,
      filters: makeFilters(),
    });
    const [[mgmtDoc]] = mocks.download.mock.calls;
    expect(mgmtDoc.courses[0].draft.run.exam_required).toBe(true);
    mocks.download.mockClear();

    mocks.from.mockReturnValue(
      chainableResponse({
        data: {
          id: runDraftZeroA,
          organisation_id: orgA,
          archived_at: null,
          time_zone: "Europe/Berlin",
          delivery_type: "online",
          venue: "",
          teaching_language: "de",
          exam_required: true,
          course_templates: {
            title: "Exam Draft",
            description: "Draft",
            syllabus: "Outline",
            prerequisites: "",
            exam_required: true,
            course_template_topics: [],
          },
          course_sessions: [],
        },
        error: null,
      }),
    );
    await exportCourseCatalogueJson({
      session: fakeSession,
      role: "company",
      portalInternalEdition: true,
      canPrepareOffer: false,
      allowedCompanyIds: [orgA],
      organisations: [organisations[0]],
      runs: [draftWithExam],
      templates: [],
      now: NOW,
      filters: makeFilters(),
    });
    const [[companyDoc]] = mocks.download.mock.calls;
    expect(companyDoc.courses[0].draft.run.exam_required).toBe(true);
  });
});
