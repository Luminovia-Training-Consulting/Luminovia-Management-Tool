import { computed, toValue, type MaybeRefOrGetter } from 'vue'
import {
  keepPreviousData,
  useMutation,
  useQuery,
  type QueryKey,
  type UseMutationOptions,
  type UseMutationReturnType,
  type UseQueryOptions,
  type UseQueryReturnType,
} from '@tanstack/vue-query'
import { usePortalAuth } from './usePortalAuth'
import {
  DEFAULT_QUERY_GC_MS,
  DEFAULT_QUERY_STALE_MS,
  createOptimisticMutationOptions,
  portalQueryClient,
  portalQueryKey,
  shouldRetryPortalQuery,
} from '~/lib/query-client'

export { createOptimisticMutationOptions }

type PortalPlaceholderData<TData, TError> = Extract<
  UseQueryOptions<TData, TError, TData, TData, QueryKey>,
  { queryKey?: unknown }
>['placeholderData']

export interface PortalQueryOptions<TData, TError = unknown> {
  key: MaybeRefOrGetter<readonly unknown[]>
  queryFn: (signal: AbortSignal) => Promise<TData>
  enabled?: MaybeRefOrGetter<boolean>
  staleTime?: number
  gcTime?: number
  retry?: boolean | ((failureCount: number, error: TError) => boolean)
  refetchOnReconnect?: boolean
  refetchOnWindowFocus?: boolean
  keepPrevious?: boolean
  placeholderData?: PortalPlaceholderData<TData, TError>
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
  const retry =
    options.retry === false
      ? false
      : typeof options.retry === 'function'
        ? options.retry
        : shouldRetryPortalQuery

  return useQuery<TData, TError, TData, QueryKey>(
    {
      queryKey,
      enabled,
      staleTime: options.staleTime ?? DEFAULT_QUERY_STALE_MS,
      gcTime: options.gcTime ?? DEFAULT_QUERY_GC_MS,
      refetchOnReconnect: options.refetchOnReconnect ?? false,
      refetchOnWindowFocus: options.refetchOnWindowFocus ?? false,
      placeholderData: options.keepPrevious ? keepPreviousData : options.placeholderData,
      retry,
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
