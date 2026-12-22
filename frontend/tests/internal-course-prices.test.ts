import { describe, expect, it } from 'vitest'
import {
  matchInternalCourses,
  parsePeriodsInput,
  parsePeriodsJson,
  type InternalCourseItem,
} from '../app/lib/internal-course-prices'

describe('internal course prices', () => {
  it('parses standard English and German JSON period arrays', () => {
    const parsed = parsePeriodsJson(
      JSON.stringify([
        { from: '2026-01-01', to: '2026-06-30', amount: 1800 },
        { von: '2026-07-01', bis: '2026-12-31', kundenpreis: '1950,50' },
      ]),
    )
    expect(parsed.error).toBeUndefined()
    expect(parsed.periods).toEqual([
      { from: '2026-01-01', to: '2026-06-30', amount: 1800 },
      { from: '2026-07-01', to: '2026-12-31', amount: 1950.5 },
    ])
  })

  it('rejects invalid JSON, inverted ranges, and non-positive amounts', () => {
    expect(parsePeriodsJson('not json').error).toBeTruthy()
    expect(parsePeriodsJson('[{"from":"2026-08-01","to":"2026-07-01","amount":100}]').error).toBeTruthy()
    expect(parsePeriodsJson('[{"from":"2026-01-01","to":"2026-02-01","amount":0}]').error).toBeTruthy()
    expect(
      parsePeriodsInput([{ id: '1', from: '2026-02-01', to: '2026-01-01', amount: '100' }]).error,
    ).toBeTruthy()
  })

  it('matches courses by earliest session date while protecting existing differing prices', () => {
    const courses: InternalCourseItem[] = [
      {
        jobId: '00000000-0000-4000-8000-000000000001',
        title: 'Security+ Q1',
        firstSessionAt: '2026-03-10T08:00:00Z',
        existingAmount: null,
        currency: 'EUR',
      },
      {
        jobId: '00000000-0000-4000-8000-000000000002',
        title: 'Security+ Geschützt',
        firstSessionAt: '2026-04-15T08:00:00Z',
        existingAmount: 2100,
        currency: 'EUR',
      },
      {
        jobId: '00000000-0000-4000-8000-000000000003',
        title: 'Security+ Gleich',
        firstSessionAt: '2026-05-01T08:00:00Z',
        existingAmount: 1800,
        currency: 'EUR',
      },
      {
        jobId: '00000000-0000-4000-8000-000000000004',
        title: 'Ohne Zeitraum',
        firstSessionAt: '2027-01-10T08:00:00Z',
        existingAmount: null,
        currency: 'EUR',
      },
    ]

    const result = matchInternalCourses(courses, [{ from: '2026-01-01', to: '2026-06-30', amount: 1800 }])
    expect(result.changes).toEqual([
      {
        job_id: '00000000-0000-4000-8000-000000000001',
        amount: 1800,
        expected: null,
      },
    ])
    expect(Object.keys(result.changes[0]!)).toEqual(['job_id', 'amount', 'expected'])
    expect(result.protectedCount).toBe(1)
    expect(result.unmatchedCount).toBe(1)
  })
})
