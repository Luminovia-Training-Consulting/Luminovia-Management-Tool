// @vitest-environment happy-dom
import USelect from '@nuxt/ui/components/Select.vue'
import { mount } from '@vue/test-utils'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
import HelpBrowser from '../app/components/organisms/HelpBrowser.vue'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import type { GuideModule, HelpCatalogue } from '../shared/help/guide'

const catalog = JSON.parse(
  readFileSync(resolve('public/help-catalogs/catalog.json'), 'utf8'),
) as HelpCatalogue
const lmsHelpGuides = JSON.parse(
  readFileSync(resolve('public/help-catalogs/lms-catalog.json'), 'utf8'),
) as GuideModule[]

const lmsIds = new Set(lmsHelpGuides.map((item) => item.id))
const staffIds = new Set([
  'admin',
  'accounts',
  'admin-people',
  'audit',
  'topics',
  'clients',
  'lecturer-finance',
  'premium-lms',
  'course-integrations',
])

beforeEach(() => {
  Object.defineProperty(window.navigator, 'language', { value: 'de-DE', configurable: true })
})

afterEach(() => {
  vi.restoreAllMocks()
})

describe('HelpBrowser organism', () => {
  it('hides LMS topics when capabilities.lms is false and filters staff topics for non-staff users', () => {
    const nonStaff = mount(HelpBrowser, {
      props: {
        catalog,
        lmsTopicIds: lmsIds,
        staffTopicIds: staffIds,
        lmsAvailable: false,
        authenticated: true,
        isStaff: false,
        lang: 'de',
      },
    })
    expect(nonStaff.text()).not.toContain('Meine Kurse und Lernmaterialien')
    expect(nonStaff.text()).not.toContain('Dozierendenfinanzen')
    expect(nonStaff.text()).not.toContain('Verwaltungslog')
    expect(nonStaff.text()).toContain('Finanzen & Rechnungen')
    nonStaff.unmount()

    const staff = mount(HelpBrowser, {
      props: {
        catalog,
        lmsTopicIds: lmsIds,
        staffTopicIds: staffIds,
        lmsAvailable: true,
        authenticated: true,
        isStaff: true,
        lang: 'de',
      },
    })
    expect(staff.text()).toContain('Meine Kurse und Lernmaterialien')
    expect(staff.text()).toContain('Verwaltungslog')
    staff.unmount()
  })

  it('ranks title matches above body matches and shows result count + clear filters', async () => {
    const view = mount(HelpBrowser, {
      props: {
        catalog,
        lmsTopicIds: lmsIds,
        staffTopicIds: staffIds,
        lmsAvailable: true,
        authenticated: true,
        isStaff: true,
        lang: 'en',
        embedded: true,
        basePath: '/assistance',
      },
    })
    expect(view.text()).toContain('Help & FAQ')
    expect(view.text()).toContain('guides found')

    const input = view.get('input[type="search"]')
    await input.setValue('calendar')
    const links = view.findAll('nav ul li a')
    expect(links.length).toBeGreaterThan(0)
    expect(links[0]!.text()).toContain('Calendar')
    expect(view.text()).toContain('Clear filters')

    await view
      .findAll('button')
      .find((b) => b.text().includes('Clear filters'))!
      .trigger('click')
    expect((input.element as HTMLInputElement).value).toBe('')
    view.unmount()
  })

  it('shows unknown-topic notice, HTTP error codes, resolveTarget deep links, and preserves compatible area topic', async () => {
    const unknown = mount(HelpBrowser, {
      props: {
        catalog,
        lmsTopicIds: lmsIds,
        staffTopicIds: staffIds,
        lmsAvailable: true,
        authenticated: true,
        isStaff: false,
        lang: 'de',
        topic: 'does-not-exist',
      },
    })
    expect(
      unknown
        .findAll('[role="status"]')
        .map((node) => node.text())
        .join(' '),
    ).toMatch(/gibt es nicht|does not exist/i)
    expect(unknown.text()).toContain('401')
    expect(unknown.text()).toContain('42501')
    expect(unknown.text()).toContain('429')
    expect(unknown.text()).toContain('502 / 503 / 504')
    unknown.unmount()

    const resolveTarget = vi.fn((path: string) => path)
    const linked = mount(HelpBrowser, {
      props: {
        catalog,
        lmsTopicIds: lmsIds,
        staffTopicIds: staffIds,
        lmsAvailable: true,
        authenticated: true,
        isStaff: false,
        lang: 'de',
        topic: 'finance',
        area: '',
        resolveTarget,
      },
    })
    expect(resolveTarget).toHaveBeenCalledWith('/finance')
    expect(linked.text()).toContain('Bereich öffnen')
    const areaSelect = linked.getComponent(USelect)
    areaSelect.vm.$emit('update:modelValue', 'finance')
    await nextTick()
    expect(linked.emitted('navigate')?.at(-1)).toEqual([{ area: 'finance', topic: 'finance' }])
    areaSelect.vm.$emit('update:modelValue', 'communication')
    await nextTick()
    expect(linked.emitted('navigate')?.at(-1)).toEqual([{ area: 'communication', topic: undefined }])
    linked.unmount()
  })
})
