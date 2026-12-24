<script setup lang="ts">
import { ArrowUpRight, Building2, Clock, Download, Sparkles, Star, Tag, Trash2, X } from 'lucide-vue-next'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import EmptyState from '~/components/ui/EmptyState.vue'
import Select from '~/components/ui/Select.vue'
import Tabs from '~/components/ui/Tabs.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { downloadCsv } from '~/lib/csv-export'
import { deCollator, formatDateTimeDe } from '~/lib/format-cache'
import {
  leaveJobWaitlist,
  readMyFavourites,
  readMyWaitlist,
  readRecommendedJobs,
  toggleFavourite,
  type FavouriteKind,
  type FavouritesPayload,
  type JobInsightsContext,
  type RecommendedJob,
  type WaitlistEntry,
} from '~/lib/job-insights'
import { jobError, type JobError } from '~/lib/jobs'
import { readTopics, type ProfileTopic } from '~/lib/profile'
import { toneAt } from '~/lib/tones'

type RecFilter = 'all' | 'fav-topic' | 'fav-customer' | 'topic-match'
type RecSort = 'relevance' | 'date-asc' | 'date-desc' | 'title-asc'
type FavKindFilter = 'all' | FavouriteKind
type FavSort = 'label-asc' | 'label-desc' | 'kind' | 'newest'
type WaitlistFilter = 'all' | 'available' | 'can-join'
type WaitlistSort = 'joined-desc' | 'joined-asc' | 'title-asc' | 'title-desc'

const FAVOURITES_LIMIT = 200
const SEARCH_DEBOUNCE_MS = 250

const emit = defineEmits<{ select: [id: string] }>()

const portal = usePortal()
const { session } = usePortalAuth()

const tabItems = [
  { value: 'recommendations', label: 'Empfehlungen' },
  { value: 'favourites', label: 'Favoriten' },
  { value: 'waitlist', label: 'Warteliste' },
] as const

const activeTab = ref<string>('recommendations')

const recommendations = shallowRef<RecommendedJob[]>([])
const recsLoaded = ref(false)
const recsLoading = ref(false)
const recsError = ref<JobError>()
const recSearch = ref('')
const recFilter = ref<RecFilter>('all')
const recSort = ref<RecSort>('relevance')

const favourites = shallowRef<FavouritesPayload>({ items: [], organisations: [] })
const favsLoaded = ref(false)
const favsLoading = ref(false)
const favsSearching = ref(false)
const favsError = ref<JobError>()
const orgSearch = ref('')
const favSearch = ref('')
const favKindFilter = ref<FavKindFilter>('all')
const favSort = ref<FavSort>('label-asc')
const selectedFavKeys = shallowRef<ReadonlySet<string>>(new Set())
const favBusyKey = ref('')
const favBulkBusy = ref(false)

const topicOptions = shallowRef<ProfileTopic[]>([])
const topicsLoaded = ref(false)
const topicsLoading = ref(false)
const topicsError = ref('')
const topicSearch = ref('')

const waitlist = shallowRef<WaitlistEntry[]>([])
const waitlistLoaded = ref(false)
const waitlistLoading = ref(false)
const waitlistError = ref<JobError>()
const waitlistSearch = ref('')
const waitlistFilter = ref<WaitlistFilter>('all')
const waitlistSort = ref<WaitlistSort>('joined-desc')
const selectedWaitlistIds = shallowRef<ReadonlySet<string>>(new Set())
const waitlistBusyId = ref('')
const waitlistBulkBusy = ref(false)

const actionNotice = ref('')
const actionError = ref('')

const starredOrgIds = computed(
  () => new Set(favourites.value.items.filter((item) => item.kind === 'organisation').map((item) => item.id)),
)
const starredTopicIds = computed(
  () => new Set(favourites.value.items.filter((item) => item.kind === 'topic').map((item) => item.id)),
)
const favouritesFull = computed(() => favourites.value.items.length >= FAVOURITES_LIMIT)

const filteredRecommendations = computed(() => {
  const needle = recSearch.value.trim().toLocaleLowerCase('de-DE')
  const mode = recFilter.value
  const list = recommendations.value.filter((job) => {
    if (mode === 'fav-topic' && !job.favourite_topic) return false
    if (mode === 'fav-customer' && !job.favourite_customer) return false
    if (mode === 'topic-match' && job.topic_matches <= 0) return false
    if (needle) {
      return `${job.title} ${job.customer}`.toLocaleLowerCase('de-DE').includes(needle)
    }
    return true
  })
  if (recSort.value === 'relevance') return list
  return [...list].sort((a, b) => {
    if (recSort.value === 'title-asc') return deCollator.compare(a.title, b.title)
    if (recSort.value === 'date-asc') return Date.parse(a.starts_at) - Date.parse(b.starts_at)
    return Date.parse(b.starts_at) - Date.parse(a.starts_at)
  })
})
const recActiveFilters = computed(() => {
  const pills: Array<{ key: 'search' | 'filter'; label: string }> = []
  if (recSearch.value.trim()) pills.push({ key: 'search', label: `Suche: „${recSearch.value.trim()}“` })
  if (recFilter.value === 'fav-topic') pills.push({ key: 'filter', label: 'Lieblingsthema' })
  else if (recFilter.value === 'fav-customer') pills.push({ key: 'filter', label: 'Lieblingsunternehmen' })
  else if (recFilter.value === 'topic-match') pills.push({ key: 'filter', label: 'Themen-Treffer' })
  return pills
})
function resetRecFilters() {
  recSearch.value = ''
  recFilter.value = 'all'
}

const filteredFavourites = computed(() => {
  const needle = favSearch.value.trim().toLocaleLowerCase('de-DE')
  const kind = favKindFilter.value
  const list = favourites.value.items.filter((item) => {
    if (kind !== 'all' && item.kind !== kind) return false
    if (needle && !item.label.toLocaleLowerCase('de-DE').includes(needle)) return false
    return true
  })
  return [...list].sort((a, b) => {
    if (favSort.value === 'label-desc') return deCollator.compare(b.label, a.label)
    if (favSort.value === 'kind') {
      return a.kind.localeCompare(b.kind) || deCollator.compare(a.label, b.label)
    }
    if (favSort.value === 'newest') return Date.parse(b.created_at) - Date.parse(a.created_at)
    return deCollator.compare(a.label, b.label)
  })
})
const favActiveFilters = computed(() => {
  const pills: Array<{ key: 'search' | 'kind'; label: string }> = []
  if (favSearch.value.trim()) pills.push({ key: 'search', label: `Suche: „${favSearch.value.trim()}“` })
  if (favKindFilter.value !== 'all') {
    pills.push({ key: 'kind', label: favKindFilter.value === 'topic' ? 'Themen' : 'Unternehmen' })
  }
  return pills
})
function resetFavFilters() {
  favSearch.value = ''
  favKindFilter.value = 'all'
}
const filteredTopics = computed(() => {
  const needle = topicSearch.value.trim().toLocaleLowerCase('de-DE')
  return topicOptions.value
    .filter((topic) => {
      if (topic.archived_at) return false
      if (!needle) return true
      return `${topic.label_de} ${topic.label_en}`.toLocaleLowerCase('de-DE').includes(needle)
    })
    .sort((a, b) => deCollator.compare(a.label_de || a.label_en, b.label_de || b.label_en))
})
const selectedFavItems = computed(() =>
  favourites.value.items.filter((item) => selectedFavKeys.value.has(`${item.kind}:${item.id}`)),
)
function toggleFavSelection(key: string) {
  const next = new Set(selectedFavKeys.value)
  if (next.has(key)) next.delete(key)
  else next.add(key)
  selectedFavKeys.value = next
}
function selectAllVisibleFavs() {
  selectedFavKeys.value = new Set(filteredFavourites.value.map((item) => `${item.kind}:${item.id}`))
}
function clearFavSelection() {
  selectedFavKeys.value = new Set()
}

const filteredWaitlist = computed(() => {
  const needle = waitlistSearch.value.trim().toLocaleLowerCase('de-DE')
  const mode = waitlistFilter.value
  const list = waitlist.value.filter((entry) => {
    if (mode === 'available' && !entry.available) return false
    if (mode === 'can-join' && !entry.can_join) return false
    if (needle && !(entry.title || '').toLocaleLowerCase('de-DE').includes(needle)) return false
    return true
  })
  return [...list].sort((a, b) => {
    if (waitlistSort.value === 'title-asc') return deCollator.compare(a.title, b.title)
    if (waitlistSort.value === 'title-desc') return deCollator.compare(b.title, a.title)
    const aMs = a.joined_at ? Date.parse(a.joined_at) : 0
    const bMs = b.joined_at ? Date.parse(b.joined_at) : 0
    if (waitlistSort.value === 'joined-asc') return aMs - bMs
    return bMs - aMs
  })
})
const waitlistActiveFilters = computed(() => {
  const pills: Array<{ key: 'search' | 'filter'; label: string }> = []
  if (waitlistSearch.value.trim()) {
    pills.push({ key: 'search', label: `Suche: „${waitlistSearch.value.trim()}“` })
  }
  if (waitlistFilter.value === 'available') pills.push({ key: 'filter', label: 'Verfügbar' })
  else if (waitlistFilter.value === 'can-join') pills.push({ key: 'filter', label: 'Anmeldung offen' })
  return pills
})
function resetWaitlistFilters() {
  waitlistSearch.value = ''
  waitlistFilter.value = 'all'
}
const selectedWaitlistEntries = computed(() =>
  waitlist.value.filter((entry) => selectedWaitlistIds.value.has(entry.job_id)),
)
function toggleWaitlistSelection(jobId: string) {
  const next = new Set(selectedWaitlistIds.value)
  if (next.has(jobId)) next.delete(jobId)
  else next.add(jobId)
  selectedWaitlistIds.value = next
}
function selectAllVisibleWaitlist() {
  selectedWaitlistIds.value = new Set(filteredWaitlist.value.map((entry) => entry.job_id))
}
function clearWaitlistSelection() {
  selectedWaitlistIds.value = new Set()
}

let recsAbort: AbortController | undefined
let favsAbort: AbortController | undefined
let topicsAbort: AbortController | undefined
let waitlistAbort: AbortController | undefined
let actionAbort: AbortController | undefined
let searchTimer: ReturnType<typeof setTimeout> | undefined

function abortAll() {
  recsAbort?.abort()
  favsAbort?.abort()
  topicsAbort?.abort()
  waitlistAbort?.abort()
  actionAbort?.abort()
  recsAbort = undefined
  favsAbort = undefined
  topicsAbort = undefined
  waitlistAbort = undefined
  actionAbort = undefined
  if (searchTimer !== undefined) {
    clearTimeout(searchTimer)
    searchTimer = undefined
  }
}

onScopeDispose(abortAll)

function createContext(signal: AbortSignal): JobInsightsContext | undefined {
  if (!portal || !session.value) return undefined
  return {
    client: portal,
    session: session.value,
    signal,
  }
}

function clearFeedback() {
  actionNotice.value = ''
  actionError.value = ''
}

function formatStart(value: string, timeZone?: string): string {
  try {
    return formatDateTimeDe(value, timeZone)
  } catch {
    try {
      return formatDateTimeDe(value)
    } catch {
      return value
    }
  }
}

function exportRecommendationsCsv() {
  if (!filteredRecommendations.value.length) return
  downloadCsv(
    'luminovia-empfehlungen.csv',
    ['Titel', 'Unternehmen', 'Beginn', 'Themen-Treffer', 'Lieblingsthema', 'Lieblingsunternehmen', 'ID'],
    filteredRecommendations.value.map((job) => [
      job.title,
      job.customer,
      formatStart(job.starts_at, job.time_zone),
      job.topic_matches,
      job.favourite_topic ? 'Ja' : 'Nein',
      job.favourite_customer ? 'Ja' : 'Nein',
      job.id,
    ]),
  )
}

function exportFavouritesCsv(onlySelected = false) {
  const source = onlySelected ? selectedFavItems.value : filteredFavourites.value
  if (!source.length) return
  downloadCsv(
    onlySelected ? 'luminovia-favoriten-auswahl.csv' : 'luminovia-favoriten.csv',
    ['Bezeichnung', 'Art', 'Gespeichert am', 'ID'],
    source.map((item) => [
      item.label,
      item.kind === 'topic' ? 'Thema' : 'Unternehmen',
      item.created_at ? formatStart(item.created_at) : '',
      item.id,
    ]),
  )
}

function exportWaitlistCsv(onlySelected = false) {
  const source = onlySelected ? selectedWaitlistEntries.value : filteredWaitlist.value
  if (!source.length) return
  downloadCsv(
    onlySelected ? 'luminovia-warteliste-auswahl.csv' : 'luminovia-warteliste.csv',
    ['Auftrag', 'Beigetreten', 'Verfügbar', 'ID'],
    source.map((entry) => [
      entry.title || 'Auftrag (Titel ausgeblendet)',
      entry.joined_at ? formatStart(entry.joined_at) : '',
      entry.available ? 'Ja' : 'Nein',
      entry.job_id,
    ]),
  )
}

async function loadRecommendations(force = false) {
  recsAbort?.abort()
  const controller = new AbortController()
  recsAbort = controller
  const ctx = createContext(controller.signal)
  if (!ctx) {
    recsError.value = 'denied'
    recsLoading.value = false
    return
  }
  recsLoading.value = true
  recsError.value = undefined
  try {
    const rows = await readRecommendedJobs(ctx, force)
    if (controller.signal.aborted) return
    recommendations.value = rows
    recsLoaded.value = true
  } catch (error) {
    if (!controller.signal.aborted) recsError.value = jobError(error)
  } finally {
    if (!controller.signal.aborted) recsLoading.value = false
  }
}

async function loadTopicOptions() {
  if (topicsLoaded.value || topicsLoading.value) return
  topicsAbort?.abort()
  const controller = new AbortController()
  topicsAbort = controller
  const ctx = createContext(controller.signal)
  if (!ctx) return
  topicsLoading.value = true
  topicsError.value = ''
  try {
    const rows = await readTopics(ctx.client, ctx.session, ctx.signal)
    if (controller.signal.aborted) return
    topicOptions.value = rows
    topicsLoaded.value = true
  } catch (error) {
    if (!controller.signal.aborted) {
      topicsError.value =
        jobError(error) === 'denied'
          ? 'Themenliste derzeit nicht verfügbar.'
          : 'Themen konnten nicht geladen werden.'
    }
  } finally {
    if (!controller.signal.aborted) topicsLoading.value = false
  }
}

async function loadFavourites(search = orgSearch.value, force = false, silent = false) {
  favsAbort?.abort()
  const controller = new AbortController()
  favsAbort = controller
  const ctx = createContext(controller.signal)
  if (!ctx) {
    favsError.value = 'denied'
    favsLoading.value = false
    favsSearching.value = false
    return
  }
  if (silent) {
    favsSearching.value = true
  } else {
    favsLoading.value = true
  }
  favsError.value = undefined
  try {
    const payload = await readMyFavourites(ctx, search, force)
    if (controller.signal.aborted) return
    favourites.value = payload
    favsLoaded.value = true
    const valid = new Set(payload.items.map((item) => `${item.kind}:${item.id}`))
    selectedFavKeys.value = new Set([...selectedFavKeys.value].filter((key) => valid.has(key)))
  } catch (error) {
    if (!controller.signal.aborted) {
      if (silent) {
        actionError.value =
          jobError(error) === 'denied'
            ? 'Kein Zugriff auf die Unternehmenssuche.'
            : 'Unternehmen konnten nicht geladen werden.'
      } else {
        favsError.value = jobError(error)
      }
    }
  } finally {
    if (!controller.signal.aborted) {
      favsLoading.value = false
      favsSearching.value = false
    }
  }
}

async function loadWaitlist(force = false) {
  waitlistAbort?.abort()
  const controller = new AbortController()
  waitlistAbort = controller
  const ctx = createContext(controller.signal)
  if (!ctx) {
    waitlistError.value = 'denied'
    waitlistLoading.value = false
    return
  }
  waitlistLoading.value = true
  waitlistError.value = undefined
  try {
    const rows = await readMyWaitlist(ctx, force)
    if (controller.signal.aborted) return
    waitlist.value = rows
    waitlistLoaded.value = true
    const valid = new Set(rows.map((entry) => entry.job_id))
    selectedWaitlistIds.value = new Set([...selectedWaitlistIds.value].filter((id) => valid.has(id)))
  } catch (error) {
    if (!controller.signal.aborted) waitlistError.value = jobError(error)
  } finally {
    if (!controller.signal.aborted) waitlistLoading.value = false
  }
}

async function setFavouriteState(kind: FavouriteKind, id: string, enabled: boolean, label: string) {
  if (favBusyKey.value || favBulkBusy.value) return
  clearFeedback()
  actionAbort?.abort()
  const controller = new AbortController()
  actionAbort = controller
  const ctx = createContext(controller.signal)
  if (!ctx) {
    actionError.value = 'Bitte erneut anmelden, um Favoriten zu ändern.'
    return
  }
  const key = `${kind}:${id}`
  favBusyKey.value = key
  try {
    await toggleFavourite(ctx, kind, id, enabled)
    if (controller.signal.aborted) return
    recsLoaded.value = false
    actionNotice.value = enabled
      ? `„${label}“ zu den Favoriten hinzugefügt.`
      : `„${label}“ aus den Favoriten entfernt.`
    await loadFavourites(orgSearch.value, true, true)
  } catch (error) {
    if (!controller.signal.aborted) {
      actionError.value =
        jobError(error) === 'denied'
          ? 'Du hast keine Berechtigung, diesen Favoriten zu ändern.'
          : 'Favorit konnte nicht aktualisiert werden.'
    }
  } finally {
    if (!controller.signal.aborted) favBusyKey.value = ''
  }
}

async function bulkRemoveFavourites() {
  const targets = [...selectedFavItems.value]
  if (!targets.length || favBulkBusy.value || favBusyKey.value) return
  clearFeedback()
  actionAbort?.abort()
  const controller = new AbortController()
  actionAbort = controller
  const ctx = createContext(controller.signal)
  if (!ctx) {
    actionError.value = 'Bitte erneut anmelden, um Favoriten zu ändern.'
    return
  }
  favBulkBusy.value = true
  let removed = 0
  let failed = 0
  try {
    for (const item of targets) {
      if (controller.signal.aborted) return
      try {
        await toggleFavourite(ctx, item.kind, item.id, false)
        removed++
      } catch {
        failed++
      }
    }
    if (controller.signal.aborted) return
    if (removed > 0) recsLoaded.value = false
    selectedFavKeys.value = new Set()
    if (failed === 0) {
      actionNotice.value = `${removed} ${removed === 1 ? 'Favorit' : 'Favoriten'} entfernt.`
    } else {
      actionError.value = `${removed} entfernt, ${failed} fehlgeschlagen.`
    }
    await loadFavourites(orgSearch.value, true, true)
  } finally {
    if (!controller.signal.aborted) favBulkBusy.value = false
  }
}

async function removeFromWaitlist(entry: WaitlistEntry) {
  if (waitlistBusyId.value || waitlistBulkBusy.value) return
  clearFeedback()
  actionAbort?.abort()
  const controller = new AbortController()
  actionAbort = controller
  const ctx = createContext(controller.signal)
  if (!ctx) {
    actionError.value = 'Bitte erneut anmelden, um dich abzumelden.'
    return
  }
  waitlistBusyId.value = entry.job_id
  try {
    await leaveJobWaitlist(ctx, entry.job_id)
    if (controller.signal.aborted) return
    waitlist.value = waitlist.value.filter((item) => item.job_id !== entry.job_id)
    if (selectedWaitlistIds.value.has(entry.job_id)) {
      const next = new Set(selectedWaitlistIds.value)
      next.delete(entry.job_id)
      selectedWaitlistIds.value = next
    }
    actionNotice.value = entry.title
      ? `Du hast dich von der Warteliste für „${entry.title}“ abgemeldet.`
      : 'Wartelisteneintrag entfernt.'
  } catch (error) {
    if (!controller.signal.aborted) {
      actionError.value =
        jobError(error) === 'denied'
          ? 'Kein Zugriff auf diesen Wartelisteneintrag.'
          : 'Abmeldung von der Warteliste fehlgeschlagen.'
    }
  } finally {
    if (!controller.signal.aborted) waitlistBusyId.value = ''
  }
}

async function bulkLeaveWaitlist() {
  const targets = [...selectedWaitlistEntries.value]
  if (!targets.length || waitlistBulkBusy.value || waitlistBusyId.value) return
  clearFeedback()
  actionAbort?.abort()
  const controller = new AbortController()
  actionAbort = controller
  const ctx = createContext(controller.signal)
  if (!ctx) {
    actionError.value = 'Bitte erneut anmelden, um dich abzumelden.'
    return
  }
  waitlistBulkBusy.value = true
  const removedIds = new Set<string>()
  let failed = 0
  try {
    for (const entry of targets) {
      if (controller.signal.aborted) return
      try {
        await leaveJobWaitlist(ctx, entry.job_id)
        removedIds.add(entry.job_id)
      } catch {
        failed++
      }
    }
    if (controller.signal.aborted) return
    waitlist.value = waitlist.value.filter((item) => !removedIds.has(item.job_id))
    selectedWaitlistIds.value = new Set()
    if (failed === 0) {
      actionNotice.value = `Von ${removedIds.size} ${removedIds.size === 1 ? 'Wartelisteneintrag' : 'Wartelisteneinträgen'} abgemeldet.`
    } else {
      actionError.value = `${removedIds.size} abgemeldet, ${failed} fehlgeschlagen.`
    }
  } finally {
    if (!controller.signal.aborted) waitlistBulkBusy.value = false
  }
}

function loadActiveTab(tab: string) {
  if (tab === 'recommendations' && !recsLoaded.value) {
    void loadRecommendations()
  } else if (tab === 'favourites') {
    if (!favsLoaded.value) void loadFavourites(orgSearch.value)
    if (!topicsLoaded.value) void loadTopicOptions()
  } else if (tab === 'waitlist' && !waitlistLoaded.value) {
    void loadWaitlist()
  }
}

watch(
  activeTab,
  (tab) => {
    clearFeedback()
    loadActiveTab(tab)
  },
  { immediate: true },
)

watch(orgSearch, (value) => {
  if (activeTab.value !== 'favourites' || !favsLoaded.value) return
  if (searchTimer !== undefined) clearTimeout(searchTimer)
  searchTimer = setTimeout(() => {
    searchTimer = undefined
    void loadFavourites(value, false, true)
  }, SEARCH_DEBOUNCE_MS)
})

watch(
  () => session.value?.user.id,
  () => {
    abortAll()
    clearFeedback()
    recommendations.value = []
    recsLoaded.value = false
    recsError.value = undefined
    resetRecFilters()
    favourites.value = { items: [], organisations: [] }
    favsLoaded.value = false
    favsError.value = undefined
    orgSearch.value = ''
    resetFavFilters()
    selectedFavKeys.value = new Set()
    topicOptions.value = []
    topicsLoaded.value = false
    topicsError.value = ''
    topicSearch.value = ''
    waitlist.value = []
    waitlistLoaded.value = false
    waitlistError.value = undefined
    resetWaitlistFilters()
    selectedWaitlistIds.value = new Set()
    loadActiveTab(activeTab.value)
  },
)
</script>

<template>
  <div class="grid min-w-0 gap-4">
    <Alert v-if="actionNotice" tone="success">{{ actionNotice }}</Alert>
    <Alert v-if="actionError" tone="destructive">{{ actionError }}</Alert>

    <Tabs
      v-model="activeTab"
      :items="tabItems"
      label="Empfehlungen, Favoriten und Warteliste"
      list-class="w-full justify-start overflow-x-auto"
    >
      <template #recommendations>
        <div class="grid min-w-0 gap-3 pt-1">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <p class="text-sm text-muted-foreground">
              Passende offene Aufträge sortiert nach Themen-Treffern und deinen Favoriten.
            </p>
            <div class="flex flex-wrap items-center gap-2">
              <Button
                v-if="filteredRecommendations.length"
                variant="outline"
                size="sm"
                shape="pill"
                @click="exportRecommendationsCsv"
              >
                <Download aria-hidden="true" />
                CSV-Export
              </Button>
              <Button
                variant="outline"
                size="sm"
                shape="pill"
                :disabled="recsLoading"
                @click="loadRecommendations(true)"
              >
                Aktualisieren
              </Button>
            </div>
          </div>

          <div
            v-if="recommendations.length"
            class="grid min-w-0 gap-3 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-center"
          >
            <SearchField
              v-model="recSearch"
              label="Empfehlungen durchsuchen"
              placeholder="Titel oder Unternehmen suchen …"
            />
            <Select
              v-model="recSort"
              class="w-full sm:w-auto sm:min-w-44"
              aria-label="Empfehlungen sortieren"
            >
              <option value="relevance">Relevanz</option>
              <option value="date-asc">Beginn (bald zuerst)</option>
              <option value="date-desc">Beginn (später zuerst)</option>
              <option value="title-asc">Titel (A–Z)</option>
            </Select>
          </div>
          <div v-if="recommendations.length" class="flex flex-wrap items-center gap-2">
            <Button
              v-for="pill in [
                { key: 'all', label: 'Alle' },
                { key: 'fav-topic', label: 'Lieblingsthema' },
                { key: 'fav-customer', label: 'Lieblingsunternehmen' },
                { key: 'topic-match', label: 'Themen-Treffer' },
              ] as const"
              :key="pill.key"
              type="button"
              :variant="recFilter === pill.key ? 'default' : 'outline'"
              size="sm"
              shape="pill"
              class="h-7 px-3 text-xs"
              @click="recFilter = pill.key"
            >
              {{ pill.label }}
            </Button>
            <Button
              v-if="recActiveFilters.length"
              type="button"
              variant="ghost"
              size="sm"
              shape="pill"
              class="h-7 gap-1 px-2.5 text-xs"
              @click="resetRecFilters"
            >
              Filter zurücksetzen
              <X class="size-3" aria-hidden="true" />
            </Button>
          </div>

          <AsyncState v-if="recsLoading && !recsLoaded" state="loading" />
          <AsyncState v-else-if="recsError" :state="recsError" @retry="loadRecommendations(true)" />
          <EmptyState
            v-else-if="!recommendations.length"
            :icon="Sparkles"
            title="Keine passenden Empfehlungen"
            message="Sobald offene Aufträge ohne Terminkonflikt zu deinen Themen oder Favoriten passen, erscheinen sie hier."
          />
          <EmptyState
            v-else-if="!filteredRecommendations.length"
            :icon="Sparkles"
            title="Keine passenden Treffer"
            message="Passe Suche oder Filter an, um weitere Empfehlungen anzuzeigen."
          />
          <ul v-else class="grid min-w-0 gap-3">
            <li v-for="(job, index) in filteredRecommendations" :key="job.id">
              <Card :accent="toneAt(index)" class="grid gap-3 rounded-2xl p-4">
                <div class="flex flex-wrap items-start justify-between gap-3">
                  <div class="grid min-w-0 gap-1">
                    <h3 class="font-display text-base font-semibold tracking-tight wrap-anywhere">
                      {{ job.title }}
                    </h3>
                    <div class="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-muted-foreground">
                      <span v-if="job.customer" class="inline-flex items-center gap-1.5 wrap-anywhere">
                        <Building2 class="size-3.5 shrink-0" aria-hidden="true" />
                        {{ job.customer }}
                      </span>
                      <span class="inline-flex items-center gap-1.5 tabular-nums">
                        <Clock class="size-3.5 shrink-0" aria-hidden="true" />
                        {{ formatStart(job.starts_at, job.time_zone) }}
                      </span>
                    </div>
                  </div>
                  <Button size="sm" shape="pill" @click="emit('select', job.id)">
                    Auftrag ansehen
                    <ArrowUpRight aria-hidden="true" />
                  </Button>
                </div>

                <div class="flex flex-wrap items-center gap-2">
                  <Badge v-if="job.topic_matches > 0" variant="info">
                    <Tag class="size-3" aria-hidden="true" />
                    {{ job.topic_matches }} Themen-Treffer
                  </Badge>
                  <Badge v-if="job.favourite_topic" variant="success">
                    <Star class="size-3" aria-hidden="true" />
                    Lieblingsthema
                  </Badge>
                  <Badge v-if="job.favourite_customer" variant="warning">
                    <Building2 class="size-3" aria-hidden="true" />
                    Lieblingsunternehmen
                  </Badge>
                </div>
              </Card>
            </li>
          </ul>
        </div>
      </template>

      <template #favourites>
        <div class="grid min-w-0 gap-5 pt-1">
          <AsyncState v-if="favsLoading && !favsLoaded" state="loading" />
          <AsyncState v-else-if="favsError" :state="favsError" @retry="loadFavourites(orgSearch, true)" />
          <template v-else>
            <section class="grid min-w-0 gap-3" aria-label="Gespeicherte Favoriten">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex flex-wrap items-center gap-2">
                  <h3 class="font-display text-sm font-semibold">Gespeicherte Favoriten</h3>
                  <Badge variant="secondary">{{ favourites.items.length }}</Badge>
                </div>
                <div class="flex flex-wrap items-center gap-2">
                  <Button
                    v-if="filteredFavourites.length"
                    variant="outline"
                    size="sm"
                    shape="pill"
                    @click="exportFavouritesCsv(false)"
                  >
                    <Download aria-hidden="true" />
                    CSV-Export
                  </Button>
                  <Button
                    variant="outline"
                    size="sm"
                    shape="pill"
                    :disabled="favsLoading || favsSearching || favBulkBusy"
                    @click="loadFavourites(orgSearch, true, true)"
                  >
                    Aktualisieren
                  </Button>
                </div>
              </div>

              <Alert v-if="favouritesFull" tone="warning">
                Du hast die maximale Anzahl von {{ FAVOURITES_LIMIT }} Favoriten erreicht. Entferne zuerst
                einen Eintrag, um weitere hinzuzufügen.
              </Alert>

              <template v-if="favourites.items.length">
                <div class="grid min-w-0 gap-3 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-center">
                  <SearchField
                    v-model="favSearch"
                    label="Favoriten durchsuchen"
                    placeholder="Favoriten suchen …"
                  />
                  <Select
                    v-model="favSort"
                    class="w-full sm:w-auto sm:min-w-44"
                    aria-label="Favoriten sortieren"
                  >
                    <option value="label-asc">Name (A–Z)</option>
                    <option value="label-desc">Name (Z–A)</option>
                    <option value="kind">Nach Art</option>
                    <option value="newest">Neueste zuerst</option>
                  </Select>
                </div>
                <div class="flex flex-wrap items-center gap-2">
                  <Button
                    v-for="pill in [
                      { key: 'all', label: 'Alle' },
                      { key: 'topic', label: 'Themen' },
                      { key: 'organisation', label: 'Unternehmen' },
                    ] as const"
                    :key="pill.key"
                    type="button"
                    :variant="favKindFilter === pill.key ? 'default' : 'outline'"
                    size="sm"
                    shape="pill"
                    class="h-7 px-3 text-xs"
                    @click="favKindFilter = pill.key"
                  >
                    {{ pill.label }}
                  </Button>
                  <Button
                    v-if="favActiveFilters.length"
                    type="button"
                    variant="ghost"
                    size="sm"
                    shape="pill"
                    class="h-7 gap-1 px-2.5 text-xs"
                    @click="resetFavFilters"
                  >
                    Filter zurücksetzen
                    <X class="size-3" aria-hidden="true" />
                  </Button>
                </div>
                <div
                  v-if="filteredFavourites.length"
                  class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-hairline/80 bg-surface-muted/40 px-3 py-2 text-xs"
                >
                  <span class="font-medium tabular-nums">{{ selectedFavItems.length }} ausgewählt</span>
                  <div class="flex flex-wrap items-center gap-2">
                    <Button variant="outline" size="sm" :disabled="favBulkBusy" @click="selectAllVisibleFavs">
                      Alle auswählen
                    </Button>
                    <Button
                      variant="outline"
                      size="sm"
                      :disabled="favBulkBusy || !selectedFavItems.length"
                      @click="exportFavouritesCsv(true)"
                    >
                      <Download class="size-3.5" aria-hidden="true" />
                      Auswahl CSV ({{ selectedFavItems.length }})
                    </Button>
                    <Button
                      variant="destructive"
                      size="sm"
                      :disabled="favBulkBusy || !selectedFavItems.length"
                      @click="bulkRemoveFavourites"
                    >
                      <Trash2 class="size-3.5" aria-hidden="true" />
                      Auswahl entfernen ({{ selectedFavItems.length }})
                    </Button>
                    <Button
                      variant="ghost"
                      size="sm"
                      :disabled="favBulkBusy || !selectedFavItems.length"
                      @click="clearFavSelection"
                    >
                      Auswahl leeren
                    </Button>
                  </div>
                </div>
              </template>

              <EmptyState
                v-if="!favourites.items.length"
                :icon="Star"
                title="Noch keine Favoriten gespeichert"
                message="Suche unten nach Unternehmen oder Themen und markiere sie mit einem Stern, um passende Aufträge in den Empfehlungen hervorzuheben."
              />
              <EmptyState
                v-else-if="!filteredFavourites.length"
                :icon="Star"
                title="Keine passenden Favoriten"
                message="Passe Suche oder Art-Filter an."
              />
              <ul v-else class="grid min-w-0 gap-2">
                <li v-for="item in filteredFavourites" :key="`${item.kind}:${item.id}`">
                  <Card
                    :accent="item.kind === 'topic' ? 'sky' : 'peach'"
                    class="flex flex-wrap items-center justify-between gap-3 rounded-2xl px-4 py-3"
                  >
                    <div class="flex min-w-0 flex-1 flex-wrap items-center gap-2">
                      <Checkbox
                        :model-value="selectedFavKeys.has(`${item.kind}:${item.id}`)"
                        :disabled="favBulkBusy || favBusyKey === `${item.kind}:${item.id}`"
                        :aria-label="`Favorit auswählen: ${item.label}`"
                        class="min-h-6 gap-0"
                        @update:model-value="toggleFavSelection(`${item.kind}:${item.id}`)"
                      />
                      <Tag
                        v-if="item.kind === 'topic'"
                        class="size-4 shrink-0 text-info"
                        aria-hidden="true"
                      />
                      <Building2 v-else class="size-4 shrink-0 text-warning" aria-hidden="true" />
                      <span class="min-w-0 text-sm font-medium wrap-anywhere">{{ item.label }}</span>
                      <Badge :variant="item.kind === 'topic' ? 'info' : 'warning'">
                        {{ item.kind === 'topic' ? 'Thema' : 'Unternehmen' }}
                      </Badge>
                    </div>
                    <Button
                      variant="outline"
                      size="sm"
                      shape="pill"
                      class="shrink-0"
                      :disabled="favBulkBusy || favBusyKey === `${item.kind}:${item.id}`"
                      @click="setFavouriteState(item.kind, item.id, false, item.label)"
                    >
                      <Trash2 aria-hidden="true" />
                      Entfernen
                    </Button>
                  </Card>
                </li>
              </ul>
            </section>

            <section class="grid min-w-0 gap-3" aria-label="Themen favorisieren">
              <div class="grid gap-1">
                <h3 class="font-display text-sm font-semibold">Themen hinzufügen oder entfernen</h3>
                <p class="text-xs text-muted-foreground">
                  Lieblingsthemen werden in deinen Empfehlungen bevorzugt angezeigt.
                </p>
              </div>
              <SearchField
                v-model="topicSearch"
                label="Themen suchen"
                placeholder="Thema suchen …"
                maxlength="100"
              />
              <Alert v-if="topicsError" tone="warning">{{ topicsError }}</Alert>
              <p v-else-if="topicsLoading" class="text-xs text-muted-foreground" role="status">
                Themen werden geladen …
              </p>
              <EmptyState
                v-else-if="!filteredTopics.length"
                :icon="Tag"
                title="Keine Themen gefunden"
                message="Passe deinen Suchbegriff an, um Themen als Favorit zu markieren."
              />
              <ul v-else class="grid min-w-0 gap-2 sm:grid-cols-2">
                <li v-for="topic in filteredTopics" :key="topic.id">
                  <div
                    class="flex flex-wrap items-center justify-between gap-2 rounded-2xl border border-hairline bg-card px-4 py-3"
                  >
                    <span class="flex min-w-0 flex-1 items-center gap-2 text-sm font-medium wrap-anywhere">
                      <Tag class="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
                      <span class="truncate">{{ topic.label_de || topic.label_en }}</span>
                    </span>
                    <Button
                      class="shrink-0"
                      :variant="starredTopicIds.has(topic.id) ? 'default' : 'outline'"
                      size="sm"
                      shape="pill"
                      :aria-pressed="starredTopicIds.has(topic.id)"
                      :disabled="
                        favBulkBusy ||
                        favBusyKey === `topic:${topic.id}` ||
                        (!starredTopicIds.has(topic.id) && favouritesFull)
                      "
                      @click="
                        setFavouriteState(
                          'topic',
                          topic.id,
                          !starredTopicIds.has(topic.id),
                          topic.label_de || topic.label_en,
                        )
                      "
                    >
                      <Star :class="starredTopicIds.has(topic.id) ? 'fill-current' : ''" aria-hidden="true" />
                      {{ starredTopicIds.has(topic.id) ? 'Entfernen' : 'Favorisieren' }}
                    </Button>
                  </div>
                </li>
              </ul>
            </section>

            <section class="grid min-w-0 gap-3" aria-label="Unternehmen favorisieren">
              <div class="grid gap-1">
                <h3 class="font-display text-sm font-semibold">Unternehmen hinzufügen oder entfernen</h3>
                <p class="text-xs text-muted-foreground">
                  Lieblingsunternehmen erhalten in deinen Empfehlungen eine höhere Priorität.
                </p>
              </div>
              <SearchField
                v-model="orgSearch"
                label="Unternehmen suchen"
                placeholder="Unternehmen suchen …"
                maxlength="100"
              />
              <p v-if="favsSearching" class="text-xs text-muted-foreground" role="status">
                Unternehmen werden aktualisiert …
              </p>
              <EmptyState
                v-else-if="!favourites.organisations.length"
                :icon="Building2"
                title="Keine Unternehmen gefunden"
                message="Passe deinen Suchbegriff an, um sichtbare Unternehmen als Favorit zu markieren."
              />
              <ul v-else class="grid min-w-0 gap-2 sm:grid-cols-2">
                <li v-for="org in favourites.organisations" :key="org.id">
                  <div
                    class="flex flex-wrap items-center justify-between gap-2 rounded-2xl border border-hairline bg-card px-4 py-3"
                  >
                    <span class="flex min-w-0 flex-1 items-center gap-2 text-sm font-medium wrap-anywhere">
                      <Building2 class="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
                      <span class="truncate">{{ org.label }}</span>
                    </span>
                    <Button
                      class="shrink-0"
                      :variant="starredOrgIds.has(org.id) ? 'default' : 'outline'"
                      size="sm"
                      shape="pill"
                      :aria-pressed="starredOrgIds.has(org.id)"
                      :disabled="
                        favBulkBusy ||
                        favBusyKey === `organisation:${org.id}` ||
                        (!starredOrgIds.has(org.id) && favouritesFull)
                      "
                      @click="
                        setFavouriteState('organisation', org.id, !starredOrgIds.has(org.id), org.label)
                      "
                    >
                      <Star :class="starredOrgIds.has(org.id) ? 'fill-current' : ''" aria-hidden="true" />
                      {{ starredOrgIds.has(org.id) ? 'Entfernen' : 'Favorisieren' }}
                    </Button>
                  </div>
                </li>
              </ul>
            </section>
          </template>
        </div>
      </template>

      <template #waitlist>
        <div class="grid min-w-0 gap-3 pt-1">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <p class="text-sm text-muted-foreground">
              Deine bestehenden Wartelisteneinträge. Du kannst den jeweiligen Auftrag öffnen oder dich
              abmelden.
            </p>
            <div class="flex flex-wrap items-center gap-2">
              <Button
                v-if="filteredWaitlist.length"
                variant="outline"
                size="sm"
                shape="pill"
                @click="exportWaitlistCsv(false)"
              >
                <Download aria-hidden="true" />
                CSV-Export
              </Button>
              <Button
                variant="outline"
                size="sm"
                shape="pill"
                :disabled="waitlistLoading || waitlistBulkBusy"
                @click="loadWaitlist(true)"
              >
                Aktualisieren
              </Button>
            </div>
          </div>

          <template v-if="waitlist.length">
            <div class="grid min-w-0 gap-3 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-center">
              <SearchField
                v-model="waitlistSearch"
                label="Warteliste durchsuchen"
                placeholder="Auftrag suchen …"
              />
              <Select
                v-model="waitlistSort"
                class="w-full sm:w-auto sm:min-w-44"
                aria-label="Warteliste sortieren"
              >
                <option value="joined-desc">Zuletzt beigetreten</option>
                <option value="joined-asc">Älteste zuerst</option>
                <option value="title-asc">Titel (A–Z)</option>
                <option value="title-desc">Titel (Z–A)</option>
              </Select>
            </div>
            <div class="flex flex-wrap items-center gap-2">
              <Button
                v-for="pill in [
                  { key: 'all', label: 'Alle' },
                  { key: 'available', label: 'Verfügbar' },
                  { key: 'can-join', label: 'Anmeldung offen' },
                ] as const"
                :key="pill.key"
                type="button"
                :variant="waitlistFilter === pill.key ? 'default' : 'outline'"
                size="sm"
                shape="pill"
                class="h-7 px-3 text-xs"
                @click="waitlistFilter = pill.key"
              >
                {{ pill.label }}
              </Button>
              <Button
                v-if="waitlistActiveFilters.length"
                type="button"
                variant="ghost"
                size="sm"
                shape="pill"
                class="h-7 gap-1 px-2.5 text-xs"
                @click="resetWaitlistFilters"
              >
                Filter zurücksetzen
                <X class="size-3" aria-hidden="true" />
              </Button>
            </div>
            <div
              v-if="filteredWaitlist.length"
              class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-hairline/80 bg-surface-muted/40 px-3 py-2 text-xs"
            >
              <span class="font-medium tabular-nums">{{ selectedWaitlistEntries.length }} ausgewählt</span>
              <div class="flex flex-wrap items-center gap-2">
                <Button
                  variant="outline"
                  size="sm"
                  :disabled="waitlistBulkBusy"
                  @click="selectAllVisibleWaitlist"
                >
                  Alle auswählen
                </Button>
                <Button
                  variant="outline"
                  size="sm"
                  :disabled="waitlistBulkBusy || !selectedWaitlistEntries.length"
                  @click="exportWaitlistCsv(true)"
                >
                  <Download class="size-3.5" aria-hidden="true" />
                  Auswahl CSV ({{ selectedWaitlistEntries.length }})
                </Button>
                <Button
                  variant="destructive"
                  size="sm"
                  :disabled="waitlistBulkBusy || !selectedWaitlistEntries.length"
                  @click="bulkLeaveWaitlist"
                >
                  <Trash2 class="size-3.5" aria-hidden="true" />
                  Auswahl abmelden ({{ selectedWaitlistEntries.length }})
                </Button>
                <Button
                  variant="ghost"
                  size="sm"
                  :disabled="waitlistBulkBusy || !selectedWaitlistEntries.length"
                  @click="clearWaitlistSelection"
                >
                  Auswahl leeren
                </Button>
              </div>
            </div>
          </template>

          <AsyncState v-if="waitlistLoading && !waitlistLoaded" state="loading" />
          <AsyncState v-else-if="waitlistError" :state="waitlistError" @retry="loadWaitlist(true)" />
          <EmptyState
            v-else-if="!waitlist.length"
            :icon="Clock"
            title="Keine Wartelisteneinträge"
            message="Aktuell stehst du für keinen Auftrag auf der Warteliste."
          />
          <EmptyState
            v-else-if="!filteredWaitlist.length"
            :icon="Clock"
            title="Keine passenden Einträge"
            message="Passe Suche oder Filter an."
          />
          <ul v-else class="grid min-w-0 gap-3">
            <li v-for="(entry, index) in filteredWaitlist" :key="entry.job_id">
              <Card :accent="toneAt(index)" class="grid gap-3 rounded-2xl p-4">
                <div class="flex flex-wrap items-start justify-between gap-3">
                  <div class="flex min-w-0 flex-1 items-start gap-2.5">
                    <Checkbox
                      :model-value="selectedWaitlistIds.has(entry.job_id)"
                      :disabled="waitlistBulkBusy || waitlistBusyId === entry.job_id"
                      :aria-label="`Wartelisteneintrag auswählen: ${entry.title || 'Auftrag'}`"
                      class="mt-1 min-h-6 gap-0"
                      @update:model-value="toggleWaitlistSelection(entry.job_id)"
                    />
                    <div class="grid min-w-0 gap-1">
                      <h3 class="font-display text-base font-semibold tracking-tight wrap-anywhere">
                        {{ entry.title || 'Auftrag (Titel ausgeblendet)' }}
                      </h3>
                      <span
                        v-if="entry.joined_at"
                        class="inline-flex flex-wrap items-center gap-1.5 text-xs text-muted-foreground tabular-nums"
                      >
                        <Clock class="size-3.5 shrink-0" aria-hidden="true" />
                        Beigetreten: {{ formatStart(entry.joined_at) }}
                      </span>
                    </div>
                  </div>
                  <div class="flex shrink-0 flex-wrap items-center gap-2">
                    <Button size="sm" shape="pill" @click="emit('select', entry.job_id)">
                      Auftrag öffnen
                      <ArrowUpRight aria-hidden="true" />
                    </Button>
                    <Button
                      variant="outline"
                      size="sm"
                      shape="pill"
                      :disabled="waitlistBulkBusy || waitlistBusyId === entry.job_id"
                      @click="removeFromWaitlist(entry)"
                    >
                      <Trash2 aria-hidden="true" />
                      Abmelden
                    </Button>
                  </div>
                </div>
              </Card>
            </li>
          </ul>
        </div>
      </template>
    </Tabs>
  </div>
</template>
