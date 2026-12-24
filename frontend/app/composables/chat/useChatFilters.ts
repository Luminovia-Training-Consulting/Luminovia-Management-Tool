import { computed, ref, watch, type ComputedRef, type ShallowRef } from 'vue'
import { useScopedAction } from '~/composables/useScopedAction'
import { chatFacets, facetIndex, filterRooms, type ChatRoom } from '~/lib/chat-history'
import { deCollator } from '~/lib/format-cache'

export type ChatRoomKindFilter = 'all' | 'dm' | 'group' | 'course'

/** Manages search, archive/unread toggles, room-kind pills, and facet filter state for the chat room directory. */
export function useChatFilters(rooms: ShallowRef<ChatRoom[]>, scope: ComputedRef<string>) {
  const search = ref('')
  const archive = ref(false)
  const unread = ref(false)
  const roomKind = ref<ChatRoomKindFilter>('all')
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
    ).filter((room) => {
      if (roomKind.value === 'all') return true
      if (roomKind.value === 'dm') return room.kind === 'dm'
      if (roomKind.value === 'group') return room.kind === 'topic' || room.kind === 'general'
      return room.kind === 'lecturer_course' || room.kind === 'participant_course'
    }),
  )
  const visible = computed(() => filtered.value.slice(0, limit.value))
  const hasActiveFilters = computed(() =>
    Boolean(
      search.value.trim() ||
      archive.value ||
      unread.value ||
      roomKind.value !== 'all' ||
      category.value ||
      filterKey.value,
    ),
  )

  function toggleFilters() {
    showFilters.value = !showFilters.value
    if (!showFilters.value) category.value = ''
  }

  function resetFilters() {
    showFilters.value = false
    category.value = filterKey.value = ''
    search.value = ''
    unread.value = archive.value = false
    roomKind.value = 'all'
  }

  watch(category, () => (filterKey.value = ''))
  watch([search, archive, unread, roomKind, category, filterKey], () => (limit.value = 50))

  return {
    search,
    archive,
    unread,
    roomKind,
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
    hasActiveFilters,
    toggleFilters,
    resetFilters,
  }
}
