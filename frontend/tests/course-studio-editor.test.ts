// @vitest-environment happy-dom
import { flushPromises, mount } from '@vue/test-utils'
import { describe, expect, it } from 'vitest'
import CourseStudioEditor from '../app/components/organisms/CourseStudioEditor.vue'
import type { Studio } from '../app/lib/course-studio'
import type { CourseWorkspace } from '../app/lib/course-workspace'

const runId = '02cf61e1-98ab-41e0-b2ab-4bd33c59bc55'
const modId = '11111111-1111-4111-8111-111111111111'

const room = {
  id: runId,
  academy: true,
  writable: true,
  lms: true,
  access: {
    lms_enabled: true,
    manager: true,
    teacher: false,
    staff: true,
    client: false,
    learner: false,
  },
  resources: [],
  preparation: [],
  sessions: [],
  registerSessions: [],
  contacts: [],
} as unknown as CourseWorkspace

function makeStudio(review: Studio['review']): Studio {
  return {
    can_edit: true,
    published_version: 1,
    published_content: { modules: [{ id: modId, title: 'Modul 1', description: '', lessons: [] }] },
    published_at: '2026-12-01T10:00:00Z',
    draft_version: 2,
    draft_base_version: 1,
    draft_content: { modules: [{ id: modId, title: 'Modul 1', description: '', lessons: [] }] },
    review,
    versions: [],
  }
}

describe('CourseStudioEditor confirmation reset', () => {
  it('closes pending confirmation when review state or publish_at changes', async () => {
    const view = mount(CourseStudioEditor, {
      props: { room, data: makeStudio(null) },
    })

    const requestBtn = view.findAll('button').find((b) => b.text().includes('Prüfung anfragen'))
    expect(requestBtn).toBeDefined()
    await requestBtn!.trigger('click')
    expect(view.text()).toContain('Verbindlich bestätigen')

    await view.setProps({
      data: makeStudio({ state: 'requested', publish_at: null }),
    })
    await flushPromises()
    expect(view.text()).not.toContain('Verbindlich bestätigen')

    await view.setProps({
      data: makeStudio({ state: 'approved', publish_at: null }),
    })
    await flushPromises()
    const scheduleInput = view.get('input[type="datetime-local"]')
    await scheduleInput.setValue('2027-01-15T10:00')
    const scheduleBtn = view.findAll('button').find((b) => b.text().includes('Veröffentlichung planen'))
    expect(scheduleBtn).toBeDefined()
    await scheduleBtn!.trigger('click')
    expect(view.text()).toContain('Verbindlich bestätigen')

    await view.setProps({
      data: makeStudio({ state: 'scheduled', publish_at: '2027-01-15T10:00:00Z' }),
    })
    await flushPromises()
    expect(view.text()).not.toContain('Verbindlich bestätigen')
    view.unmount()
  })
})
