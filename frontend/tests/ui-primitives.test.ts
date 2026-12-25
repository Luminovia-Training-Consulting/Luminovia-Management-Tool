// @vitest-environment happy-dom
import UAlert from '@nuxt/ui/components/Alert.vue'
import UApp from '@nuxt/ui/components/App.vue'
import UBadge from '@nuxt/ui/components/Badge.vue'
import UButton from '@nuxt/ui/components/Button.vue'
import UFileUpload from '@nuxt/ui/components/FileUpload.vue'
import UFormField from '@nuxt/ui/components/FormField.vue'
import UIcon from '@nuxt/ui/components/Icon.vue'
import UInput from '@nuxt/ui/components/Input.vue'
import UModal from '@nuxt/ui/components/Modal.vue'
import USeparator from '@nuxt/ui/components/Separator.vue'
import UTable from '@nuxt/ui/components/Table.vue'
import UTabs from '@nuxt/ui/components/Tabs.vue'
import { de } from '@nuxt/ui/locale'
import { mount } from '@vue/test-utils'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { defineComponent, h, nextTick, ref, type DefineComponent } from 'vue'
import ExportButton from '../app/components/atoms/ExportButton.vue'
import FieldLabel from '../app/components/atoms/FieldLabel.vue'
import MetricLink from '../app/components/atoms/MetricLink.vue'
import PortalFilePicker from '../app/components/atoms/PortalFilePicker.vue'
import SearchField from '../app/components/atoms/SearchField.vue'
import { EMPTY_SELECT_VALUE, fromSelectValue, selectItem, toSelectValue } from '../app/lib/select-items'
import { portalCardClass } from '../app/lib/tones'

describe('ui primitives (@nuxt/ui v4 foundation)', () => {
  afterEach(() => {
    document.body.innerHTML = ''
  })

  it('renders UAlert colors with accessible roles', () => {
    const info = mount(UAlert, {
      props: { color: 'info', variant: 'soft', title: 'Hinweis' },
      attrs: { role: 'status' },
    })
    expect(info.attributes('role')).toBe('status')
    expect(info.classes()).toContain('text-info')
    expect(info.text()).toContain('Hinweis')
    info.unmount()

    const warning = mount(UAlert, {
      props: { color: 'warning', variant: 'soft', title: 'Warnung' },
      attrs: { role: 'status' },
    })
    expect(warning.attributes('role')).toBe('status')
    expect(warning.classes()).toContain('text-warning')
    expect(warning.text()).toContain('Warnung')
    warning.unmount()

    const danger = mount(UAlert, {
      props: { color: 'error', variant: 'soft', title: 'Fehler' },
      attrs: { role: 'alert' },
    })
    expect(danger.attributes('role')).toBe('alert')
    expect(danger.classes()).toContain('text-error')
    expect(danger.text()).toContain('Fehler')
    danger.unmount()

    const success = mount(UAlert, {
      props: { color: 'success', variant: 'soft', title: 'Gespeichert' },
      attrs: { role: 'status' },
    })
    expect(success.attributes('role')).toBe('status')
    expect(success.classes()).toContain('text-success')
    expect(success.text()).toContain('Gespeichert')
    success.unmount()
  })

  it('supports UBadge semantic colors including warning and info', () => {
    const warn = mount(UBadge, {
      props: { color: 'warning', variant: 'subtle' },
      slots: { default: 'Offen' },
    })
    expect(warn.classes()).toContain('text-warning')
    expect(warn.text()).toBe('Offen')
    warn.unmount()

    const info = mount(UBadge, {
      props: { color: 'info', variant: 'subtle' },
      slots: { default: 'Neu' },
    })
    expect(info.classes()).toContain('text-info')
    expect(info.text()).toBe('Neu')
    info.unmount()
  })

  it('renders USeparator horizontally and vertically with Reka UI semantics', () => {
    const horizontal = mount(USeparator, { props: { decorative: false } })
    const horizontalRoot = horizontal.get('[data-slot="root"]')
    expect(horizontalRoot.attributes('role')).toBe('separator')
    expect(horizontalRoot.attributes('data-orientation')).toBe('horizontal')
    expect(horizontal.get('[data-slot="border"]').classes()).toContain('border-t')
    horizontal.unmount()

    const vertical = mount(USeparator, { props: { orientation: 'vertical', decorative: false } })
    const verticalRoot = vertical.get('[data-slot="root"]')
    expect(verticalRoot.attributes('aria-orientation')).toBe('vertical')
    expect(vertical.get('[data-slot="border"]').classes()).toContain('border-s')
    vertical.unmount()
  })

  it('renders UFormField and FieldLabel with label and hint text', () => {
    const formField = mount(UFormField, {
      props: { name: 'email', label: 'E-Mail', hint: 'Pflichtfeld' },
    })
    expect(formField.get('label').text()).toBe('E-Mail')
    expect(formField.text()).toContain('Pflichtfeld')
    formField.unmount()

    const field = mount(FieldLabel, { props: { label: 'Name', hint: 'Pflichtfeld' } })
    expect(field.get('label').text()).toContain('Name')
    expect(field.text()).toContain('Pflichtfeld')
    field.unmount()
  })

  it('opens an accessible UModal in a portal and emits update:open on close', async () => {
    const onUpdateOpen = vi.fn()
    const wrapper = mount(UApp, {
      attachTo: document.body,
      props: { locale: de, toaster: null },
      slots: {
        default: () =>
          h(
            UModal,
            {
              open: true,
              title: 'Bestätigen',
              description: 'Bitte prüfen.',
              'onUpdate:open': onUpdateOpen,
            },
            {
              body: () => 'Inhalt des Dialogs',
              footer: () => h('span', 'Footer'),
            },
          ),
      },
    })
    await nextTick()
    const content = document.body.querySelector('[role="dialog"]')
    expect(content).not.toBeNull()
    expect(content?.textContent).toContain('Bestätigen')
    expect(content?.textContent).toContain('Bitte prüfen.')
    expect(content?.textContent).toContain('Inhalt des Dialogs')
    expect(content?.textContent).toContain('Footer')
    const close = content?.querySelector('button[aria-label="Schließen"]') as HTMLButtonElement | null
    expect(close).not.toBeNull()
    close?.click()
    await nextTick()
    expect(onUpdateOpen).toHaveBeenCalledWith(false)
    wrapper.unmount()
  })

  it('switches UTabs panels and emits modelValue updates', async () => {
    const emitted: Array<string | number> = []
    const Harness = defineComponent({
      setup() {
        const active = ref<string | number>('one')
        return () =>
          h(
            UTabs,
            {
              modelValue: active.value,
              'onUpdate:modelValue': (value: string | number) => {
                emitted.push(value)
                active.value = value
              },
              items: [
                { value: 'one', label: 'Eins', slot: 'one' },
                { value: 'two', label: 'Zwei', slot: 'two' },
              ],
              'aria-label': 'Bereiche',
            },
            {
              one: () => 'Erster Inhalt',
              two: () => 'Zweiter Inhalt',
            },
          )
      },
    })
    const tabs = mount(Harness)
    expect(tabs.attributes('aria-label')).toBe('Bereiche')
    expect(tabs.text()).toContain('Erster Inhalt')
    expect(tabs.text()).not.toContain('Zweiter Inhalt')
    const triggers = tabs.findAll('[role="tab"]')
    await triggers[1]!.trigger('mousedown', { button: 0, ctrlKey: false })
    await triggers[1]!.trigger('click')
    await nextTick()
    expect(emitted.at(-1)).toBe('two')
    expect(tabs.text()).toContain('Zweiter Inhalt')
    tabs.unmount()
  })

  it('renders a semantic UTable inside a scrollable container with caption', () => {
    const table = mount(UTable, {
      props: {
        caption: 'Übersicht',
        data: [{ col: 'Wert' }],
        columns: [{ accessorKey: 'col', header: 'Spalte' }],
      },
    })
    expect(table.get('[data-slot="root"]').classes()).toContain('overflow-auto')
    expect(table.get('table caption').text()).toBe('Übersicht')
    expect(table.get('table th').text()).toBe('Spalte')
    expect(table.get('table td').text()).toBe('Wert')
    table.unmount()
  })

  it('maps empty select sentinel values and builds select items', () => {
    expect(EMPTY_SELECT_VALUE).toBe('__empty__')
    expect(toSelectValue('')).toBe(EMPTY_SELECT_VALUE)
    expect(toSelectValue(null)).toBe(EMPTY_SELECT_VALUE)
    expect(toSelectValue(undefined)).toBe(EMPTY_SELECT_VALUE)
    expect(toSelectValue('opt-1')).toBe('opt-1')
    expect(fromSelectValue(EMPTY_SELECT_VALUE)).toBe('')
    expect(fromSelectValue('opt-1')).toBe('opt-1')
    expect(fromSelectValue(123)).toBe('')
    expect(selectItem('Alle', '')).toEqual({ label: 'Alle', value: EMPTY_SELECT_VALUE })
    expect(selectItem('Gesperrt', 'locked', true)).toEqual({
      label: 'Gesperrt',
      value: 'locked',
      disabled: true,
    })
  })

  it('builds portalCardClass strings for surfaces, accents, and interactive states', () => {
    expect(portalCardClass()).toBe('bg-card')
    const hero = portalCardClass({ accent: 'peach', surface: 'hero' })
    expect(hero).toContain('surface-hero')
    expect(hero).toContain('tone-peach')
    expect(hero).toContain('border-t-[3px]')
    expect(hero).toContain('border-t-tone')
    const interactive = portalCardClass({ accent: 'mint', surface: 'tile', interactive: true })
    expect(interactive).toContain('surface-tile')
    expect(interactive).toContain('tone-mint')
    expect(interactive).toContain('hover:-translate-y-0.5')
  })

  it('wraps UFileUpload in PortalFilePicker for single and multiple file selection', async () => {
    const fileA = new File(['a'], 'a.pdf', { type: 'application/pdf' })
    const fileB = new File(['b'], 'b.json', { type: 'application/json' })

    const single = mount(PortalFilePicker, {
      props: { label: 'Datei wählen', accept: '.pdf,.json', multiple: false },
    })
    const singleInput = single.get('input[type="file"]')
    expect(singleInput.attributes('aria-label')).toBe('Datei wählen')
    expect(singleInput.attributes('accept')).toBe('.pdf,.json')
    expect(singleInput.attributes('multiple')).toBeUndefined()
    const singleUpload = single.getComponent(
      UFileUpload as unknown as DefineComponent<{ modelValue?: File | File[] | null }>,
    )
    singleUpload.vm.$emit('update:modelValue', fileA)
    await nextTick()
    await nextTick()
    expect(single.emitted('select')).toEqual([[fileA]])
    expect(singleUpload.props('modelValue')).toBeNull()
    single.unmount()

    const multi = mount(PortalFilePicker, {
      props: { label: 'Dateien wählen', accept: '.json', multiple: true, disabled: true },
    })
    const multiInput = multi.get('input[type="file"]')
    expect(multiInput.attributes('multiple')).toBeDefined()
    expect(multiInput.attributes('disabled')).toBeDefined()
    const multiUpload = multi.getComponent(
      UFileUpload as unknown as DefineComponent<{ modelValue?: File | File[] | null }>,
    )
    multiUpload.vm.$emit('update:modelValue', [fileA, fileB])
    await nextTick()
    await nextTick()
    expect(multi.emitted('files')).toEqual([[[fileA, fileB]]])
    expect(multiUpload.props('modelValue')).toBeNull()
    multi.unmount()
  })

  it('renders migrated ExportButton, MetricLink, and SearchField with Iconify icons', async () => {
    const exportDefault = mount(ExportButton, { slots: { default: 'Export' } })
    expect(exportDefault.getComponent(UButton).attributes('type')).toBe('button')
    expect(exportDefault.getComponent(UIcon).props('name')).toBe('i-lucide-download')
    exportDefault.unmount()

    const exportCsv = mount(ExportButton, {
      props: { format: 'csv', loading: true },
      slots: { default: 'CSV' },
    })
    expect(exportCsv.getComponent(UIcon).props('name')).toBe('i-lucide-loader-circle')
    expect(exportCsv.get('button').attributes('disabled')).toBeDefined()
    expect(exportCsv.get('button').attributes('aria-busy')).toBe('true')
    exportCsv.unmount()

    const metric = mount(MetricLink, {
      props: {
        icon: 'i-lucide-book-open',
        label: 'Offene Kurse',
        value: 12,
        to: '/courses',
        tone: 'success',
      },
      global: {
        stubs: {
          NuxtLink: {
            props: ['to'],
            template: '<a :href="typeof to === \'string\' ? to : String(to)"><slot /></a>',
          },
        },
      },
    })
    const link = metric.get('a')
    expect(link.attributes('href')).toBe('/courses')
    expect(link.attributes('aria-label')).toBe('Offene Kurse · 12')
    expect(link.classes()).toContain('tone-mint')
    expect(link.classes()).toContain('surface-tile')
    expect(metric.findAllComponents(UIcon).map((icon) => icon.props('name'))).toEqual([
      'i-lucide-arrow-up-right',
      'i-lucide-book-open',
    ])
    metric.unmount()

    const search = mount(SearchField, { props: { label: 'Kurse suchen', modelValue: '' } })
    expect(search.getComponent(UInput as unknown as DefineComponent<{ icon?: string }>).props('icon')).toBe(
      'i-lucide-search',
    )
    expect(search.get('input').attributes('type')).toBe('search')
    expect(search.get('input').attributes('aria-label')).toBe('Kurse suchen')
    await search.get('input').setValue('TypeScript')
    expect(search.emitted('update:modelValue')).toEqual([['TypeScript']])
    search.unmount()
  })
})
