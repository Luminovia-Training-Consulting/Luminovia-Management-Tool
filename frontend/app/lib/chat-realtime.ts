import type { SupabaseClient } from '@supabase/supabase-js'
import { z } from 'zod'

// Realtime is an invalidation hint. Only an authenticated RPC may populate the thread.
export function watchChat(
  client: SupabaseClient,
  actor: string,
  room: string,
  events: {
    refresh: () => Promise<void>
    revoke: () => void
    connected: (ready: boolean) => void
  },
) {
  z.uuid().parse(actor)
  z.uuid().parse(room)
  let active = true
  let running = false
  let queued = false
  let hasSubscribed = false
  let timer: ReturnType<typeof setTimeout> | undefined
  function schedule() {
    if (!active) return
    queued = true
    if (running || timer !== undefined) return
    timer = setTimeout(async () => {
      timer = undefined
      if (!active) return
      running = true
      queued = false
      try {
        await events.refresh()
      } catch {
        // Keep invalidation loop alive on transient refresh errors.
      } finally {
        running = false
        if (queued) schedule()
      }
    }, 150)
  }
  function stop() {
    if (!active) return
    active = false
    clearTimeout(timer)
    void Promise.resolve(client.removeChannel(channel)).catch(() => {})
  }
  const filter = 'room_id=eq.' + room
  const channel = client
    .channel('portal-room-' + room + '-' + actor, {
      config: { postgres_changes_options: { wait: true, timeout: 15000 } },
    })
    .on('postgres_changes', { event: 'INSERT', schema: 'public', table: 'messages', filter }, schedule)
    .on('postgres_changes', { event: 'UPDATE', schema: 'public', table: 'messages', filter }, schedule)
    .on(
      'postgres_changes',
      { event: 'UPDATE', schema: 'public', table: 'chat_members', filter: 'user_id=eq.' + actor },
      ({ new: row }) => {
        if (!active) return
        if (row.room_id === room && row.removed_at) {
          stop()
          events.revoke()
        } else schedule()
      },
    )
  channel.subscribe((status) => {
    if (!active) return
    const ready = status === 'SUBSCRIBED'
    events.connected(ready)
    if (ready) {
      if (hasSubscribed) schedule()
      else hasSubscribed = true
    }
  })
  return stop
}
