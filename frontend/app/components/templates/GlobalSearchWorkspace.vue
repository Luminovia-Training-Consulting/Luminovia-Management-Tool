<script setup lang="ts">
import { Download, X } from 'lucide-vue-next'
import { computed, nextTick, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { useState } from '#app'
import { RouterLink } from 'vue-router'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import PortalSearchForm from '~/components/molecules/PortalSearchForm.vue'
import PortalSearchResults from '~/components/organisms/PortalSearchResults.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useScopedRpc } from '~/composables/useScopedRpc'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { downloadCsv } from '~/lib/csv-export'
import { hasAdminAccess } from '~/lib/navigation'
import {
  cachedSearchPortal,
  categories,
  mergeResults,
  searchPortal,
  validSearch,
  type Criteria,
  type SearchPage,
} from '~/lib/portal-search'
import { invalidateQueryCache } from '~/lib/query-cache'
import { accessDenied } from '~/lib/scoped-rpc'
import { toneAt, toneClass } from '~/lib/tones'

const MAX_RECENT_SEARCHES = 6
const RECENT_KEY_PREFIX = 'luminovia.recent-searches:'
const participantCategories = ['courses', 'chats'] as const satisfies readonly (keyof typeof categories)[]
const { permissions, session } = usePortalAuth()
const { roles, loaded: rolesLoaded } = useSessionRoles(() => !hasAdminAccess(permissions.value))
const participantOnly = computed(() => {
  if (hasAdminAccess(permissions.value)) return false
  if (!rolesLoaded.value || !roles.value.length) return false
  return !roles.value.some((r) =>
    ['owner', 'admin', 'management', 'client', 'lecturer', 'senior_lecturer'].includes(r),
  )
})
const allowedCategories = computed(() => (participantOnly.value ? participantCategories : undefined))

const term = ref('')
const category = ref('')
const applied = shallowRef<Criteria>()
const result = shallowRef<SearchPage>()
const recentSearches = shallowRef<string[]>([])
const error = ref<'unavailable' | 'denied'>()
const busy = ref(false)
const { request, online, refresh } = useScopedRpc()

function recentStorageKey(userId: string) {
  return `${RECENT_KEY_PREFIX}${userId}`
}

function readRecentSearches(userId: string): string[] {
  if (!userId || typeof window === 'undefined') return []
  try {
    const raw = window.localStorage.getItem(recentStorageKey(userId))
    if (!raw) return []
    const parsed: unknown = JSON.parse(raw)
    if (!Array.isArray(parsed)) return []
    const seen = new Set<string>()
    const next: string[] = []
    for (const entry of parsed) {
      if (typeof entry !== 'string') continue
      const trimmed = entry.trim()
      if (!trimmed || seen.has(trimmed)) continue
      seen.add(trimmed)
      next.push(trimmed)
      if (next.length >= MAX_RECENT_SEARCHES) break
    }
    return next
  } catch {
    return []
  }
}

function writeRecentSearches(userId: string, list: readonly string[]) {
  if (!userId || typeof window === 'undefined') return
  try {
    if (!list.length) window.localStorage.removeItem(recentStorageKey(userId))
    else window.localStorage.setItem(recentStorageKey(userId), JSON.stringify(list))
  } catch {
    /* Storage may be unavailable or full in restricted contexts. */
  }
}

const breakdown = computed(() => {
  if (category.value !== '' || !result.value?.items.length || result.value.limited) return []
  const counts = new Map<keyof typeof categories, number>()
  for (const item of result.value.items) {
    counts.set(item.kind, (counts.get(item.kind) ?? 0) + 1)
  }
  return [...counts.entries()].map(([kind, count]) => ({
    kind,
    label: categories[kind],
    count,
  }))
})

function recordRecent(value: string) {
  const trimmed = value.trim()
  if (!trimmed) return
  const next = [trimmed, ...recentSearches.value.filter((entry) => entry !== trimmed)].slice(
    0,
    MAX_RECENT_SEARCHES,
  )
  recentSearches.value = next
  const userId = session.value?.user.id
  if (userId) writeRecentSearches(userId, next)
}

function clearRecent() {
  recentSearches.value = []
  const userId = session.value?.user.id
  if (userId) writeRecentSearches(userId, [])
}

async function selectRecent(value: string) {
  term.value = value
  await nextTick()
  void run()
}

async function selectCategory(kind: keyof typeof categories) {
  category.value = kind
  await nextTick()
  void run()
}

async function resetCategory() {
  category.value = ''
  await nextTick()
  if (validSearch(current())) void run()
}

function exportCsv() {
  const items = result.value?.items ?? []
  if (!items.length || result.value?.limited) return
  downloadCsv(
    'suchergebnisse.csv',
    ['Bereich', 'Titel', 'Details', 'Ziel'],
    items.map((item) => [categories[item.kind], item.title, item.detail, item.url]),
  )
}

let controller: AbortController | undefined
let timer: ReturnType<typeof setTimeout> | undefined
function cancel() {
  clearTimeout(timer)
  controller?.abort()
  controller = undefined
  busy.value = false
}
onScopeDispose(cancel)

watch(
  () => session.value?.user.id ?? '',
  (userId) => {
    recentSearches.value = userId ? readRecentSearches(userId) : []
  },
  { immediate: true, flush: 'sync' },
)

watch(
  request,
  () => {
    cancel()
    result.value = applied.value = error.value = undefined
    term.value = ''
    category.value = participantOnly.value ? 'courses' : ''
  },
  { flush: 'sync' },
)
watch(
  participantOnly,
  (restricted) => {
    if (restricted && category.value !== 'courses' && category.value !== 'chats') {
      category.value = 'courses'
    }
  },
  { immediate: true },
)

function current(): Criteria {
  const effectiveCategory =
    participantOnly.value && category.value !== 'courses' && category.value !== 'chats'
      ? 'courses'
      : category.value
  return { term: term.value.trim(), category: effectiveCategory }
}
async function run(next = false, force = false) {
  const rpc = request.value
  const criteria = next ? applied.value : current()
  const old = next ? result.value : undefined
  if (!rpc || !criteria || !validSearch(criteria) || (next && (!old?.cursor || busy.value))) return
  clearTimeout(timer)
  controller?.abort()
  const mine = (controller = new AbortController())
  const userId = session.value?.user.id
  busy.value = true
  applied.value = criteria
  error.value = undefined
  try {
    // Explicit submit/retry must hit the backend so access revocation is never masked by cached results.
    if (force && userId) invalidateQueryCache('search:')
    const page = userId
      ? await cachedSearchPortal(userId, rpc, criteria, old?.cursor, mine.signal)
      : await searchPortal(rpc, criteria, old?.cursor)
    if (request.value === rpc && !mine.signal.aborted) {
      result.value = old && !page.limited ? { ...page, items: mergeResults(old.items, page.items) } : page
      if (!next) recordRecent(criteria.term)
    }
  } catch (reason) {
    if (request.value !== rpc || mine.signal.aborted) return
    result.value = undefined
    const denied = accessDenied(reason)
    if (denied) invalidateQueryCache('search:')
    error.value = denied ? 'denied' : 'unavailable'
  } finally {
    if (request.value === rpc && !mine.signal.aborted) busy.value = false
  }
}
// Typing and category changes search dynamically after a short pause. Older answers are discarded.
watch([term, category], () => {
  clearTimeout(timer)
  if (!validSearch(current())) {
    controller?.abort()
    controller = undefined
    busy.value = false
    result.value = applied.value = error.value = undefined
    return
  }
  timer = setTimeout(() => {
    const wanted = current()
    if (applied.value?.term === wanted.term && applied.value.category === wanted.category && !error.value)
      return
    void run()
  }, 350)
})
// The global header search hands its term over in memory so private queries never enter URLs.
const pendingSearch = useState<string>('portal-header-search', () => '')
watch(
  () => [pendingSearch.value, request.value] as const,
  ([q, rpc]) => {
    if (!q || !rpc) return
    pendingSearch.value = ''
    term.value = q
    if (validSearch({ term: q.trim(), category: category.value })) void run()
  },
  { immediate: true },
)
</script>

<template>
  <div class="mx-auto grid max-w-4xl gap-5">
    <PageHeader
      :level="2"
      accent="sky"
      title="Suche im Portal"
      :description="
        participantOnly
          ? 'Durchsuche deine Kurse und Chats.'
          : 'Durchsuche deine Kurse, Dateien, Nachrichten und weitere Bereiche.'
      "
    />
    <Card v-if="request" accent="sky" class="rounded-2xl">
      <PortalSearchForm
        v-model:term="term"
        v-model:category="category"
        :busy="busy"
        :allowed-categories="allowedCategories"
        @submit="run(false, true)"
      />
      <div
        v-if="!participantOnly && category !== ''"
        class="mt-3 flex flex-wrap items-center gap-2 border-t border-hairline/70 pt-3"
      >
        <span class="text-xs font-medium text-muted-foreground">Aktiver Bereich</span>
        <Button type="button" variant="tinted" size="sm" shape="pill" @click="resetCategory">
          Alle Bereiche
          <X class="size-3.5" aria-hidden="true" />
        </Button>
      </div>
      <div
        v-if="recentSearches.length"
        class="mt-3 flex flex-wrap items-center gap-2 border-t border-hairline/70 pt-3"
        role="group"
        aria-label="Letzte Suchen"
      >
        <span class="text-xs font-medium text-muted-foreground">Letzte Suchen</span>
        <Button
          v-for="recent in recentSearches"
          :key="recent"
          type="button"
          variant="outline"
          size="sm"
          shape="pill"
          @click="selectRecent(recent)"
        >
          {{ recent }}
        </Button>
        <Button type="button" variant="ghost" size="sm" shape="pill" @click="clearRecent">
          Verlauf löschen
        </Button>
      </div>
    </Card>
    <AsyncState
      v-if="!request"
      :state="online ? 'denied' : 'unavailable'"
      :message="online ? undefined : 'Die Suche benötigt eine Internetverbindung.'"
      @retry="refresh"
    />
    <AsyncState v-else-if="error" :state="error" @retry="run(false, true)" />
    <AsyncState v-else-if="busy && !result" state="loading" />
    <Card
      v-else-if="result?.limited"
      role="status"
      accent="peach"
      surface="tinted"
      class="grid justify-items-start gap-3 rounded-2xl"
    >
      <p class="text-sm">
        Der Nachrichtenverlauf ist für die gemeinsame Suche zu groß. Wähle einen anderen Bereich oder öffne
        die Chats.
      </p>
      <Button as-child variant="tinted" shape="pill"><RouterLink to="/chat">Chats öffnen</RouterLink></Button>
    </Card>
    <template v-else-if="result?.items.length">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div
          v-if="breakdown.length"
          class="flex flex-wrap items-center gap-2"
          role="group"
          aria-label="Treffer nach Bereich"
        >
          <Button
            v-for="(entry, index) in breakdown"
            :key="entry.kind"
            type="button"
            variant="ghost"
            size="sm"
            shape="pill"
            class="gap-1.5 border border-tone/35 bg-tone/10 text-tone tabular-nums hover:border-tone/60 hover:bg-tone/20"
            :class="toneClass[toneAt(index)]"
            @click="selectCategory(entry.kind)"
          >
            <span>{{ entry.label }}</span>
            <span class="rounded-full bg-tone/20 px-1.5 py-0.5 text-[11px] leading-none font-bold">
              {{ entry.count }}
            </span>
          </Button>
        </div>
        <span v-else class="text-xs text-muted-foreground tabular-nums">
          {{ result.items.length }} Treffer geladen
        </span>
        <Button type="button" variant="outline" size="sm" shape="pill" @click="exportCsv">
          <Download class="size-3.5" aria-hidden="true" />
          CSV exportieren
        </Button>
      </div>
      <PortalSearchResults :items="result.items" :more="!!result.cursor" :busy="busy" @more="run(true)" />
    </template>
    <AsyncState v-else-if="result" state="empty" message="Keine Treffer. Versuche ein anderes Stichwort." />
  </div>
</template>
