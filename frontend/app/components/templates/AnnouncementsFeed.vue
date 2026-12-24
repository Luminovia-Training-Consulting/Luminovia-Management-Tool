<script setup lang="ts">
import { useRoute } from '#app'
import { computed, ref, shallowRef, watch } from 'vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import AnnouncementCard from '~/components/organisms/AnnouncementCard.vue'
import { useNoticeRevision, useNotices } from '~/composables/useNotices'
import {
  acknowledge,
  displayRange,
  noticeRevision,
  notices,
  visible,
  type Announcement,
  type AnnouncementCursor,
} from '~/lib/announcements'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'

const { request, failed, allowed, online, retry } = useNotices()
const route = useRoute()
const revision = useNoticeRevision()
const rows = shallowRef<Announcement[]>()
const cursors = shallowRef<AnnouncementCursor[]>([])
const next = shallowRef<AnnouncementCursor | null>(null)
const selectedIds = shallowRef<ReadonlySet<string>>(new Set())
const search = ref('')
const filter = ref('')
const onlyUnacknowledged = ref(false)
const onlyImportant = ref(false)
const error = ref('')
const busy = ref(false)
const refreshing = ref(false)
const state = ref<'denied' | 'loading' | 'unavailable'>('loading')
let run = 0

const deepLinkId = computed(() =>
  typeof route.query.revision === 'string' ? route.query.revision : undefined,
)
const baseRows = computed(() => {
  const list = rows.value ?? []
  const now = Date.now()
  return list.filter((item) => item.id === deepLinkId.value || visible(item, now))
})
const importantCount = computed(() => baseRows.value.filter((item) => item.important).length)
const activeRows = computed(() =>
  baseRows.value.filter(
    (item) =>
      (!onlyUnacknowledged.value || !item.acknowledged_at) && (!onlyImportant.value || item.important),
  ),
)
const unacknowledgedRows = computed(() => activeRows.value.filter((item) => !item.acknowledged_at))
const selectedRows = computed(() => activeRows.value.filter((item) => selectedIds.value.has(item.id)))
const selectedUnacknowledgedRows = computed(() => selectedRows.value.filter((item) => !item.acknowledged_at))
const allSelected = computed(
  () => activeRows.value.length > 0 && activeRows.value.every((item) => selectedIds.value.has(item.id)),
)

watch(activeRows, (items) => {
  if (!selectedIds.value.size) return
  const valid = new Set(items.map((item) => item.id))
  const nextIds = new Set([...selectedIds.value].filter((id) => valid.has(id)))
  if (nextIds.size !== selectedIds.value.size) selectedIds.value = nextIds
})

function toggleSelect(id: string) {
  const nextIds = new Set(selectedIds.value)
  if (nextIds.has(id)) nextIds.delete(id)
  else nextIds.add(id)
  selectedIds.value = nextIds
}

function selectAll() {
  selectedIds.value = new Set(activeRows.value.map((item) => item.id))
}

function clearSelection() {
  selectedIds.value = new Set()
}

function exportCsv() {
  const targets = selectedRows.value.length ? selectedRows.value : activeRows.value
  if (!targets.length) return
  downloadCsv(
    'ankuendigungen-feed.csv',
    ['Titel', 'Priorität', 'Zeitraum', 'Status'],
    targets.map((item) => [
      item.title_de,
      item.important ? 'Wichtig' : 'Information',
      displayRange(item),
      item.acknowledged_at ? 'Bestätigt' : 'Offen',
    ]),
  )
}

function exportJson() {
  const targets = selectedRows.value.length ? selectedRows.value : activeRows.value
  if (!targets.length) return
  const payload = targets.map((item) => ({
    id: item.id,
    announcement_id: item.announcement_id,
    revision: item.revision,
    title_de: item.title_de,
    title_en: item.title_en,
    body_de: item.body_de,
    body_en: item.body_en,
    important: item.important,
    starts_at: item.starts_at,
    ends_at: item.ends_at,
    time_zone: item.time_zone,
    published_at: item.published_at,
    acknowledged_at: item.acknowledged_at,
  }))
  saveBlob(
    new Blob([JSON.stringify(payload, null, 2)], { type: 'application/json;charset=utf-8' }),
    'ankuendigungen-feed.json',
  )
}

async function load(reset = false) {
  const rpc = request.value
  const id = ++run
  error.value = ''
  busy.value = false
  clearSelection()
  if (reset) {
    rows.value = undefined
    next.value = null
  }
  if (!rpc) {
    rows.value = undefined
    next.value = null
    refreshing.value = false
    state.value = online.value ? 'denied' : 'unavailable'
    return
  }
  if (rows.value) refreshing.value = true
  else state.value = 'loading'
  const key = deepLinkId.value
  try {
    const [page, selected] = await Promise.all([
      notices(rpc, filter.value, cursors.value.at(-1)),
      key ? noticeRevision(rpc, key).catch(() => null) : undefined,
    ])
    if (run !== id) return
    if (selected === null) error.value = 'Diese Ausgabe ist nicht verfügbar.'
    rows.value = selected ? [selected, ...page.items.filter((item) => item.id !== selected.id)] : page.items
    next.value = page.has_more ? page.next_cursor : null
  } catch (reason) {
    if (run === id && !failed(reason)) {
      if (rows.value) error.value = 'Aktualisierung fehlgeschlagen. Angezeigter Stand kann veraltet sein.'
      else state.value = 'unavailable'
    }
  } finally {
    if (run === id) refreshing.value = false
  }
}

watch(
  [request, () => route.query.revision],
  ([rpc], prev) => {
    const identityChanged = prev !== undefined && rpc !== prev[0]
    search.value = filter.value = ''
    onlyImportant.value = false
    clearSelection()
    cursors.value = []
    void load(identityChanged)
  },
  { immediate: true, flush: 'sync' },
)

function go(direction: number) {
  if (direction > 0 && next.value) cursors.value = [...cursors.value, next.value]
  else if (direction < 0) cursors.value = cursors.value.slice(0, -1)
  else {
    filter.value = search.value.trim()
    cursors.value = []
  }
  void load()
}

async function confirm(item: Announcement) {
  const rpc = request.value
  if (!rpc || busy.value) return
  const id = run
  busy.value = true
  try {
    const receipt = await acknowledge(rpc, item)
    if (request.value === rpc) {
      revision.value++
      if (run === id)
        rows.value = rows.value?.map((row) =>
          row.id === item.id ? { ...row, acknowledged_at: receipt } : row,
        )
    }
  } catch (reason) {
    if (run === id && !failed(reason)) error.value = 'Bestätigung fehlgeschlagen. Bitte erneut versuchen.'
  } finally {
    if (run === id) busy.value = false
  }
}

async function confirmTargets(targets: Announcement[], clearAfter = false) {
  const rpc = request.value
  if (!rpc || busy.value || !targets.length) return
  const id = run
  busy.value = true
  error.value = ''
  const receipts = new Map<string, string>()
  let failures = 0
  try {
    for (const item of targets) {
      if (request.value !== rpc || run !== id) break
      try {
        receipts.set(item.id, await acknowledge(rpc, item))
      } catch (reason) {
        if (failed(reason)) return
        failures++
      }
    }
    if (request.value === rpc && run === id && receipts.size) {
      revision.value++
      rows.value = rows.value?.map((row) => {
        const receipt = receipts.get(row.id)
        return receipt ? { ...row, acknowledged_at: receipt } : row
      })
      if (clearAfter) clearSelection()
    }
    if (run === id && failures) {
      error.value = `${failures} Ankündigung(en) konnten nicht bestätigt werden.`
    }
  } finally {
    if (run === id) busy.value = false
  }
}

function confirmAll() {
  return confirmTargets([...unacknowledgedRows.value])
}

function confirmSelected() {
  return confirmTargets([...selectedUnacknowledgedRows.value], true)
}
</script>

<template>
  <section class="mx-auto max-w-4xl space-y-4">
    <PageHeader
      :level="2"
      accent="peach"
      title="Ankündigungen"
      description="Aktuelle Hinweise und wichtige Mitteilungen."
    >
      <template #actions>
        <template v-if="activeRows.length">
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            icon="i-lucide-download"
            class="rounded-full"
            @click="exportCsv"
          >
            {{ selectedRows.length ? `Auswahl als CSV (${selectedRows.length})` : 'CSV exportieren' }}
          </UButton>
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            icon="i-lucide-download"
            class="rounded-full"
            @click="exportJson"
          >
            {{ selectedRows.length ? `Auswahl als JSON (${selectedRows.length})` : 'JSON exportieren' }}
          </UButton>
        </template>
        <UButton
          color="neutral"
          variant="outline"
          icon="i-lucide-bell"
          class="rounded-full"
          to="/notifications"
        >
          Benachrichtigungen
        </UButton>
        <UButton
          v-if="allowed"
          color="primary"
          variant="soft"
          class="rounded-full ring-1 ring-inset ring-primary/25"
          to="/admin/announcements"
        >
          Verwalten
        </UButton>
      </template>
    </PageHeader>
    <form class="flex flex-wrap gap-2" @submit.prevent="go(0)">
      <SearchField
        v-model="search"
        class="min-w-40 flex-1"
        label="Ankündigungen suchen"
        placeholder="Ankündigungen suchen"
        maxlength="160"
      />
      <UButton type="submit" color="primary" variant="solid" class="rounded-full" :disabled="busy"
        >Suchen</UButton
      >
      <UButton
        type="button"
        class="rounded-full"
        color="neutral"
        :variant="onlyUnacknowledged ? 'soft' : 'outline'"
        :aria-pressed="onlyUnacknowledged"
        @click="onlyUnacknowledged = !onlyUnacknowledged"
        >Nur unbestätigte</UButton
      >
      <UButton
        type="button"
        class="rounded-full"
        color="neutral"
        :variant="onlyImportant ? 'soft' : 'outline'"
        :aria-pressed="onlyImportant"
        @click="onlyImportant = !onlyImportant"
      >
        Nur wichtige
        <span class="text-xs opacity-75 tabular-nums">{{ importantCount }}</span>
      </UButton>
      <UButton
        v-if="unacknowledgedRows.length"
        type="button"
        color="primary"
        variant="soft"
        icon="i-lucide-check-check"
        class="rounded-full ring-1 ring-inset ring-primary/25"
        :disabled="busy"
        @click="confirmAll"
        >Alle bestätigen ({{ unacknowledgedRows.length }})</UButton
      >
    </form>
    <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />
    <AsyncState v-if="!rows" :state="state" variant="cards" @retry="retry++" />
    <template v-else>
      <p v-if="refreshing" role="status" class="text-xs text-muted-foreground">Wird aktualisiert …</p>
      <div v-if="activeRows.length" class="flex flex-wrap items-center gap-2">
        <UButton
          v-if="!allSelected"
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          :disabled="busy"
          @click="selectAll"
          >Alle auswählen</UButton
        >
        <template v-if="selectedRows.length">
          <span class="text-sm text-muted-foreground tabular-nums">{{ selectedRows.length }} ausgewählt</span>
          <UButton
            v-if="selectedUnacknowledgedRows.length"
            type="button"
            color="primary"
            variant="soft"
            size="sm"
            icon="i-lucide-check-check"
            class="rounded-full ring-1 ring-inset ring-primary/25"
            :disabled="busy"
            @click="confirmSelected"
            >Auswahl bestätigen ({{ selectedUnacknowledgedRows.length }})</UButton
          >
          <UButton
            type="button"
            color="neutral"
            variant="ghost"
            size="sm"
            class="rounded-full"
            :disabled="busy"
            @click="clearSelection"
            >Auswahl leeren</UButton
          >
        </template>
      </div>
      <AsyncState
        v-if="!activeRows.length"
        state="empty"
        :message="
          onlyImportant && onlyUnacknowledged
            ? 'Keine wichtigen unbestätigten Ankündigungen auf dieser Seite.'
            : onlyImportant
              ? 'Keine wichtigen Ankündigungen auf dieser Seite.'
              : onlyUnacknowledged
                ? 'Keine unbestätigten Ankündigungen auf dieser Seite.'
                : 'Keine aktuellen Ankündigungen vorhanden.'
        "
      />
      <AnnouncementCard
        v-for="item in activeRows"
        :key="item.id"
        :item="item"
        :busy="busy"
        selectable
        :selected="selectedIds.has(item.id)"
        :force-visible="item.id === deepLinkId"
        @toggle-select="toggleSelect"
        @acknowledge="confirm"
      />
      <nav v-if="next || cursors.length" class="flex justify-between gap-2" aria-label="Ankündigungen">
        <UButton
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="!cursors.length || busy"
          @click="go(-1)"
          >Zurück</UButton
        >
        <UButton color="primary" variant="solid" class="rounded-full" :disabled="!next || busy" @click="go(1)"
          >Weiter</UButton
        >
      </nav>
    </template>
  </section>
</template>
