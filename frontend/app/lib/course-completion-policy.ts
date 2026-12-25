import { z } from 'zod'
import { courseRpc } from './course-request'
import type { TemplateContext } from './template-library'

const uuid = z.uuid()
const timestamp = z.iso.datetime({ offset: true })

export const completionPolicyHeadSchema = z.object({
  version: z.int().positive(),
  attendance_percent: z.int().min(1).max(100),
  assignment_id: uuid.nullable(),
  competency_pin: z.int().positive().nullable(),
  competency_id: uuid.nullable(),
  minimum_level_id: uuid.nullable(),
  lecturer_verification: z.boolean(),
  target_at: timestamp.nullable(),
  created_at: timestamp,
})
export type CompletionPolicyHead = z.infer<typeof completionPolicyHeadSchema>

const namedOptionSchema = z.object({
  id: uuid,
  title: z.string(),
})

export const completionPolicyFrameworkSchema = z.object({
  pin_version: z.int().positive(),
  title: z.string(),
  competencies: z.array(namedOptionSchema).nullable(),
  levels: z.array(namedOptionSchema).nullable(),
})

export const completionPolicyOverviewSchema = z.object({
  head: completionPolicyHeadSchema.nullable(),
  framework: completionPolicyFrameworkSchema.nullable(),
  assignments: z.array(namedOptionSchema),
  can_manage: z.boolean(),
})
export type CompletionPolicyOverview = z.infer<typeof completionPolicyOverviewSchema>

export const rosterCompletionEntrySchema = z.object({
  user_id: uuid,
  name: z.string(),
  status: z.string(),
  completion_id: uuid.nullish(),
})
export type RosterCompletionEntry = z.infer<typeof rosterCompletionEntrySchema>

const workspaceRosterSchema = z.object({
  roster: z.array(rosterCompletionEntrySchema).optional(),
})

export async function loadCompletionPolicy(
  ctx: TemplateContext,
  runId: string,
): Promise<CompletionPolicyOverview> {
  const raw = await courseRpc(ctx, 'course_completion_policy', { p_run_id: uuid.parse(runId) })
  return completionPolicyOverviewSchema.parse(raw)
}

export async function loadRosterWithCompletions(
  ctx: TemplateContext,
  runId: string,
): Promise<RosterCompletionEntry[]> {
  const raw = await courseRpc(ctx, 'course_workspace', {
    p_run_id: uuid.parse(runId),
    p_projection: 'browser_compact',
  })
  return workspaceRosterSchema.parse(raw).roster ?? []
}

export async function publishCompletionPolicy(
  ctx: TemplateContext,
  runId: string,
  expectedVersion: number,
  input: {
    attendancePercent: number
    assignmentId: string | null
    competencyPin: number | null
    competencyId: string | null
    minimumLevelId: string | null
    lecturerVerification: boolean
    targetAt: string | null
  },
): Promise<number> {
  const raw = await courseRpc(ctx, 'course_completion_policy_action', {
    p_run_id: uuid.parse(runId),
    p_action: 'publish',
    p_expected_version: z.int().nonnegative().parse(expectedVersion),
    p_payload: {
      attendance_percent: z.int().min(1).max(100).parse(input.attendancePercent),
      assignment_id: input.assignmentId ? uuid.parse(input.assignmentId) : null,
      competency_pin: input.competencyPin,
      competency_id: input.competencyId ? uuid.parse(input.competencyId) : null,
      minimum_level_id: input.minimumLevelId ? uuid.parse(input.minimumLevelId) : null,
      lecturer_verification: input.lecturerVerification,
      target_at: input.targetAt,
    },
  })
  return z.int().positive().parse(raw)
}

export async function pinCompletionPolicyForLearner(
  ctx: TemplateContext,
  runId: string,
  input: { userId: string; policyVersion: number; expectedVersion: number },
): Promise<number> {
  const raw = await courseRpc(ctx, 'course_completion_policy_action', {
    p_run_id: uuid.parse(runId),
    p_action: 'pin',
    p_expected_version: z.int().nonnegative().parse(input.expectedVersion),
    p_payload: {
      user_id: uuid.parse(input.userId),
      policy_version: z.int().positive().parse(input.policyVersion),
    },
  })
  return z.int().positive().parse(raw)
}

export async function verifyLearnerCompletion(
  ctx: TemplateContext,
  runId: string,
  input: {
    userId: string
    policyVersion: number
    accepted: boolean
    reason: string
    expectedVersion: number
  },
): Promise<number> {
  const raw = await courseRpc(ctx, 'course_completion_policy_action', {
    p_run_id: uuid.parse(runId),
    p_action: 'verify',
    p_expected_version: z.int().nonnegative().parse(input.expectedVersion),
    p_payload: {
      user_id: uuid.parse(input.userId),
      policy_version: z.int().positive().parse(input.policyVersion),
      accepted: input.accepted,
      reason: z.string().trim().min(3).max(500).parse(input.reason),
    },
  })
  return z.int().positive().parse(raw)
}

export async function setCompletionException(
  ctx: TemplateContext,
  runId: string,
  input: {
    userId: string
    policyVersion: number
    requirement: 'assignment' | 'competency'
    accepted: boolean
    reason: string
    expectedVersion: number
  },
): Promise<number> {
  const raw = await courseRpc(ctx, 'course_completion_policy_action', {
    p_run_id: uuid.parse(runId),
    p_action: 'exception',
    p_expected_version: z.int().nonnegative().parse(input.expectedVersion),
    p_payload: {
      user_id: uuid.parse(input.userId),
      policy_version: z.int().positive().parse(input.policyVersion),
      requirement: input.requirement,
      accepted: input.accepted,
      reason: z.string().trim().min(3).max(500).parse(input.reason),
    },
  })
  return z.int().positive().parse(raw)
}

export async function revokeCompletionCertificate(
  ctx: TemplateContext,
  input: { runId: string; academy: boolean; certificateId: string; reason: string },
): Promise<void> {
  const rpcName = input.academy ? 'academy_learning_action' : 'course_workspace_action'
  await courseRpc(ctx, rpcName, {
    p_run_id: uuid.parse(input.runId),
    p_action: 'completion_revoke',
    p_expected_version: 0,
    p_payload: {
      id: uuid.parse(input.certificateId),
      reason: z.string().trim().min(3).max(500).parse(input.reason),
    },
  })
}
