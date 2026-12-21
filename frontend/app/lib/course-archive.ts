import {
  academyCourseArchivePage,
  academyCourseArchiveRequest,
  courseBulkArchiveRequest,
  courseBulkArchiveResult,
  type CourseBulkArchiveItem,
} from '../../shared/courses/course-bulk-archive-schema'
import type { CourseSummary } from './course-library'
import type { TemplateContext } from './template-library'
import { courseRpc } from './course-request'

export function archiveRows(
  rows: CourseSummary[],
  archived: boolean,
  offset: number,
): CourseBulkArchiveItem[] {
  return rows
    .filter((row) => !!row.archived_at === archived)
    .slice(offset, offset + 50)
    .map((row) => ({
      id: row.id,
      published: row.published,
      organisation_id: row.organisation_id ?? null,
      archived_at: row.archived_at,
      title: row.course_template_summary?.title || 'Kurs',
      organisation_name: row.organisations?.name ?? '',
      time_zone: row.time_zone ?? 'UTC',
      starts_at: row.course_sessions[0]?.starts_at ?? null,
    }))
}
export async function archivePage(
  ctx: TemplateContext,
  archived: boolean,
  offset: number,
  rows?: CourseSummary[],
) {
  if (rows)
    return {
      items: archiveRows(rows, archived, offset),
      has_more: rows.filter((row) => !!row.archived_at === archived).length > offset + 50,
    }
  const page = academyCourseArchivePage.parse(
    await courseRpc(
      ctx,
      'academy_course_archive_runs',
      academyCourseArchiveRequest.parse({ p_archived: archived, p_offset: offset }),
    ),
  )
  if (
    page.items.some((item) => !!item.archived_at !== archived) ||
    new Set(page.items.map((row) => row.id)).size !== page.items.length
  )
    throw new Error('archive_scope')
  return page
}
export function archivePayload(items: CourseBulkArchiveItem[], archive: boolean) {
  if (
    new Set(items.map((item) => item.id)).size !== items.length ||
    items.some((item) => !!item.archived_at === archive)
  )
    throw new Error('archive_state')
  return courseBulkArchiveRequest.parse({
    p_archive: archive,
    p_items: items.map(({ id, published, archived_at, organisation_id }) => ({
      id,
      published,
      archived_at,
      organisation_id,
    })),
  })
}
export async function applyArchive(ctx: TemplateContext, items: CourseBulkArchiveItem[], archive: boolean) {
  const result = courseBulkArchiveResult.parse(
    await courseRpc(ctx, 'archive_course_runs', archivePayload(items, archive)),
  )
  if (result !== items.length) throw new Error('archive_receipt')
}
