// @vitest-environment happy-dom
import { describe, expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import CompanyContacts from '../app/components/molecules/CompanyContacts.vue'
import type { CompanyContact } from '../app/lib/company-directory'

const row: CompanyContact = {
  id: 'c4000000-0000-4000-8000-000000000001',
  organisation_id: 'c1000000-0000-4000-8000-000000000001',
  name: 'Erika Beispiel',
  position: null,
  email: null,
  phone: null,
  archived_at: null,
}

describe('CompanyContacts removal', () => {
  it('shows the delete button only when deletion is permitted and emits the row', async () => {
    const hidden = mount(CompanyContacts, { props: { rows: [row], loading: false, more: false } })
    expect(hidden.text()).not.toContain('Kontakt löschen')
    const shown = mount(CompanyContacts, {
      props: { rows: [row], loading: false, more: false, canDelete: true },
    })
    const button = shown.findAll('button').find((item) => item.text() === 'Kontakt löschen')
    expect(button).toBeDefined()
    await button!.trigger('click')
    expect(shown.emitted('remove')?.[0]).toEqual([row])
  })
})
