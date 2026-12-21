// @vitest-environment happy-dom
import Disclosure from '../app/components/ui/Disclosure.vue'
import { mount } from '@vue/test-utils'
import { expect, it } from 'vitest'
import Input from '../app/components/ui/Input.vue'
import Button from '../app/components/ui/Button.vue'
import Checkbox from '../app/components/ui/Checkbox.vue'
import FieldLabel from '../app/components/atoms/FieldLabel.vue'
import { h } from 'vue'

it('retains a text model for numeric fields, including zero and an intentional blank', async () => {
  const input = mount(Input, { props: { modelValue: '1' }, attrs: { type: 'number', min: '0' } })
  await input.get('input').setValue('0')
  await input.get('input').setValue('123')
  await input.get('input').setValue('')
  expect(input.emitted('update:modelValue')).toEqual([['0'], ['123'], ['']])
  expect(input.get('input').attributes('min')).toBe('0')
  input.unmount()
})
it('shares labelled fields, merges caller classes, and avoids implicit form submission', () => {
  const label = mount(FieldLabel, {
    props: { label: 'Stunden', class: 'gap-4' },
    slots: { default: () => h(Input, { type: 'number' }) },
  })
  expect(label.get('label').classes()).toContain('gap-4')
  expect(label.get('label').classes()).not.toContain('gap-1.5')
  expect(label.get('label').text()).toContain('Stunden')
  expect(mount(Button).get('button').attributes('type')).toBe('button')
  label.unmount()
})
it('reports explicit checked state rather than mutating the parent value', async () => {
  const check = mount(Checkbox, { props: { modelValue: false }, slots: { default: 'Freigeben' } })
  await check.get('[role=checkbox]').trigger('click')
  expect(check.emitted('update:modelValue')).toEqual([[true]])
  expect(check.props('modelValue')).toBe(false)
  check.unmount()
})

it('keeps collapsed content unmounted and reports keyboard-accessible disclosure state', async () => {
  const view = mount(Disclosure, {
    props: { label: 'Monat', open: false },
    slots: { default: 'Privater Inhalt' },
  })
  expect(view.text()).not.toContain('Privater Inhalt')
  expect(view.get('button').attributes('aria-expanded')).toBe('false')
  await view.get('button').trigger('click')
  expect(view.emitted('update:open')).toEqual([[true]])
  await view.setProps({ open: true })
  expect(view.text()).toContain('Privater Inhalt')
  expect(view.get('button').attributes('aria-expanded')).toBe('true')
  view.unmount()
})
