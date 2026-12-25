// @vitest-environment happy-dom
import UApp from '@nuxt/ui/components/App.vue'
import UBadge from '@nuxt/ui/components/Badge.vue'
import UCard from '@nuxt/ui/components/Card.vue'
import UIcon from '@nuxt/ui/components/Icon.vue'
import UModal from '@nuxt/ui/components/Modal.vue'
import USlideover from '@nuxt/ui/components/Slideover.vue'
import UToast from '@nuxt/ui/components/Toast.vue'
import { de } from '@nuxt/ui/locale'
import { mount } from '@vue/test-utils'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { h, nextTick } from 'vue'
import CopyButton from '../app/components/atoms/CopyButton.vue'
import FinanceBarChart from '../app/components/atoms/FinanceBarChart.vue'
import FinanceDonut from '../app/components/atoms/FinanceDonut.vue'
import FinanceKpi from '../app/components/atoms/FinanceKpi.vue'
import FinanceLineChart from '../app/components/atoms/FinanceLineChart.vue'
import PageHeader from '../app/components/atoms/PageHeader.vue'
import ActiveFilterChips from '../app/components/molecules/ActiveFilterChips.vue'
import AsyncState from '../app/components/molecules/AsyncState.vue'
import BulkSelectionBar from '../app/components/molecules/BulkSelectionBar.vue'
import ConfirmDialog from '../app/components/molecules/ConfirmDialog.vue'
import FinanceExportMenu from '../app/components/molecules/FinanceExportMenu.vue'
import { portalCardClass } from '../app/lib/tones'

describe('Wave O1-C shared primitives', () => {
  afterEach(() => {
    vi.useRealTimers()
    vi.restoreAllMocks()
    document.body.innerHTML = ''
  })

  it('renders geometry-matched skeleton variants in AsyncState and defaults loading to rows', () => {
    for (const variant of ['rows', 'cards', 'table', 'grid', 'kanban', 'detail', 'inline'] as const) {
      const wrapper = mount(AsyncState, { props: { state: 'loading', variant, count: 2 } })
      expect(wrapper.attributes('role')).toBe('status')
      expect(wrapper.attributes('aria-busy')).toBe('true')
      expect(wrapper.get('.sr-only').text()).toBe('Wird geladen')
      wrapper.unmount()
    }
    const defaultLoading = mount(AsyncState, { props: { state: 'loading' } })
    expect(defaultLoading.attributes('role')).toBe('status')
    expect(defaultLoading.attributes('aria-busy')).toBe('true')
    expect(defaultLoading.get('.sr-only').text()).toBe('Wird geladen')
    expect(defaultLoading.findComponent(UIcon).exists()).toBe(false)
    defaultLoading.unmount()

    const spinner = mount(AsyncState, { props: { state: 'loading', variant: 'spinner' } })
    expect(spinner.attributes('role')).toBe('status')
    expect(spinner.attributes('aria-busy')).toBe('true')
    expect(spinner.text()).toContain('Wird geladen')
    expect(spinner.getComponent(UIcon).props('name')).toBe('i-lucide-loader-circle')
    spinner.unmount()

    const empty = mount(AsyncState, {
      props: {
        state: 'empty',
        icon: 'i-lucide-calendar-days',
        title: 'Keine Termine',
        message: 'Heute ist nichts geplant.',
      },
      slots: {
        actions: () => h('button', { type: 'button' }, 'Kalender öffnen'),
      },
    })
    expect(empty.attributes('role')).toBe('status')
    expect(empty.text()).toContain('Keine Termine')
    expect(empty.text()).toContain('Heute ist nichts geplant.')
    expect(empty.text()).toContain('Kalender öffnen')
    empty.unmount()

    const unavailable = mount(AsyncState, {
      props: { state: 'unavailable', message: 'Server nicht erreichbar.' },
    })
    expect(unavailable.attributes('role')).toBe('alert')
    expect(unavailable.text()).toContain('Server nicht erreichbar.')
    unavailable.unmount()
  })

  it('supports UCard portalCardClass, UBadge wrapping, UToast close, and PageHeader compact', async () => {
    const card = mount(UCard, {
      props: {
        as: 'section',
        class: portalCardClass({ accent: 'mint', surface: 'tile', interactive: true }),
      },
      slots: { default: 'Inhalt' },
    })
    expect(card.element.tagName).toBe('SECTION')
    expect(card.classes()).toContain('tone-mint')
    expect(card.classes()).toContain('surface-tile')
    expect(card.classes()).toContain('border-t-[3px]')
    card.unmount()

    const badge = mount(UBadge, {
      props: { color: 'warning', variant: 'subtle', class: 'max-w-full whitespace-normal text-left' },
      slots: { default: 'Sehr langer Statushinweis' },
    })
    expect(badge.classes()).toContain('text-warning')
    expect(badge.classes()).toContain('max-w-full')
    expect(badge.classes()).toContain('whitespace-normal')
    expect(badge.classes()).toContain('text-left')
    badge.unmount()

    const toast = mount(UApp, {
      attachTo: document.body,
      props: { locale: de, toaster: { portal: false }, portal: false },
      slots: {
        default: () =>
          h(UToast, {
            open: true,
            title: 'Gespeichert',
            progress: false,
            duration: Number.POSITIVE_INFINITY,
          }),
      },
    })
    await nextTick()
    expect(toast.text()).toContain('Gespeichert')
    expect(toast.get('button').attributes('aria-label')).toBe('Schließen')
    toast.unmount()

    const header = mount(PageHeader, { props: { title: 'Übersicht', level: 1, compact: true } })
    expect(header.classes()).toContain('rounded-2xl')
    expect(header.get('div').classes()).toContain('sm:min-w-60')
    expect(header.get('div').classes()).toContain('sm:basis-64')
    header.unmount()
  })

  it('forwards UModal body ui/close label and avoids landmark header/footer inside USlideover', async () => {
    const dialog = mount(UApp, {
      attachTo: document.body,
      props: { locale: de, toaster: null },
      slots: {
        default: () =>
          h(
            UModal,
            {
              open: true,
              title: 'Titel',
              ui: { body: 'p-0' },
              close: true,
            },
            { body: () => 'Inhalt' },
          ),
      },
    })
    await nextTick()
    const content = document.body.querySelector('[role="dialog"]')
    expect(content?.querySelector('[data-slot="body"].p-0')?.textContent).toContain('Inhalt')
    expect(content?.querySelector('button[aria-label="Schließen"]')).not.toBeNull()
    dialog.unmount()

    const slideover = mount(UApp, {
      attachTo: document.body,
      props: { locale: de, toaster: null },
      slots: {
        default: () =>
          h(
            USlideover,
            {
              open: true,
              title: 'Seitenleiste',
              close: true,
            },
            { body: () => 'Body', footer: () => 'Footer' },
          ),
      },
    })
    await nextTick()
    const sheetContent = document.body.querySelector('[role="dialog"]')
    expect(sheetContent?.querySelector('header')).toBeNull()
    expect(sheetContent?.querySelector('footer')).toBeNull()
    expect(sheetContent?.querySelector('button[aria-label="Schließen"]')).not.toBeNull()
    slideover.unmount()
  })

  it('copies text via CopyButton, swaps Iconify icons, and clears timer cleanly on unmount', async () => {
    vi.useFakeTimers()
    const writeText = vi.fn().mockResolvedValue(undefined)
    Object.defineProperty(navigator, 'clipboard', {
      value: { writeText },
      configurable: true,
    })
    const wrapper = mount(CopyButton, { props: { value: 'INV-42' } })
    expect(wrapper.getComponent(UIcon).props('name')).toBe('i-lucide-copy')
    await wrapper.get('button').trigger('click')
    await nextTick()
    expect(writeText).toHaveBeenCalledWith('INV-42')
    expect(wrapper.emitted('copied')).toEqual([['INV-42']])
    expect(wrapper.text()).toContain('Kopiert')
    expect(wrapper.getComponent(UIcon).props('name')).toBe('i-lucide-check')
    vi.advanceTimersByTime(2000)
    await nextTick()
    expect(wrapper.text()).toContain('Kopieren')
    expect(wrapper.getComponent(UIcon).props('name')).toBe('i-lucide-copy')
    wrapper.unmount()
  })

  it('gates ConfirmDialog confirmation behind optional confirmPhrase', async () => {
    const wrapper = mount(ConfirmDialog, {
      attachTo: document.body,
      props: {
        open: true,
        title: 'Löschen',
        confirmLabel: 'Endgültig löschen',
        variant: 'destructive',
        confirmPhrase: 'DELETE',
      },
    })
    await nextTick()
    const buttons = Array.from(document.body.querySelectorAll('button'))
    const confirmBtn = buttons.find((btn) => btn.textContent?.includes('Endgültig löschen'))!
    expect(confirmBtn.disabled).toBe(true)
    const input = document.body.querySelector('input')!
    input.value = 'DELETE'
    input.dispatchEvent(new Event('input'))
    await nextTick()
    expect(confirmBtn.disabled).toBe(false)
    confirmBtn.click()
    await nextTick()
    expect(wrapper.emitted('confirm')).toEqual([[]])
    wrapper.unmount()
  })

  it('handles BulkSelectionBar, ActiveFilterChips, and FinanceExportMenu', async () => {
    const hiddenBar = mount(BulkSelectionBar, { props: { count: 0 } })
    expect(hiddenBar.find('[role="region"]').exists()).toBe(false)
    hiddenBar.unmount()

    const bar = mount(BulkSelectionBar, {
      props: { count: 2, total: 5, items: [{ key: 'archive', label: 'Archivieren' }] },
    })
    expect(bar.get('[role="region"]').classes()).toContain('lg:bottom-4')
    await bar
      .findAll('button')
      .find((btn) => btn.text().includes('Alle auswählen'))!
      .trigger('click')
    await bar
      .findAll('button')
      .find((btn) => btn.text().includes('Auswahl aufheben'))!
      .trigger('click')
    expect(bar.emitted('selectAll')).toEqual([[]])
    expect(bar.emitted('clear')).toEqual([[]])
    bar.unmount()

    const chips = mount(ActiveFilterChips, {
      props: { chips: [{ key: 'status', label: 'Status: Offen' }] },
    })
    expect(chips.getComponent(UIcon).props('name')).toBe('i-lucide-x')
    await chips.get('button[aria-label="Filter entfernen: Status: Offen"]').trigger('click')
    await chips
      .findAll('button')
      .find((btn) => btn.text().includes('Filter zurücksetzen'))!
      .trigger('click')
    expect(chips.emitted('remove')).toEqual([['status']])
    expect(chips.emitted('reset')).toEqual([[]])
    chips.unmount()

    const menu = mount(FinanceExportMenu, { props: { options: ['csv', 'datev', 'print'] } })
    expect(menu.get('button').text()).toContain('Exportieren')
    expect(menu.findAllComponents(UIcon).map((icon) => icon.props('name'))).toEqual([
      'i-lucide-download',
      'i-lucide-chevron-down',
    ])
    menu.unmount()
  })

  it('emits selectIndex on charts, selectSlice on donut, and renders delta on FinanceKpi', async () => {
    const bar = mount(FinanceBarChart, {
      props: {
        label: 'Umsatz',
        labels: ['Jan', 'Feb'],
        series: [{ key: 'a', label: 'A', values: [100, 200] }],
      },
    })
    await bar.findAll('rect[tabindex="0"]')[1]!.trigger('click')
    expect(bar.emitted('selectIndex')).toEqual([[1]])
    bar.unmount()

    const line = mount(FinanceLineChart, {
      props: {
        label: 'Verlauf',
        labels: ['Jan', 'Feb'],
        series: [{ key: 'a', label: 'A', values: [100, 200] }],
      },
    })
    await line.findAll('rect[tabindex="0"]')[0]!.trigger('keydown.enter')
    expect(line.emitted('selectIndex')).toEqual([[0]])
    line.unmount()

    const donut = mount(FinanceDonut, {
      props: {
        label: 'Anteile',
        entries: [
          { label: 'Kurs A', value: 60 },
          { label: 'Kurs B', value: 40 },
        ],
      },
    })
    await donut.findAll('li[tabindex="0"]')[1]!.trigger('click')
    expect(donut.emitted('selectSlice')?.[0]?.[0]).toBe(1)
    donut.unmount()

    const kpi = mount(FinanceKpi, {
      props: { label: 'Netto', value: '1.200 €', delta: '+12 %', deltaTone: 'mint' },
    })
    expect(kpi.classes()).toContain('tone-blue')
    expect(kpi.classes()).toContain('surface-tile')
    expect(kpi.text()).toContain('+12 %')
    expect(kpi.get('span').classes()).toContain('tone-mint')
    kpi.unmount()
  })
})
