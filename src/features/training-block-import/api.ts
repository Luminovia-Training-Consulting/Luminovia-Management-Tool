import { documentIndex } from "../files/document-index";
import { queryOptions } from "@tanstack/react-query";
import { z } from "zod";
import { requireOnline } from "../../lib/online";
import { db } from "../../lib/supabase";
import type { TrainingBlockDocument, TrainingBlockPackage } from "./package";

const session = z.object({ starts_at: z.string(), ends_at: z.string() });
const document = z.object({
  name: z.string(),
  sha256: z.string().nullish(),
  document_id: z.string().nullish(),
  document_version_id: z.string().nullish(),
  release_to_lecturers: z.boolean().optional(),
});
const reviewSchema = z.object({
  job_id: z.string(),
  external_id: z.string().nullish(),
  version: z.number().int(),
  status: z.string(),
  title: z.string(),
  code: z.string().nullish(),
  code_reviewed_unknown: z.boolean().optional(),
  provisional_code: z.string().nullish(),
  department: z.string().nullish(),
  description: z.string().nullish(),
  terms: z.string().nullish(),
  provisional: z.boolean(),
  document_status: z.string(),
  documents: z.array(document).nullish(),
  review_flags: z.array(z.string()).nullish(),
  source_notes: z.record(z.string(), z.unknown()).nullish(),
  publication_ready: z.boolean().optional(),
  delivery_type: z.string().nullish(),
  location: z.string().nullish(),
  responses: z
    .array(
      z.object({
        lecturer_id: z.string(),
        name: z.string().nullish(),
        response: z.string(),
      }),
    )
    .nullish(),
  sessions: z.array(session),
  scheduled_minutes: z.number().nonnegative(),
  lecturer_fee_cents: z.number().int().nullish(),
  customer_fee_cents: z.number().int().nullish(),
  target_margin_cents: z.number().int().nullish(),
  lecturer_budget_cents: z.number().int().nullish(),
  standard_fee_cents: z.number().int().nullish(),
  currency: z.literal("EUR"),
  contact: z.string(),
  course_assistance: z.string().nullish(),
  response: z.enum(["none", "interested", "reserved"]),
  eligibility: z.enum(["interest", "reserve", "self_claim", "unavailable"]),
  management: z.boolean(),
});
export type TrainingBlockReview = z.infer<typeof reviewSchema>;

const previewSchema = z.object({
  review_token: z.string(),
  blocks: z.array(
    z.object({
      external_id: z.string(),
      job_id: z.string().nullish(),
      decision: z.enum(["new", "unchanged", "changed", "review_existing"]),
      review_warning: z.string().nullish(),
      candidate_count: z.number().int().nullish(),
      changed_fields: z.array(z.string()).nullish(),
      session_count: z.number().int(),
      provisional: z.boolean(),
    }),
  ),
  internal_rows: z.number().int(),
});
const importsSchema = z.array(
  z.object({
    job_id: z.string(),
    external_id: z.string(),
    title: z.string(),
    code: z.string().nullish(),
    department: z.string().nullish(),
    status: z.string(),
    provisional: z.boolean(),
    session_count: z.number().int(),
    scheduled_minutes: z.number().nonnegative(),
    starts_at: z.string(),
    ends_at: z.string(),
  }),
);

const offerSchema = z.object({
  job_id: z.string(),
  code: z.string().nullish(),
  department: z.string().nullish(),
  session_count: z.number().int(),
  scheduled_minutes: z.number().nonnegative(),
  starts_at: z.string(),
  ends_at: z.string(),
  provisional: z.boolean().optional(),
});

export type TrainingBlockOffer = z.infer<typeof offerSchema>;

export const trainingBlockOffersQuery = (actor: string, ids: string[]) =>
  queryOptions({
    queryKey: ["training-blocks", "offers", actor, ids],
    enabled: ids.length > 0,
    retry: false,
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("list_training_block_offers", { p_job_ids: ids })
        .abortSignal(signal);
      if (error) throw error;
      return z.array(offerSchema).parse(data);
    },
  });

export const trainingBlockReviewKey = (actor: string, jobId: string) =>
  ["training-blocks", "review", actor, jobId] as const;

export const trainingBlockReviewQuery = (actor: string, jobId: string) =>
  queryOptions({
    queryKey: trainingBlockReviewKey(actor, jobId),
    retry: false,
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("training_block_review", { p_job_id: jobId })
        .abortSignal(signal);
      if (error) throw error;
      return reviewSchema.nullable().parse(data);
    },
  });

export const trainingBlockImportsQuery = (
  actor: string,
  organisation: string,
) =>
  queryOptions({
    queryKey: ["training-blocks", "imports", actor, organisation],
    enabled: Boolean(organisation),
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("list_training_block_imports", { p_organisation_id: organisation })
        .abortSignal(signal);
      if (error) throw error;
      return importsSchema.parse(data);
    },
  });

export const trainingBlockInternalScheduleQuery = (
  actor: string,
  organisation: string,
) =>
  queryOptions({
    queryKey: ["training-blocks", "schedule", actor, organisation],
    enabled: Boolean(organisation),
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("training_block_internal_schedule", {
          p_organisation_id: organisation,
        })
        .abortSignal(signal);
      if (error) throw error;
      return z
        .array(
          z.object({
            external_id: z.string(),
            title: z.string(),
            code: z.string().nullish(),
            provisional_code: z.string().nullish(),
            role: z.string(),
            first_date: z.string(),
            last_date: z.string(),
            source_gap: z.string().nullish(),
            documents: z.array(document).nullish(),
            sessions: z.array(session),
          }),
        )
        .parse(data);
    },
  });

export async function previewTrainingBlocks(
  organisation: string,
  payload: TrainingBlockPackage,
) {
  requireOnline();
  const { data, error } = await db().rpc("preview_training_block_import", {
    p_organisation_id: organisation,
    p_package: payload,
  });
  if (error) throw error;
  return previewSchema.parse(data);
}

export async function importTrainingBlocks(
  organisation: string,
  payload: TrainingBlockPackage,
  token: string,
) {
  requireOnline();
  const { data, error } = await db().rpc("import_training_blocks", {
    p_organisation_id: organisation,
    p_package: payload,
    p_review_token: token,
  });
  if (error) throw error;
  return previewSchema
    .extend({ imported: z.number().int().nonnegative() })
    .parse(data);
}

export type TrainingBlockDocumentLink = {
  sha256: string;
  document_version_id: string;
  release_to_lecturers: boolean;
  confirm_current_version?: boolean;
};

/** Use the native authenticated document index. Only the owner's current, clean version can match. */
export async function findStoredTrainingBlockPdf(
  actor: string,
  { sha256, bytes }: Pick<TrainingBlockDocument, "sha256" | "bytes">,
) {
  requireOnline();
  const indexed = await documentIndex("own_pdf", {
    owner: actor,
    sha256,
    bytes,
  });
  if (import.meta.env.PORTAL_STORAGE_ONLY || indexed !== undefined)
    return indexed ?? null;
  const { data, error } = await db()
    .from("documents")
    .select(
      "id,current:document_versions!documents_current_version_fk!inner(id,document_id)",
    )
    .eq("owner_id", actor)
    .eq("scope", "personal")
    .eq("kind", "material")
    .eq("status", "clean")
    .is("deleted_at", null)
    .eq("current.sha256", sha256)
    .eq("current.size_bytes", bytes)
    .eq("current.mime_type", "application/pdf")
    .eq("current.status", "clean")
    .order("id")
    .limit(1)
    .maybeSingle<{
      id: string;
      current: { id: string; document_id: string };
    }>();
  if (error) throw error;
  if (!data || data.current.document_id !== data.id) return null;
  return data.current.id;
}

export async function bindTrainingBlockInternalDocuments(
  organisation: string,
  links: { external_id: string; sha256: string; document_version_id: string }[],
) {
  requireOnline();
  const { error } = await db().rpc("bind_training_block_internal_documents", {
    p_organisation_id: organisation,
    p_links: links,
  });
  if (error) throw error;
}

type ReviewDetails = {
  title?: string;
  code?: string;
  code_reviewed_unknown?: boolean;
  description?: string;
  terms?: string;
  lecturer_fee_cents?: number | null;
  clear_provisional?: boolean;
  reason?: string;
  delivery_type?: "online" | "onsite";
  location?: string;
  document_links?: TrainingBlockDocumentLink[];
};

export async function reviewTrainingBlock(
  jobId: string,
  version: number,
  action: "review" | "publish" | "withdraw",
  details: ReviewDetails,
) {
  requireOnline();
  const { data, error } = await db().rpc("review_training_block", {
    p_job_id: jobId,
    p_expected_version: version,
    p_action: action,
    p_details: details,
  });
  if (error) throw error;
  return reviewSchema.parse(data);
}

export async function respondToTrainingBlock(
  jobId: string,
  action: "interest" | "reserve",
) {
  requireOnline();
  const { data, error } = await db().rpc("respond_to_training_block", {
    p_job_id: jobId,
    p_action: action,
  });
  if (error) throw error;
  return reviewSchema.parse(data);
}

export async function qualifyTrainingModule(
  jobId: string,
  lecturerId: string,
  state: "qualified" | "completed" | "revoked",
  reason: string,
) {
  requireOnline();
  const { error } = await db().rpc("set_training_module_qualification", {
    p_job_id: jobId,
    p_lecturer_id: lecturerId,
    p_state: state,
    p_reason: reason,
  });
  if (error) throw error;
}

export async function confirmTrainingBlockAssignment(
  jobId: string,
  lecturerId: string,
  version: number,
  request: string,
  reason: string,
) {
  requireOnline();
  const { data, error } = await db().rpc("confirm_training_block_assignment", {
    p_job_id: jobId,
    p_lecturer_id: lecturerId,
    p_version: version,
    p_request_id: request,
    p_reason: reason,
  });
  if (error) throw error;
  return z.object({ status: z.string() }).parse(data);
}
