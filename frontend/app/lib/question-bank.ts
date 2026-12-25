/** Organization-scoped reusable objective questions and H5P question-bank imports. */
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { z } from 'zod'
import { sessionRequestRaw } from './order-request'
import { withReadRetry } from './read-retry'
import {
  h5pAttributionSchema,
  h5pObjectiveQuestionInput,
  type H5pAttribution,
  type H5pImport,
} from './h5p-import-schema'

export const questionDifficulties = ['introductory', 'intermediate', 'advanced'] as const
export const questionBankPageSize = 20

export const difficultyLabels: Readonly<Record<QuestionDifficulty, string>> = {
  introductory: 'Einstieg',
  intermediate: 'Mittel',
  advanced: 'Fortgeschritten',
}

export const objectiveQuestionInput = h5pObjectiveQuestionInput

export const bankQuestionContentSchema = z.strictObject({
  topic: z.string().trim().min(1).max(120),
  difficulty: z.enum(questionDifficulties),
  content: objectiveQuestionInput,
})

export type QuestionDifficulty = (typeof questionDifficulties)[number]
export type BankQuestionContent = z.infer<typeof bankQuestionContentSchema>

export const bankQuestionSchema = z.object({
  id: z.uuid(),
  revision: z.int().positive(),
  topic: z.string(),
  difficulty: z.enum(questionDifficulties),
  content: objectiveQuestionInput,
  archived: z.boolean(),
  can_edit: z.boolean(),
  h5p_attribution: h5pAttributionSchema.nullish(),
})

export const questionBankListSchema = z.object({
  items: z.array(bankQuestionSchema),
  has_more: z.boolean(),
})

export interface BankQuestion extends BankQuestionContent {
  id: string
  revision: number
  archived: boolean
  can_edit: boolean
  h5p_attribution?: H5pAttribution | null
}

export type QuestionBankList = {
  items: BankQuestion[]
  has_more: boolean
}

export type QuizConfigureEntry =
  | { question_id: string; revision: number }
  | { prompt: string; options: string[]; correct: number }

export function isQuestionBankConflict(error: unknown): boolean {
  if (typeof error !== 'object' || error === null) return false
  const record = error as { code?: unknown; status?: unknown }
  return record.code === 'PT409' || record.status === 409
}

export async function loadCourseQuestionBank(
  client: SupabaseClient,
  session: Session,
  input: { runId: string; search: string; includeArchived: boolean; offset: number },
  signal: AbortSignal,
): Promise<QuestionBankList> {
  const data = await withReadRetry(
    () =>
      sessionRequestRaw(
        client,
        session,
        'course_question_bank',
        {
          p_run_id: input.runId,
          p_search: input.search,
          p_include_archived: input.includeArchived,
          p_offset: input.offset,
        },
        signal,
      ),
    { signal },
  )
  return questionBankListSchema.parse(data)
}

export async function saveCourseQuestionBankAction(
  client: SupabaseClient,
  session: Session,
  input: {
    runId: string
    action: 'save' | 'set_archived'
    expectedVersion: number
    payload: Record<string, unknown>
  },
  signal: AbortSignal,
): Promise<{ id: string; version: number }> {
  const data = await sessionRequestRaw(
    client,
    session,
    'course_question_bank_action',
    {
      p_run_id: input.runId,
      p_action: input.action,
      p_expected_version: input.expectedVersion,
      p_payload: input.payload,
    },
    signal,
  )
  return z.object({ id: z.uuid(), version: z.int().positive() }).parse(data)
}

export async function configureCourseQuizWithBank(
  client: SupabaseClient,
  session: Session,
  input: {
    runId: string
    expectedVersion: number
    payload: {
      entries: QuizConfigureEntry[]
      published: boolean
      pass_percent: number
      max_attempts: number
      shuffle: boolean
    }
  },
  signal: AbortSignal,
): Promise<{ version: number }> {
  const data = await sessionRequestRaw(
    client,
    session,
    'course_question_bank_action',
    {
      p_run_id: input.runId,
      p_action: 'configure',
      p_expected_version: input.expectedVersion,
      p_payload: input.payload,
    },
    signal,
  )
  return z.object({ version: z.int().positive() }).parse(data)
}

export async function importH5pPackageQuestions(
  client: SupabaseClient,
  session: Session,
  runId: string,
  pkg: H5pImport,
  signal: AbortSignal,
): Promise<BankQuestion[]> {
  const isCollection = 'questions' in pkg
  const data = await sessionRequestRaw(
    client,
    session,
    isCollection ? 'course_h5p_collection_import' : 'course_h5p_question_import',
    { p_run_id: runId, p_package: pkg },
    signal,
  )
  if (isCollection) {
    return z.object({ questions: z.array(bankQuestionSchema) }).parse(data).questions
  }
  return [bankQuestionSchema.parse(data)]
}
