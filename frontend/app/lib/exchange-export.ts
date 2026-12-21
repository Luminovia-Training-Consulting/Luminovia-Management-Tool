import { z } from 'zod'
import { exchangeRpc, type ExchangeContext } from './course-exchange'
import { readCourseResource, readDocument } from './document-download'
import {
  courseJsonExportResponseSchema,
  courseJsonPackageSchema,
  maximumCourseJsonPackageBytes,
} from '../../shared/courses/course-json-package'
import { exportMaterials } from '../../shared/courses/export-materials'
import { readTemplates, templateLimit, templateName } from './template-library'
import { coursePage, coursePageSize, courseRequest, courseTitle, type CourseCursor } from './course-library'
import { readBoard } from './job-board'

export type SourceKind = 'template' | 'run' | 'job'
export type ExportSelection = {
  kind: SourceKind
  id: string
  materials: boolean
  budget: boolean
  assignee: boolean
}
export type ExportCursor = CourseCursor | string
export async function exportChoices(ctx: ExchangeContext, kind: SourceKind, after?: ExportCursor) {
  if (kind === 'template') {
    const page = await readTemplates(ctx, typeof after === 'string' ? after : undefined)
    return {
      options: page.map((row) => ({ id: row.id, label: templateName(row) })),
      next: page.length === templateLimit ? page.at(-1)?.id : undefined,
    }
  }
  if (kind === 'job') {
    const jobs = await readBoard(ctx)
    return {
      options: jobs.map((row) => ({ id: row.id, label: row.title })),
      next: undefined,
    }
  }
  const cursor = typeof after === 'object' ? after : undefined
  const page = coursePage(
    await exchangeRpc(ctx, 'course_library', courseRequest(ctx.session.user.id, cursor)),
    cursor,
  )
  const last = page.at(-1)
  return {
    options: page.map((row) => ({ id: row.id, label: courseTitle(row) })),
    next: page.length === coursePageSize && last ? { id: last.id, created_at: last.created_at } : undefined,
  }
}
export async function portableExport(ctx: ExchangeContext, selection: ExportSelection) {
  const id = z.uuid().parse(selection.id)
  const raw = await exchangeRpc(ctx, 'course_json_export', {
    p_template_id: selection.kind === 'template' ? id : null,
    p_run_id: selection.kind === 'run' ? id : null,
    p_job_id: selection.kind === 'job' ? id : null,
    p_include_budget: selection.budget,
    p_include_materials: selection.materials,
    p_include_assignee: selection.assignee,
  })
  const { materials: manifest = [], ...course } = courseJsonExportResponseSchema.parse(raw)
  const { materials } = await exportMaterials(
    manifest,
    selection.materials,
    (source) =>
      source.kind === 'document'
        ? readDocument({ ...ctx, documentId: source.id, expectedVersionId: source.versionId })
        : readCourseResource({ ...ctx, resourceId: source.id, name: source.name, sha256: source.sha256 }),
    ctx.signal,
  )
  const output = courseJsonPackageSchema.parse({ ...course, materials })
  ctx.signal.throwIfAborted()
  const filename = (output.offer?.title ?? output.course.title)
    .replace(/[\\/:*?"<>|\p{Cc}\u202a-\u202e\u2066-\u2069]/gu, '-')
    .trim()
    .slice(0, 100)
  return { filename: (filename || 'luminovia-kurs') + '.json', output }
}
export function saveJson(value: unknown, filename: string) {
  const file = new Blob([JSON.stringify(value, null, 2)], {
    type: 'application/json',
  })
  if (file.size > maximumCourseJsonPackageBytes) throw new Error('course_json_material_limit')
  const element = document.createElement('a')
  element.href = URL.createObjectURL(file)
  element.download = filename
  try {
    element.click()
  } finally {
    setTimeout(() => URL.revokeObjectURL(element.href), 60_000)
  }
}
