import { computed, toValue, type MaybeRefOrGetter } from 'vue'
import {
  useMutation,
  useQuery,
  type UseMutationOptions,
  type UseMutationReturnType,
  type UseQueryReturnType,
} from '@tanstack/vue-query'
import { usePortalAuth } from './usePortalAuth'
import {
  DEFAULT_QUERY_GC_MS,
  DEFAULT_QUERY_STALE_MS,
  portalQueryClient,
  portalQueryKey,
  shouldRetryPortalQuery,
} from '~/lib/query-client'

export interface PortalQueryOptions<TData, TError = unknown> {
  key: MaybeRefOrGetter<readonly unknown[]>
  queryFn: (signal: AbortSignal) => Promise<TData>
  enabled?: MaybeRefOrGetter<boolean>
  staleTime?: number
  gcTime?: number
  retry?: boolean | ((failureCount: number, error: TError) => boolean)
}

/**
 * Thin `@tanstack/vue-query` wrapper for `templates/` and `pages/`.
 * Always prefixes `queryKey` with `['portal', userId, permKey, ...]` and passes `AbortSignal`.
 */
export function usePortalQuery<TData, TError = unknown>(
  options: PortalQueryOptions<TData, TError>,
): UseQueryReturnType<TData, TError> {
  const { session, permissions } = usePortalAuth()
  const userId = computed(() => session.value?.user.id ?? '')
  const permKey = computed(() => permissions.value.join(','))
  const queryKey = computed(() => portalQueryKey(userId.value, permKey.value, ...toValue(options.key)))
  const enabled = computed(
    () => Boolean(userId.value) && (options.enabled === undefined ? true : Boolean(toValue(options.enabled))),
  )

  return useQuery<TData, TError>(
    {
      queryKey,
      enabled,
      staleTime: options.staleTime ?? DEFAULT_QUERY_STALE_MS,
      gcTime: options.gcTime ?? DEFAULT_QUERY_GC_MS,
      retry:
        options.retry === false
          ? false
          : typeof options.retry === 'function'
            ? options.retry
            : shouldRetryPortalQuery,
      queryFn: ({ signal }) => options.queryFn(signal),
    },
    portalQueryClient,
  )
}

/**
 * Thin `@tanstack/vue-query` mutation wrapper bound to the shared in-memory `portalQueryClient`.
 */
export function usePortalMutation<TData = unknown, TError = unknown, TVariables = void, TContext = unknown>(
  options: UseMutationOptions<TData, TError, TVariables, TContext>,
): UseMutationReturnType<TData, TError, TVariables, TContext> {
  return useMutation<TData, TError, TVariables, TContext>(options, portalQueryClient)
}
