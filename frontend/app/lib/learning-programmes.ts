import { z } from 'zod'
import type { JsonValue } from '../../shared/generated/rust'
import { courseRpc } from './course-request'
import type { TemplateContext } from './template-library'

const uuid = z.uuid()
const timestamp = z.iso.datetime({ offset: true })

export const programSummarySchema = z.object({
  id: uuid,
  title: z.string(),
  organisation_name: z.string(),
  archived: z.boolean(),
})
export type ProgramSummary = z.infer<typeof programSummarySchema>

export const programOrganisationSchema = z.object({
  id: uuid,
  name: z.string(),
})

export const programCourseOptionSchema = z.object({
  id: uuid,
  title: z.string(),
  starts_at: timestamp.nullable(),
})

export const programCandidateSchema = z.object({
  id: uuid,
  name: z.string(),
  reference: z.string().nullable(),
})

export const programPrerequisiteItemSchema = z.object({
  position: z.int().positive(),
  title: z.string(),
  completed: z.boolean(),
})

export const programStepProgressSchema = z.object({
  course_id: uuid.nullable(),
  title: z.string(),
  state: z.enum(['completed', 'unavailable', 'locked', 'in_progress', 'ready']),
  receipt_id: uuid.nullable(),
  prerequisite_exception: z.object({ revision: z.int().nonnegative(), active: z.boolean() }).nullable(),
  can_open: z.boolean(),
  completion_credited: z.boolean().optional(),
  prerequisites: z
    .object({
      mode: z.enum(['all', 'any']),
      items: z.array(programPrerequisiteItemSchema),
    })
    .optional(),
})
export type ProgramStepProgress = z.infer<typeof programStepProgressSchema>

export const programProgressSchema = z.object({
  completed: z.int().nonnegative(),
  total: z.int().nonnegative(),
  completed_at: timestamp.nullable(),
  steps: z.array(programStepProgressSchema),
})

export const programRosterMemberSchema = z.object({
  id: uuid,
  name: z.string(),
  active: z.boolean(),
  placement: z
    .object({
      class_id: uuid.nullable(),
      version: z.int().nonnegative(),
    })
    .nullable(),
  progress: programProgressSchema,
})

export const programPathRuleSchema = z.object({
  mode: z.enum(['all', 'any']),
  positions: z.array(z.int().positive()),
})

export const programDetailSchema = z.object({
  id: uuid,
  organisation_id: uuid,
  title: z.string(),
  description: z.string(),
  sequential: z.boolean(),
  version: z.int().nonnegative(),
  archived: z.boolean(),
  manage: z.boolean(),
  can_manage_path_exceptions: z.boolean(),
  can_read_grades: z.boolean(),
  can_write: z.boolean(),
  can_edit: z.boolean(),
  steps: z.array(z.object({ course_id: uuid.nullable(), title: z.string() })).nullable(),
  path_rules: z.record(z.string(), programPathRuleSchema).nullable(),
  curriculum: z.record(z.string(), z.unknown()).nullable(),
  progress: programProgressSchema.nullable(),
  learner_name: z.string().nullable(),
  organisation_name: z.string(),
  classes: z.array(z.object({ id: uuid, name: z.string() })).nullable(),
  roster: z.array(programRosterMemberSchema).nullable(),
})
export type ProgramDetail = z.infer<typeof programDetailSchema>

export const learningProgramsDirectorySchema = z.object({
  programs: z.array(programSummarySchema),
  organisations: z.array(programOrganisationSchema),
  courses: z.array(programCourseOptionSchema),
  candidates: z.array(programCandidateSchema),
  detail: programDetailSchema.nullable(),
  writable: z.boolean(),
})
export type LearningProgramsDirectory = z.infer<typeof learningProgramsDirectorySchema>

export const programClassProgressSchema = z.object({
  class_id: uuid,
  class_name: z.string(),
  participants: z.int().nonnegative(),
  participants_completed: z.int().nonnegative(),
  module_slots: z.int().nonnegative(),
  modules_completed: z.int().nonnegative(),
})
export type ProgramClassProgress = z.infer<typeof programClassProgressSchema>

export const programGradeItemSchema = z.object({
  position: z.int().positive(),
  title: z.string(),
  course_id: uuid,
  revision: z.int().positive(),
  released_at: timestamp,
  policy_version: z.int().positive(),
  percent: z.number().nullable(),
  passed: z.boolean().nullable(),
})

export const programGradeReportSchema = z.object({
  grade_count: z.int().nonnegative(),
  mean_percent: z.number().nullable(),
  grades: z.array(programGradeItemSchema),
})
export type ProgramGradeReport = z.infer<typeof programGradeReportSchema>

export const programCohortGradesSchema = z.object({
  more: z.boolean(),
  rows: z.array(
    z.object({
      participant_id: uuid,
      name: z.string(),
      report: programGradeReportSchema,
    }),
  ),
})
export type ProgramCohortGrades = z.infer<typeof programCohortGradesSchema>

export const stepStateLabels: Record<ProgramStepProgress['state'], string> = {
  completed: 'Abgeschlossen',
  unavailable: 'Nicht verfügbar',
  locked: 'Gesperrt',
  in_progress: 'In Bearbeitung',
  ready: 'Bereit zum Start',
}

export async function loadLearningPrograms(
  ctx: TemplateContext,
  params: { programId?: string | null; organisationId?: string | null; search?: string | null } = {},
): Promise<LearningProgramsDirectory> {
  const raw = await courseRpc(ctx, 'learning_programs', {
    p_program_id: params.programId ? uuid.parse(params.programId) : null,
    p_organisation_id: params.organisationId ? uuid.parse(params.organisationId) : null,
    p_search: params.search?.trim() ? params.search.trim().slice(0, 120) : null,
  })
  return learningProgramsDirectorySchema.parse(raw)
}

export async function saveLearningProgram(
  ctx: TemplateContext,
  input: {
    programId: string
    organisationId: string
    title: string
    description: string
    sequential: boolean
    courseIds: string[]
    archived: boolean
    expectedVersion: number
  },
): Promise<string> {
  const raw = await courseRpc(ctx, 'save_learning_program', {
    p_program_id: uuid.parse(input.programId),
    p_organisation_id: uuid.parse(input.organisationId),
    p_title: z.string().trim().min(1).max(140).parse(input.title),
    p_description: z.string().trim().max(4000).parse(input.description),
    p_sequential: input.sequential,
    p_course_ids: z.array(uuid).min(2).max(30).parse(input.courseIds),
    p_archived: input.archived,
    p_expected_version: z.int().nonnegative().parse(input.expectedVersion),
  })
  return uuid.parse(raw)
}

export async function enrolLearningProgram(
  ctx: TemplateContext,
  input: { programId: string; userId: string; expectedVersion: number },
): Promise<void> {
  await courseRpc(ctx, 'enrol_learning_program', {
    p_program_id: uuid.parse(input.programId),
    p_user_id: uuid.parse(input.userId),
    p_expected_version: z.int().nonnegative().parse(input.expectedVersion),
  })
}

export async function startLearningProgramCourse(
  ctx: TemplateContext,
  input: { programId: string; courseId: string },
): Promise<void> {
  await courseRpc(ctx, 'start_learning_program_course', {
    p_program_id: uuid.parse(input.programId),
    p_course_id: uuid.parse(input.courseId),
  })
}

export async function loadLearningProgramClassProgress(
  ctx: TemplateContext,
  programId: string,
): Promise<ProgramClassProgress[]> {
  const raw = await courseRpc(ctx, 'learning_program_class_progress', {
    p_program_id: uuid.parse(programId),
  })
  return z.array(programClassProgressSchema).parse(raw)
}

export async function loadLearningProgramGradeReport(
  ctx: TemplateContext,
  programId: string,
  userId: string | null = null,
): Promise<ProgramGradeReport> {
  const raw = await courseRpc(ctx, 'learning_program_grade_report', {
    p_program_id: uuid.parse(programId),
    p_user_id: userId ? uuid.parse(userId) : null,
  })
  return programGradeReportSchema.parse(raw)
}

export async function loadLearningProgramCohortGrades(
  ctx: TemplateContext,
  programId: string,
  search = '',
  offset = 0,
): Promise<ProgramCohortGrades> {
  const raw = await courseRpc(ctx, 'learning_program_cohort_grades', {
    p_program_id: uuid.parse(programId),
    p_search: search.trim().slice(0, 120),
    p_offset: z.int().nonnegative().parse(offset),
  })
  return programCohortGradesSchema.parse(raw)
}

export async function setLearningProgramPrerequisite(
  ctx: TemplateContext,
  input: {
    programId: string
    position: number
    mode: 'all' | 'any'
    requires: number[]
    expectedVersion: number
  },
): Promise<void> {
  await courseRpc(ctx, 'set_learning_program_prerequisite', {
    p_program_id: uuid.parse(input.programId),
    p_position: z.int().min(2).max(30).parse(input.position),
    p_mode: input.mode,
    p_requires: z.array(z.int().positive()).max(29).parse(input.requires),
    p_expected_version: z.int().positive().parse(input.expectedVersion),
  })
}

export async function setLearningProgramPathException(
  ctx: TemplateContext,
  input: {
    programId: string
    participantId: string
    position: number
    active: boolean
    reason: string
    expectedRevision: number
  },
): Promise<number> {
  const raw = await courseRpc(ctx, 'set_learning_program_path_exception', {
    p_program_id: uuid.parse(input.programId),
    p_participant_id: uuid.parse(input.participantId),
    p_position: z.int().min(2).max(30).parse(input.position),
    p_active: input.active,
    p_reason: z.string().trim().min(3).max(500).parse(input.reason),
    p_expected_revision: z.int().nonnegative().parse(input.expectedRevision),
  })
  return z.int().positive().parse(raw)
}

export async function configureLearningProgramCurriculum(
  ctx: TemplateContext,
  input: {
    programId: string
    curriculum: JsonValue
    expectedVersion: number
  },
): Promise<number> {
  const raw = await courseRpc(ctx, 'configure_learning_program_curriculum', {
    p_program_id: uuid.parse(input.programId),
    p_curriculum: input.curriculum,
    p_expected_version: z.int().positive().parse(input.expectedVersion),
  })
  return z.int().positive().parse(raw)
}
