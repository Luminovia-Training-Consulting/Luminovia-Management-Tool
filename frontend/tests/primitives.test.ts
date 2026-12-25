// @vitest-environment happy-dom
import UButton from '@nuxt/ui/components/Button.vue'
import UCheckbox from '@nuxt/ui/components/Checkbox.vue'
import UIcon from '@nuxt/ui/components/Icon.vue'
import UInput from '@nuxt/ui/components/Input.vue'
import { mount } from '@vue/test-utils'
import { expect, it } from 'vitest'
import { h, type Component } from 'vue'
import FieldLabel from '../app/components/atoms/FieldLabel.vue'
import PortalDisclosure from '../app/components/atoms/PortalDisclosure.vue'

it('coerces numeric UInput values, keeps zero numeric, and preserves an intentional blank', async () => {
  const input = mount(UInput, { props: { modelValue: '1', type: 'number' }, attrs: { min: '0' } })
  await input.get('input').setValue('0')
  await input.get('input').setValue('123')
  await input.get('input').setValue('')
  expect(input.emitted('update:modelValue')).toEqual([[0], [123], ['']])
  expect(input.get('input').attributes('min')).toBe('0')
  input.unmount()
})

it('shares labelled fields, merges caller classes, and avoids implicit form submission', () => {
  const label = mount(FieldLabel, {
    props: { label: 'Stunden', class: 'gap-4' },
    slots: { default: () => h(UInput as unknown as Component<{ type?: string }>, { type: 'number' }) },
  })
  expect(label.get('label').classes()).toContain('gap-4')
  expect(label.get('label').classes()).not.toContain('gap-1.5')
  expect(label.get('label').text()).toContain('Stunden')
  label.unmount()

  const button = mount(UButton)
  expect(button.get('button').attributes('type')).toBe('button')
  button.unmount()
})

it('reports explicit checked state rather than mutating the parent value', async () => {
  const check = mount(UCheckbox, { props: { modelValue: false, label: 'Freigeben' } })
  await check.get('[role="checkbox"]').trigger('click')
  expect(check.emitted('update:modelValue')).toEqual([[true]])
  expect(check.props('modelValue')).toBe(false)
  check.unmount()
})

it('keeps collapsed content unmounted and reports keyboard-accessible disclosure state', async () => {
  const view = mount(PortalDisclosure, {
    props: { label: 'Monat', open: false },
    slots: { default: 'Privater Inhalt' },
  })
  expect(view.text()).not.toContain('Privater Inhalt')
  expect(view.get('button').attributes('aria-expanded')).toBe('false')
  expect(view.getComponent(UIcon).props('name')).toBe('i-lucide-chevron-down')
  await view.get('button').trigger('click')
  expect(view.emitted('update:open')).toEqual([[true]])
  expect(view.emitted('toggle')).toEqual([[true]])
  await view.setProps({ open: true })
  expect(view.text()).toContain('Privater Inhalt')
  expect(view.get('button').attributes('aria-expanded')).toBe('true')
  view.unmount()
})
