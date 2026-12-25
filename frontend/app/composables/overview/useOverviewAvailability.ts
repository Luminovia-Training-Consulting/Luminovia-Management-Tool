import { computed, onScopeDispose, ref, shallowRef, watch, type ComputedRef, type Ref } from 'vue'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import {
  readMyAvailability,
  removeAvailability,
  saveAvailability,
  type AvailabilityEntry,
} from '~/lib/availability'
import { loadJobSubstitutions } from '~/lib/job-substitutions'

export interface OverviewAvailabilityOptions {
  client: SupabaseClient | null
  session: Readonly<Ref<Session | null>>
  actor: ComputedRef<string>
  isTeaching: ComputedRef<boolean>
  online: Readonly<Ref<boolean>>
}

function todayBounds() {
  const now = new Date()
  const start = new Date(now.getFullYear(), now.getMonth(), now.getDate(), 0, 0, 0, 0)
  const end = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1, 0, 0, 0, 0)
  return {
    fromMs: start.getTime(),
    toMs: end.getTime(),
    fromIso: start.toISOString(),
    toIso: end.toISOString(),
    zone: Intl.DateTimeFormat().resolvedOptions().timeZone || 'Europe/Berlin',
  }
}

export function useOverviewAvailability(options: OverviewAvailabilityOptions) {
  const { client, session, actor, isTeaching, online } = options
  const pendingSubstitutions = ref(0)
  const todayAvailableEntries = shallowRef<AvailabilityEntry[]>([])
  const todayAvailable = computed(() => todayAvailableEntries.value[0] ?? null)
  const todayUnavailable = shallowRef<AvailabilityEntry | null>(null)
  const availabilityBusy = ref(false)
  const availabilityError = ref('')

  let lecturerWidgetController: AbortController | undefined
  let toggleAbortController: AbortController | undefined

  onScopeDispose(() => {
    lecturerWidgetController?.abort()
    toggleAbortController?.abort()
  })

  function resetAvailability() {
    pendingSubstitutions.value = 0
    todayAvailableEntries.value = []
    todayUnavailable.value = null
    availabilityError.value = ''
  }

  watch(
    [actor, isTeaching, online],
    async ([uid, teaching, isOnline], _, cleanup) => {
      lecturerWidgetController?.abort()
      resetAvailability()
      const currentSession = session.value
      if (!uid || !teaching || !isOnline || !client || !currentSession) return
      const controller = new AbortController()
      lecturerWidgetController = controller
      cleanup(() => controller.abort())
      const { fromIso, toIso } = todayBounds()
      const [subsResult, availResult] = await Promise.allSettled([
        loadJobSubstitutions(client, currentSession, controller.signal, null),
        readMyAvailability({ client, session: currentSession, signal: controller.signal }, fromIso, toIso),
      ])
      if (controller.signal.aborted) return
      if (subsResult.status === 'fulfilled') {
        pendingSubstitutions.value = subsResult.value.filter(
          (item) => item.status === 'pending' && item.can_accept,
        ).length
      }
      if (availResult.status === 'fulfilled') {
        todayAvailableEntries.value = availResult.value.filter((entry) => entry.kind === 'available')
        todayUnavailable.value = availResult.value.find((entry) => entry.kind === 'unavailable') ?? null
      }
    },
    { immediate: true },
  )

  async function refreshTodayAvailability(
    ctx: { client: SupabaseClient; session: Session; signal: AbortSignal },
    fromIso: string,
    toIso: string,
  ) {
    const refreshed = await readMyAvailability(ctx, fromIso, toIso, true)
    if (!ctx.signal.aborted) {
      todayAvailableEntries.value = refreshed.filter((entry) => entry.kind === 'available')
      todayUnavailable.value = refreshed.find((entry) => entry.kind === 'unavailable') ?? null
    }
  }

  async function clearTodayFromEntry(
    ctx: { client: SupabaseClient; session: Session; signal: AbortSignal },
    entry: AvailabilityEntry,
    fromMs: number,
    toMs: number,
    fromIso: string,
    toIso: string,
  ) {
    const entryStart = Date.parse(entry.starts_at)
    const entryEnd = Date.parse(entry.ends_at)
    if (entryEnd <= fromMs || entryStart >= toMs) return
    if (entryStart >= fromMs && entryEnd <= toMs) {
      await removeAvailability(ctx, entry.id, entry.version)
      return
    }
    if (entryStart < fromMs && entryEnd > toMs) {
      // Create the trailing segment first so the original block stays intact if creation fails.
      const tailId = await saveAvailability(ctx, {
        kind: entry.kind,
        starts_at: toIso,
        ends_at: entry.ends_at,
        time_zone: entry.time_zone,
        notes: entry.notes,
        share_with_management: entry.share_with_management,
      })
      try {
        await saveAvailability(ctx, {
          id: entry.id,
          version: entry.version,
          kind: entry.kind,
          starts_at: entry.starts_at,
          ends_at: fromIso,
          time_zone: entry.time_zone,
          notes: entry.notes,
          share_with_management: entry.share_with_management,
        })
      } catch (trimError) {
        await removeAvailability(ctx, tailId, 1).catch(() => undefined)
        throw trimError
      }
      return
    }
    if (entryStart < fromMs) {
      await saveAvailability(ctx, {
        id: entry.id,
        version: entry.version,
        kind: entry.kind,
        starts_at: entry.starts_at,
        ends_at: fromIso,
        time_zone: entry.time_zone,
        notes: entry.notes,
        share_with_management: entry.share_with_management,
      })
      return
    }
    await saveAvailability(ctx, {
      id: entry.id,
      version: entry.version,
      kind: entry.kind,
      starts_at: toIso,
      ends_at: entry.ends_at,
      time_zone: entry.time_zone,
      notes: entry.notes,
      share_with_management: entry.share_with_management,
    })
  }

  async function toggleTodayAvailability() {
    const currentSession = session.value
    if (!client || !currentSession || availabilityBusy.value) return
    const { fromMs, toMs, fromIso, toIso, zone } = todayBounds()
    const existingEntries = todayAvailableEntries.value
    if (!existingEntries.length && todayUnavailable.value) {
      availabilityError.value = 'Für heute besteht eine Abwesenheit – bitte im Kalender anpassen.'
      return
    }
    const hasInvalidBounds = existingEntries.some((entry) => {
      const startMs = Date.parse(entry.starts_at)
      const endMs = Date.parse(entry.ends_at)
      return !Number.isFinite(startMs) || !Number.isFinite(endMs) || startMs >= endMs
    })
    if (hasInvalidBounds) {
      availabilityError.value = 'Verfügbarkeit konnte nicht aktualisiert werden.'
      return
    }
    toggleAbortController?.abort()
    const controller = new AbortController()
    toggleAbortController = controller
    availabilityBusy.value = true
    availabilityError.value = ''
    const ctx = { client, session: currentSession, signal: controller.signal }
    try {
      if (existingEntries.length) {
        for (const entry of existingEntries) {
          await clearTodayFromEntry(ctx, entry, fromMs, toMs, fromIso, toIso)
        }
      } else {
        await saveAvailability(ctx, {
          kind: 'available',
          starts_at: fromIso,
          ends_at: toIso,
          time_zone: zone,
          notes: 'Über Übersicht als verfügbar markiert',
          share_with_management: true,
        })
      }
      await refreshTodayAvailability(ctx, fromIso, toIso)
    } catch {
      if (!controller.signal.aborted) {
        availabilityError.value = 'Verfügbarkeit konnte nicht aktualisiert werden.'
        await refreshTodayAvailability(ctx, fromIso, toIso).catch(() => undefined)
      }
    } finally {
      if (toggleAbortController === controller) {
        toggleAbortController = undefined
        availabilityBusy.value = false
      }
    }
  }

  return {
    pendingSubstitutions,
    todayAvailable,
    todayUnavailable,
    availabilityBusy,
    availabilityError,
    resetAvailability,
    toggleTodayAvailability,
  }
}
