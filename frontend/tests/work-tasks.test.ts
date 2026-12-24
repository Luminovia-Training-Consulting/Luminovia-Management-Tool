import { describe, expect, it, vi } from 'vitest'
import type { ScopedRpc } from '../app/lib/scoped-rpc'
import { listWorkTasks, readWorkTaskDetail } from '../app/lib/work-tasks'

const taskA = '10000000-0000-4000-8000-000000000001'
const taskB = '10000000-0000-4000-8000-000000000002'
const creatorId = '20000000-0000-4000-8000-000000000001'
const assigneeId = '30000000-0000-4000-8000-000000000001'
const roomId = '40000000-0000-4000-8000-000000000001'
const messageId = '50000000-0000-4000-8000-000000000001'

function makeRpc(handler: (method: string, args?: Record<string, unknown>) => Promise<unknown>): {
  rpc: ScopedRpc
  mock: ReturnType<typeof vi.fn>
} {
  const mock = vi.fn(handler)
  return { rpc: mock as unknown as ScopedRpc, mock }
}

describe('work-tasks client wrapper', () => {
  it('maps real backend work.rs keys and mirrors legacy aliases', async () => {
    const backendTask = {
      id: taskA,
      title: 'Unterlagen prüfen',
      description: 'Handout kontrollieren',
      state: 'doing',
      scope: 'operations',
      due_at: '2026-06-10T15:00:00Z',
      time_zone: 'Europe/Berlin',
      version: 3,
      creator_id: creatorId,
      assignee_id: assigneeId,
      assignee_name: 'Ada Lovelace',
      source_message_id: messageId,
      source_room_id: roomId,
      created_at: '2026-06-01T08:00:00.123456Z',
      updated_at: '2026-06-02T09:00:00Z',
    }
    const { rpc } = makeRpc(async () => ({ items: [backendTask] }))

    const page = await listWorkTasks(rpc, { limit: 30 })
    expect(page.next).toBeNull()
    expect(page.items).toEqual([
      {
        id: taskA,
        title: 'Unterlagen prüfen',
        description: 'Handout kontrollieren',
        state: 'doing',
        scope: 'operations',
        due_at: '2026-06-10T15:00:00Z',
        time_zone: 'Europe/Berlin',
        assignee_id: assigneeId,
        assignee_name: 'Ada Lovelace',
        display_name: 'Ada Lovelace',
        source_room_id: roomId,
        room_id: roomId,
        source_message_id: messageId,
        creator_id: creatorId,
        created_at: '2026-06-01T08:00:00.123456Z',
        version: 3,
        kind: null,
        course_run_id: null,
        updated_at: '2026-06-02T09:00:00Z',
      },
    ])
  })

  it('falls back to legacy display_name and room_id keys when modern keys are absent', async () => {
    const legacyTask = {
      id: taskB,
      title: 'Legacy Task',
      description: '',
      state: 'open',
      scope: 'private',
      due_at: null,
      time_zone: 'Europe/Berlin',
      assignee_id: assigneeId,
      display_name: 'Grace Hopper',
      room_id: roomId,
      version: 1,
    }
    const { rpc } = makeRpc(async () => legacyTask)

    const item = await readWorkTaskDetail(rpc, taskB)
    expect(item).toMatchObject({
      id: taskB,
      assignee_name: 'Grace Hopper',
      display_name: 'Grace Hopper',
      source_room_id: roomId,
      room_id: roomId,
      creator_id: null,
      created_at: null,
    })
  })

  it('derives (created_at, id) pagination cursor from the last raw item when page hits limit', async () => {
    const rawItems = [
      {
        id: taskA,
        title: 'First',
        description: '',
        state: 'open',
        scope: 'operations',
        due_at: null,
        time_zone: 'Europe/Berlin',
        assignee_id: assigneeId,
        assignee_name: 'Ada',
        source_room_id: null,
        created_at: '2026-06-05T10:00:00Z',
        version: 1,
      },
      {
        id: taskB,
        title: 'Second',
        description: '',
        state: 'open',
        scope: 'private',
        due_at: null,
        time_zone: 'Europe/Berlin',
        assignee_id: assigneeId,
        assignee_name: 'Ada',
        source_room_id: null,
        created_at: '2026-06-04T09:30:00.500000Z',
        version: 1,
      },
    ]
    const { rpc, mock } = makeRpc(async () => ({ items: rawItems }))

    const filtered = await listWorkTasks(rpc, { scope: 'operations', limit: 2 })
    expect(mock).toHaveBeenCalledWith('work_tasks', {
      p_state: undefined,
      p_before_at: null,
      p_before_id: null,
      p_limit: 2,
    })
    expect(filtered.items).toHaveLength(1)
    expect(filtered.next).toEqual({
      before_at: '2026-06-04T09:30:00.500000Z',
      before_id: taskB,
    })

    const explicitNext = await listWorkTasks(
      makeRpc(async () => ({
        items: rawItems,
        next: { before_at: '2026-06-01T00:00:00Z', before_id: creatorId },
      })).rpc,
      { limit: 2 },
    )
    expect(explicitNext.next).toEqual({ before_at: '2026-06-01T00:00:00Z', before_id: creatorId })

    const partial = await listWorkTasks(rpc, { limit: 5 })
    expect(partial.next).toBeNull()
  })

  it('clamps limit to [1, 100] and defaults to 30', async () => {
    const { rpc, mock } = makeRpc(async () => ({ items: [] }))
    await listWorkTasks(rpc)
    expect(mock).toHaveBeenLastCalledWith('work_tasks', {
      p_state: undefined,
      p_before_at: null,
      p_before_id: null,
      p_limit: 30,
    })
    await listWorkTasks(rpc, { limit: 0 })
    expect(mock).toHaveBeenLastCalledWith('work_tasks', {
      p_state: undefined,
      p_before_at: null,
      p_before_id: null,
      p_limit: 1,
    })
    await listWorkTasks(rpc, { limit: 500 })
    expect(mock).toHaveBeenLastCalledWith('work_tasks', {
      p_state: undefined,
      p_before_at: null,
      p_before_id: null,
      p_limit: 100,
    })
  })
})
