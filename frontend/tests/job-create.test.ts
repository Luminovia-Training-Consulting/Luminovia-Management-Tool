import { describe, expect, it, vi } from 'vitest'
import {
  buildCourseRunJobRequest,
  buildStandaloneJobRequest,
  createEmptyJobDraft,
  draftFromCourseRunDefaults,
  submitJobCreateRequest,
  type CourseRunDefaults,
} from '../app/lib/job-create'
import { retries } from '../app/lib/request-key'
import type { CommercialPreset } from '../app/lib/training-price'

const orgId = '90990f89-1b9a-4410-9822-3071f801e396'
const runId = '1dfa270d-07b9-4bdb-92d8-68d940d7272b'
const jobId = '86027c97-4536-4518-878d-37aaf37a3c30'
const presetId = '22222222-2222-4222-8222-222222222222'
const nowMs = Date.parse('2026-12-25T12:00:00Z')

const defaults: CourseRunDefaults = {
  course_run_id: runId,
  organisation_id: orgId,
  customer_name: 'Muster GmbH',
  title: 'TypeScript Grundlagen',
  description: 'Intensivkurs',
  delivery_type: 'online',
  location: '',
  time_zone: 'Europe/Berlin',
  topic_ids: [],
  source_revision: 'abc123revision',
  sessions: [
    {
      source_course_session_id: '33333333-3333-4333-8333-333333333333',
      starts_at: '2027-01-10T09:00:00Z',
      ends_at: '2027-01-10T17:00:00Z',
    },
  ],
  company_only_course: false,
  has_company_lecturers: true,
}

const preset: CommercialPreset = {
  id: presetId,
  name: 'Standard EUR',
  currency: 'EUR',
  revision: 2,
  base_rate: '800',
  rate_unit: 'per_day',
  configuration: { unit_minutes: 45, components: [] },
}

describe('job creation payload builders', () => {
  it('builds a gross standalone capacity job and enforces fixed_total & overlap checks', () => {
    const draft = {
      ...createEmptyJobDraft(orgId),
      title: '  Cloud Kurs  ',
      timeZone: 'Europe/Berlin',
      sessions: [{ start: '2027-02-01T09:00', end: '2027-02-01T17:00' }],
      rateUnit: 'fixed_total' as const,
      rate: '1200,50',
      shareMode: 'percent' as const,
      shareValue: '25',
      status: 'published' as const,
    }
    const req = buildStandaloneJobRequest(draft, { can_manage_gross: true }, nowMs)
    expect(req.rpc).toBe('create_capacity_job')
    if (req.rpc !== 'create_capacity_job') return
    expect(req.args.p_capacity).toBe(1)
    expect(req.args.p_organisation_id).toBe(orgId)
    expect(req.args.p_platform_percent).toBe(25)
    expect(req.args.p_payload).toMatchObject({
      title: 'Cloud Kurs',
      gross_amount: 1200.5,
      gross_total_amount: 1200.5,
      currency: 'EUR',
      rate_unit: 'fixed_total',
      terms: 'Accepted lecturer assignment terms.',
    })
    expect(req.args.p_payload).not.toHaveProperty('amount')

    const overlapping = {
      ...draft,
      sessions: [
        { start: '2027-02-01T09:00', end: '2027-02-01T13:00' },
        { start: '2027-02-01T12:00', end: '2027-02-01T16:00' },
      ],
    }
    expect(() => buildStandaloneJobRequest(overlapping, { can_manage_gross: true }, nowMs)).toThrow(
      /überschneiden/,
    )
    const past = {
      ...draft,
      sessions: [{ start: '2026-12-20T09:00', end: '2026-12-20T12:00' }],
    }
    expect(() => buildStandaloneJobRequest(past, { can_manage_gross: true }, nowMs)).toThrow(/Zukunft/)
  })

  it('builds a net standalone job without gross fields and internal standalone jobs with zero gross', () => {
    const netDraft = {
      ...createEmptyJobDraft(null),
      customerName: 'Neue Firma',
      title: 'Rust Training',
      timeZone: 'Europe/Berlin',
      sessions: [{ start: '2027-02-02T09:00', end: '2027-02-02T17:00' }],
      rateUnit: 'per_day' as const,
      rate: '500',
      total: '500',
    }
    const netReq = buildStandaloneJobRequest(netDraft, { can_manage_gross: false }, nowMs)
    expect(netReq.rpc).toBe('create_capacity_job')
    if (netReq.rpc !== 'create_capacity_job') return
    expect(netReq.args.p_organisation_id).toBeNull()
    expect(netReq.args.p_platform_percent).toBeNull()
    expect(netReq.args.p_payload).toMatchObject({
      customer_name: 'Neue Firma',
      amount: 500,
      total_amount: 500,
    })
    expect(netReq.args.p_payload).not.toHaveProperty('gross_amount')

    const internalDraft = {
      ...netDraft,
      organisationId: orgId,
      customerName: '',
      ownLecturersOnly: true,
    }
    const internalReq = buildStandaloneJobRequest(internalDraft, { can_manage_gross: true }, nowMs)
    if (internalReq.rpc !== 'create_capacity_job') return
    expect(internalReq.args.p_payload).toMatchObject({
      own_lecturers_only: true,
      gross_amount: 0,
      gross_total_amount: 0,
      currency: 'EUR',
      rate_unit: 'fixed_total',
      requires_contract: false,
    })
  })

  it('switches between course-run job, preset offer, and internal course-run job', () => {
    const base = {
      ...draftFromCourseRunDefaults(defaults),
      rate: '800',
      total: '800',
      claimDeadline: '2027-01-09T12:00',
    }
    const presetReq = buildCourseRunJobRequest(base, defaults, { can_manage_gross: true }, preset, nowMs)
    expect(presetReq.rpc).toBe('create_training_offer_from_preset')
    if (presetReq.rpc === 'create_training_offer_from_preset') {
      expect(presetReq.args.p_preset_id).toBe(presetId)
      expect(presetReq.args.p_preset_revision).toBe(2)
      expect(presetReq.args.p_payload).toMatchObject({ source_revision: 'abc123revision' })
    }

    expect(() =>
      buildCourseRunJobRequest(
        { ...base, currency: 'USD' },
        defaults,
        { can_manage_gross: true },
        preset,
        nowMs,
      ),
    ).toThrow(/Währung/)

    const internalReq = buildCourseRunJobRequest(
      { ...base, ownLecturersOnly: true },
      defaults,
      { can_manage_gross: true },
      null,
      nowMs,
    )
    expect(internalReq.rpc).toBe('create_course_run_job')
    if (internalReq.rpc !== 'create_course_run_job') return
    expect(internalReq.args.p_platform_percent).toBeNull()
    expect(internalReq.args.p_payload).toMatchObject({
      source_revision: 'abc123revision',
      own_lecturers_only: true,
    })
    expect(internalReq.args.p_payload).not.toHaveProperty('gross_amount')
    expect(internalReq.args.p_payload).not.toHaveProperty('requires_contract')
  })

  it('reuses idempotency key on retry for identical payloads', async () => {
    const rpc = vi.fn().mockResolvedValue(jobId)
    const key = retries()
    const draft = {
      ...draftFromCourseRunDefaults(defaults),
      rate: '800',
      total: '800',
    }
    const req = buildCourseRunJobRequest(draft, defaults, { can_manage_gross: true }, null, nowMs)
    expect(await submitJobCreateRequest(rpc, req, key)).toBe(jobId)
    expect(await submitJobCreateRequest(rpc, req, key)).toBe(jobId)
    const firstCall = rpc.mock.calls[0]?.[1] as { p_client_id: string }
    const secondCall = rpc.mock.calls[1]?.[1] as { p_client_id: string }
    expect(firstCall.p_client_id).toBe(secondCall.p_client_id)
  })

  it('builds standalone standard (create_job) and commission (create_commission_job) requests', async () => {
    const base = {
      ...createEmptyJobDraft(orgId),
      title: 'Kubernetes Workshop',
      timeZone: 'Europe/Berlin',
      sessions: [{ start: '2027-03-01T09:00', end: '2027-03-01T17:00' }],
      rateUnit: 'per_day' as const,
      rate: '900',
      total: '900',
    }
    const stdReq = buildStandaloneJobRequest(
      { ...base, creationMode: 'standard' },
      { can_manage_gross: true },
      nowMs,
    )
    expect(stdReq.rpc).toBe('create_job')
    if (stdReq.rpc === 'create_job') {
      expect(stdReq.args.p_payload).toMatchObject({
        organisation_id: orgId,
        amount: 900,
        total_amount: 900,
      })
      expect(stdReq.args.p_payload).not.toHaveProperty('gross_amount')
    }
    expect(() =>
      buildStandaloneJobRequest(
        { ...base, creationMode: 'standard', ownLecturersOnly: true },
        { can_manage_gross: true },
        nowMs,
      ),
    ).toThrow(/Standardaufträge/)

    const commReq = buildStandaloneJobRequest(
      { ...base, creationMode: 'commission', shareMode: 'percent', shareValue: '20' },
      { can_manage_gross: true },
      nowMs,
    )
    expect(commReq.rpc).toBe('create_commission_job')
    if (commReq.rpc === 'create_commission_job') {
      expect(commReq.args.p_organisation_id).toBe(orgId)
      expect(commReq.args.p_platform_percent).toBe(20)
      expect(commReq.args.p_payload).toMatchObject({ gross_amount: 900, gross_total_amount: 900 })
      expect(commReq.args.p_payload).not.toHaveProperty('amount')
    }
    expect(() =>
      buildStandaloneJobRequest({ ...base, creationMode: 'commission' }, { can_manage_gross: false }, nowMs),
    ).toThrow(/Provisionsaufträge/)

    const rpc = vi.fn().mockResolvedValue(jobId)
    const key = retries()
    expect(await submitJobCreateRequest(rpc, stdReq, key)).toBe(jobId)
    expect(rpc).toHaveBeenCalledWith('create_job', stdReq.args)
    expect(await submitJobCreateRequest(rpc, commReq, key)).toBe(jobId)
    expect(rpc).toHaveBeenLastCalledWith(
      'create_commission_job',
      expect.objectContaining({ p_client_id: expect.any(String) }),
    )
  })

  it('serializes, loads, lists, saves, duplicates, and discards creator drafts', async () => {
    const {
      applyOfferCreatorDraftPayload,
      discardOfferCreatorDraft,
      duplicateOfferCreatorDraft,
      listOfferCreatorDrafts,
      loadOfferCreatorDraft,
      saveOfferCreatorDraft,
      serializeOfferCreatorDraft,
    } = await import('../app/lib/job-create')
    const draftId = '44444444-4444-4444-8444-444444444444'
    const copyId = '55555555-5555-4555-8555-555555555555'
    const draft = {
      ...createEmptyJobDraft(orgId),
      title: 'Saved Draft',
      rate: '1000',
      total: '1000',
      shareMode: 'percent' as const,
      shareValue: '15',
      creationMode: 'commission' as const,
    }
    const serialized = serializeOfferCreatorDraft(draft, preset, null)
    const restored = applyOfferCreatorDraftPayload(createEmptyJobDraft(null), serialized)
    expect(restored.draft.title).toBe('Saved Draft')
    expect(restored.draft.creationMode).toBe('commission')
    expect(restored.draft.shareMode).toBe('percent')
    expect(restored.draft.shareValue).toBe('15')
    expect(restored.presetId).toBe(presetId)

    const legacy = applyOfferCreatorDraftPayload(createEmptyJobDraft(orgId), {
      values: { title: 'Legacy Draft' },
      source_revision: null,
    })
    expect(legacy.draft.title).toBe('Legacy Draft')
    expect(legacy.draft.organisationId).toBe(orgId)

    const receipt = {
      id: draftId,
      revision: 1,
      updated_at: '2026-12-25T12:00:00Z',
      title: 'Saved Draft',
      state: 'editing',
      job_id: null,
      payload: serialized,
    }
    const rpc = vi
      .fn()
      .mockResolvedValueOnce([receipt])
      .mockResolvedValueOnce([receipt])
      .mockResolvedValueOnce(receipt)
      .mockResolvedValueOnce({ ...receipt, id: copyId })
      .mockResolvedValueOnce({ ...receipt, state: 'discarded', payload: null })

    expect(await listOfferCreatorDrafts(rpc, null)).toHaveLength(1)
    expect((await loadOfferCreatorDraft(rpc, null, draftId))?.id).toBe(draftId)
    expect(
      (
        await saveOfferCreatorDraft(rpc, {
          courseRunId: null,
          draftId,
          expectedRevision: 0,
          payload: serialized,
        })
      ).revision,
    ).toBe(1)
    expect(
      (
        await duplicateOfferCreatorDraft(rpc, {
          courseRunId: null,
          draftId,
          expectedRevision: 1,
          newDraftId: copyId,
        })
      ).id,
    ).toBe(copyId)
    expect(
      (
        await discardOfferCreatorDraft(rpc, {
          courseRunId: null,
          draftId,
          expectedRevision: 1,
        })
      ).state,
    ).toBe('discarded')
  })

  it('computes commercial quote preview for percent, daily, fixed, standard, and preset components', async () => {
    const { buildJobQuotePreview } = await import('../app/lib/job-create')
    const base = {
      ...draftFromCourseRunDefaults(defaults),
      rate: '1000',
      total: '1000',
      shareMode: 'percent' as const,
      shareValue: '25',
    }
    const presetWithComponent: CommercialPreset = {
      ...preset,
      configuration: {
        unit_minutes: 45,
        components: [
          {
            kind: 'travel',
            label: 'Anreise',
            basis: 'fixed_total',
            treatment: 'pass_through',
            customer_rate: '120',
            reason: 'Bahnticket',
          },
        ],
      },
    }
    const pctPreview = buildJobQuotePreview(
      base,
      { can_manage_gross: true },
      presetWithComponent,
      defaults.sessions,
      nowMs,
    )
    expect(pctPreview).toMatchObject({
      grossMode: true,
      baseTotal: 1000,
      estimatedPlatform: 250,
      estimatedLecturer: 750,
      presetName: 'Standard EUR',
    })
    expect(pctPreview?.presetComponents).toEqual([
      {
        label: 'Anreise',
        basisLabel: 'Pauschale',
        treatmentLabel: 'Vollständig an die Lehrkraft',
        rate: '120',
      },
    ])

    const dailyPreview = buildJobQuotePreview(
      { ...base, shareMode: 'daily', shareValue: '150' },
      { can_manage_gross: true },
      null,
      defaults.sessions,
      nowMs,
    )
    expect(dailyPreview?.estimatedPlatform).toBe(150)
    expect(dailyPreview?.estimatedLecturer).toBe(850)

    const netPreview = buildJobQuotePreview(
      { ...base, creationMode: 'standard', shareMode: 'default' },
      { can_manage_gross: true },
      null,
      defaults.sessions,
      nowMs,
    )
    expect(netPreview?.grossMode).toBe(false)
    expect(netPreview?.estimatedLecturer).toBe(1000)
    expect(netPreview?.estimatedPlatform).toBeNull()

    expect(
      buildJobQuotePreview(
        { ...base, ownLecturersOnly: true },
        { can_manage_gross: true },
        null,
        defaults.sessions,
        nowMs,
      ),
    ).toBeNull()
  })
})
