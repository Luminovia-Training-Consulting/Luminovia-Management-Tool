import { readCourseJsonBatch, type CourseJsonBatchEntry } from '../../shared/courses/course-json-batch'
import { exchangeError, type ExchangeDiagnostic } from './exchange-errors'
export type ReviewEntry =
  | Exclude<CourseJsonBatchEntry, { status: 'invalid' }>
  | {
      key: string
      name: string
      status: 'invalid'
      diagnostic: ExchangeDiagnostic
    }
export type ReadResult = { entries: ReviewEntry[] } | { failure: ExchangeDiagnostic }
export async function inspectPackages(files: File[], signal?: AbortSignal): Promise<ReadResult> {
  try {
    const entries = await readCourseJsonBatch(files, signal)
    return {
      entries: entries.map((row) =>
        row.status === 'invalid'
          ? {
              key: row.key,
              name: row.name,
              status: 'invalid',
              diagnostic: exchangeError(row.error, 'read'),
            }
          : row,
      ),
    }
  } catch (e) {
    signal?.throwIfAborted()
    return { failure: exchangeError(e, 'read') }
  }
}
