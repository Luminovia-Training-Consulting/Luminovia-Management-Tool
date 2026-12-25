// @vitest-environment happy-dom
import UIcon from '@nuxt/ui/components/Icon.vue'
import { mount } from '@vue/test-utils'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
import PortalToggleGroup from '../app/components/atoms/PortalToggleGroup.vue'
import ThemePicker from '../app/components/atoms/ThemePicker.vue'
import CourseRow from '../app/components/molecules/CourseRow.vue'
import TemplateRow from '../app/components/molecules/TemplateRow.vue'
import JobStaffingCandidateForm from '../app/components/organisms/JobStaffingCandidateForm.vue'
import { coursePage, indexCourse } from '../app/lib/course-library'
import { localReview, reviewedAction, type Access } from '../app/lib/exchange-review'
import { saveRequirements } from '../app/lib/job-matching'
import { navigation } from '../app/lib/navigation'
import { readConfirmedBoardPage } from '../app/lib/orders'
import type { ScopedRpc } from '../app/lib/scoped-rpc'
import {
  createCourseJsonBatchPlan,
  readCourseJsonBatch,
  type CourseJsonBatchReadyEntry,
} from '../shared/courses/course-json-batch'
import type { CourseJsonPackage } from '../shared/courses/course-json-package'
import type { Installation } from '../app/lib/installation'

const actor = '86027c97-4536-4518-878d-37aaf37a3c30'
const orgId = '4feb9bf8-a954-4a56-886a-2862c55de1b9'
const runId = '11111111-1111-4111-8111-111111111111'
const tplId = '22222222-2222-4222-8222-222222222222'
const jobId = '33333333-3333-4333-8333-333333333333'
const topicId = '44444444-4444-4444-8444-444444444444'

const session = {
  access_token: 'tok-wave-n',
  user: { id: actor },
} as Session

function makeClient(rpcImpl: (name: string, args: unknown) => Promise<unknown>) {
  const rpc = vi.fn((name: string, args: unknown) => {
    const query = {
      setHeader: vi.fn(() => query),
      abortSignal: vi.fn(async () => ({
        data: await rpcImpl(name, args),
        error: null,
        status: 200,
      })),
    }
    return query
  })
  return {
    rpc,
    client: {
      rpc,
      auth: { getSession: vi.fn(async () => ({ data: { session }, error: null })) },
    } as unknown as SupabaseClient,
  }
}

describe('Wave N regression suite', () => {
  it('CourseRow and TemplateRow checkboxes emit toggleSelect without bubbling select', async () => {
    const [course] = coursePage([
      {
        id: runId,
        template_id: tplId,
        organisation_id: orgId,
        organisations: { id: orgId, name: 'Demo GmbH' },
        course_template_summary: {
          id: tplId,
          title: 'Kurs Alpha',
          description: null,
          owner_organisation_id: orgId,
          exam_required: false,
          archived_at: null,
        },
        course_sessions: [{ id: jobId, starts_at: '2035-06-01T09:00:00Z', ends_at: '2035-06-01T16:00:00Z' }],
        created_at: '2030-01-01T09:00:00Z',
        archived_at: null,
        published: false,
        time_zone: 'Europe/Berlin',
        venue: null,
        delivery_type: 'online',
        teaching_language: 'de',
        jobs: [],
      },
    ])
    const courseWrapper = mount(CourseRow, {
      props: { entry: indexCourse(course!), active: false, selectable: true, selected: false, busy: false },
    })
    await courseWrapper.get('[role="checkbox"]').trigger('click')
    expect(courseWrapper.emitted('toggleSelect')).toEqual([[runId, false]])
    expect(courseWrapper.emitted('select')).toBeUndefined()
    courseWrapper.unmount()

    const tplWrapper = mount(TemplateRow, {
      props: {
        item: {
          id: tplId,
          title: 'Vorlage Beta',
          description: null,
          syllabus: null,
          prerequisites: null,
          exam_required: false,
          archived_at: null,
          owner_organisation_id: orgId,
          building_block_id: null,
          building_block_source_id: null,
          course_template_topics: [],
        },
        selected: false,
        removable: false,
        busy: false,
        selectable: true,
        checked: false,
      },
    })
    await tplWrapper.get('[role="checkbox"]').trigger('click')
    expect(tplWrapper.emitted('toggleSelect')).toEqual([[tplId, false]])
    expect(tplWrapper.emitted('select')).toBeUndefined()
    tplWrapper.unmount()
  })

  it('PortalToggleGroup ignores empty deselect in single mode and ThemePicker localizes labels', async () => {
    const group = mount(PortalToggleGroup, {
      props: {
        type: 'single',
        modelValue: 'light',
        items: [
          { value: 'light', label: 'Hell' },
          { value: 'dark', label: 'Dunkel' },
        ],
      },
    })
    expect(group.attributes('role')).toBe('radiogroup')
    expect(group.get('button[aria-label="Hell"]').attributes('aria-checked')).toBe('true')
    expect(group.get('button[aria-label="Hell"]').attributes('data-state')).toBe('on')
    await group.get('button[aria-label="Hell"]').trigger('click')
    expect(group.emitted('update:modelValue')).toBeUndefined()
    await group.get('button[aria-label="Dunkel"]').trigger('click')
    expect(group.emitted('update:modelValue')).toEqual([['dark']])
    group.unmount()

    const multi = mount(PortalToggleGroup, {
      props: {
        type: 'multiple',
        modelValue: ['a'],
        items: [
          { value: 'a', label: 'Alpha' },
          { value: 'b', label: 'Beta' },
        ],
      },
    })
    expect(multi.attributes('role')).toBe('group')
    await multi.get('button[aria-label="Beta"]').trigger('click')
    expect(multi.emitted('update:modelValue')).toEqual([[['a', 'b']]])
    await multi.get('button[aria-label="Alpha"]').trigger('click')
    expect(multi.emitted('update:modelValue')?.at(-1)).toEqual([[]])
    multi.unmount()

    const pickerDe = mount(ThemePicker, { props: { modelValue: 'system', locale: 'de' } })
    expect(pickerDe.attributes('aria-label')).toBe('Farbschema')
    expect(pickerDe.text()).toContain('Hell')
    expect(pickerDe.text()).toContain('Dunkel')
    expect(pickerDe.findAllComponents(UIcon).map((icon) => icon.props('name'))).toEqual([
      'i-lucide-sun',
      'i-lucide-moon',
      'i-lucide-monitor',
    ])
    pickerDe.unmount()

    const pickerEn = mount(ThemePicker, { props: { modelValue: 'system', locale: 'en' } })
    expect(pickerEn.attributes('aria-label')).toBe('Color scheme')
    expect(pickerEn.text()).toContain('Light')
    expect(pickerEn.text()).toContain('Dark')
    pickerEn.unmount()
  })

  it('readConfirmedBoardPage passes p_confirmed_only true without p_status', async () => {
    const { client, rpc } = makeClient(async () => ({
      items: [
        {
          id: jobId,
          title: 'Bestätigter Kurs',
          status: 'published',
          version: 2,
          capacity: 2,
          confirmed_count: 1,
          created_at: '2030-01-01T09:00:00Z',
          course_run_id: runId,
          assigned_lecturers: [{ id: actor, display_name: 'Max Muster' }],
        },
      ],
      has_more: false,
      next_before_at: null,
      next_before_id: null,
      lecturers: [],
    }))
    const res = await readConfirmedBoardPage(
      client,
      session,
      ['jobs.manage'],
      { limit: 50, search: 'Kurs' },
      new AbortController().signal,
    )
    expect(res.items).toHaveLength(1)
    const callArgs = rpc.mock.calls[0]?.[1] as Record<string, unknown>
    expect(callArgs.p_confirmed_only).toBe(true)
    expect(callArgs).not.toHaveProperty('p_status')
  })

  it('saveRequirements supports can_admin_override and forwards p_admin_override true', async () => {
    const rpc = vi.fn(async () => ({
      version: 2,
      can_edit: false,
      can_admin_override: true,
      qualification_topics: [topicId],
      teaching_languages: ['de', 'en'],
      document_evidence_required: true,
    }))
    const previous = {
      version: 1,
      can_edit: false,
      can_admin_override: true,
      qualification_topics: [],
      teaching_languages: ['de'],
      document_evidence_required: false,
    }
    const next = await saveRequirements(
      rpc as unknown as ScopedRpc,
      jobId,
      previous,
      {
        ...previous,
        qualification_topics: [topicId],
        document_evidence_required: true,
      },
      'de, en',
    )
    expect(next.version).toBe(2)
    expect(rpc).toHaveBeenCalledWith('save_job_matching_requirements', {
      p_job_id: jobId,
      p_expected_version: 1,
      p_payload: {
        qualification_topics: [topicId],
        teaching_languages: ['de', 'en'],
        document_evidence_required: true,
      },
      p_admin_override: true,
    })
  })

  it('JobStaffingCandidateForm keeps combobox and lecturer cards mounted while filtering live', async () => {
    const alice = '55555555-5555-4555-8555-555555555555'
    const bob = '66666666-6666-4666-8666-666666666666'
    const wrapper = mount(JobStaffingCandidateForm, {
      props: {
        search: '',
        chosen: '',
        reason: '',
        exception: false,
        people: [
          { id: alice, name: 'Alice Weber', eligibility: 'eligible', terms_version: 1, quote: null },
          { id: bob, name: 'Bob Richter', eligibility: 'exception_available', terms_version: 1, quote: null },
        ],
        loading: false,
        submitting: false,
        pending: false,
        canSubmit: false,
      },
    })
    await wrapper.setProps({ search: 'Alice' })
    await nextTick()
    expect(wrapper.find('select').exists()).toBe(true)
    expect(wrapper.text()).toContain('Alice Weber')
    expect(wrapper.text()).not.toContain('Bob Richter')
    wrapper.unmount()
  })

  it('Exchange template mode strips run/offer/materials and audienceOverride switches company vs marketplace', async () => {
    const pkg: CourseJsonPackage = {
      format: 'luminovia.course',
      version: 1,
      organisation_name: 'Alpha GmbH',
      course: {
        title: 'Projektkurs',
        description: 'Ausführliche Kursbeschreibung',
        syllabus: 'Modul 1: Grundlagen\nModul 2: Praxis',
        prerequisites: 'Keine Vorkenntnisse nötig',
        exam_required: true,
        topics: [{ kind: 'topic', label_de: 'Projektmanagement', label_en: 'Project Management' }],
        planning_budget: { amount: 1500, currency: 'EUR', rate_unit: 'fixed_total' },
      },
      run: {
        time_zone: 'Europe/Berlin',
        delivery_type: 'onsite',
        venue: 'Berlin Mitte, Raum 204',
        teaching_language: 'de',
        exam_required: true,
        sessions: [
          { starts_at: '2038-03-10T09:00:00Z', ends_at: '2038-03-10T12:30:00Z' },
          { starts_at: '2038-03-11T09:00:00Z', ends_at: '2038-03-11T12:00:00Z' },
        ],
      },
      offer: {
        linked_course: true,
        title: 'Projektkurs Auftrag',
        description: 'Auftrag für erfahrenes Lehrteam',
        audience: 'marketplace',
        publication: 'draft',
        terms: 'Standardbedingungen für den Lehrauftrag',
        requires_contract: true,
        claim_deadline: '2038-03-01T12:00:00Z',
        pricing: {
          basis: 'gross',
          amount: 1200,
          total_amount: 1200,
          rate_unit: 'fixed_total',
          currency: 'EUR',
          platform_percent: 15,
        },
      },
      materials: [],
    }
    const staffAccess: Access = {
      scope: 'staff',
      offers: true,
      companies: [{ id: orgId, name: 'Alpha GmbH' }],
    }
    const batch = await readCourseJsonBatch([
      new File([JSON.stringify(pkg)], 'projektkurs.json', { type: 'application/json' }),
    ])
    const entry = batch[0]!
    expect(entry.status).toBe('ready')
    const ready = entry as CourseJsonBatchReadyEntry
    const review = localReview([ready], staffAccess, orgId)
    const row = review.rows[0]!
    const templateSel = reviewedAction(row, ready, orgId, 'staff', 'template', false)
    expect(templateSel.templateOnly).toBe(true)

    const templatePlan = await createCourseJsonBatchPlan([templateSel], actor, 'staff')
    expect(templatePlan[0]?.packageData.run).toBeNull()
    expect(templatePlan[0]?.packageData.offer).toBeNull()
    expect(templatePlan[0]?.packageData.materials).toEqual([])

    const companySel = reviewedAction(row, ready, orgId, 'staff', 'publish', false, null, {
      audienceOverride: 'company',
      requiresContractOverride: false,
    })
    const companyPlan = await createCourseJsonBatchPlan([companySel], actor, 'staff')
    expect(companyPlan[0]?.packageData.offer?.audience).toBe('company')
    expect(companyPlan[0]?.packageData.offer?.pricing).toBeUndefined()

    const marketSel = reviewedAction(row, ready, orgId, 'staff', 'publish', false, null, {
      audienceOverride: 'marketplace',
      requiresContractOverride: true,
    })
    const marketPlan = await createCourseJsonBatchPlan([marketSel], actor, 'staff')
    expect(marketPlan[0]?.packageData.offer?.audience).toBe('marketplace')
    expect(marketPlan[0]?.packageData.offer?.requires_contract).toBe(true)
  })

  it('Navigation gates /orders to teaching roles or jobs.manage and nests /admin/announcements under /admin/platform', () => {
    const internal: Installation = { edition: 'internal', academy: false, lms: false, writable: true }
    const pages = new Set([
      '/orders',
      '/admin',
      '/admin/platform',
      '/admin/announcements',
      '/admin/platform/support',
    ])
    const guestLinks = navigation(internal, [], pages, '/orders', false, ['guest']).flatMap((g) => g.items)
    expect(guestLinks.map((i) => i.to)).not.toContain('/orders')

    const lecturerLinks = navigation(internal, [], pages, '/orders', false, ['lecturer']).flatMap(
      (g) => g.items,
    )
    expect(lecturerLinks.map((i) => i.to)).toContain('/orders')

    const managerLinks = navigation(internal, ['jobs.manage'], pages, '/orders', false, ['client']).flatMap(
      (g) => g.items,
    )
    expect(managerLinks.map((i) => i.to)).toContain('/orders')

    const annLinks = navigation(
      internal,
      ['users.manage', 'support.manage'],
      pages,
      '/admin/announcements',
      false,
      ['admin'],
    ).flatMap((g) => g.items)
    expect(annLinks.filter((i) => i.active).map((i) => i.to)).toEqual(['/admin/platform'])
  })
})
