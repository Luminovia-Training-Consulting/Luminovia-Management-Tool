// @vitest-environment happy-dom
import { mount } from '@vue/test-utils'
import { describe, expect, it } from 'vitest'
import { nextTick, ref } from 'vue'
import JobsPersonalHubWaitlistTab from '../app/components/organisms/JobsPersonalHubWaitlistTab.vue'
import type { WaitlistEntry } from '../app/lib/job-insights'

const entries: WaitlistEntry[] = [
  {
    job_id: '11111111-1111-4111-8111-111111111111',
    title: 'Beta Seminar',
    joined: true,
    available: false,
    can_join: false,
    joined_at: '2026-12-10T08:00:00Z',
  },
  {
    job_id: '22222222-2222-4222-8222-222222222222',
    title: 'Alpha Workshop',
    joined: true,
    available: false,
    can_join: false,
    joined_at: '2026-12-20T08:00:00Z',
  },
]

describe('JobsPersonalHubWaitlistTab', () => {
  it('omits dead availability filter pills and supports search, sort, and reset', async () => {
    const search = ref('')
    const sort = ref<'joined-desc' | 'joined-asc' | 'title-asc' | 'title-desc'>('joined-desc')
    const wrapper = mount(JobsPersonalHubWaitlistTab, {
      props: {
        entries,
        filteredEntries: entries,
        selectedEntries: [],
        selectedIds: new Set<string>(),
        loaded: true,
        loading: false,
        busyId: '',
        bulkBusy: false,
        hasActiveFilters: false,
        formatStart: (value: string) => value,
        search: search.value,
        sort: sort.value,
        'onUpdate:search': (value: string) => {
          search.value = value
        },
        'onUpdate:sort': (value: 'joined-desc' | 'joined-asc' | 'title-asc' | 'title-desc') => {
          sort.value = value
        },
      },
    })

    expect(wrapper.text()).not.toContain('Verfügbar')
    expect(wrapper.text()).not.toContain('Anmeldung offen')
    expect(wrapper.text()).toContain('Beta Seminar')
    expect(wrapper.text()).toContain('Alpha Workshop')

    await wrapper.get('input[type="search"]').setValue('Alpha')
    expect(search.value).toBe('Alpha')

    await wrapper.setProps({ search: 'Alpha', filteredEntries: [entries[1]!], hasActiveFilters: true })
    await nextTick()
    const resetButton = wrapper
      .findAll('button')
      .find((button) => button.text().includes('Filter zurücksetzen'))
    expect(resetButton).toBeDefined()
    await resetButton!.trigger('click')
    expect(wrapper.emitted('resetFilters')).toHaveLength(1)

    await wrapper.setProps({ search: '', filteredEntries: [], hasActiveFilters: true })
    await nextTick()
    expect(wrapper.text()).toContain('Passe deine Suche an.')
    wrapper.unmount()
  })
})
