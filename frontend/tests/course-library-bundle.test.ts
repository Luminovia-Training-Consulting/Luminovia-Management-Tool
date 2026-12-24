import { describe, expect, it } from 'vitest'
import { coursePage, courseRequest, extractBundledReadiness } from '../app/lib/course-library'

const actor = 'be672220-50b6-404b-9710-df92d2e8c95c'
const runWithReadiness = '045360e7-cb22-42d2-8d55-11fc4d8745f3'
const runWithNullReadiness = '145360e7-cb22-42d2-8d55-11fc4d8745f3'
const runWithoutReadiness = '245360e7-cb22-42d2-8d55-11fc4d8745f3'
const archivedRun = '345360e7-cb22-42d2-8d55-11fc4d8745f3'

function baseRun(id: string, createdAt: string, archivedAt: string | null = null) {
  return {
    id,
    created_at: createdAt,
    archived_at: archivedAt,
    published: true,
    time_zone: 'Europe/Berlin',
    delivery_type: 'online' as const,
    venue: null,
    teaching_language: 'de',
    organisations: { name: 'Alpha GmbH' },
    course_sessions: [],
    jobs: [],
    course_template_summary: { title: 'TypeScript', description: null, exam_required: false },
  }
}

describe('course_library bundled readiness', () => {
  it('includes include_readiness only when requested on courseRequest', () => {
    expect(courseRequest(actor, undefined, true)).not.toHaveProperty('include_readiness')
    expect(courseRequest(actor, undefined, true, true)).toMatchObject({
      p_lookup: 'runs',
      actor,
      assignments: true,
      include_readiness: true,
    })
    expect(courseRequest(actor, undefined, true, false)).toMatchObject({
      include_readiness: false,
    })
  })

  it('extracts bundled readiness and skips fallback calls when readiness key is present', () => {
    const readiness = {
      id: runWithReadiness,
      title: 'TypeScript',
      percentage: 75,
      completed_count: 3,
      applicable_count: 4,
    }
    const page = coursePage([
      { ...baseRun(runWithReadiness, '2026-04-04T10:00:00Z'), readiness },
      { ...baseRun(runWithNullReadiness, '2026-04-03T10:00:00Z'), readiness: null },
      baseRun(archivedRun, '2026-04-02T10:00:00Z', '2026-04-02T11:00:00Z'),
    ])
    expect('readiness' in page[0]!).toBe(true)
    expect('readiness' in page[1]!).toBe(true)
    expect(page[1]?.readiness).toBeNull()

    const extracted = extractBundledReadiness(page)
    expect(extracted.bundled.get(runWithReadiness)).toEqual(readiness)
    expect(extracted.clearedIds).toEqual([runWithNullReadiness])
    expect(extracted.missingIds).toEqual([])
  })

  it('detects rows without readiness key so callers fall back to course_card_readiness', () => {
    const readiness = {
      id: runWithReadiness,
      title: 'TypeScript',
      percentage: 100,
      completed_count: 4,
      applicable_count: 4,
    }
    const page = coursePage([
      { ...baseRun(runWithReadiness, '2026-04-04T10:00:00Z'), readiness },
      baseRun(runWithoutReadiness, '2026-04-03T10:00:00Z'),
    ])
    expect('readiness' in page[1]!).toBe(false)

    const extracted = extractBundledReadiness(page)
    expect(extracted.bundled.size).toBe(1)
    expect(extracted.clearedIds).toEqual([])
    expect(extracted.missingIds).toEqual([runWithoutReadiness])
  })
})
