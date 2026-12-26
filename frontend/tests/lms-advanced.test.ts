import { describe, expect, it, vi } from 'vitest'
import { createAdvancedLessonBlock } from '../app/lib/course-studio-rich'
import {
  buildLmsApiUrl,
  computeProgramProgress,
  createLocalQaStore,
  createScorm2004ApiBridge,
  evaluateDripUnlock,
  evaluateLessonProgress,
  fetchLessonProgress,
  filterAndSortQa,
  formatIso8601Duration,
  isRichBlockKind,
  normalizeScorm2004Cmi,
  parseIso8601DurationSeconds,
  saveLessonProgress,
  sendCmi5Statement,
  toggleQaUpvote,
  validateSafeVideoUrl,
  type CohortQaQuestion,
} from '../app/lib/lms-advanced'

const runId = '02cf61e1-98ab-41e0-b2ab-4bd33c59bc55'
const lessonId = '22222222-2222-4222-8222-222222222222'
const prereqId = '33333333-3333-4333-8333-333333333333'

describe('evaluateDripUnlock', () => {
  it('unlocks when no rule is defined', () => {
    expect(evaluateDripUnlock(undefined, { now: '2026-12-26' })).toMatchObject({
      unlocked: true,
      unlockOn: null,
      daysRemaining: 0,
      reason: 'open',
    })
  })

  it('locks until fixed unlock_at date and counts remaining days', () => {
    expect(evaluateDripUnlock({ unlock_at: '2027-01-02' }, { now: '2026-12-26' })).toEqual({
      unlocked: false,
      unlockOn: '2027-01-02',
      daysRemaining: 7,
      reason: 'date',
      prerequisiteLessonId: null,
    })
    expect(evaluateDripUnlock({ unlock_at: '2026-12-26' }, { now: '2026-12-26' }).unlocked).toBe(true)
  })

  it('applies days_after_enrolment and picks the later of fixed and offset dates', () => {
    expect(
      evaluateDripUnlock(
        { unlock_at: '2026-12-28', days_after_enrolment: 10 },
        { now: '2026-12-26', enrolledAt: '2026-12-20T09:00:00Z' },
      ),
    ).toEqual({
      unlocked: false,
      unlockOn: '2026-12-30',
      daysRemaining: 4,
      reason: 'enrolment_offset',
      prerequisiteLessonId: null,
    })
  })

  it('checks prerequisite_lesson_id case-insensitively', () => {
    const rule = { prerequisite_lesson_id: prereqId }
    expect(evaluateDripUnlock(rule, { now: '2026-12-26', completedLessonIds: [] })).toMatchObject({
      unlocked: false,
      reason: 'prerequisite',
      prerequisiteLessonId: prereqId,
    })
    expect(
      evaluateDripUnlock(rule, { now: '2026-12-26', completedLessonIds: [prereqId.toUpperCase()] }),
    ).toMatchObject({ unlocked: true, reason: 'open' })
  })
})

describe('evaluateLessonProgress', () => {
  it('auto-completes at >= 90% and stays incomplete at 89%', () => {
    const at89 = evaluateLessonProgress({
      course_run_id: runId,
      lesson_id: lessonId,
      position_secs: 89,
      duration_secs: 100,
    })
    expect(at89.watched_percent).toBe(89)
    expect(at89.watch_ratio).toBeCloseTo(0.89)
    expect(at89.auto_completed).toBe(false)

    const at90 = evaluateLessonProgress({
      course_run_id: runId,
      lesson_id: lessonId,
      position_secs: 90,
      duration_secs: 100,
    })
    expect(at90.watched_percent).toBe(90)
    expect(at90.auto_completed).toBe(true)
  })

  it('clamps position, watch ratio, and playback rate safely', () => {
    const clamped = evaluateLessonProgress({
      course_run_id: runId,
      lesson_id: lessonId,
      position_secs: 500,
      duration_secs: 200,
      playback_rate_hundredths: 999,
    })
    expect(clamped.position_secs).toBe(200)
    expect(clamped.watch_ratio).toBe(1)
    expect(clamped.watched_percent).toBe(100)
    expect(clamped.auto_completed).toBe(true)
    expect(clamped.playback_rate_hundredths).toBe(400)

    const negative = evaluateLessonProgress({
      course_run_id: runId,
      lesson_id: lessonId,
      position_secs: -15,
      duration_secs: 100,
      playback_rate_hundredths: 5,
    })
    expect(negative.position_secs).toBe(0)
    expect(negative.playback_rate_hundredths).toBe(25)
  })
})

describe('ISO-8601 durations and SCORM 2004 runtime bridge', () => {
  it('parses and formats SCORM 2004 durations accurately', () => {
    expect(parseIso8601DurationSeconds('PT0S')).toBe(0)
    expect(parseIso8601DurationSeconds('PT1H2M3.45S')).toBeCloseTo(3723.45)
    expect(parseIso8601DurationSeconds('PT15M')).toBe(900)
    expect(parseIso8601DurationSeconds('P2D')).toBe(172_800)
    expect(parseIso8601DurationSeconds('P1W')).toBe(604_800)
    expect(parseIso8601DurationSeconds('')).toBeNull()
    expect(parseIso8601DurationSeconds('P')).toBeNull()
    expect(parseIso8601DurationSeconds('PT')).toBeNull()
    expect(parseIso8601DurationSeconds('P1WT1H')).toBeNull()
    expect(parseIso8601DurationSeconds('PT1M2H')).toBeNull()
    expect(parseIso8601DurationSeconds('-PT5S')).toBeNull()

    expect(formatIso8601Duration(0)).toBe('PT0S')
    expect(formatIso8601Duration(3723.45)).toBe('PT1H2M3.45S')
    expect(formatIso8601Duration(90.5)).toBe('PT1M30.5S')
    expect(formatIso8601Duration(-10)).toBe('PT0S')
  })

  it('normalizes SCORM 2004 CMI fields and enforces bounds', () => {
    const normalized = normalizeScorm2004Cmi({
      completion_status: 'not_attempted' as 'not attempted',
      success_status: 'invalid' as 'unknown',
      score_scaled: 2.5,
      score_raw: 85,
      score_min: 100,
      score_max: 50,
      progress_measure: -0.2,
      session_time: 'PT2M30S',
      total_time: 'bad',
      location: 'a'.repeat(1200),
      suspend_data: 'x'.repeat(70_000),
      exit: 'suspend',
    })
    expect(normalized.completion_status).toBe('not attempted')
    expect(normalized.success_status).toBe('unknown')
    expect(normalized.score_scaled).toBe(1)
    expect(normalized.score_min).toBeNull()
    expect(normalized.score_max).toBeNull()
    expect(normalized.progress_measure).toBe(0)
    expect(normalized.session_time).toBe('PT2M30S')
    expect(normalized.total_time).toBe('PT0S')
    expect(normalized.location.length).toBe(1000)
    expect(new TextEncoder().encode(normalized.suspend_data).length).toBe(65_536)
    expect(normalized.exit).toBe('suspend')
  })

  it('supports IEEE 1484.11.2 lifecycle and commit callbacks in createScorm2004ApiBridge', () => {
    const commits: Array<{ location: string; total_time: string; completion_status: string }> = []
    const api = createScorm2004ApiBridge({ total_time: 'PT10S' }, (cmi) => commits.push(cmi))

    expect(api.GetValue('cmi.location')).toBe('')
    expect(api.GetLastError()).toBe('122')
    expect(api.Commit('')).toBe('false')
    expect(api.GetLastError()).toBe('142')

    expect(api.Initialize('')).toBe('true')
    expect(api.SetValue('cmi.total_time', 'PT99S')).toBe('false')
    expect(api.GetLastError()).toBe('404')
    expect(api.SetValue('cmi.unknown_field', 'x')).toBe('false')
    expect(api.GetLastError()).toBe('401')
    expect(api.SetValue('cmi.completion_status', 'completed')).toBe('true')
    expect(api.SetValue('cmi.location', 'slide-4')).toBe('true')
    expect(api.SetValue('cmi.session_time', 'PT20S')).toBe('true')
    expect(api.GetValue('cmi.location')).toBe('slide-4')
    expect(api.Commit('')).toBe('true')
    expect(commits).toHaveLength(1)
    expect(api.Terminate('')).toBe('true')
    expect(commits).toHaveLength(2)
    expect(commits[1]?.total_time).toBe('PT30S')
    expect(api.GetErrorString('404')).toContain('Read Only')
    expect(api.GetDiagnostic('401')).toContain('Undefined')
  })
})

describe('validateSafeVideoUrl and rich block helpers', () => {
  it('accepts safe HTTPS, localhost HTTP, and relative paths and rejects unsafe URLs', () => {
    expect(validateSafeVideoUrl('https://cdn.example.org/videos/intro.mp4')).toBe(
      'https://cdn.example.org/videos/intro.mp4',
    )
    expect(validateSafeVideoUrl('http://localhost:8080/video.mp4')).toBe('http://localhost:8080/video.mp4')
    expect(validateSafeVideoUrl('/media/lessons/1.mp4')).toBe('/media/lessons/1.mp4')

    expect(validateSafeVideoUrl('javascript:alert(1)')).toBeNull()
    expect(validateSafeVideoUrl('data:video/mp4;base64,AA==')).toBeNull()
    expect(validateSafeVideoUrl('//evil.example/video.mp4')).toBeNull()
    expect(validateSafeVideoUrl('http://remote.example/video.mp4')).toBeNull()
    expect(validateSafeVideoUrl('https://user:pass@cdn.example.org/a.mp4')).toBeNull()
    expect(validateSafeVideoUrl('/media/../secret.mp4')).toBeNull()
    expect(validateSafeVideoUrl('https://cdn.example.org/%2e%2e/secret.mp4')).toBeNull()
    expect(validateSafeVideoUrl('https://cdn.example.org/a\\b.mp4')).toBeNull()
  })

  it('recognizes extended rich block kinds and creates defaults', () => {
    expect(isRichBlockKind('video')).toBe(true)
    expect(isRichBlockKind('callout')).toBe(true)
    expect(isRichBlockKind('unknown')).toBe(false)
    expect(createAdvancedLessonBlock('video')).toMatchObject({
      kind: 'video',
      url: '',
      duration_seconds: null,
    })
    expect(createAdvancedLessonBlock('callout')).toMatchObject({ kind: 'callout', title: 'Hervorhebung' })
  })
})

describe('portal-api clients, program progress, and Q&A helpers', () => {
  it('calls /functions/v1/portal-api/v1 endpoints with bearer auth and handles 404', async () => {
    expect(buildLmsApiUrl('https://portal.example.org', 'lesson_progress').pathname).toBe(
      '/functions/v1/portal-api/v1/lesson_progress',
    )
    const mockFetch = vi.fn<typeof fetch>()
    mockFetch.mockResolvedValueOnce(new Response(null, { status: 404 }))
    expect(
      await fetchLessonProgress(
        { baseUrl: 'https://portal.example.org', accessToken: 'tok', fetchImpl: mockFetch },
        { courseRunId: runId, lessonId },
      ),
    ).toBeNull()

    mockFetch.mockResolvedValueOnce(new Response('{}', { status: 200 }))
    const saved = await saveLessonProgress(
      { baseUrl: 'https://portal.example.org', accessToken: 'tok', fetchImpl: mockFetch },
      { course_run_id: runId, lesson_id: lessonId, position_secs: 95, duration_secs: 100 },
    )
    expect(saved.auto_completed).toBe(true)
    expect(mockFetch.mock.calls[1]?.[0]).toContain('/functions/v1/portal-api/v1/lesson_progress')

    mockFetch.mockResolvedValueOnce(new Response('{}', { status: 201 }))
    await sendCmi5Statement(
      { baseUrl: 'https://portal.example.org', accessToken: 'tok', fetchImpl: mockFetch },
      {
        actor_id: 'learner-1',
        verb_iri: 'http://adlnet.gov/expapi/verbs/completed',
        activity_id: 'https://portal.example.org/au/1',
        registration: runId,
      },
    )
    expect(mockFetch.mock.calls[2]?.[0]).toContain('/functions/v1/portal-api/v1/cmi5_statements')
  })

  it('computes learning program progress excluding archived entries', () => {
    expect(computeProgramProgress([])).toEqual({
      totalPrograms: 0,
      activePrograms: 0,
      completedPrograms: 0,
      totalCourses: 0,
      completedCourses: 0,
      overallPercent: 0,
    })
    expect(
      computeProgramProgress([
        { id: '1', title: 'A', courseCount: 4, completedCourses: 4 },
        { id: '2', title: 'B', courseCount: 4, completedCourses: 1 },
        { id: '3', title: 'C', courseCount: 10, completedCourses: 0, archived: true },
      ]),
    ).toEqual({
      totalPrograms: 3,
      activePrograms: 2,
      completedPrograms: 1,
      totalCourses: 8,
      completedCourses: 5,
      overallPercent: 62,
    })
  })

  it('filters, sorts, toggles upvotes, and scopes Q&A storage keys', () => {
    const sample: CohortQaQuestion[] = [
      {
        id: 'q1',
        author: 'Anna',
        title: 'SCORM Export',
        body: 'Wie exportiere ich?',
        createdAt: '2026-12-20T10:00:00Z',
        votes: 2,
        votedByMe: false,
        replies: [
          {
            id: 'r1',
            author: 'Coach',
            isInstructor: true,
            body: 'Via Paket',
            createdAt: '2026-12-20T11:00:00Z',
          },
        ],
      },
      {
        id: 'q2',
        author: 'Ben',
        title: 'Video Streaming',
        body: 'Funktioniert Seeking?',
        createdAt: '2026-12-22T10:00:00Z',
        votes: 5,
        votedByMe: false,
        replies: [],
      },
    ]
    expect(filterAndSortQa(sample, '', 'open', 'recent').map((q) => q.id)).toEqual(['q2'])
    expect(filterAndSortQa(sample, '', 'answered', 'recent').map((q) => q.id)).toEqual(['q1'])
    expect(filterAndSortQa(sample, '', 'all', 'votes').map((q) => q.id)).toEqual(['q2', 'q1'])
    expect(filterAndSortQa(sample, '', 'all', 'unanswered').map((q) => q.id)).toEqual(['q2', 'q1'])
    expect(filterAndSortQa(sample, 'paket', 'all', 'recent').map((q) => q.id)).toEqual(['q1'])

    const up = toggleQaUpvote(sample, 'q1')
    expect(up[0]?.votes).toBe(3)
    expect(up[0]?.votedByMe).toBe(true)
    const down = toggleQaUpvote(up, 'q1')
    expect(down[0]?.votes).toBe(2)
    expect(down[0]?.votedByMe).toBe(false)

    expect(createLocalQaStore('', 'u1').load()).toEqual([])
  })
})
