import { describe, expect, it, vi } from 'vitest'
import {
  applyCourseJsonBatch,
  createCourseJsonBatchPlan,
  readCourseJsonBatch,
  type CourseJsonBatchAttempt,
} from '../shared/courses/course-json-batch'
import { courseJsonExample } from '../shared/courses/course-json-package'
import {
  courseJsonContext,
  courseJsonUploadFailure,
  temporaryUploadFailure,
} from '../shared/courses/course-json-context'

async function attempts() {
  const first = courseJsonExample('course')
  const second = structuredClone(first)
  second.course.title += ' 2'
  const entries = await readCourseJsonBatch(
    [first, second].map((data, i) => new File([JSON.stringify(data)], 'course-' + i + '.json')),
  )
  const ready = entries.filter((entry) => entry.status === 'ready')
  expect(ready).toHaveLength(2)
  return createCourseJsonBatchPlan(
    ready.map((entry) => ({
      entry,
      organisationId: crypto.randomUUID(),
      publish: false,
      assign: false,
    })),
    crypto.randomUUID(),
  )
}

describe('course import upload retries', () => {
  it('retries a browser connection failure with the same request identity', async () => {
    const plan = await attempts()
    const identities: string[] = []
    const importer = vi.fn(async (attempt: CourseJsonBatchAttempt) => {
      identities.push(attempt.requestId)
      if (identities.length === 1) courseJsonUploadFailure(new TypeError('Failed to fetch'))
      return 'saved'
    })
    const result = await applyCourseJsonBatch(plan, importer)
    expect(result.map((row) => row.status)).toEqual(['imported', 'imported'])
    expect(importer).toHaveBeenCalledTimes(3)
    expect(identities[0]).toBe(identities[1])
  })

  it('pauses the batch after a repeated upload timeout', async () => {
    vi.useFakeTimers()
    try {
      const plan = await attempts()
      const importer = vi.fn(async () => courseJsonUploadFailure(new DOMException('timeout', 'TimeoutError')))
      const promise = applyCourseJsonBatch(plan, importer)
      await vi.runAllTimersAsync()
      const result = await promise
      expect(importer).toHaveBeenCalledTimes(4)
      expect(result.map((row) => row.status)).toEqual(['failed'])
      const failed = result[0]
      if (failed?.status !== 'failed') throw new Error('Expected failed upload')
      expect(courseJsonContext(failed.error).step).toBe('upload')
      expect(temporaryUploadFailure(failed.error)).toBe(true)
    } finally {
      vi.useRealTimers()
    }
  })

  it('retries HTTP 429 upload_busy failures with the same request identity', async () => {
    const plan = await attempts()
    const identities: string[] = []
    const importer = vi.fn(async (attempt: CourseJsonBatchAttempt) => {
      identities.push(attempt.requestId)
      if (identities.length === 1) courseJsonUploadFailure(new Error('HTTP 429'))
      return 'saved'
    })
    const result = await applyCourseJsonBatch(plan, importer, { retryDelaysMs: [0, 0, 0] })
    expect(result.map((row) => row.status)).toEqual(['imported', 'imported'])
    expect(importer).toHaveBeenCalledTimes(3)
    expect(identities[0]).toBe(identities[1])
    try {
      courseJsonUploadFailure(new Error('HTTP 429'))
    } catch (error) {
      expect(courseJsonContext(error).status).toBe(429)
      expect(temporaryUploadFailure(error)).toBe(true)
    }
  })

  it('preserves cancellation and does not retry ordinary validation errors', () => {
    const controller = new AbortController()
    controller.abort(new Error('cancelled'))
    expect(() => courseJsonUploadFailure(new TypeError('Failed to fetch'), controller.signal)).toThrow(
      'cancelled',
    )
    const invalid = new Error('file_type')
    try {
      courseJsonUploadFailure(invalid)
    } catch (error) {
      expect(error).toBe(invalid)
      expect(temporaryUploadFailure(error)).toBe(false)
    }
  })
})
