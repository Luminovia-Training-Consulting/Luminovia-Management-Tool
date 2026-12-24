/** Typed client wrapper for unified workflow tasks (`work_tasks`, `work_task_detail`, `save_work_task`, `bulk_work_task_state`). */
import type { ScopedRpc } from './scoped-rpc'

export type WorkTaskState = 'open' | 'doing' | 'done' | 'cancelled'
export type WorkTaskScope = 'private' | 'operations'

export interface WorkTaskItem {
  id: string
  title: string
  description: string
  state: WorkTaskState
  scope: WorkTaskScope
  due_at: string | null
  time_zone: string
  assignee_id: string
  assignee_name: string | null
  display_name?: string | null
  source_room_id: string | null
  room_id?: string | null
  source_message_id?: string | null
  creator_id?: string | null
  created_at?: string | null
  version: number
  kind?: string | null
  course_run_id?: string | null
  updated_at?: string | null
}

export interface WorkTasksPage {
  items: WorkTaskItem[]
  next: { before_at: string; before_id: string } | null
}

function asString(value: unknown, fallback = ''): string {
  return typeof value === 'string' ? value : fallback
}

function asNullableString(value: unknown): string | null {
  return typeof value === 'string' && value.length > 0 ? value : null
}

function asState(value: unknown): WorkTaskState {
  if (value === 'doing' || value === 'done' || value === 'cancelled') return value
  return 'open'
}

function parseTask(raw: unknown): WorkTaskItem | null {
  if (typeof raw !== 'object' || raw === null) return null
  const r = raw as Record<string, unknown>
  const id = asString(r.id)
  if (!id) return null
  const assigneeName = asNullableString(r.assignee_name) ?? asNullableString(r.display_name)
  const sourceRoomId = asNullableString(r.source_room_id) ?? asNullableString(r.room_id)
  return {
    id,
    title: asString(r.title, 'Ohne Titel'),
    description: asString(r.description),
    state: asState(r.state),
    scope: r.scope === 'private' ? 'private' : 'operations',
    due_at: asNullableString(r.due_at),
    time_zone: asString(r.time_zone, 'Europe/Berlin'),
    assignee_id: asString(r.assignee_id),
    assignee_name: assigneeName,
    display_name: assigneeName,
    source_room_id: sourceRoomId,
    room_id: sourceRoomId,
    source_message_id: asNullableString(r.source_message_id),
    creator_id: asNullableString(r.creator_id),
    created_at: asNullableString(r.created_at),
    version: typeof r.version === 'number' && Number.isFinite(r.version) ? r.version : 1,
    kind: asNullableString(r.kind),
    course_run_id: asNullableString(r.course_run_id),
    updated_at: asNullableString(r.updated_at),
  }
}

export async function listWorkTasks(
  rpc: ScopedRpc,
  options: {
    state?: WorkTaskState | null
    scope?: WorkTaskScope | null
    beforeAt?: string | null
    beforeId?: string | null
    limit?: number
  } = {},
): Promise<WorkTasksPage> {
  const limit = Math.min(Math.max(options.limit ?? 30, 1), 100)
  const payload: unknown = await rpc('work_tasks', {
    p_state: options.state ?? undefined,
    p_before_at: options.beforeAt ?? null,
    p_before_id: options.beforeId ?? null,
    p_limit: limit,
  })
  if (typeof payload !== 'object' || payload === null) return { items: [], next: null }
  const obj = payload as Record<string, unknown>
  const list = Array.isArray(obj.items) ? obj.items : Array.isArray(payload) ? payload : []
  const parsedItems = list.map(parseTask).filter((item): item is WorkTaskItem => item !== null)
  const items = options.scope ? parsedItems.filter((item) => item.scope === options.scope) : parsedItems
  let next: WorkTasksPage['next'] = null
  if (obj.next && typeof obj.next === 'object') {
    const n = obj.next as Record<string, unknown>
    const before_at = asString(n.before_at)
    const before_id = asString(n.before_id)
    if (before_at && before_id) next = { before_at, before_id }
  } else if (typeof obj.next_before_at === 'string' && typeof obj.next_before_id === 'string') {
    next = { before_at: obj.next_before_at, before_id: obj.next_before_id }
  }
  if (!next && list.length >= limit) {
    const last = list[list.length - 1]
    if (typeof last === 'object' && last !== null) {
      const lastRecord = last as Record<string, unknown>
      const before_at = asString(lastRecord.created_at)
      const before_id = asString(lastRecord.id)
      if (before_at && before_id) next = { before_at, before_id }
    }
  }
  return { items, next }
}

export async function readWorkTaskDetail(rpc: ScopedRpc, id: string): Promise<WorkTaskItem | null> {
  const payload: unknown = await rpc('work_task_detail', { p_id: id })
  return parseTask(payload)
}

export async function saveWorkTask(
  rpc: ScopedRpc,
  input: {
    id: string | null
    expectedVersion: number
    clientId?: string | null
    payload: {
      title: string
      description: string
      state: WorkTaskState
      due_at: string | null
      time_zone: string
      scope: WorkTaskScope
      assignee_id: string
      source_message_id?: string | null
    }
  },
): Promise<WorkTaskItem | null> {
  const result: unknown = await rpc('save_work_task', {
    p_id: input.id,
    p_expected_version: input.expectedVersion,
    p_client_id: input.clientId ?? null,
    p_payload: {
      title: input.payload.title,
      description: input.payload.description,
      state: input.payload.state,
      due_at: input.payload.due_at,
      time_zone: input.payload.time_zone,
      scope: input.payload.scope,
      assignee_id: input.payload.assignee_id,
      source_message_id: input.payload.source_message_id ?? null,
    },
  })
  return parseTask(result)
}

export async function bulkUpdateWorkTaskState(
  rpc: ScopedRpc,
  items: readonly { id: string; version: number }[],
  state: WorkTaskState,
): Promise<number> {
  const result: unknown = await rpc('bulk_work_task_state', {
    p_items: items.map((item) => ({ id: item.id, version: item.version })),
    p_state: state,
  })
  if (typeof result === 'number' && Number.isFinite(result)) return result
  if (typeof result === 'object' && result !== null && 'updated' in result) {
    const val = (result as Record<string, unknown>).updated
    if (typeof val === 'number' && Number.isFinite(val)) return val
  }
  return items.length
}
