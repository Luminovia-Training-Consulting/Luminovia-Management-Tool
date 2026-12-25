// @vitest-environment happy-dom
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { flushPromises, mount } from '@vue/test-utils'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'

const toastAdd = vi.fn()
vi.mock('#imports', async (importOriginal) => ({
  ...(await importOriginal<typeof import('#imports')>()),
  useToast: () => ({ add: toastAdd }),
}))

import CompanyContacts from '~/components/molecules/CompanyContacts.vue'
import CompanyVenuesPanel from '~/components/organisms/CompanyVenuesPanel.vue'
import CourseInspectorActions from '~/components/organisms/CourseInspectorActions.vue'
import FinanceInvoiceList from '~/components/organisms/FinanceInvoiceList.vue'
import TemplateReview from '~/components/organisms/TemplateReview.vue'
import { useSelection } from '~/composables/useSelection'
import type { CompanyContact } from '~/lib/company-directory'
import {
  deletionContactChoices,
  humanizeDeletionDependency,
  reassignOrganisationContact,
} from '~/lib/entity-removal'
import type { FinanceInvoice } from '~/lib/finance'
import type { Venue } from '../shared/courses/delivery-schema'

const mounted: Array<{ unmount: () => void }> = []
function track<T extends { unmount: () => void }>(wrapper: T): T {
  mounted.push(wrapper)
  return wrapper
}

afterEach(() => {
  while (mounted.length) mounted.pop()?.unmount()
  document.body.innerHTML = ''
  toastAdd.mockClear()
})

const contact = (n: number, archived_at: string | null = null): CompanyContact => ({
  id: `c4000000-0000-4000-8000-00000000000${n}`,
  organisation_id: 'c1000000-0000-4000-8000-000000000001',
  name: `Kontakt ${n}`,
  position: null,
  email: `k${n}@example.org`,
  phone: null,
  archived_at,
})

const venue = (n: number, archived_at: string | null = null): Venue => ({
  id: `d4000000-0000-4000-8000-00000000000${n}`,
  revision: 1,
  is_default: n === 1 && !archived_at,
  archived_at,
  details: {
    name: `Standort ${n}`,
    street: 'Musterstr.',
    house_number: String(n),
    postal_code: '10115',
    city: n === 1 ? 'Berlin' : 'München',
    country: 'Deutschland',
    room: '',
    time_zone: 'Europe/Berlin',
  },
})

const invoice = (n: number): FinanceInvoice => ({
  id: `e4000000-0000-4000-8000-00000000000${n}`,
  number: `RE-2026-00${n}`,
  status: 'submitted',
  user_id: 'f1000000-0000-4000-8000-000000000001',
  user_name: 'Dozent A',
  issued_on: '2026-01-10',
  due_on: '2026-01-24',
  currency: 'EUR',
  total_amount: 100 * n,
  paid_amount: 0,
  document_version_id: `f4000000-0000-4000-8000-00000000000${n}`,
  note: null,
  labels: [],
  version: 1,
  created_at: '2026-01-10T10:00:00Z',
})

describe('useSelection Shift-select', () => {
  it('supports backwards-compatible toggle and forward/backward Shift-range selection', () => {
    const sel = useSelection()
    const order = ['a', 'b', 'c', 'd', 'e']

    sel.toggle('b')
    expect(sel.selected.value).toEqual(['b'])

    sel.toggle('d', { shiftKey: true, orderedIds: order })
    expect(sel.selected.value).toEqual(['b', 'c', 'd'])

    // Backward range deselect when clicking an already selected item with Shift
    sel.toggle('b', { checked: false, shiftKey: true, orderedIds: order })
    expect(sel.selected.value).toEqual([])

    // Explicit boolean arg remains backwards compatible
    sel.toggle('a', true)
    sel.toggle('c', { checked: true, shiftKey: true, orderedIds: order })
    expect(sel.selected.value).toEqual(['a', 'b', 'c'])

    sel.clear()
    expect(sel.selected.value).toEqual([])
    expect(sel.lastSelectedId.value).toBe('')
  })
})

describe('entity-removal centralization and contact reassignment RPCs', () => {
  it('humanizes all newly added schema-qualified dependency names in German', () => {
    expect(humanizeDeletionDependency('private.website_enquiries')).toBe('Webseitenanfragen')
    expect(humanizeDeletionDependency('private.support_tickets')).toBe('Supportanfragen')
    expect(humanizeDeletionDependency('private.training_venues')).toBe('Standorte')
    expect(humanizeDeletionDependency('private.course_workspace_settings')).toBe('Kurseinstellungen')
    expect(humanizeDeletionDependency('private.company_dispatch_settings')).toBe('Versandeinstellungen')
    expect(humanizeDeletionDependency('public.payment_records')).toBe('Zahlungen')
  })

  it('calls deletion_contact_choices and reassign_organisation_contact with exact parameters', async () => {
    const planId = 'a1000000-0000-4000-8000-000000000010'
    const replacementId = 'a1000000-0000-4000-8000-000000000011'
    const session = { user: { id: 'a1000000-0000-4000-8000-000000000099' }, access_token: 'tok' } as Session
    const abortSignal = vi
      .fn()
      .mockResolvedValueOnce({
        data: { items: [{ id: replacementId, name: 'Ersatz Person' }], next_cursor: null },
        status: 200,
        error: null,
      })
      .mockResolvedValueOnce({
        data: { course_count: 2, company_default_count: 1 },
        status: 200,
        error: null,
      })
    const setHeader = vi.fn(() => ({ abortSignal }))
    const rpc = vi.fn(() => ({ setHeader }))
    const client = {
      auth: { getSession: vi.fn().mockResolvedValue({ data: { session } }) },
      rpc,
    } as unknown as SupabaseClient
    const ctx = { client, session, signal: new AbortController().signal }

    const choices = await deletionContactChoices(ctx, planId, { search: '  Ersatz  ', afterId: null })
    expect(choices.items).toEqual([{ id: replacementId, name: 'Ersatz Person' }])
    expect(rpc).toHaveBeenCalledWith('deletion_contact_choices', {
      p_plan_id: planId,
      p_search: 'Ersatz',
      p_after_id: null,
    })

    const result = await reassignOrganisationContact(ctx, planId, replacementId)
    expect(result).toEqual({ course_count: 2, company_default_count: 1 })
    expect(rpc).toHaveBeenLastCalledWith('reassign_organisation_contact', {
      p_plan_id: planId,
      p_replacement_id: replacementId,
    })
  })
})

describe('TemplateReview centralization, DELETE trimming, dynamic counts, and skip', () => {
  it('renders template counts dynamically, trims DELETE, and supports canSkip', async () => {
    const wrapper = track(
      mount(TemplateReview, {
        props: {
          plan: {
            plan_id: 'a1000000-0000-4000-8000-000000000002',
            id: 'a1000000-0000-4000-8000-000000000001',
            kind: 'course_template',
            label: 'Vorlage A',
            expires_at: '2099-01-01T10:00:00Z',
            can_confirm: true,
            blockers: [],
            counts: {
              'public.course_templates': 1,
              'public.course_template_topics': 4,
              'private.course_template_planning_budgets': 2,
            },
          },
          linked: [],
          busy: false,
          acknowledged: true,
          confirmation: ' DELETE ',
        },
      }),
    )

    expect(wrapper.text()).toContain('Kursvorlagen (1)')
    expect(wrapper.text()).toContain('Vorlagenthemen (4)')
    expect(wrapper.text()).toContain('Planungsbudgets (2)')

    const confirmBtn = wrapper
      .findAll('button')
      .find((btn) => btn.text().trim() === 'Jetzt endgültig löschen')!
    expect(confirmBtn.attributes('disabled')).toBeUndefined()
    await confirmBtn.trigger('click')
    expect(wrapper.emitted('update:confirmation')?.[0]).toEqual(['DELETE'])
    expect(wrapper.emitted('confirm')).toEqual([[]])

    const blocked = track(
      mount(TemplateReview, {
        props: {
          plan: {
            plan_id: 'a1000000-0000-4000-8000-000000000002',
            id: 'a1000000-0000-4000-8000-000000000001',
            kind: 'course_template',
            label: 'Vorlage B',
            expires_at: '2099-01-01T10:00:00Z',
            can_confirm: false,
            blockers: [{ kind: 'private.website_enquiries', count: 1 }],
            counts: { 'public.course_templates': 1 },
          },
          linked: [],
          busy: false,
          canSkip: true,
          acknowledged: false,
          confirmation: '',
        },
      }),
    )
    expect(blocked.text()).toContain('Webseitenanfragen (1)')
    const skipBtn = blocked.findAll('button').find((btn) => btn.text().trim() === 'Überspringen')!
    await skipBtn.trigger('click')
    expect(blocked.emitted('skip')).toEqual([[]])
  })
})

describe('CourseInspectorActions and follow-up wiring', () => {
  it('keeps failure and saving messages visible on xl viewports', () => {
    const wrapper = track(
      mount(CourseInspectorActions, {
        props: {
          canPlan: true,
          manageOrders: true,
          reviewing: false,
          allowed: false,
          saving: true,
          checking: false,
          hasAttempt: false,
          hasPendingSelected: false,
          failure: 'Fehler beim Prüfen',
          previewError: '',
          acknowledged: false,
          confirmation: '',
        },
      }),
    )
    expect(wrapper.html()).not.toContain('xl:hidden')
    expect(wrapper.text()).toContain('Fehler beim Prüfen')
    expect(wrapper.text()).toContain('Löschvorgang wird geprüft …')
  })

  it('wires canArchive in CourseDirectoryPanel/CourseDirectoryCard, clearSelection on close, and @skip in FileArchive', () => {
    const panel = readFileSync(
      resolve(__dirname, '../app/components/templates/CourseDirectoryPanel.vue'),
      'utf8',
    )
    const card = readFileSync(
      resolve(__dirname, '../app/components/organisms/CourseDirectoryCard.vue'),
      'utf8',
    )
    const archive = readFileSync(resolve(__dirname, '../app/components/templates/FileArchive.vue'), 'utf8')
    const adminDeletions = readFileSync(
      resolve(__dirname, '../app/components/templates/AdminDeletions.vue'),
      'utf8',
    )
    expect(panel).toContain(':can-archive="isAdmin"')
    expect(panel).toContain('@close="clearSelection()"')
    expect(card).toContain(':can-archive="Boolean(canArchive)"')
    expect(archive).toContain(':can-skip="deleteQueue.length > 1"')
    expect(archive).toContain('@skip="skipDeleteItem"')
    expect(adminDeletions).toContain(':can-skip="queue.length > 1"')
  })
})

describe('CompanyContacts single archive and confirmation modal', () => {
  it('requires confirmation before single-contact archiving and emits bulk-archive', async () => {
    const rows = [contact(1), contact(2, '2026-01-01T00:00:00Z')]
    const wrapper = track(
      mount(CompanyContacts, {
        attachTo: document.body,
        props: { rows, loading: false, more: false, canArchive: true },
      }),
    )

    const archiveBtn = wrapper.findAll('button').find((btn) => btn.text().trim() === 'Kontakt archivieren')!
    expect(archiveBtn).toBeDefined()
    await archiveBtn.trigger('click')
    await flushPromises()
    await nextTick()

    expect(wrapper.emitted('bulk-archive')).toBeUndefined()
    const confirmBtn = Array.from(document.body.querySelectorAll('button')).find(
      (btn) => btn.textContent?.trim() === 'Archivierung bestätigen',
    )!
    expect(confirmBtn).toBeDefined()
    confirmBtn.click()
    await flushPromises()
    expect(wrapper.emitted('bulk-archive')?.[0]).toEqual([[rows[0]]])
  })
})

describe('CompanyVenuesPanel filter, confirm modal, and sequential bulk queue', () => {
  it('confirms venue archiving and processes bulk selections sequentially', async () => {
    const v1 = venue(1)
    const v2 = venue(2)
    const wrapper = track(
      mount(CompanyVenuesPanel, {
        attachTo: document.body,
        props: {
          venues: [v1, v2],
          loading: false,
          error: undefined,
          venueForm: undefined,
          editingVenue: undefined,
          busy: false,
          notice: '',
          formError: '',
        },
      }),
    )

    const selectAll = wrapper.findAll('button').find((btn) => btn.text().trim() === 'Alle auswählen')!
    await selectAll.trigger('click')
    const bulkArchive = wrapper.findAll('button').find((btn) => btn.text().includes('Archivieren (2)'))!
    await bulkArchive.trigger('click')
    await flushPromises()
    await nextTick()

    expect(wrapper.emitted('toggleArchive')).toBeUndefined()
    const confirmBtn = Array.from(document.body.querySelectorAll('button')).find(
      (btn) => btn.textContent?.trim() === 'Archivierung bestätigen',
    )!
    confirmBtn.click()
    await flushPromises()

    expect(wrapper.emitted('toggleArchive')).toEqual([[v1]])
    await wrapper.setProps({ busy: true })
    await wrapper.setProps({ busy: false })
    expect(wrapper.emitted('toggleArchive')).toEqual([[v1], [v2]])
  })
})

describe('FinanceInvoiceList admin bulk delete hook', () => {
  it('emits bulkDelete only when staff and canDelete are enabled', async () => {
    const inv1 = invoice(1)
    const wrapper = track(
      mount(FinanceInvoiceList, {
        props: {
          linked: false,
          loading: false,
          invoices: [inv1],
          cursor: null,
          selectedInvoice: '',
          payments: [],
          paymentLoading: false,
          reversing: false,
          reverseError: false,
          staff: true,
          canDelete: true,
          search: '',
          status: '',
          currency: '',
        },
      }),
    )

    const cb = wrapper.find('[aria-label="Rechnung RE-2026-001 auswählen"]')
    await cb.trigger('click')
    await nextTick()
    const delBtn = wrapper.findAll('button').find((btn) => btn.text().includes('Endgültig löschen (1)'))!
    expect(delBtn).toBeDefined()
    await delBtn.trigger('click')
    expect(wrapper.emitted('bulkDelete')?.[0]).toEqual([[inv1]])
  })
})
