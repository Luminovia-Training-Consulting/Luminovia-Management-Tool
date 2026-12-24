<script setup lang="ts">
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { adminFailure, type AdminContext } from '~/lib/admin'
import { downloadCsv } from '~/lib/csv-export'
import { deletionAccess } from '~/lib/entity-removal'
import { invalidateDomainQueries } from '~/lib/query-client'
import { readTopics } from '~/lib/profile'
import { scopedRpc } from '~/lib/scoped-rpc'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import {
  catalogue,
  archiveTopic,
  exportTopics,
  saveTopic,
  topicLabels,
  topicError,
  topicDraft,
  type TaxonomyTopic,
} from '~/lib/topics'

const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)
const TopicLecturerAssign = defineAsyncComponent(
  () => import('~/components/templates/TopicLecturerAssign.vue'),
)
const TopicTransfer = defineAsyncComponent(() => import('./TopicTransfer.vue'))

const props = defineProps<{ ctx: AdminContext }>()
const assigningTopics = shallowRef<readonly TaxonomyTopic[]>([])
const canAssign = computed(
  () =>
    props.ctx.permissions.includes('users.manage') &&
    props.ctx.permissions.includes('qualifications.verify') &&
    props.ctx.permissions.includes('users.roles.manage') &&
    props.ctx.roles.some((role) => role === 'admin' || role === 'owner' || role === 'management'),
)
const canDelete = ref(false)
const deleting = shallowRef<TaxonomyTopic>()
const deleteQueue = shallowRef<TaxonomyTopic[]>([])
const deleteTotal = ref(0)
const deleteDone = ref(0)
const filterOpen = ref(false)
const copiedId = ref('')
let advancingDelete = false
const activeDeleteTarget = computed(() => deleteQueue.value[0] ?? deleting.value)
watch(
  () => props.ctx,
  (ctx) => {
    canDelete.value = false
    void deletionAccess(ctx)
      .then((access) => {
        if (!ctx.signal.aborted) canDelete.value = access.can_admin && access.kinds.includes('topic')
      })
      .catch(() => {})
  },
  { immediate: true },
)
const manage = computed(() => props.ctx.permissions.includes('taxonomy.manage'))
const search = ref(''),
  kind = ref(''),
  hierarchy = ref<'all' | 'root' | 'child'>('all'),
  usage = ref<'all' | 'used' | 'unused'>('all'),
  sortBy = ref<'name-asc' | 'name-desc' | 'kind' | 'courses' | 'status'>('name-asc'),
  archived = ref(false),
  retry = ref(0),
  limit = ref(30)
const popoverFilterCount = computed(() => {
  let count = 0
  if (kind.value) count++
  if (hierarchy.value !== 'all') count++
  if (usage.value !== 'all') count++
  if (sortBy.value !== 'name-asc') count++
  if (archived.value) count++
  return count
})
const baseItems = shallowRef<TaxonomyTopic[]>([])
const baseArchived = ref<boolean | null>(null)
const baseComplete = ref(false)
const items = shallowRef<TaxonomyTopic[]>([])
const state = ref<'loading' | 'unavailable' | 'denied' | 'ready'>('loading')
const refreshing = ref(false)
const parents = shallowRef<Awaited<ReturnType<typeof readTopics>>>([])
const selected = shallowRef<TaxonomyTopic>(),
  draft = ref(topicDraft()),
  open = ref(false),
  archive = ref(false),
  busy = ref(false),
  notice = ref(''),
  warning = ref('')
const selectedIds = shallowRef<string[]>([])
const lastSelectedId = ref('')
let nextShiftKey = false
const confirmBulk = ref<'archive' | 'restore' | null>(null)

const parentNames = computed(() => {
  const map = new Map<string, string>()
  for (const row of baseItems.value) map.set(row.id, row.label_de)
  for (const row of items.value) map.set(row.id, row.label_de)
  for (const row of parents.value) map.set(row.id, row.label_de)
  return map
})
const kindFilterItems = [
  selectItem('Alle Arten', ''),
  ...Object.entries(topicLabels).map(([value, label]) => selectItem(label, value)),
]
const kindItems = Object.entries(topicLabels).map(([value, label]) => selectItem(label, value))
const hierarchyFilterItems = [
  selectItem('Alle Ebenen', 'all'),
  selectItem('Nur Hauptthemen', 'root'),
  selectItem('Nur Unterthemen', 'child'),
]
const usageFilterItems = [
  selectItem('Alle Verwendungen', 'all'),
  selectItem('Mit Kursen', 'used'),
  selectItem('Ohne Kurse', 'unused'),
]
const sortFilterItems = [
  selectItem('Name (A–Z)', 'name-asc'),
  selectItem('Name (Z–A)', 'name-desc'),
  selectItem('Art', 'kind'),
  selectItem('Meiste Kurse', 'courses'),
  selectItem('Status', 'status'),
]
const parentItems = computed(() => [
  selectItem('Kein Eintrag', ''),
  ...parents.value
    .filter((p) => p.id !== selected.value?.id && (!p.archived_at || p.id === selected.value?.parent_id))
    .map((p) => selectItem(p.label_de, p.id)),
])

function parentLabel(parentId: string | null): string {
  if (!parentId) return ''
  return parentNames.value.get(parentId) ?? 'Übergeordnetes Thema'
}

const displayedItems = computed(() => {
  const filtered = items.value.filter((row) => {
    if (hierarchy.value === 'root' && row.parent_id) return false
    if (hierarchy.value === 'child' && !row.parent_id) return false
    if (usage.value === 'used' && !row.related_courses.length) return false
    if (usage.value === 'unused' && row.related_courses.length > 0) return false
    return true
  })
  const sorted = [...filtered]
  sorted.sort((a, b) => {
    if (sortBy.value === 'name-desc') return b.label_de.localeCompare(a.label_de, 'de')
    if (sortBy.value === 'kind')
      return (
        topicLabels[a.kind].localeCompare(topicLabels[b.kind], 'de') ||
        a.label_de.localeCompare(b.label_de, 'de')
      )
    if (sortBy.value === 'courses')
      return b.related_courses.length - a.related_courses.length || a.label_de.localeCompare(b.label_de, 'de')
    if (sortBy.value === 'status') {
      const aArch = a.archived_at ? 1 : 0
      const bArch = b.archived_at ? 1 : 0
      return aArch - bArch || a.label_de.localeCompare(b.label_de, 'de')
    }
    return a.label_de.localeCompare(b.label_de, 'de')
  })
  return sorted
})

const selectedTopics = computed(() => {
  const idSet = new Set(selectedIds.value)
  return displayedItems.value.filter((row) => idSet.has(row.id))
})
const selectedActiveItems = computed(() => selectedTopics.value.filter((row) => !row.archived_at))
const selectedArchivedItems = computed(() => selectedTopics.value.filter((row) => Boolean(row.archived_at)))

const activeFilters = computed(() => {
  const pills: Array<{ key: string; label: string; clear: () => void }> = []
  if (search.value.trim()) {
    pills.push({ key: 'search', label: `Suche: ${search.value.trim()}`, clear: () => (search.value = '') })
  }
  if (kind.value) {
    pills.push({
      key: 'kind',
      label: `Art: ${topicLabels[kind.value as keyof typeof topicLabels] ?? kind.value}`,
      clear: () => (kind.value = ''),
    })
  }
  if (hierarchy.value !== 'all') {
    pills.push({
      key: 'hierarchy',
      label: hierarchy.value === 'root' ? 'Nur Hauptthemen' : 'Nur Unterthemen',
      clear: () => (hierarchy.value = 'all'),
    })
  }
  if (usage.value !== 'all') {
    pills.push({
      key: 'usage',
      label: usage.value === 'used' ? 'Mit Kursen' : 'Ohne Kurse',
      clear: () => (usage.value = 'all'),
    })
  }
  if (sortBy.value !== 'name-asc') {
    const labels: Record<string, string> = {
      'name-desc': 'Name Z–A',
      kind: 'Art',
      courses: 'Meiste Kurse',
      status: 'Status',
    }
    pills.push({
      key: 'sort',
      label: `Sortierung: ${labels[sortBy.value] ?? sortBy.value}`,
      clear: () => (sortBy.value = 'name-asc'),
    })
  }
  return pills
})

function resetAllFilters() {
  search.value = ''
  kind.value = ''
  hierarchy.value = 'all'
  usage.value = 'all'
  sortBy.value = 'name-asc'
  limit.value = 30
}

watch(displayedItems, (visible) => {
  const ids = new Set(visible.map((row) => row.id))
  const pruned = selectedIds.value.filter((id) => ids.has(id))
  if (pruned.length !== selectedIds.value.length) selectedIds.value = pruned
})

function startBulkDelete() {
  if (!canDelete.value || !selectedIds.value.length || busy.value) return
  const targets = selectedTopics.value
  if (!targets.length) return
  notice.value = ''
  warning.value = ''
  deleting.value = undefined
  deleteTotal.value = targets.length
  deleteDone.value = 0
  advancingDelete = false
  deleteQueue.value = targets
}

function finishDeleteQueue(finished: number) {
  deleteQueue.value = []
  deleteTotal.value = 0
  deleteDone.value = 0
  deleting.value = undefined
  advancingDelete = false
  if (finished > 0) {
    invalidateDomainQueries('taxonomy:')
    selectedIds.value = []
    lastSelectedId.value = ''
    notice.value = finished === 1 ? 'Thema endgültig gelöscht.' : `${finished} Themen endgültig gelöscht.`
    retry.value++
  }
}

function skipDeleteQueue() {
  if (!deleteQueue.value.length) return
  advancingDelete = false
  const rest = deleteQueue.value.slice(1)
  if (!rest.length) {
    finishDeleteQueue(deleteDone.value)
  } else {
    deleteQueue.value = rest
  }
}

function onTopicDeleted() {
  if (deleteQueue.value.length) {
    const current = deleteQueue.value[0]
    advancingDelete = true
    deleteDone.value++
    if (current) selectedIds.value = selectedIds.value.filter((id) => id !== current.id)
    const rest = deleteQueue.value.slice(1)
    if (!rest.length) {
      finishDeleteQueue(deleteDone.value)
    } else {
      deleteQueue.value = rest
    }
    return
  }
  deleting.value = undefined
  invalidateDomainQueries('taxonomy:')
  selectedIds.value = []
  lastSelectedId.value = ''
  notice.value = 'Thema endgültig gelöscht.'
  retry.value++
}

function onDeleteDialogOpen(value: boolean) {
  if (value) return
  if (advancingDelete) {
    advancingDelete = false
    return
  }
  if (deleteQueue.value.length) {
    finishDeleteQueue(deleteDone.value)
  } else {
    deleting.value = undefined
  }
}

function filterLocally(rows: readonly TaxonomyTopic[], term: string, topicKind: string) {
  const needle = term.trim().toLocaleLowerCase('de')
  return rows.filter((row) => {
    if (topicKind && row.kind !== topicKind) return false
    if (!needle) return true
    return [row.label_de, row.label_en, ...row.aliases, row.description_de, row.description_en].some((text) =>
      text.toLocaleLowerCase('de').includes(needle),
    )
  })
}

watch(
  [archived, retry],
  (_, __, cleanup) => {
    const cancel = new AbortController()
    const ctx = { ...props.ctx, signal: AbortSignal.any([cancel.signal, props.ctx.signal]) }
    baseComplete.value = false
    baseArchived.value = null
    selectedIds.value = []
    lastSelectedId.value = ''
    limit.value = 30
    const keepStale = items.value.length > 0
    if (keepStale) {
      refreshing.value = true
    } else {
      state.value = 'loading'
    }
    void (async () => {
      try {
        const rows = await catalogue(ctx, search.value, kind.value, archived.value)
        if (ctx.signal.aborted) return
        if (!search.value.trim() && !kind.value) {
          baseItems.value = rows
          baseArchived.value = archived.value
          baseComplete.value = rows.length < 500
        }
        items.value = rows
        state.value = 'ready'
      } catch (error) {
        if (!ctx.signal.aborted) {
          if (keepStale) {
            warning.value = 'Aktualisierung fehlgeschlagen. Bestehende Einträge bleiben sichtbar.'
            state.value = 'ready'
          } else {
            state.value = adminFailure(error)
          }
        }
      } finally {
        if (!ctx.signal.aborted) refreshing.value = false
      }
    })()
    cleanup(() => cancel.abort())
  },
  { immediate: true },
)

watch([search, kind], (_, __, cleanup) => {
  limit.value = 30
  selectedIds.value = []
  lastSelectedId.value = ''
  if (baseComplete.value && baseArchived.value === archived.value) {
    items.value = filterLocally(baseItems.value, search.value, kind.value)
    state.value = 'ready'
    return
  }
  const cancel = new AbortController()
  const ctx = { ...props.ctx, signal: AbortSignal.any([cancel.signal, props.ctx.signal]) }
  const keepStale = items.value.length > 0
  if (keepStale) {
    refreshing.value = true
  } else {
    state.value = 'loading'
  }
  const timer = setTimeout(
    async () => {
      try {
        const rows = await catalogue(ctx, search.value, kind.value, archived.value)
        if (ctx.signal.aborted) return
        if (!search.value.trim() && !kind.value) {
          baseItems.value = rows
          baseArchived.value = archived.value
          baseComplete.value = rows.length < 500
        }
        items.value = rows
        state.value = 'ready'
      } catch (error) {
        if (!ctx.signal.aborted) {
          if (keepStale) {
            warning.value = 'Suche fehlgeschlagen. Bestehende Einträge bleiben sichtbar.'
            state.value = 'ready'
          } else {
            state.value = adminFailure(error)
          }
        }
      } finally {
        if (!ctx.signal.aborted) refreshing.value = false
      }
    },
    search.value ? 240 : 0,
  )
  cleanup(() => {
    cancel.abort()
    clearTimeout(timer)
  })
})

function toggleSelect(id: string, checked: boolean) {
  const useShift = nextShiftKey
  nextShiftKey = false
  if (useShift && lastSelectedId.value && lastSelectedId.value !== id) {
    const ordered = displayedItems.value.map((item) => item.id)
    const startIdx = ordered.indexOf(lastSelectedId.value)
    const endIdx = ordered.indexOf(id)
    if (startIdx >= 0 && endIdx >= 0) {
      const [from, to] = startIdx < endIdx ? [startIdx, endIdx] : [endIdx, startIdx]
      const next = new Set(selectedIds.value)
      for (let i = from; i <= to; i++) {
        const rangeId = ordered[i]
        if (!rangeId) continue
        if (checked) next.add(rangeId)
        else next.delete(rangeId)
      }
      selectedIds.value = [...next]
      lastSelectedId.value = id
      return
    }
  }
  if (checked) {
    if (!selectedIds.value.includes(id)) selectedIds.value = [...selectedIds.value, id]
  } else {
    selectedIds.value = selectedIds.value.filter((item) => item !== id)
  }
  lastSelectedId.value = id
}

function selectAllVisible() {
  selectedIds.value = displayedItems.value.map((item) => item.id)
}

function clearSelection() {
  selectedIds.value = []
  lastSelectedId.value = ''
}

function exportTopicsCsv(selectedOnly = false) {
  const source = selectedOnly ? selectedTopics.value : displayedItems.value
  if (!source.length) return
  downloadCsv(
    selectedOnly ? 'luminovia-themen-auswahl.csv' : 'luminovia-themen.csv',
    [
      'Name (DE)',
      'Name (EN)',
      'Art',
      'Übergeordnet',
      'Verknüpfte Kurse',
      'Aliasse',
      'Status',
      'Beschreibung (DE)',
    ],
    source.map((item) => [
      item.label_de,
      item.label_en,
      topicLabels[item.kind],
      parentLabel(item.parent_id),
      item.related_courses.map((course) => course.title).join(', '),
      item.aliases.join(', '),
      item.archived_at ? 'Archiviert' : 'Aktiv',
      item.description_de,
    ]),
  )
}

async function exportSelectedJson() {
  if (!selectedTopics.value.length || busy.value) return
  busy.value = true
  warning.value = ''
  try {
    await exportTopics(props.ctx, selectedTopics.value, 0)
    notice.value = `${selectedTopics.value.length} Eintrag/Einträge als JSON exportiert.`
  } catch (e) {
    warning.value = topicError(e)
  } finally {
    busy.value = false
  }
}

async function runBulkArchive() {
  const mode = confirmBulk.value
  confirmBulk.value = null
  if (!mode || busy.value || !manage.value) return
  const wantArchived = mode === 'archive'
  const targets = wantArchived ? selectedActiveItems.value : selectedArchivedItems.value
  if (!targets.length) {
    notice.value = wantArchived
      ? 'Keine aktiven Einträge ausgewählt.'
      : 'Keine archivierten Einträge ausgewählt.'
    return
  }
  busy.value = true
  notice.value = ''
  warning.value = ''
  let ok = 0
  let failed = 0
  try {
    for (const row of targets) {
      if (props.ctx.signal.aborted) return
      try {
        await scopedRpc(props.ctx, 'set_taxonomy_topic_archived', {
          p_id: row.id,
          p_version: row.version,
          p_archived: wantArchived,
        })
        ok++
      } catch {
        failed++
      }
    }
    invalidateDomainQueries('taxonomy:')
    selectedIds.value = []
    lastSelectedId.value = ''
    notice.value = failed
      ? `${ok} Eintrag/Einträge geändert, ${failed} fehlgeschlagen.`
      : wantArchived
        ? `${ok} Eintrag/Einträge archiviert.`
        : `${ok} Eintrag/Einträge wiederhergestellt.`
    retry.value++
  } finally {
    busy.value = false
  }
}

async function show(row?: TaxonomyTopic, toggle = false) {
  if (busy.value) return
  notice.value = ''
  warning.value = ''
  busy.value = true
  try {
    if (!toggle) {
      draft.value = topicDraft(row)
      parents.value = await readTopics(props.ctx.client, props.ctx.session, props.ctx.signal, true)
    }
    selected.value = row
    archive.value = toggle
    open.value = true
  } catch (e) {
    notice.value = topicError(e)
  } finally {
    busy.value = false
  }
}
async function duplicateTopic(row: TaxonomyTopic) {
  if (busy.value) return
  notice.value = ''
  warning.value = ''
  busy.value = true
  try {
    const base = topicDraft(row)
    draft.value = {
      ...base,
      label_de: `${base.label_de} (Kopie)`.slice(0, 120),
      label_en: `${base.label_en} (Copy)`.slice(0, 120),
    }
    parents.value = await readTopics(props.ctx.client, props.ctx.session, props.ctx.signal, true)
    selected.value = undefined
    archive.value = false
    open.value = true
  } catch (e) {
    notice.value = topicError(e)
  } finally {
    busy.value = false
  }
}

async function copyTopicId(id: string) {
  try {
    await navigator.clipboard.writeText(id)
    copiedId.value = id
    setTimeout(() => {
      if (copiedId.value === id) copiedId.value = ''
    }, 2000)
  } catch {
    copiedId.value = ''
  }
}

async function submit() {
  if (busy.value) return
  busy.value = true
  warning.value = ''
  try {
    if (archive.value && selected.value) await archiveTopic(props.ctx, selected.value)
    else await saveTopic(props.ctx, selected.value, draft.value)
    open.value = false
    notice.value = 'Änderung gespeichert.'
    invalidateDomainQueries('taxonomy:')
    retry.value++
  } catch (e) {
    warning.value = topicError(e)
  } finally {
    busy.value = false
  }
}
</script>
<template>
  <div class="grid min-w-0 gap-4">
    <PageHeader :level="2" accent="peach" title="Themen, Werkzeuge und Sprachen">
      <template #actions>
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-download"
          class="rounded-full"
          :disabled="busy || state !== 'ready' || !displayedItems.length"
          @click="exportTopicsCsv(false)"
        >
          CSV exportieren
        </UButton>
        <UButton
          v-if="manage"
          type="button"
          color="primary"
          variant="solid"
          class="rounded-full bg-linear-110 from-brand to-brand-deep text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
          :disabled="busy"
          @click="show()"
          >Eintrag hinzufügen</UButton
        >
      </template>
    </PageHeader>
    <div class="flex flex-wrap items-center gap-3">
      <SearchField
        v-model="search"
        class="min-w-0 flex-1 basis-52"
        label="Katalog durchsuchen"
        placeholder="Name oder Alias"
        maxlength="120"
      />
      <UPopover
        v-model:open="filterOpen"
        :content="{ align: 'end', side: 'bottom', sideOffset: 6 }"
        :ui="{ content: 'w-80 sm:w-96 max-w-[calc(100vw-2rem)] p-4' }"
      >
        <UButton
          type="button"
          :color="popoverFilterCount > 0 ? 'primary' : 'neutral'"
          :variant="popoverFilterCount > 0 ? 'soft' : 'outline'"
          size="sm"
          icon="i-lucide-sliders-horizontal"
          class="shrink-0 gap-1.5 rounded-full"
          :aria-expanded="filterOpen"
        >
          Filter &amp; Sortierung
          <UBadge
            v-if="popoverFilterCount > 0"
            color="info"
            variant="subtle"
            class="ml-0.5 px-1.5 py-0 text-[0.65rem] tabular-nums"
          >
            {{ popoverFilterCount }}
          </UBadge>
        </UButton>
        <template #content>
          <div class="grid gap-3">
            <div class="flex items-center justify-between">
              <p class="text-sm font-semibold">Filter &amp; Sortierung</p>
              <UButton
                v-if="popoverFilterCount > 0"
                type="button"
                color="neutral"
                variant="ghost"
                size="sm"
                class="min-h-0 h-auto px-2 py-1 text-xs"
                @click="resetAllFilters"
              >
                Zurücksetzen
              </UButton>
            </div>
            <label class="grid gap-1 text-xs font-medium text-muted-foreground">
              Art
              <USelect
                :model-value="toSelectValue(kind)"
                :items="kindFilterItems"
                value-key="value"
                label-key="label"
                aria-label="Art filtern"
                class="w-full"
                @update:model-value="kind = fromSelectValue($event)"
              />
            </label>
            <label class="grid gap-1 text-xs font-medium text-muted-foreground">
              Ebene
              <USelect
                :model-value="hierarchy"
                :items="hierarchyFilterItems"
                value-key="value"
                label-key="label"
                aria-label="Ebene filtern"
                class="w-full"
                @update:model-value="hierarchy = String($event ?? 'all') as 'all' | 'root' | 'child'"
              />
            </label>
            <label class="grid gap-1 text-xs font-medium text-muted-foreground">
              Verwendung
              <USelect
                :model-value="usage"
                :items="usageFilterItems"
                value-key="value"
                label-key="label"
                aria-label="Verwendung filtern"
                class="w-full"
                @update:model-value="usage = String($event ?? 'all') as 'all' | 'used' | 'unused'"
              />
            </label>
            <label class="grid gap-1 text-xs font-medium text-muted-foreground">
              Sortierung
              <USelect
                :model-value="sortBy"
                :items="sortFilterItems"
                value-key="value"
                label-key="label"
                aria-label="Sortierung"
                class="w-full"
                @update:model-value="
                  sortBy = String($event ?? 'name-asc') as
                    | 'name-asc'
                    | 'name-desc'
                    | 'kind'
                    | 'courses'
                    | 'status'
                "
              />
            </label>
            <UCheckbox
              v-if="manage"
              :model-value="archived"
              label="Mit Archiv"
              @update:model-value="archived = $event === true"
            />
          </div>
        </template>
      </UPopover>
    </div>
    <div v-if="activeFilters.length || refreshing" class="flex flex-wrap items-center gap-1.5">
      <UButton
        v-for="pill in activeFilters"
        :key="pill.key"
        type="button"
        size="sm"
        color="neutral"
        variant="soft"
        trailing-icon="i-lucide-x"
        class="min-h-0 h-7 gap-1 rounded-full px-2.5 text-xs"
        @click="pill.clear()"
      >
        {{ pill.label }}
      </UButton>
      <UButton
        v-if="activeFilters.length > 1"
        type="button"
        size="sm"
        color="neutral"
        variant="ghost"
        class="min-h-0 h-7 rounded-full px-2.5 text-xs"
        @click="resetAllFilters"
      >
        Filter zurücksetzen
      </UButton>
      <UBadge v-if="refreshing" color="neutral" variant="subtle">Aktualisiert …</UBadge>
    </div>
    <TopicTransfer v-if="manage" :ctx="ctx" :items="displayedItems" @changed="retry++" />
    <div
      v-if="manage && state === 'ready' && displayedItems.length"
      class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 px-3 py-2 text-xs"
      role="region"
      aria-label="Sammelaktionen für Themen"
    >
      <span class="font-medium tabular-nums">{{ selectedIds.length }} ausgewählt</span>
      <UButton
        type="button"
        size="sm"
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="busy || selectedIds.length === displayedItems.length"
        @click="selectAllVisible"
      >
        Alle auswählen
      </UButton>
      <UButton
        v-if="selectedIds.length"
        type="button"
        size="sm"
        color="neutral"
        variant="ghost"
        class="rounded-full"
        :disabled="busy"
        @click="clearSelection"
      >
        Auswahl aufheben
      </UButton>
      <template v-if="selectedIds.length">
        <UButton
          type="button"
          size="sm"
          color="neutral"
          variant="outline"
          icon="i-lucide-download"
          class="rounded-full"
          :disabled="busy"
          @click="exportTopicsCsv(true)"
        >
          Auswahl CSV ({{ selectedIds.length }})
        </UButton>
        <UButton
          type="button"
          size="sm"
          color="neutral"
          variant="outline"
          icon="i-lucide-file-json"
          class="rounded-full"
          :disabled="busy"
          @click="exportSelectedJson"
        >
          Auswahl JSON ({{ selectedIds.length }})
        </UButton>
        <UButton
          v-if="canAssign"
          type="button"
          size="sm"
          color="neutral"
          variant="outline"
          icon="i-lucide-user-plus"
          class="rounded-full"
          :disabled="busy || !selectedActiveItems.length"
          @click="assigningTopics = selectedActiveItems"
        >
          Dozent:in zuordnen ({{ selectedActiveItems.length }})
        </UButton>
        <UButton
          type="button"
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy || !selectedActiveItems.length"
          @click="confirmBulk = 'archive'"
        >
          Archivieren ({{ selectedActiveItems.length }})
        </UButton>
        <UButton
          v-if="archived"
          type="button"
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy || !selectedArchivedItems.length"
          @click="confirmBulk = 'restore'"
        >
          Wiederherstellen ({{ selectedArchivedItems.length }})
        </UButton>
        <UButton
          v-if="canDelete"
          type="button"
          size="sm"
          color="error"
          variant="solid"
          class="rounded-full"
          :disabled="busy"
          @click="startBulkDelete"
        >
          Endgültig löschen ({{ selectedIds.length }})
        </UButton>
      </template>
    </div>
    <UAlert
      v-if="deleteQueue.length && deleteTotal > 1"
      color="info"
      variant="subtle"
      role="status"
      :title="`Löschfortschritt: ${deleteDone} / ${deleteTotal} abgeschlossen.`"
    />
    <UAlert v-if="warning && !open" color="error" variant="subtle" role="alert" :title="warning" />
    <UAlert v-if="notice" color="info" variant="subtle" role="status" :title="notice" />
    <AsyncState v-if="state !== 'ready'" :state="state" @retry="retry++" />
    <AsyncState v-else-if="!displayedItems.length" state="empty" message="Keine passenden Einträge." />
    <template v-else>
      <p role="status" class="text-sm text-muted-foreground tabular-nums">
        {{ displayedItems.length }} Treffer
        {{ items.length === 500 ? '· Suche eingrenzen, maximal 500 Treffer' : '' }}
      </p>
      <UCard
        v-for="item in displayedItems.slice(0, limit)"
        :key="item.id"
        :class="['list-row-virtual wrap-anywhere', portalCardClass({ accent: 'peach' })]"
        :ui="{ body: 'grid gap-2 p-4 text-sm' }"
      >
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex min-w-0 items-center gap-2">
            <span v-if="manage" class="shrink-0" @pointerdown="nextShiftKey = $event.shiftKey">
              <UCheckbox
                :model-value="selectedIds.includes(item.id)"
                :disabled="busy"
                :aria-label="item.label_de + ' auswählen'"
                @update:model-value="toggleSelect(item.id, $event === true)"
              />
            </span>
            <h3 class="font-display text-base font-semibold">{{ item.label_de }} · {{ item.label_en }}</h3>
          </div>
          <div class="flex flex-wrap items-center gap-1.5">
            <UBadge v-if="item.parent_id" color="neutral" variant="outline">
              Übergeordnet: {{ parentLabel(item.parent_id) }}
            </UBadge>
            <UBadge
              color="neutral"
              :variant="item.archived_at ? 'subtle' : 'soft'"
              :class="item.archived_at ? '' : 'bg-tone/15 text-tone ring-1 ring-inset ring-tone/30'"
              >{{ topicLabels[item.kind] }} {{ item.archived_at ? '· Archiv' : '' }}</UBadge
            >
          </div>
        </div>
        <p v-if="item.aliases.length" class="text-muted-foreground">{{ item.aliases.join(' · ') }}</p>
        <p v-if="item.description_de || item.description_en">
          {{ item.description_de || item.description_en }}
        </p>
        <div v-if="item.related_courses.length" class="flex flex-wrap gap-1.5">
          <UButton
            v-for="course in item.related_courses"
            :key="course.id"
            :to="{ path: '/courses', query: { template: course.id } }"
            color="neutral"
            variant="soft"
            size="sm"
            class="min-h-0 h-7 rounded-full px-2.5 text-xs"
          >
            {{ course.title }}
          </UButton>
        </div>
        <div class="flex flex-wrap gap-2">
          <template v-if="manage">
            <UButton
              type="button"
              color="neutral"
              variant="outline"
              size="sm"
              class="rounded-full"
              :disabled="busy"
              @click="show(item)"
              >Bearbeiten</UButton
            >
            <UButton
              type="button"
              color="neutral"
              variant="outline"
              size="sm"
              icon="i-lucide-copy"
              class="rounded-full"
              :disabled="busy"
              @click="duplicateTopic(item)"
            >
              Duplizieren
            </UButton>
            <UButton
              type="button"
              color="neutral"
              variant="ghost"
              size="sm"
              class="rounded-full"
              :disabled="busy"
              @click="show(item, true)"
              >{{ item.archived_at ? 'Wiederherstellen' : 'Archivieren' }}</UButton
            >
            <UButton
              v-if="canAssign && !item.archived_at"
              type="button"
              color="neutral"
              variant="outline"
              size="sm"
              class="rounded-full"
              :disabled="busy"
              @click="assigningTopics = [item]"
              >Dozent:in zuordnen</UButton
            >
            <UButton
              v-if="canDelete"
              type="button"
              color="error"
              variant="solid"
              size="sm"
              class="rounded-full"
              :disabled="busy"
              @click="((deleteQueue = []), (deleting = item))"
              >Endgültig löschen</UButton
            >
          </template>
          <UButton
            type="button"
            color="neutral"
            variant="ghost"
            size="sm"
            :icon="copiedId === item.id ? 'i-lucide-check' : 'i-lucide-copy'"
            class="rounded-full"
            @click="copyTopicId(item.id)"
          >
            {{ copiedId === item.id ? 'ID kopiert' : 'ID kopieren' }}
          </UButton>
        </div>
      </UCard>
      <InfiniteSentinel v-if="displayedItems.length > limit" :key="limit" @visible="limit += 30" />
    </template>
    <UModal
      v-if="confirmBulk"
      :open="!!confirmBulk"
      :dismissible="!busy"
      :close="!busy"
      :title="
        confirmBulk === 'archive' ? 'Ausgewählte Themen archivieren' : 'Ausgewählte Themen wiederherstellen'
      "
      :description="
        confirmBulk === 'archive'
          ? `${selectedActiveItems.length} aktive Einträge.`
          : `${selectedArchivedItems.length} archivierte Einträge.`
      "
      @update:open="!$event && !busy && (confirmBulk = null)"
    >
      <template #body>
        <p class="text-sm text-muted-foreground">
          {{
            confirmBulk === 'archive'
              ? 'Die ausgewählten aktiven Einträge werden archiviert. Bestehende Verknüpfungen bleiben erhalten.'
              : 'Die ausgewählten archivierten Einträge werden wieder aktiviert.'
          }}
        </p>
      </template>
      <template #footer>
        <div class="flex w-full flex-wrap justify-end gap-2">
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy"
            @click="confirmBulk = null"
            >Abbrechen</UButton
          >
          <UButton
            type="button"
            color="primary"
            variant="solid"
            class="rounded-full"
            :disabled="busy"
            @click="runBulkArchive"
          >
            {{ confirmBulk === 'archive' ? 'Archivieren bestätigen' : 'Wiederherstellen bestätigen' }}
          </UButton>
        </div>
      </template>
    </UModal>
    <TopicLecturerAssign
      v-if="assigningTopics.length"
      :open="assigningTopics.length > 0"
      :ctx="ctx"
      :topics="assigningTopics"
      @update:open="(value: boolean) => !value && (assigningTopics = [])"
    />
    <PermanentDeletionDialog
      v-if="activeDeleteTarget"
      :key="activeDeleteTarget.id"
      :open="!!activeDeleteTarget"
      :ctx="ctx"
      kind="topic"
      :target-id="activeDeleteTarget.id"
      :target-label="
        deleteQueue.length > 1
          ? `${deleteDone + 1} / ${deleteTotal}: ${activeDeleteTarget.label_de}`
          : activeDeleteTarget.label_de
      "
      :can-skip="deleteQueue.length > 0"
      @update:open="onDeleteDialogOpen"
      @skip="skipDeleteQueue"
      @deleted="onTopicDeleted"
    />
    <UModal
      v-if="manage && open"
      v-model:open="open"
      :dismissible="!busy"
      :close="!busy"
      :title="archive ? 'Archivstatus ändern' : selected ? 'Eintrag bearbeiten' : 'Neuer Eintrag'"
      :ui="{ content: 'max-h-[92dvh] w-[min(44rem,calc(100%-2rem))] max-w-none' }"
    >
      <template #body>
        <form id="topic-catalogue-form" class="grid gap-3 text-sm" @submit.prevent="submit">
          <p v-if="archive">
            {{ selected?.label_de }} {{ selected?.archived_at ? 'wiederherstellen' : 'archivieren' }}?
            Bestehende Verknüpfungen bleiben erhalten.
          </p>
          <template v-else>
            <label class="grid gap-1 text-sm font-medium"
              >Name (Deutsch)<UInput
                :model-value="draft.label_de"
                required
                maxlength="120"
                class="w-full"
                @update:model-value="draft.label_de = String($event ?? '')"
            /></label>
            <label class="grid gap-1 text-sm font-medium"
              >Name (Englisch)<UInput
                :model-value="draft.label_en"
                required
                maxlength="120"
                class="w-full"
                @update:model-value="draft.label_en = String($event ?? '')"
            /></label>
            <label class="grid gap-1 text-sm font-medium"
              >Art<USelect
                :model-value="draft.kind"
                :items="kindItems"
                value-key="value"
                label-key="label"
                class="w-full"
                @update:model-value="draft.kind = String($event ?? 'topic') as TaxonomyTopic['kind']"
            /></label>
            <label class="grid gap-1 text-sm font-medium"
              >Übergeordnet<USelect
                :model-value="toSelectValue(draft.parent_id)"
                :items="parentItems"
                value-key="value"
                label-key="label"
                class="w-full"
                @update:model-value="draft.parent_id = fromSelectValue($event)"
            /></label>
            <label class="grid gap-1 text-sm font-medium"
              >Aliasse, mit Komma getrennt<UInput
                :model-value="draft.aliases"
                maxlength="2500"
                class="w-full"
                @update:model-value="draft.aliases = String($event ?? '')"
            /></label>
            <label class="grid gap-1 text-sm font-medium"
              >Beschreibung (Deutsch)<UTextarea
                :model-value="draft.description_de"
                maxlength="4000"
                class="w-full"
                @update:model-value="draft.description_de = String($event ?? '')"
            /></label>
            <label class="grid gap-1 text-sm font-medium"
              >Beschreibung (Englisch)<UTextarea
                :model-value="draft.description_en"
                maxlength="4000"
                class="w-full"
                @update:model-value="draft.description_en = String($event ?? '')"
            /></label>
          </template>
          <UAlert v-if="warning" color="error" variant="subtle" role="alert" :title="warning" />
        </form>
      </template>
      <template #footer>
        <div class="flex w-full flex-wrap justify-end gap-2">
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy"
            @click="open = false"
            >Abbrechen</UButton
          >
          <UButton
            type="submit"
            form="topic-catalogue-form"
            color="primary"
            variant="solid"
            class="rounded-full"
            :disabled="busy"
            >{{ archive ? 'Änderung bestätigen' : 'Speichern' }}</UButton
          >
        </div>
      </template>
    </UModal>
  </div>
</template>
