import { computed, ref, watch, type ComputedRef, type ShallowRef } from 'vue'
import { useScopedAction } from '~/composables/useScopedAction'
import { chatFacets, facetIndex, filterRooms, type ChatRoom } from '~/lib/chat-history'
import { deCollator } from '~/lib/format-cache'

/** Manages search, archive/unread toggles, and facet filter state for the chat room directory. */
export function useChatFilters(rooms: ShallowRef<ChatRoom[]>, scope: ComputedRef<string>) {
  const search = ref('')
  const archive = ref(false)
  const unread = ref(false)
  const limit = ref(50)
  const showFilters = ref(false)
  const category = ref('')
  const filterKey = ref('')
  const categories = { company: 'Unternehmen', staff: 'Team', course: 'Kurs', lecturer: 'Lehrkraft' }

  const {
    data: facets,
    state: facetStatus,
    retry: retryFilters,
  } = useScopedAction(
    () =>
      rooms.value.length && (showFilters.value || search.value.trim() || category.value)
        ? scope.value
        : undefined,
    async (rpc) => chatFacets.parse(await rpc('chat_directory_filters', {})),
  )

  const index = computed(() => facetIndex(rooms.value, facets.value ?? []))
  const choices = computed(() =>
    [
      ...new Map(
        [...index.value.values()]
          .flat()
          .filter((row) => row.category === category.value)
          .map((row) => [row.facet_key, row.label]),
      ).entries(),
    ].sort((a, b) => deCollator.compare(a[1], b[1])),
  )

  const filtered = computed(() =>
    filterRooms(
      rooms.value,
      search.value,
      archive.value,
      unread.value,
      index.value,
      category.value,
      filterKey.value,
    ),
  )
  const visible = computed(() => filtered.value.slice(0, limit.value))

  function toggleFilters() {
    showFilters.value = !showFilters.value
    if (!showFilters.value) category.value = ''
  }

  function resetFilters() {
    showFilters.value = false
    category.value = filterKey.value = ''
    search.value = ''
    unread.value = archive.value = false
  }

  watch(category, () => (filterKey.value = ''))
  watch([search, archive, unread, category, filterKey], () => (limit.value = 50))

  return {
    search,
    archive,
    unread,
    limit,
    showFilters,
    category,
    filterKey,
    facets,
    facetStatus,
    retryFilters,
    categories,
    choices,
    filtered,
    visible,
    toggleFilters,
    resetFilters,
  }
}
