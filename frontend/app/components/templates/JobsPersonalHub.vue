<script setup lang="ts">
import { ArrowUpRight, Building2, Clock, Sparkles, Star, Tag, Trash2 } from 'lucide-vue-next'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import EmptyState from '~/components/ui/EmptyState.vue'
import Tabs from '~/components/ui/Tabs.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { formatDateTimeDe } from '~/lib/format-cache'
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
import { toneAt } from '~/lib/tones'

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

const favourites = shallowRef<FavouritesPayload>({ items: [], organisations: [] })
const favsLoaded = ref(false)
const favsLoading = ref(false)
const favsSearching = ref(false)
const favsError = ref<JobError>()
const orgSearch = ref('')
const favBusyKey = ref('')

const waitlist = shallowRef<WaitlistEntry[]>([])
const waitlistLoaded = ref(false)
const waitlistLoading = ref(false)
const waitlistError = ref<JobError>()
const waitlistBusyId = ref('')

const actionNotice = ref('')
const actionError = ref('')

const starredOrgIds = computed(
  () => new Set(favourites.value.items.filter((item) => item.kind === 'organisation').map((item) => item.id)),
)
const favouritesFull = computed(() => favourites.value.items.length >= FAVOURITES_LIMIT)

let recsAbort: AbortController | undefined
let favsAbort: AbortController | undefined
let waitlistAbort: AbortController | undefined
let actionAbort: AbortController | undefined
let searchTimer: ReturnType<typeof setTimeout> | undefined

function abortAll() {
  recsAbort?.abort()
  favsAbort?.abort()
  waitlistAbort?.abort()
  actionAbort?.abort()
  recsAbort = undefined
  favsAbort = undefined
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
  } catch (error) {
    if (!controller.signal.aborted) waitlistError.value = jobError(error)
  } finally {
    if (!controller.signal.aborted) waitlistLoading.value = false
  }
}

async function setFavouriteState(kind: FavouriteKind, id: string, enabled: boolean, label: string) {
  if (favBusyKey.value) return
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

async function removeFromWaitlist(entry: WaitlistEntry) {
  if (waitlistBusyId.value) return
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

function loadActiveTab(tab: string) {
  if (tab === 'recommendations' && !recsLoaded.value) {
    void loadRecommendations()
  } else if (tab === 'favourites' && !favsLoaded.value) {
    void loadFavourites(orgSearch.value)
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
    favourites.value = { items: [], organisations: [] }
    favsLoaded.value = false
    favsError.value = undefined
    orgSearch.value = ''
    waitlist.value = []
    waitlistLoaded.value = false
    waitlistError.value = undefined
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
      list-class="w-full justify-start"
    >
      <template #recommendations>
        <div class="grid min-w-0 gap-3 pt-1">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <p class="text-sm text-muted-foreground">
              Passende offene Aufträge sortiert nach Themen-Treffern und deinen Favoriten.
            </p>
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

          <AsyncState v-if="recsLoading && !recsLoaded" state="loading" />
          <AsyncState v-else-if="recsError" :state="recsError" @retry="loadRecommendations(true)" />
          <EmptyState
            v-else-if="!recommendations.length"
            :icon="Sparkles"
            title="Keine passenden Empfehlungen"
            message="Sobald offene Aufträge ohne Terminkonflikt zu deinen Themen oder Favoriten passen, erscheinen sie hier."
          />
          <ul v-else class="grid min-w-0 gap-3">
            <li v-for="(job, index) in recommendations" :key="job.id">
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
                <Button
                  variant="outline"
                  size="sm"
                  shape="pill"
                  :disabled="favsLoading || favsSearching"
                  @click="loadFavourites(orgSearch, true, true)"
                >
                  Aktualisieren
                </Button>
              </div>

              <Alert v-if="favouritesFull" tone="warning">
                Du hast die maximale Anzahl von {{ FAVOURITES_LIMIT }} Favoriten erreicht. Entferne zuerst
                einen Eintrag, um weitere hinzuzufügen.
              </Alert>

              <EmptyState
                v-if="!favourites.items.length"
                :icon="Star"
                title="Noch keine Favoriten gespeichert"
                message="Suche unten nach Unternehmen und markiere sie mit einem Stern, um passende Aufträge in den Empfehlungen hervorzuheben."
              />
              <ul v-else class="grid min-w-0 gap-2">
                <li v-for="item in favourites.items" :key="`${item.kind}:${item.id}`">
                  <Card
                    :accent="item.kind === 'topic' ? 'sky' : 'peach'"
                    class="flex flex-wrap items-center justify-between gap-3 rounded-2xl px-4 py-3"
                  >
                    <div class="flex min-w-0 flex-wrap items-center gap-2">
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
                      :disabled="favBusyKey === `${item.kind}:${item.id}`"
                      @click="setFavouriteState(item.kind, item.id, false, item.label)"
                    >
                      <Trash2 aria-hidden="true" />
                      Entfernen
                    </Button>
                  </Card>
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
                    class="flex items-center justify-between gap-2 rounded-2xl border border-hairline bg-card px-4 py-3"
                  >
                    <span class="flex min-w-0 items-center gap-2 text-sm font-medium wrap-anywhere">
                      <Building2 class="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
                      <span class="truncate">{{ org.label }}</span>
                    </span>
                    <Button
                      :variant="starredOrgIds.has(org.id) ? 'default' : 'outline'"
                      size="sm"
                      shape="pill"
                      :aria-pressed="starredOrgIds.has(org.id)"
                      :disabled="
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
            <Button
              variant="outline"
              size="sm"
              shape="pill"
              :disabled="waitlistLoading"
              @click="loadWaitlist(true)"
            >
              Aktualisieren
            </Button>
          </div>

          <AsyncState v-if="waitlistLoading && !waitlistLoaded" state="loading" />
          <AsyncState v-else-if="waitlistError" :state="waitlistError" @retry="loadWaitlist(true)" />
          <EmptyState
            v-else-if="!waitlist.length"
            :icon="Clock"
            title="Keine Wartelisteneinträge"
            message="Aktuell stehst du für keinen Auftrag auf der Warteliste."
          />
          <ul v-else class="grid min-w-0 gap-3">
            <li v-for="(entry, index) in waitlist" :key="entry.job_id">
              <Card :accent="toneAt(index)" class="grid gap-3 rounded-2xl p-4">
                <div class="flex flex-wrap items-start justify-between gap-3">
                  <div class="grid min-w-0 gap-1">
                    <h3 class="font-display text-base font-semibold tracking-tight wrap-anywhere">
                      {{ entry.title || 'Auftrag (Titel ausgeblendet)' }}
                    </h3>
                    <span
                      v-if="entry.joined_at"
                      class="inline-flex items-center gap-1.5 text-xs text-muted-foreground tabular-nums"
                    >
                      <Clock class="size-3.5 shrink-0" aria-hidden="true" />
                      Beigetreten: {{ formatStart(entry.joined_at) }}
                    </span>
                  </div>
                  <div class="flex flex-wrap items-center gap-2">
                    <Button size="sm" shape="pill" @click="emit('select', entry.job_id)">
                      Auftrag öffnen
                      <ArrowUpRight aria-hidden="true" />
                    </Button>
                    <Button
                      variant="outline"
                      size="sm"
                      shape="pill"
                      :disabled="waitlistBusyId === entry.job_id"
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
