import type { Session, SupabaseClient } from '@supabase/supabase-js'
import type { QueryKey } from '@tanstack/vue-query'
import { z } from 'zod'
import { abortSignalAny, abortSignalTimeout } from './abort-signal'
import { dashboardPreferencesSchema } from '../../shared/settings/personal-schema'
import { fetchCalendarFirstPage } from '~/lib/agenda'
import { coursePage, courseRequest } from '~/lib/course-library'
import { sessionReadRequest } from '~/lib/order-request'
import {
  DEFAULT_QUERY_GC_MS,
  DEFAULT_QUERY_STALE_MS,
  REFERENCE_QUERY_STALE_MS,
  portalQueryClient,
  portalQueryKey,
  seedBootstrapQueryData,
  type BootstrapSeedPayload,
} from '~/lib/query-client'

const bootstrapAvatarSchema = z.object({
  version_id: z.string(),
  updated_at: z.string(),
})

const bootstrapPayloadSchema = z.object({
  access: z.boolean(),
  permissions: z.array(z.string()),
  capabilities: z.record(z.string(), z.unknown()),
  directory: z.array(z.string()).nullable(),
  preferences: dashboardPreferencesSchema.nullable(),
  avatar: bootstrapAvatarSchema.nullable(),
})

function isUnsupportedBootstrapRpc(error: unknown, status: number | undefined): boolean {
  if (status === 404) return true
  if (typeof error !== 'object' || error === null) return false
  const record = error as { code?: unknown; status?: unknown; message?: unknown }
  if (record.status === 404 || record.code === 'PGRST202' || record.code === 'PT404') return true
  return (
    typeof record.message === 'string' && /portal_bootstrap.*not found|could not find/i.test(record.message)
  )
}

function rpcWithAbort<T>(call: PromiseLike<T>, signal?: AbortSignal): Promise<T> {
  const timeout = abortSignalTimeout(15_000)
  const combined = signal ? abortSignalAny([signal, timeout]) : timeout
  return new Promise<T>((resolve, reject) => {
    const onAbort = () => reject(combined.reason ?? new DOMException('Aborted', 'AbortError'))
    if (combined.aborted) {
      onAbort()
      return
    }
    combined.addEventListener('abort', onAbort, { once: true })
    Promise.resolve(call).then(
      (value) => {
        combined.removeEventListener('abort', onAbort)
        resolve(value)
      },
      (err) => {
        combined.removeEventListener('abort', onAbort)
        reject(err)
      },
    )
  })
}

async function fallbackIndividualBootstrap(
  client: SupabaseClient,
  session: Session,
  signal?: AbortSignal,
): Promise<BootstrapSeedPayload | null> {
  const userId = session.user.id
  const authHeader = 'Bearer ' + session.access_token
  const runRpc = async (name: string, args: Record<string, unknown> = {}) => {
    const query = client.rpc(name, args).setHeader('Authorization', authHeader)
    const builder = signal ? query.abortSignal(signal) : query
    const res = await rpcWithAbort(builder, signal)
    if (res.error) throw Object.assign(res.error, { status: res.status })
    return res.data
  }
  const [accessRes, permsRes, capsRes, dirRes, prefsRes, avatarRes] = await Promise.allSettled([
    runRpc('portal_access', {}),
    runRpc('get_my_permissions', {}),
    runRpc('installation_capabilities', {}),
    runRpc('session_directory', { p_lookup: 'roles', user: userId }),
    runRpc('dashboard_preferences', {}),
    runRpc('profile_avatar', { p_user_id: userId }),
  ])
  if (signal?.aborted) return null
  const access = accessRes.status === 'fulfilled' && accessRes.value === true
  const permissions =
    permsRes.status === 'fulfilled' && Array.isArray(permsRes.value)
      ? permsRes.value.filter((item): item is string => typeof item === 'string')
      : []
  const capabilities =
    capsRes.status === 'fulfilled' && capsRes.value && typeof capsRes.value === 'object'
      ? (capsRes.value as Record<string, unknown>)
      : null
  const directory =
    dirRes.status === 'fulfilled' && Array.isArray(dirRes.value)
      ? dirRes.value.filter((item): item is string => typeof item === 'string')
      : null
  const parsedPrefs =
    prefsRes.status === 'fulfilled' ? dashboardPreferencesSchema.safeParse(prefsRes.value) : null
  const parsedAvatar =
    avatarRes.status === 'fulfilled' ? bootstrapAvatarSchema.nullable().safeParse(avatarRes.value) : null
  if (!capabilities) return null
  return {
    access,
    permissions,
    capabilities,
    directory,
    preferences: parsedPrefs?.success ? parsedPrefs.data : null,
    avatar: parsedAvatar?.success ? parsedAvatar.data : null,
  }
}

/**
 * Fetch the bundled `portal_bootstrap` RPC (1 DB roundtrip) and seed all 6 Vue-Query
 * bootstrap entries. Falls back cleanly to individual RPCs if the server returns 404
 * or `PGRST202` during a rolling upgrade.
 */
export async function bootstrapPortalSession(
  client: SupabaseClient,
  session: Session,
  knownPermissions: readonly string[] = [],
  signal?: AbortSignal,
): Promise<BootstrapSeedPayload | null> {
  const userId = session.user.id
  if (!userId) return null
  const permKey = knownPermissions.join(',')
  try {
    const query = client
      .rpc('portal_bootstrap', {})
      .setHeader('Authorization', 'Bearer ' + session.access_token)
    const builder = signal ? query.abortSignal(signal) : query
    const result = await rpcWithAbort(builder, signal)
    if (signal?.aborted) return null
    if (result.error) {
      if (isUnsupportedBootstrapRpc(result.error, result.status)) {
        const fallback = await fallbackIndividualBootstrap(client, session, signal)
        if (fallback && !signal?.aborted) {
          seedBootstrapQueryData(userId, permKey || fallback.permissions.join(','), fallback)
        }
        return fallback
      }
      return null
    }
    const parsed = bootstrapPayloadSchema.safeParse(result.data)
    if (!parsed.success) return null
    seedBootstrapQueryData(userId, permKey || parsed.data.permissions.join(','), parsed.data)
    return parsed.data
  } catch (error) {
    if (signal?.aborted) return null
    if (isUnsupportedBootstrapRpc(error, undefined)) {
      const fallback = await fallbackIndividualBootstrap(client, session, signal)
      if (fallback && !signal?.aborted) {
        seedBootstrapQueryData(userId, permKey || fallback.permissions.join(','), fallback)
      }
      return fallback
    }
    return null
  }
}

function isOnlineAndVisible(): boolean {
  if (typeof navigator !== 'undefined' && !navigator.onLine) return false
  if (typeof document !== 'undefined' && document.hidden) return false
  return true
}

/** Speculatively prefetch the current month's calendar runs into the shared Vue-Query cache. */
export async function prefetchCalendarCourses(
  client: SupabaseClient,
  session: Session,
  permKey: string,
  options?: { from?: Date; to?: Date; signal?: AbortSignal },
): Promise<void> {
  const userId = session.user.id
  if (!userId || !isOnlineAndVisible() || options?.signal?.aborted) return
  const now = new Date()
  const from = options?.from ?? new Date(Date.UTC(now.getUTCFullYear(), now.getUTCMonth(), 1))
  const to = options?.to ?? new Date(Date.UTC(now.getUTCFullYear(), now.getUTCMonth() + 1, 1))
  const monthKey = `${from.getUTCFullYear()}-${String(from.getUTCMonth() + 1).padStart(2, '0')}`
  const queryKey: QueryKey = portalQueryKey(userId, permKey, 'prefetch:calendar_course_runs', monthKey)
  try {
    await portalQueryClient.prefetchQuery({
      queryKey,
      staleTime: DEFAULT_QUERY_STALE_MS,
      gcTime: DEFAULT_QUERY_GC_MS,
      queryFn: ({ signal }) => {
        const combined = options?.signal ? abortSignalAny([signal, options.signal]) : signal
        return fetchCalendarFirstPage(client, from, to, combined)
      },
    })
  } catch {
    // Best-effort speculative prefetch must never disrupt navigation.
  }
}

/** Speculatively prefetch the first page of the course library into the shared Vue-Query cache. */
export async function prefetchCourseLibrary(
  client: SupabaseClient,
  session: Session,
  permKey: string,
  signal?: AbortSignal,
): Promise<void> {
  const userId = session.user.id
  if (!userId || !isOnlineAndVisible() || signal?.aborted) return
  const queryKey: QueryKey = portalQueryKey(userId, permKey, 'prefetch:course_library', 'first-page')
  try {
    await portalQueryClient.prefetchQuery({
      queryKey,
      staleTime: REFERENCE_QUERY_STALE_MS,
      gcTime: DEFAULT_QUERY_GC_MS,
      queryFn: async ({ signal: querySignal }) => {
        const combined = signal ? abortSignalAny([querySignal, signal]) : querySignal
        const raw = await sessionReadRequest(
          client,
          session,
          'course_library',
          courseRequest(userId),
          combined,
        )
        return coursePage(raw)
      },
    })
  } catch {
    // Best-effort speculative prefetch must never disrupt navigation.
  }
}

export interface IdlePrefetchOptions {
  roles?: readonly string[]
  path?: string
}

/** Schedule idle-time speculative prefetching after initial dashboard boot. */
export function scheduleIdlePrefetch(
  client: SupabaseClient,
  session: Session,
  permKey: string,
  delayMs = 200,
  options?: IdlePrefetchOptions,
): () => void {
  if (typeof window === 'undefined') return () => {}
  const permSet = new Set(
    permKey
      .split(',')
      .map((item) => item.trim())
      .filter(Boolean),
  )
  const roles = options?.roles ?? []
  const isGuestOnly = permSet.size === 0 && roles.length > 0 && roles.every((role) => role === 'guest')
  if (isGuestOnly) return () => {}

  const canPrefetchCourses = permSet.has('courses.manage') && options?.path === '/courses'
  const shouldPrefetchCalendar = options?.path === '/calendar'
  if (!canPrefetchCourses && !shouldPrefetchCalendar) return () => {}

  const controller = new AbortController()
  let cancelled = false
  let idleHandle: number | undefined
  let fallbackTimer: ReturnType<typeof setTimeout> | undefined

  const run = () => {
    if (cancelled || !isOnlineAndVisible()) return
    const currentPath = window.location.pathname.replace(/\/$/, '') || '/'
    if (shouldPrefetchCalendar && currentPath === '/calendar') {
      void prefetchCalendarCourses(client, session, permKey, { signal: controller.signal })
    }
    if (canPrefetchCourses && currentPath === '/courses') {
      void prefetchCourseLibrary(client, session, permKey, controller.signal)
    }
  }

  const delayTimer = setTimeout(() => {
    if (cancelled) return
    if (typeof window.requestIdleCallback === 'function') {
      idleHandle = window.requestIdleCallback(run, { timeout: 1_500 })
    } else {
      fallbackTimer = setTimeout(run, 0)
    }
  }, delayMs)

  return () => {
    cancelled = true
    controller.abort()
    clearTimeout(delayTimer)
    if (fallbackTimer !== undefined) clearTimeout(fallbackTimer)
    if (idleHandle !== undefined && typeof window.cancelIdleCallback === 'function') {
      window.cancelIdleCallback(idleHandle)
    }
  }
}
