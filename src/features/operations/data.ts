import { parseInstantPoint, compareInstantPoints } from "../../lib/dates";
import { paged, companyDirectory } from "../../lib/session-directory";
import { nativeRead } from "../../lib/native-read";
/**
 * DTOs and actor-scoped reads for organizations, contacts, course sources, templates and course
 * runs. Relational references keep reusable content separate from scheduled teaching.
 */
import { queryOptions } from "@tanstack/react-query";
import { z } from "zod";
import { db } from "../../lib/supabase";
import { readDirectoryPages } from "../../lib/paged-read";
import {
  calendarCourseRunsPageSchema,
  type CalendarCourseRun,
} from "../calendar/course-window-schema";
import { companyPremiumSettingsSchema } from "./company-premium-schema";
import { courseTemplatePlanningBudgetSchema } from "./course-building-block-schema";

/** Shared organization metadata from the permitted directory. */
export interface Organisation {
  id: string;
  name: string;
  country: string | null;
  time_zone: string;
  industry: string;
  city: string;
  tags: string[];
  archived_at: string | null;
}

const companyCourseAssignmentsSchema = z.array(
  z.object({
    id: z.uuid(),
    title: z.string(),
    can_request_change: z.boolean(),
  }),
);

export const companyCourseAssignmentsQuery = (actor: string, runId: string) =>
  queryOptions({
    queryKey: ["operations", actor, "company-course-assignments", runId],
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("company_course_assignments", { p_course_run_id: runId })
        .abortSignal(signal);
      if (error) throw error;
      return companyCourseAssignmentsSchema.parse(data);
    },
    gcTime: 0,
    refetchOnMount: "always",
    retry: false,
  });

/** Read current company LMS flags for staff who may already manage the organization directory. */
export const companyPremiumSettingsQuery = (actor: string) =>
  queryOptions({
    queryKey: ["operations", "company-premium", actor],
    queryFn: async () => {
      const { data, error } = await db().rpc("company_premium_settings");
      if (error) throw error;
      return companyPremiumSettingsSchema.parse(data);
    },
  });

type Lecturer = { id: string; display_name: string };
type Roster = { members: Lecturer[]; candidates: Lecturer[]; can_add: boolean };

export const companyLecturersQuery = (actor: string, organisation: string) =>
  queryOptions({
    queryKey: ["company-lecturers", actor, organisation],
    enabled: Boolean(organisation),
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("company_lecturer_roster", { p_organisation_id: organisation })
        .abortSignal(signal);
      if (error) throw error;
      return data as Roster;
    },
  });

/** Business contact in its separately authorized organization context. */
export interface Contact {
  id: string;
  organisation_id: string;
  name: string;
  position: string;
  email: string;
  phone: string;
  notes: string;
  archived_at: string | null;
}

/** Reusable course content without concrete sessions or copies of personal contracts. */
export interface Template {
  id: string;
  owner_organisation_id?: string | null;
  title: string;
  description: string;
  syllabus: string;
  prerequisites: string;
  exam_required?: boolean;
  archived_at: string | null;
  building_block_id: string | null;
  building_block_source_id: string | null;
  course_template_topics: { topic_id: string }[];
}

/** Exact original course revision with hash and provenance metadata. */
export interface BuildingBlockSource {
  id: string;
  file_name: string;
  sha256: string;
  page_count: number;
  content_pages: number[];
  created_on: string;
  revision_on: string;
  is_primary: boolean;
}

/** Canonical course curriculum with separately retained original source revisions. */
export interface BuildingBlock {
  id: string;
  code: string;
  duration_days: number;
  duration_hours: number;
  notes: string;
  building_block_sources: BuildingBlockSource[];
}

/** Read the course codes used for template search. */
export const buildingBlockCodesQuery = (actor: string) =>
  queryOptions({
    queryKey: ["operations", "building-block-codes", actor],
    queryFn: async ({ signal }) => {
      const rows = await paged<Pick<BuildingBlock, "id" | "code">>(
        { p_lookup: "codes" },
        (r) => r.id,
        signal,
        "course_library",
      );
      if (import.meta.env.PORTAL_STORAGE_ONLY || rows !== undefined) {
        const names = new Intl.Collator("de");
        return rows!.sort((a, b) => names.compare(a.code, b.code));
      }
      return readDirectoryPages<Pick<BuildingBlock, "id" | "code">>(
        (from, to) =>
          db()
            .from("building_blocks")
            .select("id,code")
            .order("code")
            .order("id")
            .range(from, to)
            .abortSignal(signal),
      );
    },
  });

/** Read provenance only for the requested course source. */
export const buildingBlockQuery = (actor: string, id: string | undefined) =>
  queryOptions({
    queryKey: ["operations", "building-block", actor, id],
    enabled: Boolean(id),
    queryFn: async ({ signal }) => {
      const block = await nativeRead<BuildingBlock | null>(
        "course_library",
        { p_lookup: "block", block: id! },
        signal,
      );
      if (import.meta.env.PORTAL_STORAGE_ONLY || block !== undefined)
        return block as BuildingBlock | null;
      const { data, error } = await db()
        .from("building_blocks")
        .select(
          "id,code,duration_days,duration_hours,notes,building_block_sources(id,file_name,sha256,page_count,content_pages,created_on,revision_on,is_primary)",
        )
        .eq("id", id!)
        .abortSignal(signal)
        .maybeSingle<BuildingBlock>();
      if (error) throw error;
      return data;
    },
  });

/** Actual run with customer, zone and concrete sessions, separate from its content template. */
export interface CourseRun {
  id: string;
  template_id: string;
  organisation_id: string | null;
  time_zone: string;
  delivery_type: "online" | "onsite";
  venue: string;
  published: boolean;
  teaching_language?: "de" | "en" | null;
  creation_origin?: "staff" | "company" | "unknown";
  own_lecturers_only?: boolean;
  exam_required?: boolean | null;
  archived_at: string | null;
  created_at?: string;
  course_sessions: { id: string; starts_at: string; ends_at: string }[];
  course_templates?: Template | null;
  course_template_summary?: Omit<Template, "syllabus" | "prerequisites"> | null;
  organisations?: { name: string; archived_at?: string | null } | null;
  jobs?: {
    id: string;
    title: string;
    status: string;
    company_internal?: boolean;
    claim_deadline?: string | null;
    first_session?: { starts_at: string }[];
    capacity?: number;
    own_claim?: { lecturer_id: string }[];
    job_claims?: {
      status: string;
      lecturer_id?: string;
      profiles: { display_name: string } | null;
    }[];
  }[];
}

/** Read organisations through the native client, propagate access/read failures and scope cached data to the actor and requested resource. */
export const orgQuery = (actor: string) =>
  queryOptions({
    queryKey: ["operations", "organisations", actor],
    queryFn: async ({ signal }) => {
      const rows = await companyDirectory<Organisation>(
        { p_lookup: "companies", active: false },
        signal,
      );
      if (import.meta.env.PORTAL_STORAGE_ONLY || rows !== undefined)
        return rows!;
      return readDirectoryPages<Organisation>((from, to) =>
        db()
          .from("organisations")
          .select("*")
          .order("name")
          .order("id")
          .range(from, to)
          .abortSignal(signal),
      );
    },
  });
/** Read organisation_contacts through the native client, propagate access/read failures and scope cached data to the actor and requested resource. */
export const contactsQuery = (
  actor: string,
  organisation: string | undefined,
) =>
  queryOptions({
    queryKey: ["operations", "contacts", actor, organisation],
    enabled: Boolean(organisation),
    queryFn: async ({ signal }) => {
      const rows = await companyDirectory<Contact>(
        { p_lookup: "contacts", company: organisation! },
        signal,
      );
      if (import.meta.env.PORTAL_STORAGE_ONLY || rows !== undefined)
        return rows!;
      return readDirectoryPages<Contact>((from, to) =>
        db()
          .from("organisation_contacts")
          .select("*")
          .eq("organisation_id", organisation!)
          .order("name")
          .order("id")
          .range(from, to)
          .abortSignal(signal),
      );
    },
  });
/** Fetch only the selected organisation's private notes under the existing RLS policy. */
export const notesQuery = (actor: string, organisation: string | undefined) =>
  queryOptions({
    queryKey: ["operations", "notes", actor, organisation],
    enabled: Boolean(organisation),
    queryFn: async ({ signal }) => {
      const notes = await nativeRead<string>(
        "organisation_directory",
        { p_lookup: "notes", company: organisation! },
        signal,
      );
      if (import.meta.env.PORTAL_STORAGE_ONLY || notes !== undefined)
        return notes!;
      const { data, error } = await db()
        .from("organisation_private_details")
        .select("private_notes")
        .eq("organisation_id", organisation!)
        .abortSignal(signal)
        .maybeSingle<{ private_notes: string }>();
      if (error) throw error;
      return data?.private_notes ?? "";
    },
  });
/** Keep the selected company's library separate from the actor's run metadata and global library. */
export const templatesQuery = (actor: string, company?: string) =>
  queryOptions({
    queryKey: company
      ? ["operations", "templates", actor, company]
      : ["operations", "templates", actor],
    queryFn: async ({ signal }) => {
      const rows = await paged<Template>(
        { p_lookup: "templates", company },
        (r) => r.id,
        signal,
        "course_library",
      );
      if (import.meta.env.PORTAL_STORAGE_ONLY || rows !== undefined) {
        const names = new Intl.Collator("de");
        return rows!.sort((a, b) => names.compare(a.title, b.title));
      }
      return readDirectoryPages<Template>((from, to) => {
        const query = db()
          .from("course_templates")
          .select("*,course_template_topics(topic_id)");
        if (company) query.eq("owner_organisation_id", company);
        return query
          .order("title")
          .order("id")
          .range(from, to)
          .abortSignal(signal);
      });
    },
  });
type RunLookup =
  | { p_lookup: "linked"; template: string }
  | {
      p_lookup: "runs";
      actor: string;
      company?: string;
      run?: string;
      assignments: boolean;
      metadata: boolean;
      own: boolean;
      internal: boolean;
    };
async function libraryRuns<T extends { id: string }>(
  args: RunLookup,
  signal: AbortSignal,
) {
  type Row = T & { created_at: string };
  const limit = args.p_lookup === "linked" ? 250 : 50;
  const rows: Row[] = [];
  let previous: ReturnType<typeof parseInstantPoint> = null;
  const seen = new Set<string>();
  for (;;) {
    const cursor = rows.at(-1);
    const page: Row[] | undefined = await nativeRead<Row[]>(
      "course_library",
      { ...args, before_at: cursor?.created_at, before_id: cursor?.id },
      signal,
    );
    if (!import.meta.env.PORTAL_STORAGE_ONLY && !cursor && page === undefined)
      return undefined;
    if (!Array.isArray(page) || page.length > limit)
      throw new Error("invalid_directory_page");
    for (const row of page) {
      const at = parseInstantPoint(row.created_at);
      if (!at || !row.id || seen.has(row.id))
        throw new Error("invalid_directory_cursor");
      if (previous) {
        const order = compareInstantPoints(at, previous);
        if (order > 0 || (order === 0 && row.id <= rows.at(-1)!.id))
          throw new Error("invalid_directory_cursor");
      }
      previous = at;
      seen.add(row.id);
      rows.push(row);
    }
    if (page.length < limit) return rows;
  }
}
/** Read the first date of each linked course for the template deletion preview. */
export const templateLinkedRunsQuery = (actor: string, templateId: string) =>
  queryOptions({
    queryKey: ["operations", "template-linked-runs", actor, templateId],
    queryFn: async ({ signal }) => {
      type Linked = {
        id: string;
        time_zone: string;
        course_sessions: { starts_at: string }[];
      };
      const rows = await libraryRuns<Linked>(
        { p_lookup: "linked", template: templateId },
        signal,
      );
      if (import.meta.env.PORTAL_STORAGE_ONLY || rows !== undefined)
        return rows!;
      return readDirectoryPages<Linked>((from, to) =>
        db()
          .from("course_runs")
          .select("id,time_zone,course_sessions(starts_at)")
          .eq("template_id", templateId)
          .order("created_at", { ascending: false })
          .order("id")
          .order("starts_at", { referencedTable: "course_sessions" })
          .limit(1, { referencedTable: "course_sessions" })
          .range(from, to)
          .abortSignal(signal),
      );
    },
  });

/** Read a selected private planning estimate without exposing it in the public course catalogue. */
export const templatePlanningBudgetQuery = (actor: string, template?: string) =>
  queryOptions({
    queryKey: ["operations", "template-planning-budget", actor, template],
    enabled: Boolean(template),
    queryFn: async () => {
      const { data, error } = await db().rpc(
        "course_template_planning_budget",
        {
          p_template_id: template!,
        },
      );
      if (error) throw error;
      return courseTemplatePlanningBudgetSchema.nullable().parse(data);
    },
  });
/** Read the catalogue in stable cursor order or one exact run through the same RLS projection. */
export const runsQuery = (
  actor: string,
  withAssignments = false,
  withCatalogueMetadata = false,
  withOwnClaim = false,
  runId?: string | null,
  organisationId?: string,
  internalOwnOnly = false,
) =>
  queryOptions({
    queryKey: [
      "operations",
      "runs",
      actor,
      ...(withAssignments ? ["assignments"] : []),
      ...(withCatalogueMetadata ? ["catalogue-metadata"] : []),
      ...(withOwnClaim ? ["own-claim"] : []),
      ...(runId !== undefined ? ["exact", runId] : []),
      ...(organisationId ? ["organisation", organisationId] : []),
      ...(internalOwnOnly ? ["internal-own"] : []),
    ],
    queryFn: async ({ signal }) => {
      if (organisationId && !z.uuid().safeParse(organisationId).success)
        return [];
      const directory = await libraryRuns<CourseRun>(
        {
          p_lookup: "runs",
          actor,
          company: organisationId,
          run: runId ?? undefined,
          assignments: withAssignments,
          metadata: withCatalogueMetadata,
          own: withOwnClaim,
          internal: internalOwnOnly,
        },
        signal,
      );
      if (import.meta.env.PORTAL_STORAGE_ONLY || directory !== undefined)
        return directory! as CourseRun[];
      const pageSize = runId ? 1 : 250;
      const runs: CourseRun[] = [];
      for (;;) {
        signal.throwIfAborted();
        const cursor = runs.at(-1);
        const query = db()
          .from("course_runs")
          .select(
            `id,template_id,organisation_id,time_zone,delivery_type,venue,published,teaching_language,creation_origin,own_lecturers_only,archived_at,created_at,course_sessions(id,starts_at,ends_at),jobs${internalOwnOnly ? "!inner" : ""}(id,title,status,company_internal,claim_deadline,first_session:job_sessions(starts_at)${
              withAssignments
                ? ",capacity,job_claims(status,lecturer_id,profiles!job_claims_lecturer_id_fkey(display_name))"
                : ""
            }${
              withOwnClaim
                ? `,own_claim:job_claims${internalOwnOnly ? "!inner" : ""}(lecturer_id)`
                : ""
            })${
              withCatalogueMetadata
                ? `,${runId ? "course_templates" : "course_template_summary:course_templates"}(id,owner_organisation_id,title,description${runId ? ",syllabus,prerequisites" : ""},exam_required,archived_at,building_block_id,building_block_source_id,course_template_topics(topic_id)),organisations(name,archived_at)`
                : ""
            }`,
          )
          .order("created_at", { ascending: false })
          .order("id")
          .order("starts_at", { referencedTable: "course_sessions" })
          .order("starts_at", { referencedTable: "jobs.first_session" })
          .limit(1, { referencedTable: "jobs.first_session" });
        if (runId) query.eq("id", runId);
        if (organisationId) query.eq("organisation_id", organisationId);
        if (internalOwnOnly) query.eq("jobs.company_internal", true);
        if (withAssignments) query.eq("jobs.job_claims.status", "confirmed");
        if (withOwnClaim)
          query
            .eq("jobs.own_claim.lecturer_id", actor)
            .eq("jobs.own_claim.status", "confirmed");
        // After the inclusive time bound, a row qualifies if its timestamp is
        // older or its equal-time ID follows the last row of the previous page.
        if (cursor) {
          const time = cursor.created_at;
          if (typeof time !== "string" || !time)
            throw new Error("Missing course directory cursor timestamp");
          query
            .lte("created_at", time)
            .or(`created_at.lt.${time},id.gt.${cursor.id}`);
        }
        // The PostgREST type parser cannot infer the conditional relationship list.
        const { data, error }: { data: unknown[] | null; error: unknown } =
          await query.range(0, pageSize - 1).abortSignal(signal);
        signal.throwIfAborted();
        if (error) throw error;
        const page = (data ?? []) as CourseRun[];
        runs.push(...page);
        if (runId || page.length < pageSize) return runs;
      }
    },
  });

/** Keep authorised company course details separate from a wider role's previous read. */
export const companyCourseDetailQuery = (
  actor: string,
  runId: string | null,
) => {
  const read = runsQuery(actor, false, true, false, runId);
  return queryOptions({
    ...read,
    queryKey: [...read.queryKey, "company-detail"],
    gcTime: 0,
    retry: false,
    staleTime: 0,
    refetchOnMount: "always",
  });
};

/** Load the published schedule for the current actor's visible calendar window. */
export const calendarCourseRunsQuery = (
  actor: string,
  from: string,
  to: string,
) =>
  queryOptions({
    queryKey: ["operations", "calendar-runs", actor, from, to],
    queryFn: async ({ signal }) => {
      const runs: CalendarCourseRun[] = [];
      const cursors = new Set<string>();
      let after: string | null = null;
      do {
        const { data, error } = await db()
          .rpc("calendar_course_runs", {
            p_from: from,
            p_to: to,
            p_after_id: after ?? undefined,
          })
          .abortSignal(signal);
        signal.throwIfAborted();
        if (error) throw error;
        const page = calendarCourseRunsPageSchema.parse(data);
        if (page.next_after !== null) {
          if (cursors.has(page.next_after))
            throw new Error("calendar_course_cursor_repeated");
          cursors.add(page.next_after);
        }
        runs.push(...page.items);
        after = page.next_after;
      } while (after !== null);
      return runs;
    },
  });
