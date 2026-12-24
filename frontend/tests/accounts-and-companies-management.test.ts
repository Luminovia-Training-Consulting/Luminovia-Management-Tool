// @vitest-environment happy-dom
import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'

vi.mock('~/components/templates/CompanyContracts.vue', () => ({
  default: { name: 'CompanyContracts', template: '<div />' },
}))
vi.mock('~/components/templates/CompanyTransfer.vue', () => ({
  default: { name: 'CompanyTransfer', template: '<div />' },
}))
vi.mock('~/components/templates/CompanyDispatch.vue', () => ({
  default: { name: 'CompanyDispatch', template: '<div />' },
}))
vi.mock('~/components/templates/CompanyParticipants.vue', () => ({
  default: { name: 'CompanyParticipants', template: '<div />' },
}))

import PeopleRow from '../app/components/molecules/PeopleRow.vue'
import CompanyListCard from '../app/components/organisms/CompanyListCard.vue'
import PeopleRowActions from '../app/components/organisms/PeopleRowActions.vue'
import CompanyInspectorBody from '../app/components/templates/CompanyInspectorBody.vue'
import type { Company } from '../app/lib/company-directory'
import type { Person } from '../app/lib/people-directory'

const activeCompany: Company = {
  id: '10000000-0000-4000-8000-000000000001',
  name: 'Aktiv GmbH',
  country: 'DE',
  city: 'Berlin',
  industry: 'Beratung',
  time_zone: 'Europe/Berlin',
  tags: ['VIP'],
  archived_at: null,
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
}

const blockedPerson: Person = {
  id: '20000000-0000-4000-8000-000000000001',
  display_name: 'Anna Dozentin',
  bio_de: null,
  bio_en: null,
  country: 'DE',
  luminovia_user_id: 'LUM-001',
  account: {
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

const routerLinkStub = {
  props: ['to'],
  template: "<a :href=\"typeof to === 'string' ? to : ''\"><slot /></a>",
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
  it('keeps blocked companies visible with a destructive Gesperrt badge and danger tint', () => {
    const wrapper = mount(CompanyListCard, {
      props: {
        filtered: [activeCompany, blockedCompany],
        totalLoaded: 2,
        loading: false,
        more: false,
      },
    })
    const buttons = wrapper.findAll('li button')
    expect(buttons).toHaveLength(2)
    expect(buttons[0]!.text()).toContain('Aktiv GmbH')
    expect(buttons[0]!.text()).not.toContain('Gesperrt')
    expect(buttons[1]!.text()).toContain('Gesperrt AG')
    expect(buttons[1]!.text()).toContain('Gesperrt')
    expect(buttons[1]!.classes()).toContain('bg-danger/5')
    const badge = buttons[1]!.findAll('span').find((span) => span.text().trim() === 'Gesperrt')
    expect(badge?.classes()).toContain('text-danger')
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
})
