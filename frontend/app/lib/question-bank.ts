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

export const quizQuestionSourceSchema = z.object({
  question_id: z.uuid(),
  revision: z.int().positive(),
})
export const quizPoolSchema = z.object({
  draw_count: z.int().positive(),
  request_id: z.uuid().nullable().optional(),
})
export const staffQuizQuestionSchema = z.object({
  prompt: z.string(),
  options: z.array(z.string()).min(2).max(6),
  correct: z.int().nonnegative().optional().default(0),
  source: quizQuestionSourceSchema.nullish(),
  h5p_attribution: h5pAttributionSchema.nullish(),
})
export const staffQuizSchema = z.object({
  version: z.int().nonnegative(),
  published: z.boolean(),
  pass_percent: z.int().min(0).max(100),
  max_attempts: z.int().positive(),
  pool: quizPoolSchema.nullish(),
  questions: z.array(staffQuizQuestionSchema).max(20),
})
export const workspaceQuizSchema = z.object({ quiz: staffQuizSchema.nullable().optional() })

export type QuizQuestionSource = z.infer<typeof quizQuestionSourceSchema>
export type QuizPool = z.infer<typeof quizPoolSchema>
export type StaffQuizQuestion = z.infer<typeof staffQuizQuestionSchema>
export type StaffQuiz = z.infer<typeof staffQuizSchema>
export interface QuizConfigPayload {
  questions: StaffQuizQuestion[]
  published: boolean
  pass_percent: number
  max_attempts: number
  pool?: QuizPool | null
}

export type QuizConfigureEntry =
  | { question_id: string; revision: number }
  | { prompt: string; options: string[]; correct: number }

export interface QuizConfigurePayload {
  entries: QuizConfigureEntry[]
  published: boolean
  pass_percent: number
  max_attempts: number
  shuffle: boolean
  draw_count?: number
}

export type QuizSavePlan =
  | { kind: 'legacy' }
  | { kind: 'bank'; payload: QuizConfigurePayload }
  | { kind: 'invalid_pool'; message: string }

export function sameObjectiveQuestion(
  a: Pick<StaffQuizQuestion, 'prompt' | 'options' | 'correct'>,
  b: Pick<StaffQuizQuestion, 'prompt' | 'options' | 'correct'>,
): boolean {
  return (
    a.prompt === b.prompt &&
    a.correct === b.correct &&
    a.options.length === b.options.length &&
    a.options.every((opt, idx) => opt === b.options[idx])
  )
}

export function validateStaffQuizDraft(input: {
  passPercent: string
  maxAttempts: string
  questions: readonly StaffQuizQuestion[]
  poolDrawCount?: number | null
  isQuestionUnlinked?: (question: StaffQuizQuestion) => boolean
}): string {
  const threshold = Number(input.passPercent)
  const attempts = Number(input.maxAttempts)
  if (!Number.isInteger(threshold) || threshold < 50 || threshold > 100) {
    return 'Bestehensgrenze muss zwischen 50 % und 100 % liegen.'
  }
  if (!Number.isInteger(attempts) || attempts < 1 || attempts > 10) {
    return 'Maximale Versuche müssen zwischen 1 und 10 liegen.'
  }
  if (!input.questions.length || input.questions.length > 20) {
    return 'Bitte 1 bis 20 Fragen anlegen.'
  }
  for (let i = 0; i < input.questions.length; i++) {
    const q = input.questions[i]!
    const promptLen = q.prompt.trim().length
    if (promptLen < 1 || promptLen > 500) {
      return `Frage ${i + 1}: Bitte eine Frage mit 1–500 Zeichen eingeben.`
    }
    if (q.options.length < 2 || q.options.length > 6) {
      return `Frage ${i + 1}: Bitte 2 bis 6 Antwortoptionen angeben.`
    }
    if (q.correct < 0 || q.correct >= q.options.length) {
      return `Frage ${i + 1}: Bitte eine gültige richtige Antwort markieren.`
    }
    for (let j = 0; j < q.options.length; j++) {
      const optLen = q.options[j]!.trim().length
      if (optLen < 1 || optLen > 300) {
        return `Frage ${i + 1}, Option ${j + 1}: Bitte 1–300 Zeichen eingeben.`
      }
    }
  }
  if (input.poolDrawCount != null) {
    const unlinked = input.questions.some((q) => !q.source || Boolean(input.isQuestionUnlinked?.(q)))
    if (unlinked) {
      return 'Dieser Fragenpool zieht zufällig aus der Fragenbank. Bitte alle Fragen unverändert aus der Fragenbank verknüpft lassen.'
    }
    if (input.questions.length <= input.poolDrawCount) {
      return `Dieser Fragenpool zieht ${input.poolDrawCount} Fragen. Bitte mindestens ${input.poolDrawCount + 1} Fragenbank-Fragen behalten.`
    }
  }
  return ''
}

/**
 * Route quiz saves through `course_question_bank_action(configure)` whenever bank links, H5P attributions,
 * or a random-draw pool exist (or are newly staged) so `quiz_config` never silently wipes them.
 */
export function buildQuizSavePlan(
  current: StaffQuiz | null | undefined,
  payload: QuizConfigPayload,
  staged: readonly BankQuestion[],
): QuizSavePlan {
  const knownById = new Map<
    string,
    { content: Pick<StaffQuizQuestion, 'prompt' | 'options' | 'correct'>; source: QuizQuestionSource }
  >()
  for (const question of current?.questions ?? []) {
    if (question.source) {
      knownById.set(question.source.question_id, {
        content: { prompt: question.prompt, options: question.options, correct: question.correct },
        source: question.source,
      })
    }
  }
  for (const item of staged) {
    knownById.set(item.id, {
      content: item.content,
      source: { question_id: item.id, revision: item.revision },
    })
  }

  const remaining = [...staged]
  const usedIds = new Set<string>()
  const entries: QuizConfigureEntry[] = payload.questions.map((question) => {
    if (question.source) {
      const known = knownById.get(question.source.question_id)
      if (
        known &&
        sameObjectiveQuestion(known.content, question) &&
        !usedIds.has(question.source.question_id)
      ) {
        usedIds.add(question.source.question_id)
        const stagedIndex = remaining.findIndex((item) => item.id === question.source?.question_id)
        if (stagedIndex >= 0) remaining.splice(stagedIndex, 1)
        return { question_id: question.source.question_id, revision: question.source.revision }
      }
      return { prompt: question.prompt, options: [...question.options], correct: question.correct }
    }
    const matchIndex = remaining.findIndex(
      (item) => !usedIds.has(item.id) && sameObjectiveQuestion(item.content, question),
    )
    if (matchIndex >= 0) {
      const [matched] = remaining.splice(matchIndex, 1)
      if (matched) {
        usedIds.add(matched.id)
        return { question_id: matched.id, revision: matched.revision }
      }
    }
    return { prompt: question.prompt, options: [...question.options], correct: question.correct }
  })

  const drawCount = payload.pool?.draw_count ?? current?.pool?.draw_count
  const hasLinkedEntry = entries.some((entry) => 'question_id' in entry)
  const hadExistingMetadata = Boolean(
    current?.pool?.draw_count != null ||
    current?.questions.some((question) => Boolean(question.source || question.h5p_attribution)),
  )

  if (drawCount != null) {
    const allLinked = entries.length > 0 && entries.every((entry) => 'question_id' in entry)
    if (!allLinked) {
      return {
        kind: 'invalid_pool',
        message:
          'Dieser Fragenpool zieht zufällig aus der Fragenbank. Alle Fragen müssen unverändert aus der Fragenbank verknüpft sein.',
      }
    }
    if (entries.length <= drawCount) {
      return {
        kind: 'invalid_pool',
        message: `Dieser Fragenpool zieht ${drawCount} Fragen. Bitte mindestens ${drawCount + 1} Fragenbank-Fragen behalten.`,
      }
    }
  }

  if (staged.length > 0 || hasLinkedEntry || hadExistingMetadata) {
    const configurePayload: QuizConfigurePayload = {
      entries,
      published: payload.published,
      pass_percent: payload.pass_percent,
      max_attempts: payload.max_attempts,
      shuffle: false,
    }
    if (drawCount != null) {
      configurePayload.draw_count = drawCount
    }
    return { kind: 'bank', payload: configurePayload }
  }

  return { kind: 'legacy' }
}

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
    payload: QuizConfigurePayload
  },
  signal: AbortSignal,
): Promise<{ version: number }> {
  const p_payload: QuizConfigurePayload = {
    entries: input.payload.entries,
    published: input.payload.published,
    pass_percent: input.payload.pass_percent,
    max_attempts: input.payload.max_attempts,
    shuffle: input.payload.shuffle,
  }
  if (input.payload.draw_count !== undefined) {
    p_payload.draw_count = input.payload.draw_count
  }
  const data = await sessionRequestRaw(
    client,
    session,
    'course_question_bank_action',
    {
      p_run_id: input.runId,
      p_action: 'configure',
      p_expected_version: input.expectedVersion,
      p_payload,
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
