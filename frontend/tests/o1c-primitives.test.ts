// @vitest-environment happy-dom
import { mount } from '@vue/test-utils'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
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
import Badge from '../app/components/ui/Badge.vue'
import Card from '../app/components/ui/Card.vue'
import Dialog from '../app/components/ui/Dialog.vue'
import Sheet from '../app/components/ui/Sheet.vue'
import Toast from '../app/components/ui/Toast.vue'

describe('Wave O1-C shared primitives', () => {
  afterEach(() => {
    vi.useRealTimers()
    vi.restoreAllMocks()
    document.body.innerHTML = ''
  })

  it('renders geometry-matched skeleton variants in AsyncState when loading', () => {
    for (const variant of ['rows', 'cards', 'table', 'grid', 'kanban', 'detail', 'inline'] as const) {
      const wrapper = mount(AsyncState, { props: { state: 'loading', variant, count: 2 } })
      expect(wrapper.attributes('role')).toBe('status')
      expect(wrapper.attributes('aria-busy')).toBe('true')
      expect(wrapper.get('.sr-only').text()).toBe('Wird geladen')
      wrapper.unmount()
    }
    const spinner = mount(AsyncState, { props: { state: 'loading' } })
    expect(spinner.attributes('role')).toBe('status')
    expect(spinner.attributes('aria-busy')).toBe('true')
    expect(spinner.text()).toContain('Wird geladen')
    spinner.unmount()
  })

  it('supports Card min-w-0 + semantic as, Badge wrapping, Toast closeLabel, and PageHeader compact', () => {
    const card = mount(Card, { props: { as: 'section' }, slots: { default: 'Inhalt' } })
    expect(card.element.tagName).toBe('SECTION')
    expect(card.classes()).toContain('min-w-0')
    card.unmount()

    const badge = mount(Badge, { slots: { default: 'Sehr langer Statushinweis' } })
    expect(badge.classes()).toContain('max-w-full')
    expect(badge.classes()).toContain('whitespace-normal')
    expect(badge.classes()).toContain('text-left')
    badge.unmount()

    const toast = mount(Toast, {
      props: { dismissible: true, closeLabel: 'Schließen', message: 'Gespeichert' },
    })
    expect(toast.get('button').attributes('aria-label')).toBe('Schließen')
    toast.unmount()

    const header = mount(PageHeader, { props: { title: 'Übersicht', level: 1, compact: true } })
    expect(header.classes()).toContain('rounded-2xl')
    expect(header.get('div').classes()).toContain('sm:min-w-60')
    expect(header.get('div').classes()).toContain('sm:basis-64')
    header.unmount()
  })

  it('forwards Dialog bodyClass/closeLabel and avoids landmark header/footer inside Sheet', async () => {
    const dialog = mount(Dialog, {
      attachTo: document.body,
      props: { open: true, title: 'Titel', bodyClass: 'p-0', closeLabel: 'Fenster schließen' },
      slots: { default: 'Inhalt' },
    })
    await nextTick()
    const content = document.body.querySelector('[role="dialog"]')
    expect(content?.querySelector('.p-0')?.textContent).toContain('Inhalt')
    expect(content?.querySelector('button[aria-label="Fenster schließen"]')).not.toBeNull()
    dialog.unmount()

    const sheet = mount(Sheet, {
      attachTo: document.body,
      props: { open: true, title: 'Seitenleiste', closeLabel: 'Panel schließen' },
      slots: { default: 'Body', footer: 'Footer' },
    })
    await nextTick()
    const sheetContent = document.body.querySelector('[role="dialog"]')
    expect(sheetContent?.querySelector('header')).toBeNull()
    expect(sheetContent?.querySelector('footer')).toBeNull()
    expect(sheetContent?.querySelector('button[aria-label="Panel schließen"]')).not.toBeNull()
    sheet.unmount()
  })

  it('copies text via CopyButton and clears timer cleanly on unmount', async () => {
    vi.useFakeTimers()
    const writeText = vi.fn().mockResolvedValue(undefined)
    Object.defineProperty(navigator, 'clipboard', {
      value: { writeText },
      configurable: true,
    })
    const wrapper = mount(CopyButton, { props: { value: 'INV-42' } })
    await wrapper.get('button').trigger('click')
    await nextTick()
    expect(writeText).toHaveBeenCalledWith('INV-42')
    expect(wrapper.emitted('copied')).toEqual([['INV-42']])
    expect(wrapper.text()).toContain('Kopiert')
    vi.advanceTimersByTime(2000)
    await nextTick()
    expect(wrapper.text()).toContain('Kopieren')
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
    expect(kpi.text()).toContain('+12 %')
    expect(kpi.get('span').classes()).toContain('tone-mint')
    kpi.unmount()
  })
})
