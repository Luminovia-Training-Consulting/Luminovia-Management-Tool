// @vitest-environment happy-dom
import { mount } from '@vue/test-utils'
import { describe, expect, it } from 'vitest'
import { h, nextTick } from 'vue'
import Alert from '../app/components/ui/Alert.vue'
import Badge from '../app/components/ui/Badge.vue'
import DataTable from '../app/components/ui/DataTable.vue'
import Dialog from '../app/components/ui/Dialog.vue'
import Label from '../app/components/ui/Label.vue'
import Separator from '../app/components/ui/Separator.vue'
import Tabs from '../app/components/ui/Tabs.vue'
import StatusNotice from '../app/components/atoms/StatusNotice.vue'
import FieldLabel from '../app/components/atoms/FieldLabel.vue'

describe('ui primitives', () => {
  it('renders Alert tones with accessible roles and delegates from StatusNotice', () => {
    const info = mount(Alert, { props: { tone: 'info' }, slots: { default: 'Hinweis' } })
    expect(info.attributes('role')).toBe('status')
    expect(info.classes()).toContain('text-info')
    info.unmount()

    const warning = mount(Alert, { props: { tone: 'warning' }, slots: { default: 'Warnung' } })
    expect(warning.attributes('role')).toBe('status')
    expect(warning.classes()).toContain('text-warning')
    warning.unmount()

    const danger = mount(Alert, { props: { tone: 'destructive' }, slots: { default: 'Fehler' } })
    expect(danger.attributes('role')).toBe('alert')
    expect(danger.classes()).toContain('text-danger')
    danger.unmount()

    const notice = mount(StatusNotice, { props: { tone: 'success' }, slots: { default: 'Gespeichert' } })
    expect(notice.attributes('role')).toBe('status')
    expect(notice.classes()).toContain('text-success')
    expect(notice.text()).toContain('Gespeichert')
    notice.unmount()
  })

  it('supports Badge semantic variants including warning and info', () => {
    const warn = mount(Badge, { props: { variant: 'warning' }, slots: { default: 'Offen' } })
    expect(warn.classes()).toContain('text-warning')
    warn.unmount()

    const info = mount(Badge, { props: { variant: 'info' }, slots: { default: 'Neu' } })
    expect(info.classes()).toContain('text-info')
    info.unmount()
  })

  it('renders Separator horizontally and vertically with Reka UI semantics', () => {
    const horizontal = mount(Separator, { props: { decorative: false } })
    expect(horizontal.attributes('role')).toBe('separator')
    expect(horizontal.attributes('data-orientation')).toBe('horizontal')
    expect(horizontal.classes()).toContain('h-px')
    horizontal.unmount()

    const vertical = mount(Separator, { props: { orientation: 'vertical', decorative: false } })
    expect(vertical.attributes('aria-orientation')).toBe('vertical')
    expect(vertical.classes()).toContain('w-px')
    vertical.unmount()
  })

  it('renders Label and composes cleanly inside FieldLabel', () => {
    const label = mount(Label, { props: { for: 'email-field' }, slots: { default: 'E-Mail' } })
    expect(label.attributes('for')).toBe('email-field')
    expect(label.text()).toBe('E-Mail')
    label.unmount()

    const field = mount(FieldLabel, { props: { label: 'Name', hint: 'Pflichtfeld' } })
    expect(field.get('label').text()).toContain('Name')
    expect(field.text()).toContain('Pflichtfeld')
    field.unmount()
  })

  it('opens an accessible Dialog in a portal and emits update:open on close', async () => {
    const dialog = mount(Dialog, {
      attachTo: document.body,
      props: { open: true, title: 'Bestätigen', description: 'Bitte prüfen.' },
      slots: {
        default: 'Inhalt des Dialogs',
        footer: () => h('span', 'Footer'),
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
    expect(dialog.emitted('update:open')).toEqual([[false]])
    dialog.unmount()
  })

  it('switches Tabs panels and emits modelValue updates', async () => {
    const tabs = mount(Tabs, {
      props: {
        modelValue: 'one',
        label: 'Bereiche',
        items: [
          { value: 'one', label: 'Eins' },
          { value: 'two', label: 'Zwei' },
        ],
      },
      slots: {
        one: 'Erster Inhalt',
        two: 'Zweiter Inhalt',
      },
    })
    expect(tabs.get('[role="tablist"]').attributes('aria-label')).toBe('Bereiche')
    expect(tabs.text()).toContain('Erster Inhalt')
    expect(tabs.text()).not.toContain('Zweiter Inhalt')
    const triggers = tabs.findAll('[role="tab"]')
    await triggers[1]!.trigger('mousedown', { button: 0, ctrlKey: false })
    await triggers[1]!.trigger('click')
    expect(tabs.emitted('update:modelValue')?.at(-1)).toEqual(['two'])
    await tabs.setProps({ modelValue: 'two' })
    expect(tabs.text()).toContain('Zweiter Inhalt')
    tabs.unmount()
  })

  it('wraps a semantic table inside a scrollable DataTable container with optional caption', () => {
    const table = mount(DataTable, {
      props: { caption: 'Übersicht' },
      slots: {
        default: '<thead><tr><th>Spalte</th></tr></thead><tbody><tr><td>Wert</td></tr></tbody>',
      },
    })
    expect(table.classes()).toContain('overflow-x-auto')
    expect(table.get('table caption').text()).toBe('Übersicht')
    expect(table.get('table th').text()).toBe('Spalte')
    expect(table.get('table td').text()).toBe('Wert')
    table.unmount()
  })
})
