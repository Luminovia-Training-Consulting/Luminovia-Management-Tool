// @vitest-environment happy-dom
import { flushPromises, mount } from '@vue/test-utils'
import { describe, expect, it, vi } from 'vitest'
import CourseQuizEditor from '../app/components/organisms/CourseQuizEditor.vue'
import {
  buildQuizSavePlan,
  configureCourseQuizWithBank,
  workspaceQuizSchema,
  type BankQuestion,
  type StaffQuiz,
} from '../app/lib/question-bank'
import type { H5pAttribution } from '../app/lib/h5p-import-schema'
import type { Session, SupabaseClient } from '@supabase/supabase-js'

const q1Id = '11111111-1111-4111-8111-111111111111'
const q2Id = '22222222-2222-4222-8222-222222222222'
const q3Id = '33333333-3333-4333-8333-333333333333'
const runId = '44444444-4444-4444-8444-444444444444'

const sampleAttribution: H5pAttribution = {
  title: 'H5P Quelle',
  language: 'de',
  library: 'H5P.MultiChoice 1.16',
  license: 'CC-BY-4.0',
  authors: [{ name: 'Ada Lovelace', role: 'Author' }],
  source_url: 'https://example.org/h5p',
  license_notice: 'CC BY 4.0',
  changes: [],
}

const linkedQuizRaw = {
  quiz: {
    version: 3,
    published: true,
    pass_percent: 75,
    max_attempts: 2,
    pool: { draw_count: 1, request_id: null },
    questions: [
      {
        prompt: 'Bankfrage 1',
        options: ['A', 'B'],
        correct: 0,
        source: { question_id: q1Id, revision: 2 },
        h5p_attribution: sampleAttribution,
      },
      {
        prompt: 'Bankfrage 2',
        options: ['C', 'D'],
        correct: 1,
        source: { question_id: q2Id, revision: 1 },
      },
    ],
  },
}

const stagedBankQ3: BankQuestion = {
  id: q3Id,
  revision: 4,
  topic: 'Grundlagen',
  difficulty: 'introductory',
  archived: false,
  can_edit: true,
  content: { prompt: 'Bankfrage 3', options: ['E', 'F'], correct: 0 },
  h5p_attribution: sampleAttribution,
}

describe('CourseStudio quiz save & link preservation', () => {
  it('preserves pool.draw_count, source, and h5p_attribution in workspaceQuizSchema', () => {
    const parsed = workspaceQuizSchema.parse(linkedQuizRaw).quiz
    expect(parsed?.pool).toEqual({ draw_count: 1, request_id: null })
    expect(parsed?.questions[0]?.source).toEqual({ question_id: q1Id, revision: 2 })
    expect(parsed?.questions[0]?.h5p_attribution).toEqual(sampleAttribution)
    expect(parsed?.questions[1]?.source).toEqual({ question_id: q2Id, revision: 1 })
  })

  it('routes saves through course_question_bank_action even with zero newly staged questions when links/pool exist', () => {
    const current = workspaceQuizSchema.parse(linkedQuizRaw).quiz as StaffQuiz
    const plan = buildQuizSavePlan(
      current,
      {
        published: false,
        pass_percent: 80,
        max_attempts: 4,
        pool: current.pool,
        questions: current.questions,
      },
      [],
    )
    expect(plan).toEqual({
      kind: 'bank',
      payload: {
        entries: [
          { question_id: q1Id, revision: 2 },
          { question_id: q2Id, revision: 1 },
        ],
        published: false,
        pass_percent: 80,
        max_attempts: 4,
        shuffle: false,
        draw_count: 1,
      },
    })
  })

  it('blocks saving a pooled quiz when an inline question is added or pool shrinks below draw_count + 1', () => {
    const current = workspaceQuizSchema.parse(linkedQuizRaw).quiz as StaffQuiz
    const inlinePlan = buildQuizSavePlan(
      current,
      {
        published: true,
        pass_percent: 75,
        max_attempts: 2,
        pool: current.pool,
        questions: [...current.questions, { prompt: 'Eigene Frage', options: ['X', 'Y'], correct: 0 }],
      },
      [],
    )
    expect(inlinePlan.kind).toBe('invalid_pool')

    const shrunkPlan = buildQuizSavePlan(
      current,
      {
        published: true,
        pass_percent: 75,
        max_attempts: 2,
        pool: current.pool,
        questions: [current.questions[0]!],
      },
      [],
    )
    expect(shrunkPlan.kind).toBe('invalid_pool')
  })

  it('omits draw_count when undefined and forwards it when set in configureCourseQuizWithBank', async () => {
    const session = { user: { id: 'u1' }, access_token: 'tok' } as Session
    const rpc = vi.fn(() => ({
      setHeader: () => ({
        abortSignal: async () => ({ data: { version: 4 }, error: null }),
      }),
    }))
    const client = {
      rpc,
      auth: { getSession: vi.fn(async () => ({ data: { session }, error: null })) },
    } as unknown as SupabaseClient
    const signal = new AbortController().signal

    await configureCourseQuizWithBank(
      client,
      session,
      {
        runId,
        expectedVersion: 3,
        payload: {
          entries: [{ question_id: q1Id, revision: 2 }],
          published: true,
          pass_percent: 70,
          max_attempts: 3,
          shuffle: false,
        },
      },
      signal,
    )
    const firstPayload = (rpc.mock.calls[0] as unknown as [string, { p_payload: Record<string, unknown> }])[1]
      .p_payload
    expect('draw_count' in firstPayload).toBe(false)

    await configureCourseQuizWithBank(
      client,
      session,
      {
        runId,
        expectedVersion: 3,
        payload: {
          entries: [
            { question_id: q1Id, revision: 2 },
            { question_id: q2Id, revision: 1 },
          ],
          published: true,
          pass_percent: 70,
          max_attempts: 3,
          shuffle: false,
          draw_count: 1,
        },
      },
      signal,
    )
    const secondPayload = (
      rpc.mock.calls[1] as unknown as [string, { p_payload: Record<string, unknown> }]
    )[1].p_payload
    expect(secondPayload.draw_count).toBe(1)
  })

  it('appends bank questions in CourseQuizEditor without wiping unsaved edits and preserves metadata on submit', async () => {
    const wrapper = mount(CourseQuizEditor, {
      props: {
        quiz: workspaceQuizSchema.parse(linkedQuizRaw).quiz as StaffQuiz,
        busy: false,
      },
    })

    const inputs = wrapper.findAll('input[type="number"]')
    await inputs[0]!.setValue('85')
    await inputs[1]!.setValue('4')

    await wrapper.setProps({
      appendQuestion: {
        seq: 1,
        question: {
          prompt: stagedBankQ3.content.prompt,
          options: [...stagedBankQ3.content.options],
          correct: stagedBankQ3.content.correct,
          source: { question_id: q3Id, revision: 4 },
          h5p_attribution: sampleAttribution,
        },
      },
    })
    await flushPromises()

    expect((wrapper.findAll('input[type="number"]')[0]!.element as HTMLInputElement).value).toBe('85')
    expect((wrapper.findAll('input[type="number"]')[1]!.element as HTMLInputElement).value).toBe('4')
    expect(wrapper.emitted('update:questionCount')?.at(-1)).toEqual([3])
    expect(wrapper.emitted('update:linkedIds')?.at(-1)).toEqual([[q1Id, q2Id, q3Id]])

    await wrapper.get('form').trigger('submit')
    await flushPromises()

    const saved = wrapper.emitted('save')?.[0]?.[0] as {
      pass_percent: number
      max_attempts: number
      pool?: { draw_count: number }
      questions: Array<{ source?: { question_id: string; revision: number }; h5p_attribution?: unknown }>
    }
    expect(saved.pass_percent).toBe(85)
    expect(saved.max_attempts).toBe(4)
    expect(saved.pool?.draw_count).toBe(1)
    expect(saved.questions.map((q) => q.source)).toEqual([
      { question_id: q1Id, revision: 2 },
      { question_id: q2Id, revision: 1 },
      { question_id: q3Id, revision: 4 },
    ])
    expect(saved.questions[0]?.h5p_attribution).toEqual(sampleAttribution)
    expect(saved.questions[2]?.h5p_attribution).toEqual(sampleAttribution)
    wrapper.unmount()
  })

  it('uses legacy quiz_config only when no bank links, attributions, or pool exist or are staged', () => {
    const plan = buildQuizSavePlan(
      null,
      {
        published: false,
        pass_percent: 70,
        max_attempts: 3,
        questions: [{ prompt: 'Inline', options: ['1', '2'], correct: 0 }],
      },
      [],
    )
    expect(plan).toEqual({ kind: 'legacy' })
  })
})
