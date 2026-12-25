// @vitest-environment happy-dom
import { mount } from '@vue/test-utils'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
import ActiveFilterChips from '../app/components/molecules/ActiveFilterChips.vue'
import HeaderSearch from '../app/components/molecules/HeaderSearch.vue'
import AppShell from '../app/components/organisms/AppShell.vue'
import MonthReport from '../app/components/organisms/MonthReport.vue'
import TeachingSchedule from '../app/components/organisms/TeachingSchedule.vue'
import { accents as calendarAccents, tones as calendarTones } from '../app/lib/agenda-display'
import { featureAccent, featureAccentOrder } from '../app/lib/feature-accents'
import { toneCycle, tonePalette } from '../app/lib/tones'

describe('Shard W4-A theme, shortcuts, touch targets, and empty states', () => {
  afterEach(() => {
    document.body.innerHTML = ''
    vi.restoreAllMocks()
  })

  it('derives feature accents and calendar tones from the shared semantic tonePalette', () => {
    expect(featureAccentOrder).toBe(toneCycle)
    for (const tone of featureAccentOrder) {
      const accent = featureAccent(tone)
      expect(accent.top).toBe(tonePalette[tone].top)
      expect(accent.wash).toBe(tonePalette[tone].wash)
      expect(accent.chip).toBe(tonePalette[tone].chip)
      expect(accent.ink).toBe(tonePalette[tone].ink)
      expect(accent.stroke).toBe(tonePalette[tone].stroke)
      expect(accent.rail).toBe(tonePalette[tone].rail)
    }
    expect(calendarAccents.calendarColorBlue[1]).toBe(tonePalette.sky.border)
    expect(calendarTones.blue.chip).toBe(tonePalette.sky.calendarChip)
    expect(calendarTones.mint.border).toBe(tonePalette.mint.border)
    expect(calendarTones.slate.dot).toBe(tonePalette.slate.dot)
  })

  it('ignores Ctrl/Cmd+K in AppShell while an external [role="dialog"] is open', async () => {
    const dialog = document.createElement('div')
    dialog.setAttribute('role', 'dialog')
    document.body.appendChild(dialog)

    const wrapper = mount(AppShell, {
      attachTo: document.body,
      props: {
        groups: [],
        title: 'Start',
        build: 'test',
      },
      global: {
        stubs: {
          RouterLink: { props: ['to'], template: '<a :href="to"><slot /></a>' },
          ShellNavigation: true,
          CommandPalette: { props: ['open'], template: '<div data-testid="palette" :data-open="open" />' },
          ShortcutsDialog: true,
        },
      },
    })
    await nextTick()

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', ctrlKey: true, cancelable: true }))
    await nextTick()
    expect(wrapper.find('[data-testid="palette"]').exists()).toBe(false)

    dialog.remove()
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', metaKey: true, cancelable: true }))
    await nextTick()
    expect(wrapper.find('[data-testid="palette"]').exists()).toBe(true)
    wrapper.unmount()
  })

  it('provides 44px mobile touch targets on ActiveFilterChips and HeaderSearch', () => {
    const chips = mount(ActiveFilterChips, {
      props: { chips: [{ key: 'k', label: 'Status: Aktiv' }] },
    })
    const removeClasses = chips.get('button[aria-label="Filter entfernen: Status: Aktiv"]').classes()
    expect(removeClasses).toContain('min-h-11')
    expect(removeClasses).toContain('lg:min-h-0')
    chips.unmount()

    const search = mount(HeaderSearch, { props: { showPalette: true, compactMobile: true } })
    expect(search.get('form').classes()).toContain('h-11')
    expect(search.get('form').classes()).toContain('lg:h-10')
    const paletteClasses = search.get('button[aria-label="Schnellsuche öffnen"]').classes()
    expect(paletteClasses).toContain('min-h-11')
    expect(paletteClasses).toContain('lg:min-h-0')
    search.unmount()
  })

  it('renders actionable empty states in TeachingSchedule and MonthReport from real data only', () => {
    const schedule = mount(TeachingSchedule, {
      props: {
        day: { day: '2026-12-25', time_zone: 'Europe/Berlin', sessions: [] },
        disabled: false,
        downloading: false,
        lms: true,
      },
      global: {
        stubs: {
          RouterLink: { props: ['to'], template: '<a :href="to"><slot /></a>' },
          NuxtLink: { props: ['to'], template: '<a :href="to"><slot /></a>' },
        },
      },
    })
    expect(schedule.text()).toContain('Unterrichtsfreier Tag')
    expect(schedule.text()).toContain('Heute sind keine Unterrichtstermine eingetragen.')
    expect(schedule.text()).toContain('Kalender öffnen')
    expect(schedule.text()).toContain('Aufträge prüfen')
    expect(schedule.text()).toContain('Klassenbuch')
    schedule.unmount()

    const emptyMonthNoHours = mount(MonthReport, {
      props: { report: { label: 'Dezember 2026', zone: 'Europe/Berlin', hours: 0, amounts: [] } },
      global: {
        stubs: {
          NuxtLink: { props: ['to'], template: '<a :href="to"><slot /></a>' },
        },
      },
    })
    expect(emptyMonthNoHours.text()).toContain('Noch keine Beträge')
    expect(emptyMonthNoHours.text()).toContain('Für diesen Monat sind noch keine Beträge erfasst.')
    expect(emptyMonthNoHours.text()).toContain('Kalender öffnen')
    emptyMonthNoHours.unmount()

    const emptyMonthWithHours = mount(MonthReport, {
      props: { report: { label: 'Dezember 2026', zone: 'Europe/Berlin', hours: 6, amounts: [] } },
      global: {
        stubs: {
          NuxtLink: { props: ['to'], template: '<a :href="to"><slot /></a>' },
        },
      },
    })
    expect(emptyMonthWithHours.text()).toContain('Beträge stehen noch aus')
    expect(emptyMonthWithHours.text()).toContain(
      'Für die geplanten Unterrichtsstunden sind noch keine Beträge erfasst.',
    )
    emptyMonthWithHours.unmount()
  })
})
