import { describe, expect, it, vi } from 'vitest'
import { localReview, matchReview, reviewedAction } from '../app/lib/exchange-review'
import { exchangeError } from '../app/lib/exchange-errors'
import { inspectPackages } from '../app/lib/exchange-inspect'
import { reviewDestination, type ExchangeContext } from '../app/lib/course-exchange'
import { courseJsonExample, courseJsonSha256 } from '../shared/courses/course-json-package'
import { courseJsonFailure, temporaryRpcFailure } from '../shared/courses/course-json-context'
import { prepareCourseJsonImport } from '../shared/courses/prepare'
import { exportMaterials } from '../shared/courses/export-materials'
import {
  applyCourseJsonBatch,
  createCourseJsonBatchPlan,
  readCourseJsonBatch,
  type CourseJsonBatchAttempt,
} from '../shared/courses/course-json-batch'
import type { CourseJsonExistingCandidate } from '../shared/courses/course-json-batch-existing'
const actor = '86027c97-4536-4518-878d-37aaf37a3c30'
const company = '4feb9bf8-a954-4a56-886a-2862c55de1b9'
const staff = { scope: 'staff', offers: true, companies: [{ id: company, name: 'Company' }] } as const
function mockExchangeContext(
  rpcImpl: (
    name: string,
    args: { p_items: CourseJsonExistingCandidate[] },
  ) => {
    data: unknown
    error: unknown
    status: number
  },
): ExchangeContext {
  const session = {
    access_token: 'test-token',
    user: { id: actor },
  }
  const client = {
    auth: {
      getSession: async () => ({ data: { session }, error: null }),
    },
    rpc: (name: string, args: { p_items: CourseJsonExistingCandidate[] }) => {
      const builder = {
        setHeader: () => builder,
        abortSignal: async () => rpcImpl(name, args),
      }
      return builder
    },
  }
  return {
    client: client as unknown as ExchangeContext['client'],
    session: session as unknown as ExchangeContext['session'],
    permissions: ['courses.manage', 'jobs.manage'],
    signal: new AbortController().signal,
    config: { supabaseUrl: 'https://example.supabase.co', supabasePublishableKey: 'anon' },
  }
}
function candidate(index: number): CourseJsonExistingCandidate {
  return {
    key: 'item-' + index,
    organisation_id: company,
    kind: 'course_run',
    title: 'Course ' + index,
    sessions: [{ starts_at: '2026-06-01T09:00:00Z', ends_at: '2026-06-01T12:00:00Z' }],
  }
}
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
  it('classifies temporary RPC and gateway failures accurately', () => {
    expect(temporaryRpcFailure({ status: 408 })).toBe(true)
    expect(temporaryRpcFailure({ status: 502 })).toBe(true)
    expect(temporaryRpcFailure({ status: 503 })).toBe(true)
    expect(temporaryRpcFailure({ status: 504 })).toBe(true)
    expect(temporaryRpcFailure({ code: '40001' })).toBe(true)
    expect(temporaryRpcFailure({ code: '40P01' })).toBe(true)
    expect(temporaryRpcFailure({ code: '57014' })).toBe(true)
    expect(temporaryRpcFailure(new DOMException('timeout', 'TimeoutError'))).toBe(true)
    expect(temporaryRpcFailure(new TypeError('Failed to fetch'))).toBe(true)
    expect(
      temporaryRpcFailure({ code: '', message: 'NetworkError when attempting to fetch resource.' }),
    ).toBe(true)
    expect(temporaryRpcFailure({ status: 429 })).toBe(false)
    expect(temporaryRpcFailure({ status: 403, code: '42501' })).toBe(false)
    expect(temporaryRpcFailure(new Error('invalid_input'))).toBe(false)
  })
  it('chunks reviewDestination calls over 25 items and retries transient 408/504/57014 errors', async () => {
    const items = Array.from({ length: 53 }, (_, i) => candidate(i))
    const chunkSizes: number[] = []
    let call = 0
    const ctx = mockExchangeContext((name, args) => {
      expect(name).toBe('course_json_batch_existing')
      chunkSizes.push(args.p_items.length)
      call++
      if (call === 1) return { data: null, error: { message: 'timeout' }, status: 408 }
      if (call === 2) return { data: null, error: { message: 'gateway' }, status: 504 }
      if (call === 4) return { data: null, error: { code: '57014', message: 'canceled' }, status: 500 }
      const data = Object.fromEntries(
        args.p_items.map((item) => [
          item.key,
          item.key === 'item-0' || item.key === 'item-52'
            ? [{ id: actor, label: item.title, kind: 'course_run' as const }]
            : [],
        ]),
      )
      return { data, error: null, status: 200 }
    })
    const merged = await reviewDestination(ctx, items, [0, 0, 0])
    expect(chunkSizes).toEqual([25, 25, 25, 25, 25, 3])
    expect(Object.keys(merged)).toHaveLength(53)
    expect(merged['item-0']).toHaveLength(1)
    expect(merged['item-52']).toHaveLength(1)
  })
  it('keeps single RPC call for 25 or fewer items and rejects unknown candidate keys', async () => {
    const items = Array.from({ length: 25 }, (_, i) => candidate(i))
    let calls = 0
    const ctx = mockExchangeContext((_name, args) => {
      calls++
      return {
        data: Object.fromEntries(args.p_items.map((item) => [item.key, []])),
        error: null,
        status: 200,
      }
    })
    const result = await reviewDestination(ctx, items, [0, 0, 0])
    expect(calls).toBe(1)
    expect(Object.keys(result)).toHaveLength(25)

    const badCtx = mockExchangeContext(() => ({
      data: { unexpected: [] },
      error: null,
      status: 200,
    }))
    await expect(reviewDestination(badCtx, [candidate(1)], [0, 0, 0])).rejects.toThrow('unknown_candidate')
  })
  it('retries 408/504/57014 in applyCourseJsonBatch and continues past one exhausted 408 item', async () => {
    const first = courseJsonExample('course')
    const second = structuredClone(first)
    second.course.title += ' 2'
    const third = structuredClone(first)
    third.course.title += ' 3'
    const entries = await readCourseJsonBatch(
      [first, second, third].map((data, i) => new File([JSON.stringify(data)], `batch-${i}.json`)),
    )
    const ready = entries.filter((entry) => entry.status === 'ready')
    const plan = await createCourseJsonBatchPlan(
      ready.map((entry) => ({ entry, organisationId: company, publish: false, assign: false })),
      actor,
    )
    const callsByKey = new Map<string, number>()
    const importer = vi.fn(async (attempt: CourseJsonBatchAttempt) => {
      const count = (callsByKey.get(attempt.key) ?? 0) + 1
      callsByKey.set(attempt.key, count)
      if (attempt.key === plan[0]!.key) {
        courseJsonFailure({ message: 'request timeout' }, { status: 408 })
      }
      if (attempt.key === plan[1]!.key && count === 1) {
        throw { code: '57014', message: 'statement timeout' }
      }
      if (attempt.key === plan[1]!.key && count === 2) {
        courseJsonFailure({ message: 'gateway timeout' }, { status: 504 })
      }
      return 'imported-' + attempt.key
    })
    const outcomes = await applyCourseJsonBatch(plan, importer, { retryDelaysMs: [0, 0, 0] })
    expect(outcomes.map((item) => item.status)).toEqual(['failed', 'imported', 'imported'])
    expect(callsByKey.get(plan[0]!.key)).toBe(4)
    expect(callsByKey.get(plan[1]!.key)).toBe(3)
    expect(callsByKey.get(plan[2]!.key)).toBe(1)
  })
  it('enforces the 120-course quota only for luminovia.course JSONs inside a ZIP archive', async () => {
    const { BlobWriter, TextReader, ZipWriter } = await import('@zip.js/zip.js')
    const writer = new ZipWriter(new BlobWriter('application/zip'))
    const base = courseJsonExample('template')
    for (let i = 0; i < 120; i++) {
      const course = structuredClone(base)
      course.course.title = 'Kurs ' + i
      await writer.add(`courses/course-${i}.json`, new TextReader(JSON.stringify(course)))
    }
    await writer.add('manifest.json', new TextReader(JSON.stringify({ format: 'meta.manifest', count: 120 })))
    await writer.add(
      'schema.json',
      new TextReader(JSON.stringify({ $schema: 'https://json-schema.org/draft/2020-12/schema' })),
    )
    const blob = await writer.close()
    const entries = await readCourseJsonBatch([new File([blob], 'bundle.zip', { type: 'application/zip' })])
    expect(entries).toHaveLength(120)
    expect(entries.every((entry) => entry.status === 'ready')).toBe(true)

    const overflowWriter = new ZipWriter(new BlobWriter('application/zip'))
    for (let i = 0; i < 121; i++) {
      const course = structuredClone(base)
      course.course.title = 'Kurs ' + i
      await overflowWriter.add(`courses/course-${i}.json`, new TextReader(JSON.stringify(course)))
    }
    const overflowBlob = await overflowWriter.close()
    await expect(
      readCourseJsonBatch([new File([overflowBlob], 'overflow.zip', { type: 'application/zip' })]),
    ).rejects.toThrow('course_json_batch_file_count')
  })
  it('pauses remaining batch items after 3 consecutive transient failures', async () => {
    const base = courseJsonExample('template')
    const files = [0, 1, 2, 3].map((i) => {
      const copy = structuredClone(base)
      copy.course.title = 'Circuit ' + i
      return new File([JSON.stringify(copy)], `circuit-${i}.json`)
    })
    const entries = await readCourseJsonBatch(files)
    const ready = entries.filter((entry) => entry.status === 'ready')
    const plan = await createCourseJsonBatchPlan(
      ready.map((entry) => ({ entry, organisationId: company, publish: false, assign: false })),
      actor,
    )
    const seen: string[] = []
    const outcomes = await applyCourseJsonBatch(
      plan,
      async (attempt) => {
        seen.push(attempt.key)
        courseJsonFailure({ message: 'gateway timeout' }, { status: 504 })
      },
      { retryDelaysMs: [] },
    )
    expect(seen).toEqual([plan[0]!.key, plan[1]!.key, plan[2]!.key])
    expect(outcomes.map((item) => item.status)).toEqual(['failed', 'failed', 'failed'])
  })
  it('hydrates worker-computed normalized hashes and verified material bytes without recomputing', async () => {
    const { hydrateWorkerReadPayload, packWorkerReadPayload } = await import('../app/lib/exchange-inspect')
    const { getCourseJsonNormalizedHash } = await import('../shared/courses/course-json-batch')
    const { getVerifiedCourseJsonBytes } = await import('../shared/courses/course-json-package')
    const sample = courseJsonExample('course')
    const result = await inspectPackages([new File([JSON.stringify(sample)], 'worker.json')])
    expect('entries' in result).toBe(true)
    const packed = packWorkerReadPayload(result)
    expect(packed.transfer).toHaveLength(1)
    const cloned = structuredClone(packed.payload, { transfer: packed.transfer })
    const hydrated = hydrateWorkerReadPayload(cloned)
    expect('entries' in hydrated).toBe(true)
    if (!('entries' in hydrated)) throw new Error('expected entries')
    const first = hydrated.entries[0]
    expect(first?.status).toBe('ready')
    if (first?.status !== 'ready') throw new Error('expected ready')
    expect(getCourseJsonNormalizedHash(first.packageData)).toMatch(/^[a-f0-9]{64}$/)
    expect(getVerifiedCourseJsonBytes(first.packageData.materials![0]!)).toBeInstanceOf(Uint8Array)
  })
  it('rejects course JSON whose metadata without embedded materials exceeds 512 KiB', async () => {
    const { maximumCourseJsonMetadataBytes } = await import('../shared/courses/course-json-package')
    expect(maximumCourseJsonMetadataBytes).toBe(524_288)
    const oversized = structuredClone(courseJsonExample('offer'))
    // Control chars serialize as 6-byte JSON escapes (\u0001) while counting as 1 code unit in Zod max checks.
    const esc = '\u0001'
    oversized.course.syllabus = esc.repeat(30_000)
    oversized.course.description = esc.repeat(12_000)
    oversized.course.prerequisites = esc.repeat(8_000)
    oversized.offer!.description = esc.repeat(12_000)
    oversized.offer!.terms = esc.repeat(12_000)
    const euroTopics = Array.from({ length: 50 }, (_, i) => ({
      kind: 'topic',
      label_de: '€'.repeat(190) + String(i).padStart(3, '0'),
      label_en: '€'.repeat(190) + String(i).padStart(3, '0'),
    }))
    oversized.course.topics = euroTopics
    oversized.offer!.topics = euroTopics
    oversized.materials = []
    expect(new TextEncoder().encode(JSON.stringify(oversized)).length).toBeGreaterThan(
      maximumCourseJsonMetadataBytes,
    )
    const read = await inspectPackages([new File([JSON.stringify(oversized)], 'oversized.json')])
    expect(read).toMatchObject({
      entries: [{ status: 'invalid', diagnostic: { path: '$', code: 'SIZE' } }],
    })
  })
  it('unwraps course runs and templates JSON bundles inside readCourseJsonBatch', async () => {
    const first = structuredClone(courseJsonExample('course'))
    first.course.title = 'Bundle Run 1'
    const second = structuredClone(courseJsonExample('course'))
    second.course.title = 'Bundle Run 2'
    const runsBundle = {
      format: 'luminovia-course-runs-bundle-v1',
      exported_at: '2026-12-24T00:00:00.000Z',
      items: [first, second, first],
    }
    const runsEntries = await readCourseJsonBatch([
      new File([JSON.stringify(runsBundle)], 'luminovia-kurse-auswahl.json', { type: 'application/json' }),
    ])
    expect(runsEntries).toHaveLength(3)
    expect(runsEntries[0]?.status).toBe('ready')
    expect(runsEntries[1]?.status).toBe('ready')
    expect(runsEntries[2]?.status).toBe('duplicate')
    expect(runsEntries[0]?.name).toBe('luminovia-kurse-auswahl.json #1')

    const tpl = structuredClone(courseJsonExample('template'))
    tpl.course.title = 'Bundle Template'
    const templatesBundle = {
      format: 'luminovia-course-templates-bundle-v1',
      exported_at: '2026-12-24T00:00:00.000Z',
      items: [tpl, { format: 'wrong' }],
    }
    const tplEntries = await readCourseJsonBatch([
      new File([JSON.stringify(templatesBundle)], 'luminovia-kursvorlagen-auswahl.json', {
        type: 'application/json',
      }),
    ])
    expect(tplEntries).toHaveLength(2)
    expect(tplEntries[0]?.status).toBe('ready')
    expect(tplEntries[1]?.status).toBe('invalid')

    const emptyBundle = {
      format: 'luminovia-course-runs-bundle-v1',
      exported_at: '2026-12-24T00:00:00.000Z',
      items: [],
    }
    const emptyEntries = await readCourseJsonBatch([
      new File([JSON.stringify(emptyBundle)], 'empty-bundle.json', { type: 'application/json' }),
    ])
    expect(emptyEntries).toHaveLength(1)
    expect(emptyEntries[0]?.status).toBe('invalid')

    const exportBundle = {
      format: 'luminovia-course-bundle-v1',
      kind: 'run',
      exported_at: '2026-12-24T00:00:00.000Z',
      items: [first, second],
    }
    const exportBundleEntries = await readCourseJsonBatch([
      new File([JSON.stringify(exportBundle)], 'luminovia-export-run-auswahl.json', {
        type: 'application/json',
      }),
    ])
    expect(exportBundleEntries).toHaveLength(2)
    expect(exportBundleEntries.map((item) => item.status)).toEqual(['ready', 'ready'])
    expect(exportBundleEntries[0]?.name).toBe('luminovia-export-run-auswahl.json #1')
  })
  it('humanizes topic kinds and training component enums in buildExchangePreview and formats course ICS', async () => {
    const { buildExchangePreview } = await import('../app/lib/exchange-review')
    const { buildCourseIcs, escapeIcsText } = await import('../app/lib/ics-export')
    const sample = courseJsonExample('priced')
    sample.course.topics = [{ kind: 'tool', label_de: 'Docker', label_en: 'Docker' }]
    sample.offer!.topics = [{ kind: 'language', label_de: 'Deutsch', label_en: 'German' }]
    const read = await inspectPackages([new File([JSON.stringify(sample)], 'preview.json')])
    if (!('entries' in read)) throw new Error('invalid fixture')
    const review = localReview(read.entries, { ...staff, companies: [...staff.companies] }, company)
    const entry = read.entries[0]!
    if (entry.status !== 'ready') throw new Error('expected ready')
    const preview = buildExchangePreview(entry.packageData, review.rows[0]!, 'draft', 'Company', null)
    expect(preview.courseTopics[0]?.kindLabel).toBe('Werkzeug')
    expect(preview.offer?.topics[0]?.kindLabel).toBe('Sprache')
    const firstComponent = preview.offer?.trainingComponents?.items[0]
    expect(firstComponent).toMatchObject({
      kind: 'Präsenz',
      basis: 'Präsenztermin',
      treatment: 'Vollständig an die Lehrkraft',
    })

    expect(escapeIcsText('A; B, C\\D\u0007\nE')).toBe('A\\; B\\, C\\\\D\\nE')
    const ics = buildCourseIcs({
      prodId: '-//Luminovia//Portal Course//DE',
      calendarName: 'Kurs A',
      generatedAt: '2026-12-24T12:00:00Z',
      events: [
        {
          uid: 'course.1.1@luminovia.org',
          startsAt: '2026-12-25T09:00:00Z',
          endsAt: '2026-12-25T11:00:00Z',
          summary: 'Kurs A, Teil 1',
          location: 'Berlin; Raum 2',
          timeZone: 'Europe/Berlin',
        },
        {
          uid: 'course.1.bad@luminovia.org',
          startsAt: '2026-12-25T11:00:00Z',
          endsAt: '2026-12-25T09:00:00Z',
          summary: 'Invalid',
        },
      ],
    })
    expect(ics).toContain('SUMMARY:Kurs A\\, Teil 1')
    expect(ics).toContain('LOCATION:Berlin\\; Raum 2')
    expect(ics).not.toContain('course.1.bad@luminovia.org')
  })
})
