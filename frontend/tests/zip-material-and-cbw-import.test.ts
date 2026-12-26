import { describe, expect, it } from 'vitest'
import { Uint8ArrayReader, Uint8ArrayWriter, ZipWriter } from '@zip.js/zip.js'
import { expandMaterialZipFiles } from '~/lib/document-upload'
import { inspectPackages } from '~/lib/exchange-inspect'
import { localReview, matchReview, reviewedAction, type Access } from '~/lib/exchange-review'

async function sha256Hex(bytes: Uint8Array): Promise<string> {
  const digest = await crypto.subtle.digest('SHA-256', bytes as BufferSource)
  return Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, '0')).join('')
}

describe('ZIP material expansion & CBW course JSON import', () => {
  it('extracts valid PDF/DOCX/PPTX files from a ZIP archive and skips unsafe/unsupported entries', async () => {
    const writer = new ZipWriter(new Uint8ArrayWriter(), { useWebWorkers: false })
    const enc = (s: string) => new Uint8ArrayReader(new TextEncoder().encode(s))
    await writer.add('Session-01/Plan.pdf', enc('%PDF-1.7\n%%EOF'), {})
    await writer.add('Session-01/Learning-Pack.docx', enc('PK-docx'), {})
    await writer.add('Session-01/Slides.pptx', enc('PK-pptx'), {})
    await writer.add('__MACOSX/._Plan.pdf', enc('bad'), {})
    await writer.add('Session-01/.DS_Store', enc('bad'), {})
    await writer.add('Session-01/malware.exe', enc('bad'), {})
    const archiveBytes = await writer.close()
    const zipBuffer = archiveBytes.buffer.slice(
      archiveBytes.byteOffset,
      archiveBytes.byteOffset + archiveBytes.byteLength,
    )
    const zipFile = new File([zipBuffer], 'ESHA-Teilzeitgruppe-1-Unterlagen-Sitzung-1.zip', {
      type: 'application/zip',
    })
    expect(zipFile.size).toBe(archiveBytes.byteLength)

    const { files, skipped } = await expandMaterialZipFiles([zipFile])
    expect(skipped).toEqual(['__MACOSX/._Plan.pdf', 'Session-01/.DS_Store', 'malware.exe'])
    expect(files.map((f) => f.name)).toEqual(['Plan.pdf', 'Learning-Pack.docx', 'Slides.pptx'])
    expect(files.map((f) => f.type)).toEqual([
      'application/pdf',
      'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
      'application/vnd.openxmlformats-officedocument.presentationml.presentation',
    ])

    const unsafeWriter = new ZipWriter(new Uint8ArrayWriter(), { useWebWorkers: false })
    await unsafeWriter.add('../evil.pdf', enc('bad'), {})
    const unsafeBytes = await unsafeWriter.close()
    const unsafeBuf = unsafeBytes.buffer.slice(
      unsafeBytes.byteOffset,
      unsafeBytes.byteOffset + unsafeBytes.byteLength,
    )
    const unsafeZip = new File([unsafeBuf], 'traversal.zip', { type: 'application/zip' })
    const unsafeResult = await expandMaterialZipFiles([unsafeZip])
    expect(unsafeResult.files).toEqual([])
    expect(unsafeResult.skipped).toEqual(['traversal.zip'])
  })

  it('allows CBW online course packages with configured meeting_platform to publish, assign, draft, and save as template', async () => {
    const pdfBytes = new TextEncoder().encode('%PDF-1.7\n1 0 obj<<>>endobj\n%%EOF')
    const pdfSha = await sha256Hex(pdfBytes)
    const pdfBase64 = Buffer.from(pdfBytes).toString('base64')
    const cbwOrgId = '11111111-1111-4111-8111-111111111111'
    const cbwPkg = {
      format: 'luminovia.course',
      version: 1,
      organisation_name: 'CBW GmbH',
      course: {
        title: 'IFPP – Investitions- und Finanzierungsprozesse planen',
        description: 'Praxisorientierter Kurs',
        syllabus: 'Finanzierung und Investition',
        prerequisites: 'Keine',
        exam_required: true,
        topics: [],
        planning_budget: { amount: 3000, currency: 'EUR', rate_unit: 'fixed_total' },
      },
      run: {
        time_zone: 'Europe/Berlin',
        delivery_type: 'online',
        venue: '',
        teaching_language: 'de',
        exam_required: true,
        delivery: {
          defaults: { mode: 'online', meeting_platform: 'teams' },
          overrides_enabled: false,
          overrides: [],
        },
        sessions: [
          {
            starts_at: '2027-01-18T08:00:00+01:00',
            ends_at: '2027-01-18T16:15:00+01:00',
          },
        ],
      },
      offer: {
        linked_course: true,
        title: 'Dozentenauftrag: IFPP – Investitions- und Finanzierungsprozesse planen',
        description: 'Live-Online-Durchführung',
        topics: [],
        audience: 'marketplace',
        terms: 'Pauschalhonorar für Dozierende: 2.000,00 EUR für den vollständigen Kursblock.',
        requires_contract: true,
        publication: 'draft',
        pricing: {
          basis: 'gross',
          amount: 3000,
          total_amount: 3000,
          currency: 'EUR',
          rate_unit: 'fixed_total',
          platform_share_fixed_total: 1000,
        },
      },
      materials: [
        {
          name: 'Bausteinbeschreibung_IFPP.pdf',
          mime_type: 'application/pdf',
          sha256: pdfSha,
          size_bytes: pdfBytes.byteLength,
          audience: 'staff',
          category: 'material',
          content_base64: pdfBase64,
        },
      ],
    }

    const file = new File([JSON.stringify(cbwPkg)], 'luminovia-kurs-IFPP-2027-01-18.json', {
      type: 'application/json',
    })
    const read = await inspectPackages([file])
    expect('entries' in read).toBe(true)
    if (!('entries' in read)) return

    const access: Access = {
      scope: 'staff',
      offers: true,
      companies: [{ id: cbwOrgId, name: 'CBW GmbH' }],
    }
    const review = localReview(read.entries, access, cbwOrgId, {})
    const matched = matchReview(review, {})
    const row = matched[0]!
    expect(row.issue).toBeUndefined()
    expect(row.companyPlatform).toBe(true)
    expect(row.meetingReady).toBe(true)
    expect(row.canPublish).toBe(true)
    expect(row.canAssign).toBe(true)
    expect(row.publishHint).toBeUndefined()

    const entry = review.inputs.get(row.key)!
    expect(reviewedAction(row, entry, cbwOrgId, 'staff', 'template', false).templateOnly).toBe(true)
    expect(reviewedAction(row, entry, cbwOrgId, 'staff', 'draft', false).publish).toBe(false)
    const pub = reviewedAction(row, entry, cbwOrgId, 'staff', 'publish', false)
    expect(pub.publish).toBe(true)
    expect(pub.meetingLink).toEqual({ url: null, companyPlatform: true })

    const lecturer = {
      id: '22222222-2222-4222-8222-222222222222',
      display_name: 'Dr. Max Beispiel',
      terms_version: 1,
    }
    const assign = reviewedAction(row, entry, cbwOrgId, 'staff', 'assign', false, lecturer)
    expect(assign.publish).toBe(true)
    expect(assign.assign).toBe(true)
    expect(assign.assignee).toEqual(lecturer)
  })
})
