import type { TabsItem } from '@nuxt/ui'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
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

export type RecFilter = 'all' | 'fav-topic' | 'fav-customer' | 'topic-match'
export type RecSort = 'relevance' | 'date-asc' | 'date-desc' | 'title-asc'
export type FavKindFilter = 'all' | FavouriteKind
export type FavSort = 'label-asc' | 'label-desc' | 'kind' | 'newest'
export type WaitlistFilter = 'all' | 'available' | 'can-join'
export type WaitlistSort = 'joined-desc' | 'joined-asc' | 'title-asc' | 'title-desc'

export const FAVOURITES_LIMIT = 200
const SEARCH_DEBOUNCE_MS = 250

export function useJobsPersonalHub() {
  const portal = usePortal()
  const { session } = usePortalAuth()

  const tabItems: TabsItem[] = [
    { value: 'recommendations', slot: 'recommendations', label: 'Empfehlungen' },
    { value: 'favourites', slot: 'favourites', label: 'Favoriten' },
    { value: 'waitlist', slot: 'waitlist', label: 'Warteliste' },
  ]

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
    () =>
      new Set(favourites.value.items.filter((item) => item.kind === 'organisation').map((item) => item.id)),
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
  function setFavSelection(key: string, selected: boolean) {
    const next = new Set(selectedFavKeys.value)
    if (selected) next.add(key)
    else next.delete(key)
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
  function setWaitlistSelection(jobId: string, selected: boolean) {
    const next = new Set(selectedWaitlistIds.value)
    if (selected) next.add(jobId)
    else next.delete(jobId)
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

  return {
    tabItems,
    activeTab,
    favouritesLimit: FAVOURITES_LIMIT,
    recommendations,
    recsLoaded,
    recsLoading,
    recsError,
    recSearch,
    recFilter,
    recSort,
    filteredRecommendations,
    recActiveFilters,
    resetRecFilters,
    favourites,
    favsLoaded,
    favsLoading,
    favsSearching,
    favsError,
    orgSearch,
    favSearch,
    favKindFilter,
    favSort,
    selectedFavKeys,
    favBusyKey,
    favBulkBusy,
    topicsLoading,
    topicsError,
    topicSearch,
    starredOrgIds,
    starredTopicIds,
    favouritesFull,
    filteredFavourites,
    favActiveFilters,
    resetFavFilters,
    filteredTopics,
    selectedFavItems,
    setFavSelection,
    selectAllVisibleFavs,
    clearFavSelection,
    waitlist,
    waitlistLoaded,
    waitlistLoading,
    waitlistError,
    waitlistSearch,
    waitlistFilter,
    waitlistSort,
    selectedWaitlistIds,
    waitlistBusyId,
    waitlistBulkBusy,
    filteredWaitlist,
    waitlistActiveFilters,
    resetWaitlistFilters,
    selectedWaitlistEntries,
    setWaitlistSelection,
    selectAllVisibleWaitlist,
    clearWaitlistSelection,
    actionNotice,
    actionError,
    formatStart,
    exportRecommendationsCsv,
    exportFavouritesCsv,
    exportWaitlistCsv,
    loadRecommendations,
    loadFavourites,
    loadWaitlist,
    setFavouriteState,
    bulkRemoveFavourites,
    removeFromWaitlist,
    bulkLeaveWaitlist,
  }
}
