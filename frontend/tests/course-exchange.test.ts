import { describe, expect, it } from 'vitest'
import { localReview, matchReview, reviewedAction } from '../app/lib/exchange-review'
import { exchangeError } from '../app/lib/exchange-errors'
import { inspectPackages } from '../app/lib/exchange-inspect'
import { courseJsonExample, courseJsonSha256 } from '../shared/courses/course-json-package'
import { prepareCourseJsonImport } from '../shared/courses/prepare'
import { exportMaterials } from '../shared/courses/export-materials'
import { createCourseJsonBatchPlan } from '../shared/courses/course-json-batch'
const actor = '86027c97-4536-4518-878d-37aaf37a3c30'
const company = '4feb9bf8-a954-4a56-886a-2862c55de1b9'
const staff = { scope: 'staff', offers: true, companies: [{ id: company, name: 'Company' }] } as const
describe('nuxt course import and durable file references', () => {
  it('uses the pinned document for a staff import and strips internal IDs on export', async () => {
    const bytes = new TextEncoder().encode('abc')
    const item = {
      id: actor,
      version_id: company,
      category: 'material',
      audience: 'staff',
      name: 'handout.txt',
      size_bytes: bytes.length,
      sha256: await courseJsonSha256(bytes),
    } as const
    const { materials, size } = await exportMaterials([item], true, async (source) => {
      expect(source).toEqual({ kind: 'document', id: actor, versionId: company })
      return new Blob([bytes], { type: 'application/octet-stream' })
    })
    expect(size).toBe(3)
    expect(materials[0]).toMatchObject({ audience: 'staff', mime_type: 'text/plain', content_base64: 'YWJj' })
    expect(materials[0]).not.toHaveProperty('version_id')
    expect(materials[0]).not.toHaveProperty('id')
    const download = async () => new Blob(['xyz'])
    await expect(exportMaterials([item], true, download)).rejects.toThrow('course_json_material_changed')
    await expect(exportMaterials([item], false, download)).rejects.toThrow('course_json_material_changed')
    await expect(exportMaterials([item], true, download, undefined, 2)).rejects.toThrow(
      'course_json_material_limit',
    )
    await expect(
      exportMaterials([{ ...item, version_id: undefined }], true, async (source) => {
        expect(source.kind).toBe('resource')
        return new Blob([bytes], { type: 'text/plain' })
      }),
    ).resolves.toEqual({ materials, size })
  })
  it('refuses writes when another attachment is corrupt and keeps the file number', async () => {
    const p = structuredClone(courseJsonExample('course'))
    const item = {
      category: 'material',
      name: 'test.txt',
      mime_type: 'text/plain',
      content_base64: 'YWJj',
      size_bytes: 3,
      sha256: await courseJsonSha256(new TextEncoder().encode('abc')),
      audience: 'staff',
    } as const
    p.materials = [item, { ...item, sha256: 'f'.repeat(64) }]
    let calls = 0
    const cmd = () =>
      prepareCourseJsonImport(
        { packageData: p, organisationId: company, requestId: actor, publish: false, assign: false },
        async () => {
          calls++
          return actor
        },
      )
    await expect(cmd().catch(exchangeError)).resolves.toMatchObject({
      material: 2,
      code: 'COURSE_JSON_MATERIAL_CHANGED',
    })
    expect(calls).toBe(0)
  })
  it('skips embedded PDF attachments during prepare and lists them separately in review', async () => {
    const p = structuredClone(courseJsonExample('course'))
    const pdf = {
      category: 'material' as const,
      name: 'syllabus.pdf',
      mime_type: 'application/pdf' as const,
      content_base64: Buffer.from('%PDF-1.4\n%%EOF').toString('base64'),
      size_bytes: 14,
      sha256: '0'.repeat(64),
      audience: 'staff' as const,
    }
    const txt = {
      category: 'material' as const,
      name: 'notes.txt',
      mime_type: 'text/plain' as const,
      content_base64: 'YWJj',
      size_bytes: 3,
      sha256: await courseJsonSha256(new TextEncoder().encode('abc')),
      audience: 'staff' as const,
    }
    p.materials = [pdf, txt]
    const uploaded: string[] = []
    const prepared = await prepareCourseJsonImport(
      { packageData: p, organisationId: company, requestId: actor, publish: false, assign: false },
      async (item) => {
        uploaded.push(item.name)
        return actor
      },
    )
    expect(uploaded).toEqual(['notes.txt'])
    expect(prepared.p_payload.materials).toHaveLength(1)
    const pdfOnly = { ...p, materials: [pdf] }
    const pdfPrepared = await prepareCourseJsonImport(
      { packageData: pdfOnly, organisationId: company, requestId: actor, publish: false, assign: false },
      async () => {
        throw new Error('should_not_upload_pdf')
      },
    )
    expect(pdfPrepared.p_payload.materials).toEqual([])
    const read = await inspectPackages([new File([JSON.stringify(p)], 'mixed.json')])
    if (!('entries' in read)) throw new Error('invalid fixture')
    const review = localReview(read.entries, { ...staff, companies: [...staff.companies] }, company)
    expect(review.rows[0]?.attachments).toEqual(['notes.txt'])
    expect(review.rows[0]?.skippedPdfs).toEqual(['syllabus.pdf'])
  })
  it('keeps duplicates opt-in and does not lose the reviewed company or request on retries', async () => {
    const p = structuredClone(courseJsonExample('course'))
    const file = new File([JSON.stringify(p)], 'course.json')
    const read = await inspectPackages([file, file])
    if (!('entries' in read)) throw new Error('invalid fixture')
    const review = localReview(read.entries, { ...staff, companies: [...staff.companies] }, company)
    const first = review.groups[0]!
    const rows = matchReview(review, {
      [first.candidates[0]!.key]: [{ id: actor, label: 'Similar', kind: 'course_run' }],
    })
    expect(rows[1]?.issue?.code).toBe('DUPLICATE_FILE')
    const row = rows[0]!
    const input = review.inputs.get(row.key)!
    expect(() => reviewedAction(row, input, company, 'staff', 'draft', false)).toThrow(
      'course_json_existing_match',
    )
    const selected = reviewedAction(row, input, company, 'staff', 'draft', true)
    expect(selected.createCopy).toBe(true)
    const alternate = { ...selected, createCopy: false }
    const [a] = await createCourseJsonBatchPlan([alternate], actor)
    const [b] = await createCourseJsonBatchPlan([alternate], actor)
    expect(a?.requestId).toBe(b?.requestId)
    expect(a?.organisationId).toBe(company)
  })
  it('reports the affected JSON field without echoing private input', async () => {
    const read = await inspectPackages([new File(['{"format":"private-value"}'], 'test.json')])
    expect(JSON.stringify(read)).not.toContain('private-value')
    expect(read).toMatchObject({ entries: [{ status: 'invalid', diagnostic: { path: 'format' } }] })
  })
  it('identifies permission and delivery failures, retaining status and code', () => {
    expect(
      exchangeError({
        code: '42501',
        status: 403,
        details: 'course_json_material',
        message: 'Insufficient privileges',
      }),
    ).toMatchObject({ code: '42501', status: 403 })
    expect(
      exchangeError({ code: '22023', message: 'course_json_delivery_meeting_required' }).message,
    ).toContain('Besprechungslink')
  })
})
