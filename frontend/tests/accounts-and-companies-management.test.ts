// @vitest-environment happy-dom
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { nextTick, reactive, ref } from 'vue'

const mocks = vi.hoisted(() => ({
  downloadCsv: vi.fn(),
  downloadJson: vi.fn(),
  routerReplace: vi.fn(),
  routeQuery: {} as Record<string, string | undefined>,
  lmsEnabled: true,
  transferOpen: vi.fn().mockResolvedValue(undefined),
  membershipCompanies: vi.fn(),
  freshFields: vi.fn(),
  previewEntityDeletion: vi.fn(),
  deletionAccess: vi.fn(),
  portalClient: {} as SupabaseClient,
  sessionRef: null as unknown,
  permissionsRef: null as unknown,
  toastAdd: vi.fn(),
}))

vi.mock('#imports', async (importOriginal) => ({
  ...(await importOriginal<typeof import('#imports')>()),
  useToast: () => ({ add: mocks.toastAdd }),
}))

vi.mock('vue-router', async (importOriginal) => {
  const actual = await importOriginal<typeof import('vue-router')>()
  return {
    ...actual,
    useRoute: () => ({ query: mocks.routeQuery }),
    useRouter: () => ({ replace: mocks.routerReplace }),
  }
})
vi.mock('~/composables/usePortal', () => ({
  usePortal: () => mocks.portalClient,
}))
vi.mock('~/composables/usePortalAuth', () => ({
  usePortalAuth: () => ({
    session: mocks.sessionRef,
    permissions: mocks.permissionsRef,
  }),
}))
vi.mock('~/composables/useInstallation', () => ({
  useInstallation: () => ({
    capabilities: { value: { lms: mocks.lmsEnabled } },
  }),
}))
vi.mock('~/lib/company-contracts', () => ({
  membershipCompanies: mocks.membershipCompanies,
}))
vi.mock('~/lib/company-edits', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../app/lib/company-edits')>()
  return {
    ...actual,
    freshFields: mocks.freshFields,
  }
})
vi.mock('~/lib/csv-export', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../app/lib/csv-export')>()
  return {
    ...actual,
    downloadCsv: mocks.downloadCsv,
    downloadJson: mocks.downloadJson,
  }
})
vi.mock('~/lib/entity-removal', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../app/lib/entity-removal')>()
  return {
    ...actual,
    deletionAccess: mocks.deletionAccess,
    previewEntityDeletion: mocks.previewEntityDeletion,
  }
})
vi.mock('~/components/templates/CompanyContracts.vue', () => ({
  __esModule: true,
  default: { name: 'CompanyContracts', template: '<div data-test="contracts" />' },
}))
vi.mock('~/components/templates/CompanyTransfer.vue', () => ({
  __esModule: true,
  default: {
    name: 'CompanyTransfer',
    props: ['ctx', 'company', 'contacts', 'hideTrigger'],
    setup(_props: unknown, { expose }: { expose: (exposed: Record<string, unknown>) => void }) {
      expose({ open: mocks.transferOpen, busy: false, canImport: true })
      return {}
    },
    template: '<div data-test="company-transfer" />',
  },
}))
vi.mock('~/components/templates/CompanyDispatch.vue', () => ({
  __esModule: true,
  default: { name: 'CompanyDispatch', template: '<div data-test="dispatch" />' },
}))
vi.mock('~/components/templates/CompanyParticipants.vue', () => ({
  __esModule: true,
  default: { name: 'CompanyParticipants', template: '<div data-test="participants" />' },
}))
vi.mock('~/components/templates/CompanyRoster.vue', () => ({
  __esModule: true,
  default: { name: 'CompanyRoster', template: '<div data-test="roster" />' },
}))
vi.mock('~/components/templates/TakeoverExemption.vue', () => ({
  __esModule: true,
  default: {
    name: 'TakeoverExemption',
    props: ['kind', 'id', 'silentDenied'],
    template: '<div data-test="takeover-exemption">{{ kind }}:{{ id }}</div>',
  },
}))

import PeopleRow from '../app/components/molecules/PeopleRow.vue'
import CompanyListCard from '../app/components/organisms/CompanyListCard.vue'
import CompanyMembers from '../app/components/organisms/CompanyMembers.vue'
import CompanyParticipantRow from '../app/components/organisms/CompanyParticipantRow.vue'
import PeopleRowActions from '../app/components/organisms/PeopleRowActions.vue'
import CompanyDirectory from '../app/components/templates/CompanyDirectory.vue'
import CompanyEdit from '../app/components/templates/CompanyEdit.vue'
import CompanyInspectorBody from '../app/components/templates/CompanyInspectorBody.vue'
import CompanySelfService from '../app/components/templates/CompanySelfService.vue'
import PermanentDeletionDialog from '../app/components/templates/PermanentDeletionDialog.vue'
import { companyInitials, type Company, type CompanyContext } from '../app/lib/company-directory'
import { editFields } from '../app/lib/company-edits'
import type { Person } from '../app/lib/people-directory'
import { clearPortalQueries } from '../app/lib/query-client'

const session = {
  user: { id: '30000000-0000-4000-8000-000000000001' },
  access_token: 'tok-test',
} as Session

const baseCtx: CompanyContext = {
  client: {} as SupabaseClient,
  session,
  permissions: ['organisations.manage', 'users.manage'],
  signal: new AbortController().signal,
}

const activeCompany: Company = {
  id: '10000000-0000-4000-8000-000000000001',
  name: 'Aktiv GmbH',
  country: 'DE',
  city: 'Berlin',
  industry: 'Beratung',
  time_zone: 'Europe/Berlin',
  tags: ['VIP', 'IT', 'DACH', 'Cloud', 'Enterprise'],
  archived_at: null,
  contact_count: 3,
  primary_contact_name: 'Erika Muster',
  primary_contact_email: 'erika@aktiv.example',
  active_course_count: 4,
  active_order_count: 2,
  active_contract_count: 1,
  member_count: 5,
  lms_enabled: true,
}

const blockedCompany: Company = {
  id: '10000000-0000-4000-8000-000000000002',
  name: 'Gesperrt AG',
  country: 'AT',
  city: 'Wien',
  industry: 'Training',
  time_zone: 'Europe/Vienna',
  tags: [],
  archived_at: '2026-12-01T10:00:00Z',
  lms_enabled: false,
}

const blockedPerson: Person = {
  id: '20000000-0000-4000-8000-000000000001',
  display_name: 'Anna Dozentin',
  bio_de: null,
  bio_en: null,
  country: 'DE',
  luminovia_user_id: 'LUM-001',
  account: {
    id: '20000000-0000-4000-8000-000000000001',
    luminovia_user_id: 'LUM-001',
    display_name: 'Anna Dozentin',
    active: false,
    roles: ['lecturer'],
    can_assign_roles: true,
    can_resend_setup: false,
  },
}

const emptyListState = {
  rows: [],
  loading: false,
  more: false,
  failure: undefined,
}

const routerLinkStub = {
  props: ['to'],
  template: "<a :href=\"typeof to === 'string' ? to : ''\"><slot /></a>",
}

beforeEach(() => {
  vi.clearAllMocks()
  clearPortalQueries()
  mocks.routeQuery = reactive({})
  mocks.lmsEnabled = true
  mocks.sessionRef = ref(session)
  mocks.permissionsRef = ref(['organisations.manage', 'users.manage'])
  mocks.portalClient = {
    auth: { getSession: vi.fn().mockResolvedValue({ data: { session } }) },
    functions: {
      invoke: vi.fn().mockResolvedValue({ data: [], error: null }),
    },
    rpc: vi.fn().mockImplementation((name: string, args?: Record<string, unknown>) => {
      let data: unknown = []
      if (name === 'organisation_directory' && args?.p_lookup === 'companies') {
        data = [activeCompany, blockedCompany]
      } else if (name === 'commission_access') {
        data = { can_manage_client_memberships: true }
      } else if (name === 'company_employee_accounts') {
        data = { items: [], has_more: false }
      }
      const builder = {
        setHeader: () => builder,
        abortSignal: () => Promise.resolve({ data, error: null, status: 200 }),
      }
      return builder
    }),
  } as unknown as SupabaseClient
  mocks.deletionAccess.mockResolvedValue({ can_admin: true, kinds: ['organisation'] })
  mocks.freshFields.mockResolvedValue(editFields(activeCompany, ''))
  mocks.membershipCompanies.mockResolvedValue([{ id: activeCompany.id, name: activeCompany.name }])
  mocks.routerReplace.mockImplementation(({ query }: { query: Record<string, string | undefined> }) => {
    for (const key of Object.keys(mocks.routeQuery)) delete mocks.routeQuery[key]
    Object.assign(mocks.routeQuery, query)
  })
})

afterEach(() => {
  document.body.innerHTML = ''
})

async function openDropdown(wrapper: ReturnType<typeof mount>, triggerText: string) {
  const trigger = wrapper.findAll('button').find((btn) => btn.text().includes(triggerText))
  expect(trigger).toBeDefined()
  await trigger!.trigger('pointerdown', { button: 0, ctrlKey: false, pointerType: 'mouse' })
  await trigger!.trigger('click')
  await flushPromises()
  await nextTick()
}

async function clickTab(tab: ReturnType<ReturnType<typeof mount>['find']>) {
  await tab.trigger('pointerdown', { button: 0, ctrlKey: false, pointerType: 'mouse' })
  await tab.trigger('mousedown', { button: 0 })
  await tab.trigger('click')
  await flushPromises()
  await nextTick()
}

async function openDropdownByAriaLabel(wrapper: ReturnType<typeof mount>, label: string) {
  const trigger = wrapper.find(`button[aria-label="${label}"]`)
  expect(trigger.exists()).toBe(true)
  await trigger.trigger('pointerdown', { button: 0, ctrlKey: false, pointerType: 'mouse' })
  await trigger.trigger('click')
  await flushPromises()
  await nextTick()
}

describe('PeopleRow', () => {
  it('tints blocked account rows and keeps Gesperrt badge and Konto aktivieren directly accessible', () => {
    const wrapper = mount(PeopleRow, {
      global: { stubs: { RouterLink: routerLinkStub } },
      props: {
        person: blockedPerson,
        inspect: false,
        allowed: false,
        busy: false,
        blocked: false,
        details: false,
        expanded: false,
        activation: true,
      },
    })
    expect(wrapper.get('article').classes()).toContain('bg-danger/5')
    expect(wrapper.text()).toContain('Gesperrt')
    expect(wrapper.findAll('button').some((btn) => btn.text().trim() === 'Konto aktivieren')).toBe(true)
    wrapper.unmount()
  })

  it('displays email confirmation, pending invite, failed mail, and sign-in metadata badges', () => {
    const confirmed = mount(PeopleRow, {
      global: { stubs: { RouterLink: routerLinkStub } },
      props: {
        person: {
          ...blockedPerson,
          account: {
            id: blockedPerson.id,
            luminovia_user_id: 'LUM-001',
            display_name: 'Anna Dozentin',
            active: true,
            roles: ['lecturer'],
            can_assign_roles: true,
            can_resend_setup: false,
            email: 'anna@example.invalid',
            email_confirmed_at: '2026-12-01T10:00:00Z',
            last_sign_in_at: '2026-12-10T12:30:00Z',
            invite_status: 'sent',
            invite_sent_at: '2026-11-30T09:00:00Z',
          },
        },
        inspect: false,
        allowed: false,
        busy: false,
        blocked: false,
        details: false,
        expanded: false,
        activation: false,
      },
    })
    expect(confirmed.text()).toContain('anna@example.invalid')
    expect(confirmed.text()).toContain('E-Mail bestätigt')
    expect(confirmed.text()).toContain('Zuletzt aktiv')
    confirmed.unmount()

    const pending = mount(PeopleRow, {
      global: { stubs: { RouterLink: routerLinkStub } },
      props: {
        person: {
          ...blockedPerson,
          account: {
            id: blockedPerson.id,
            luminovia_user_id: 'LUM-002',
            display_name: 'Bernd Neu',
            active: true,
            roles: ['client'],
            can_assign_roles: true,
            can_resend_setup: true,
            email: 'bernd@example.invalid',
            email_confirmed_at: null,
            last_sign_in_at: null,
            invite_status: 'sent',
            invite_sent_at: '2026-12-20T08:00:00Z',
          },
        },
        inspect: false,
        allowed: true,
        busy: false,
        blocked: false,
        details: false,
        expanded: false,
        activation: false,
      },
    })
    expect(pending.text()).toContain('Einladungsmail gesendet · Bestätigung offen')
    expect(pending.text()).toContain('Noch nicht angemeldet')
    expect(
      pending.findAll('button').some((btn) => btn.text().includes('Bestätigungsmail erneut senden')),
    ).toBe(true)
    pending.unmount()

    const failed = mount(PeopleRow, {
      global: { stubs: { RouterLink: routerLinkStub } },
      props: {
        person: {
          ...blockedPerson,
          account: {
            id: blockedPerson.id,
            luminovia_user_id: 'LUM-003',
            display_name: 'Clara Fehler',
            active: true,
            roles: ['client'],
            can_assign_roles: true,
            can_resend_setup: true,
            email: 'clara@example.invalid',
            email_confirmed_at: null,
            last_sign_in_at: null,
            invite_status: 'failed',
            invite_sent_at: null,
          },
        },
        inspect: false,
        allowed: true,
        busy: false,
        blocked: false,
        details: false,
        expanded: false,
        activation: false,
      },
    })
    expect(failed.text()).toContain('Mail-Zustellung fehlgeschlagen')
    failed.unmount()
  })
})

describe('PeopleRowActions', () => {
  it('renders Rollen bearbeiten directly and moves secondary and delete actions into the dropdown', async () => {
    const personId = '20000000-0000-4000-8000-000000000002'
    const wrapper = mount(PeopleRowActions, {
      attachTo: document.body,
      props: {
        personId,
        canEditProfile: true,
        canEditApi: true,
        canEditRoles: true,
        canManageContracts: true,
        canManageTakeover: true,
        canDeleteAccount: true,
        editing: '',
        blocked: false,
      },
    })

    const topButtons = wrapper.findAll('button').map((btn) => btn.text().trim())
    expect(topButtons).toContain('Rollen bearbeiten')
    expect(topButtons).toContain('Weitere Aktionen')
    expect(topButtons).not.toContain('Profil bearbeiten')
    expect(topButtons).not.toContain('Buchungsausnahme')
    expect(topButtons).not.toContain('Verträge verwalten')
    expect(topButtons).not.toContain('Account endgültig löschen')

    await openDropdown(wrapper, 'Weitere Aktionen')
    const menuItems = Array.from(document.body.querySelectorAll('[role="menuitem"]'))
    const labels = menuItems.map((el) => el.textContent?.trim())
    expect(labels).toEqual([
      'Profil bearbeiten',
      'Buchungsausnahme',
      'Verträge verwalten',
      'API-Zugriff',
      'Account endgültig löschen',
    ])

    ;(menuItems[2] as HTMLElement).click()
    await nextTick()
    expect(wrapper.emitted('open-contracts')).toEqual([[personId]])

    await openDropdown(wrapper, 'Weitere Aktionen')
    const reopenedItems = Array.from(document.body.querySelectorAll('[role="menuitem"]'))
    ;(reopenedItems[4] as HTMLElement).click()
    await nextTick()
    expect(wrapper.emitted('delete-account')).toEqual([[]])

    await wrapper.setProps({ editing: 'profile-' + personId })
    expect(wrapper.findAll('button').some((btn) => btn.text().trim() === 'Bearbeitung schließen')).toBe(true)
    wrapper.unmount()
  })
})

describe('CompanyListCard', () => {
  it('renders responsive Unternehmenskacheln with avatars, O0-B summary strip, tags, badges, and O(1) Set selection', async () => {
    expect(companyInitials('Aktiv GmbH')).toBe('AG')
    expect(companyInitials('Luminovia')).toBe('LU')
    expect(companyInitials('')).toBe('U')

    const wrapper = mount(CompanyListCard, {
      attachTo: document.body,
      props: {
        filtered: [activeCompany, blockedCompany],
        totalLoaded: 2,
        selectedSet: new Set([activeCompany.id]),
        selectable: true,
        canDelete: true,
        loading: false,
        more: false,
      },
    })

    const grid = wrapper.get('ul')
    expect(grid.classes()).toEqual(
      expect.arrayContaining(['grid-cols-1', 'md:grid-cols-2', 'xl:grid-cols-3']),
    )

    const tiles = wrapper.findAll('ul > li')
    expect(tiles).toHaveLength(2)

    const activeTile = tiles[0]!
    expect(activeTile.text()).toContain('AG')
    expect(activeTile.text()).toContain('Aktiv GmbH')
    expect(activeTile.text()).toContain('Aktiv')
    expect(activeTile.text()).toContain('LMS')
    expect(activeTile.text()).toContain('Erika Muster · erika@aktiv.example')
    expect(activeTile.text()).toContain('Kontakte')
    expect(activeTile.text()).toContain('Mitarbeitende')
    expect(activeTile.text()).toContain('Kurse')
    expect(activeTile.text()).toContain('Aufträge')
    expect(activeTile.text()).toContain('Verträge')
    expect(activeTile.text()).toContain('+1')
    expect(activeTile.get('button[role="checkbox"]').attributes('aria-checked')).toBe('true')

    const blockedTile = tiles[1]!
    expect(blockedTile.classes()).toContain('bg-danger/5')
    expect(blockedTile.text()).toContain('Gesperrt AG')
    expect(blockedTile.text()).toContain('Gesperrt')
    expect(blockedTile.text()).toContain('Kein LMS')
    const badge = blockedTile.findAll('span').find((span) => span.text().trim() === 'Gesperrt')
    expect(badge?.classes()).toContain('text-error')

    await openDropdownByAriaLabel(wrapper, 'Aktionen für Aktiv GmbH')
    const items = Array.from(document.body.querySelectorAll('[role="menuitem"]'))
    expect(items.map((el) => el.textContent?.trim())).toEqual([
      'Öffnen',
      'Bearbeiten',
      'Sperren',
      'Endgültig löschen',
    ])
    ;(items[1] as HTMLElement).click()
    await nextTick()
    expect(wrapper.emitted('edit')).toEqual([[activeCompany]])

    await openDropdownByAriaLabel(wrapper, 'Aktionen für Aktiv GmbH')
    const reopened = Array.from(document.body.querySelectorAll('[role="menuitem"]'))
    ;(reopened[2] as HTMLElement).click()
    await nextTick()
    expect(wrapper.emitted('toggle-block')).toEqual([[activeCompany]])

    await openDropdownByAriaLabel(wrapper, 'Aktionen für Aktiv GmbH')
    const reopenedDelete = Array.from(document.body.querySelectorAll('[role="menuitem"]'))
    ;(reopenedDelete[3] as HTMLElement).click()
    await nextTick()
    expect(wrapper.emitted('delete')).toEqual([[activeCompany]])

    wrapper.unmount()
  })
})

describe('CompanyInspectorBody', () => {
  it('keeps Unternehmen bearbeiten directly visible and confirms blocking an active company', async () => {
    const wrapper = mount(CompanyInspectorBody, {
      global: { stubs: { NuxtLink: true } },
      props: {
        selected: activeCompany,
        edit: false,
        permissions: [],
        actor: '30000000-0000-4000-8000-000000000001',
        canViewMembers: false,
        contactsState: emptyListState,
        membersState: emptyListState,
        states: {},
        busy: '',
      },
    })

    const editBtn = wrapper.findAll('button').find((btn) => btn.text().trim() === 'Unternehmen bearbeiten')
    expect(editBtn).toBeDefined()
    await editBtn!.trigger('click')
    expect(wrapper.emitted('start-edit')).toEqual([[]])

    const blockBtn = wrapper.findAll('button').find((btn) => btn.text().includes('Unternehmen sperren'))
    expect(blockBtn).toBeDefined()
    await blockBtn!.trigger('click')
    expect(wrapper.emitted('toggle-block')).toBeUndefined()

    const confirmBtn = wrapper.findAll('button').find((btn) => btn.text().trim() === 'Sperrung bestätigen')
    expect(confirmBtn).toBeDefined()
    const cancelBtn = wrapper.findAll('button').find((btn) => btn.text().trim() === 'Abbrechen')
    expect(cancelBtn).toBeDefined()
    await cancelBtn!.trigger('click')
    expect(wrapper.emitted('toggle-block')).toBeUndefined()

    await wrapper
      .findAll('button')
      .find((btn) => btn.text().includes('Unternehmen sperren'))!
      .trigger('click')
    await wrapper
      .findAll('button')
      .find((btn) => btn.text().trim() === 'Sperrung bestätigen')!
      .trigger('click')
    expect(wrapper.emitted('toggle-block')).toEqual([[]])
    wrapper.unmount()
  })

  it('confirms unblocking a blocked company and displays blockError alerts', async () => {
    const wrapper = mount(CompanyInspectorBody, {
      global: { stubs: { NuxtLink: true } },
      props: {
        selected: blockedCompany,
        edit: false,
        permissions: [],
        actor: '30000000-0000-4000-8000-000000000001',
        canViewMembers: false,
        contactsState: emptyListState,
        membersState: emptyListState,
        states: {},
        busy: '',
        blockError: 'Statusänderung fehlgeschlagen.',
      },
    })

    expect(wrapper.get('[role="alert"]').text()).toContain('Statusänderung fehlgeschlagen.')

    const unblockBtn = wrapper.findAll('button').find((btn) => btn.text().includes('Unternehmen entsperren'))
    expect(unblockBtn).toBeDefined()
    await unblockBtn!.trigger('click')

    const confirmBtn = wrapper.findAll('button').find((btn) => btn.text().trim() === 'Entsperrung bestätigen')
    expect(confirmBtn).toBeDefined()
    await confirmBtn!.trigger('click')
    expect(wrapper.emitted('toggle-block')).toEqual([[]])
    wrapper.unmount()
  })

  it('surfaces TakeoverExemption and lazily emits load-members once when activating Mitarbeitende tab', async () => {
    const wrapper = mount(CompanyInspectorBody, {
      global: { stubs: { NuxtLink: true, CompanyDispatch: true, CoursePresetEditor: true } },
      props: {
        detail: baseCtx,
        selected: activeCompany,
        edit: false,
        permissions: ['organisations.manage'],
        actor: session.user.id,
        canViewMembers: true,
        contactsState: emptyListState,
        membersState: emptyListState,
        states: {},
        busy: '',
      },
    })
    await flushPromises()
    await nextTick()
    expect(wrapper.find('[data-test="takeover-exemption"]').text()).toContain(
      `organisation:${activeCompany.id}`,
    )
    expect(wrapper.emitted('load-members')).toBeUndefined()

    const membersTab = wrapper.findAll('[role="tab"]').find((tab) => tab.text().includes('Mitarbeitende'))
    expect(membersTab).toBeDefined()
    await clickTab(membersTab!)
    expect(wrapper.emitted('load-members')).toEqual([[]])

    const overviewTab = wrapper.findAll('[role="tab"]').find((tab) => tab.text().includes('Übersicht'))
    await clickTab(overviewTab!)
    await clickTab(membersTab!)
    expect(wrapper.emitted('load-members')).toHaveLength(1)
    wrapper.unmount()
  })
})

describe('CompanyDirectory', () => {
  it('consolidates PageHeader actions, exposes import/export/select/refresh, shows filter chips, and opens edit mode via quick action', async () => {
    const wrapper = mount(CompanyDirectory, {
      attachTo: document.body,
      global: { stubs: { NuxtLink: routerLinkStub } },
    })
    await flushPromises()
    await nextTick()

    const header = wrapper.get('header')
    expect(header.text()).toContain('Unternehmen anlegen')
    expect(header.text()).toContain('Aktionen')
    expect(header.text()).not.toContain('CSV exportieren')
    expect(header.text()).not.toContain('JSON exportieren')

    await openDropdown(wrapper, 'Aktionen')
    const menuItems = Array.from(document.body.querySelectorAll('[role="menuitem"]'))
    const labels = menuItems.map((el) => el.textContent?.trim())
    expect(labels).toContain('Unternehmen importieren')
    expect(labels).toContain('CSV exportieren')
    expect(labels).toContain('JSON exportieren')
    expect(labels).toContain('Alle auswählen')
    expect(labels).toContain('Aktualisieren')

    ;(menuItems.find((el) => el.textContent?.includes('Unternehmen importieren')) as HTMLElement).click()
    await nextTick()
    expect(mocks.transferOpen).toHaveBeenCalledTimes(1)

    await openDropdown(wrapper, 'Aktionen')
    const reopened = Array.from(document.body.querySelectorAll('[role="menuitem"]'))
    ;(reopened.find((el) => el.textContent?.includes('Alle auswählen')) as HTMLElement).click()
    await nextTick()
    expect(wrapper.text()).toContain('2 von 2 ausgewählt')

    const searchInput = wrapper.get('input[type="search"]')
    await searchInput.setValue('Aktiv')
    await nextTick()
    expect(wrapper.get('[aria-label="Aktive Filter"]').text()).toContain('Suche: Aktiv')
    await wrapper
      .findAll('button')
      .find((btn) => btn.text().trim() === 'Filter zurücksetzen')!
      .trigger('click')
    await nextTick()
    expect(wrapper.find('[aria-label="Aktive Filter"]').exists()).toBe(false)

    await openDropdownByAriaLabel(wrapper, 'Aktionen für Aktiv GmbH')
    const cardMenu = Array.from(document.body.querySelectorAll('[role="menuitem"]'))
    ;(cardMenu.find((el) => el.textContent?.trim() === 'Bearbeiten') as HTMLElement).click()
    await flushPromises()
    await nextTick()
    expect(document.body.textContent).toContain('Unternehmen bearbeiten')
    wrapper.unmount()
  })
})

describe('CompanyEdit', () => {
  it('offers IANA timezone suggestions through a datalist', async () => {
    const wrapper = mount(CompanyEdit, {
      props: { ctx: baseCtx, company: activeCompany },
    })
    await flushPromises()
    const listId = wrapper.find('input[list]').attributes('list')
    expect(listId).toBeTruthy()
    const options = wrapper.findAll(`datalist#${listId} option`).map((opt) => opt.attributes('value'))
    expect(options).toContain('Europe/Berlin')
    expect(options).toContain('UTC')
    wrapper.unmount()
  })
})

describe('CompanyMembers', () => {
  it('maps invite_status enum values to German labels during CSV export', async () => {
    const rows = [
      {
        id: '40000000-0000-4000-8000-000000000001',
        display_name: 'Sent User',
        active: true,
        added_at: '2026-12-01T10:00:00Z',
        can_manage: true,
      },
      {
        id: '40000000-0000-4000-8000-000000000002',
        display_name: 'Failed User',
        active: true,
        added_at: '2026-12-01T10:00:00Z',
        can_manage: true,
      },
      {
        id: '40000000-0000-4000-8000-000000000003',
        display_name: 'Confirmed User',
        active: true,
        added_at: '2026-12-01T10:00:00Z',
        can_manage: true,
      },
    ]
    const wrapper = mount(CompanyMembers, {
      global: { stubs: { NuxtLink: routerLinkStub } },
      props: {
        actor: session.user.id,
        company: activeCompany,
        rows,
        loading: false,
        more: false,
        busy: '',
        states: {},
        memberMeta: {
          [rows[0]!.id]: {
            email: 'sent@example.invalid',
            invite_status: 'sent',
            email_confirmed_at: null,
          },
          [rows[1]!.id]: {
            email: 'failed@example.invalid',
            invite_status: 'failed',
            email_confirmed_at: null,
          },
          [rows[2]!.id]: {
            email: 'confirmed@example.invalid',
            invite_status: 'sent',
            email_confirmed_at: '2026-12-02T12:00:00Z',
          },
        },
      },
    })
    const exportBtn = wrapper.findAll('button').find((btn) => btn.text().includes('CSV exportieren'))
    await exportBtn!.trigger('click')
    expect(mocks.downloadCsv).toHaveBeenCalledTimes(1)
    const exportedRows = mocks.downloadCsv.mock.calls[0]![2] as string[][]
    expect(exportedRows[0]![4]).toBe('Einladung gesendet')
    expect(exportedRows[1]![4]).toBe('Mail-Zustellung fehlgeschlagen')
    expect(exportedRows[2]![4]).toBe('Bestätigt')
    wrapper.unmount()
  })
})

describe('CompanyParticipantRow', () => {
  it('uses a div root rather than li so parent role=listitem remains valid HTML/ARIA', () => {
    const wrapper = mount(CompanyParticipantRow, {
      props: {
        participant: {
          user_id: '50000000-0000-4000-8000-000000000001',
          display_name: 'Lernende Person',
          luminovia_user_id: 'LUM-100',
          joined_at: '2026-11-01T10:00:00Z',
          company_reference: 'PN-42',
          class_name: 'Klasse A',
          class_id: null,
          version: 1,
        },
        classes: [],
        busy: false,
        lmsEnabled: false,
        coursesLoading: false,
        coursesHasMore: false,
      },
    })
    expect(wrapper.element.tagName).toBe('DIV')
    wrapper.unmount()
  })
})

describe('CompanySelfService', () => {
  it('syncs ?tab= query param, renders compact KPI strip, and links to /client/finance, /client/finance/analytics, and /learning', async () => {
    mocks.routeQuery.tab = 'contracts'
    const wrapper = mount(CompanySelfService, {
      global: { stubs: { NuxtLink: routerLinkStub } },
    })
    await flushPromises()
    await nextTick()

    const hrefs = wrapper.findAll('a').map((link) => link.attributes('href'))
    expect(hrefs).toContain('/client/finance')
    expect(hrefs).toContain('/client/finance/analytics')
    expect(hrefs).toContain('/learning')
    expect(wrapper.get('dl[aria-label="Unternehmensstatus"]').text()).toContain('Aktive Unternehmen')
    expect(wrapper.get('dl[aria-label="Unternehmensstatus"]').text()).toContain('LMS aktiv')

    const contractsTab = wrapper.findAll('[role="tab"]').find((tab) => tab.text().includes('Rahmenverträge'))
    expect(contractsTab?.attributes('data-state')).toBe('active')

    const participantsTab = wrapper.findAll('[role="tab"]').find((tab) => tab.text().includes('Teilnehmende'))
    await clickTab(participantsTab!)
    expect(mocks.routerReplace).toHaveBeenCalledWith({ query: { tab: 'participants' } })
    wrapper.unmount()
  })
})

describe('PermanentDeletionDialog', () => {
  it('renders Überspringen when canSkip is true and target is blocked and emits skip', async () => {
    mocks.previewEntityDeletion.mockResolvedValue({
      plan_id: '60000000-0000-4000-8000-000000000001',
      id: activeCompany.id,
      kind: 'organisation',
      label: activeCompany.name,
      expires_at: '2099-01-01T10:00:00Z',
      can_confirm: false,
      blockers: [{ kind: 'public.invoices', count: 2 }],
      counts: {},
    })
    const wrapper = mount(PermanentDeletionDialog, {
      attachTo: document.body,
      props: {
        open: true,
        ctx: baseCtx,
        kind: 'organisation',
        targetId: activeCompany.id,
        targetLabel: activeCompany.name,
        canSkip: true,
      },
    })
    await flushPromises()
    await nextTick()

    const skipBtn = Array.from(document.body.querySelectorAll('button')).find(
      (btn) => btn.textContent?.trim() === 'Überspringen',
    )
    expect(skipBtn).toBeDefined()
    skipBtn!.click()
    await nextTick()
    expect(wrapper.emitted('skip')).toEqual([[]])
    wrapper.unmount()
  })
})
