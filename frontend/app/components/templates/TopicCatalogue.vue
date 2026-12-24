<script setup lang="ts">
import { Check, Copy, Download, FileJson, SlidersHorizontal, UserPlus, X } from 'lucide-vue-next'
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Input from '~/components/ui/Input.vue'
import Popover from '~/components/ui/Popover.vue'
import Select from '~/components/ui/Select.vue'
import Textarea from '~/components/ui/Textarea.vue'
import { adminFailure, type AdminContext } from '~/lib/admin'
import { downloadCsv } from '~/lib/csv-export'
import { deletionAccess } from '~/lib/entity-removal'
import { invalidateDomainQueries } from '~/lib/query-client'
import { readTopics } from '~/lib/profile'
import { scopedRpc } from '~/lib/scoped-rpc'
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
        <Button
          variant="outline"
          size="sm"
          shape="pill"
          :disabled="busy || state !== 'ready' || !displayedItems.length"
          @click="exportTopicsCsv(false)"
        >
          <Download class="size-4" aria-hidden="true" />
          CSV exportieren
        </Button>
        <Button v-if="manage" variant="brand" shape="pill" :disabled="busy" @click="show()"
          >Eintrag hinzufügen</Button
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
      <Popover v-model:open="filterOpen" align="end" class="w-80 sm:w-96">
        <template #trigger>
          <Button
            type="button"
            :variant="popoverFilterCount > 0 ? 'tinted' : 'outline'"
            size="sm"
            shape="pill"
            class="shrink-0 gap-1.5"
            :aria-expanded="filterOpen"
          >
            <SlidersHorizontal class="size-4" aria-hidden="true" />
            Filter &amp; Sortierung
            <Badge
              v-if="popoverFilterCount > 0"
              variant="info"
              class="ml-0.5 px-1.5 py-0 text-[0.65rem] tabular-nums"
            >
              {{ popoverFilterCount }}
            </Badge>
          </Button>
        </template>
        <div class="grid gap-3">
          <div class="flex items-center justify-between">
            <p class="text-sm font-semibold">Filter &amp; Sortierung</p>
            <Button
              v-if="popoverFilterCount > 0"
              type="button"
              variant="ghost"
              size="sm"
              class="h-auto px-2 py-1 text-xs"
              @click="resetAllFilters"
            >
              Zurücksetzen
            </Button>
          </div>
          <label class="grid gap-1 text-xs font-medium text-muted-foreground">
            Art
            <Select v-model="kind" aria-label="Art filtern">
              <option value="">Alle Arten</option>
              <option v-for="(label, key) in topicLabels" :key="key" :value="key">{{ label }}</option>
            </Select>
          </label>
          <label class="grid gap-1 text-xs font-medium text-muted-foreground">
            Ebene
            <Select v-model="hierarchy" aria-label="Ebene filtern">
              <option value="all">Alle Ebenen</option>
              <option value="root">Nur Hauptthemen</option>
              <option value="child">Nur Unterthemen</option>
            </Select>
          </label>
          <label class="grid gap-1 text-xs font-medium text-muted-foreground">
            Verwendung
            <Select v-model="usage" aria-label="Verwendung filtern">
              <option value="all">Alle Verwendungen</option>
              <option value="used">Mit Kursen</option>
              <option value="unused">Ohne Kurse</option>
            </Select>
          </label>
          <label class="grid gap-1 text-xs font-medium text-muted-foreground">
            Sortierung
            <Select v-model="sortBy" aria-label="Sortierung">
              <option value="name-asc">Name (A–Z)</option>
              <option value="name-desc">Name (Z–A)</option>
              <option value="kind">Art</option>
              <option value="courses">Meiste Kurse</option>
              <option value="status">Status</option>
            </Select>
          </label>
          <Checkbox v-if="manage" v-model="archived">Mit Archiv</Checkbox>
        </div>
      </Popover>
    </div>
    <div v-if="activeFilters.length || refreshing" class="flex flex-wrap items-center gap-1.5">
      <Button
        v-for="pill in activeFilters"
        :key="pill.key"
        size="sm"
        variant="secondary"
        shape="pill"
        class="h-7 gap-1 px-2.5 text-xs"
        @click="pill.clear()"
      >
        {{ pill.label }}
        <X class="size-3" aria-hidden="true" />
      </Button>
      <Button
        v-if="activeFilters.length > 1"
        size="sm"
        variant="ghost"
        shape="pill"
        class="h-7 px-2.5 text-xs"
        @click="resetAllFilters"
      >
        Filter zurücksetzen
      </Button>
      <Badge v-if="refreshing" variant="neutral">Aktualisiert …</Badge>
    </div>
    <TopicTransfer v-if="manage" :ctx="ctx" :items="displayedItems" @changed="retry++" />
    <div
      v-if="manage && state === 'ready' && displayedItems.length"
      class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 px-3 py-2 text-xs"
      role="region"
      aria-label="Sammelaktionen für Themen"
    >
      <span class="font-medium tabular-nums">{{ selectedIds.length }} ausgewählt</span>
      <Button
        size="sm"
        variant="outline"
        shape="pill"
        :disabled="busy || selectedIds.length === displayedItems.length"
        @click="selectAllVisible"
      >
        Alle auswählen
      </Button>
      <Button
        v-if="selectedIds.length"
        size="sm"
        variant="ghost"
        shape="pill"
        :disabled="busy"
        @click="clearSelection"
      >
        Auswahl aufheben
      </Button>
      <template v-if="selectedIds.length">
        <Button size="sm" variant="outline" shape="pill" :disabled="busy" @click="exportTopicsCsv(true)">
          <Download class="size-3.5" aria-hidden="true" />
          Auswahl CSV ({{ selectedIds.length }})
        </Button>
        <Button size="sm" variant="outline" shape="pill" :disabled="busy" @click="exportSelectedJson">
          <FileJson class="size-3.5" aria-hidden="true" />
          Auswahl JSON ({{ selectedIds.length }})
        </Button>
        <Button
          v-if="canAssign"
          size="sm"
          variant="outline"
          shape="pill"
          :disabled="busy || !selectedActiveItems.length"
          @click="assigningTopics = selectedActiveItems"
        >
          <UserPlus class="size-3.5" aria-hidden="true" />
          Dozent:in zuordnen ({{ selectedActiveItems.length }})
        </Button>
        <Button
          size="sm"
          variant="outline"
          shape="pill"
          :disabled="busy || !selectedActiveItems.length"
          @click="confirmBulk = 'archive'"
        >
          Archivieren ({{ selectedActiveItems.length }})
        </Button>
        <Button
          v-if="archived"
          size="sm"
          variant="outline"
          shape="pill"
          :disabled="busy || !selectedArchivedItems.length"
          @click="confirmBulk = 'restore'"
        >
          Wiederherstellen ({{ selectedArchivedItems.length }})
        </Button>
        <Button
          v-if="canDelete"
          size="sm"
          variant="destructive"
          shape="pill"
          :disabled="busy"
          @click="startBulkDelete"
        >
          Endgültig löschen ({{ selectedIds.length }})
        </Button>
      </template>
    </div>
    <Alert v-if="deleteQueue.length && deleteTotal > 1" tone="info" role="status">
      Löschfortschritt: {{ deleteDone }} / {{ deleteTotal }} abgeschlossen.
    </Alert>
    <Alert v-if="warning && !open" tone="destructive">{{ warning }}</Alert>
    <Alert v-if="notice" tone="info">{{ notice }}</Alert>
    <AsyncState v-if="state !== 'ready'" :state="state" @retry="retry++" />
    <AsyncState v-else-if="!displayedItems.length" state="empty" message="Keine passenden Einträge." />
    <template v-else>
      <p role="status" class="text-sm text-muted-foreground tabular-nums">
        {{ displayedItems.length }} Treffer
        {{ items.length === 500 ? '· Suche eingrenzen, maximal 500 Treffer' : '' }}
      </p>
      <Card
        v-for="item in displayedItems.slice(0, limit)"
        :key="item.id"
        accent="peach"
        class="list-row-virtual grid gap-2 rounded-2xl p-4 text-sm wrap-anywhere"
      >
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex min-w-0 items-center gap-2">
            <span v-if="manage" class="shrink-0" @pointerdown="nextShiftKey = $event.shiftKey">
              <Checkbox
                :model-value="selectedIds.includes(item.id)"
                :disabled="busy"
                :aria-label="item.label_de + ' auswählen'"
                @update:model-value="toggleSelect(item.id, Boolean($event))"
              />
            </span>
            <h3 class="font-display text-base font-semibold">{{ item.label_de }} · {{ item.label_en }}</h3>
          </div>
          <div class="flex flex-wrap items-center gap-1.5">
            <Badge v-if="item.parent_id" variant="outline">
              Übergeordnet: {{ parentLabel(item.parent_id) }}
            </Badge>
            <Badge :variant="item.archived_at ? 'neutral' : 'tone'"
              >{{ topicLabels[item.kind] }} {{ item.archived_at ? '· Archiv' : '' }}</Badge
            >
          </div>
        </div>
        <p v-if="item.aliases.length" class="text-muted-foreground">{{ item.aliases.join(' · ') }}</p>
        <p v-if="item.description_de || item.description_en">
          {{ item.description_de || item.description_en }}
        </p>
        <div v-if="item.related_courses.length" class="flex flex-wrap gap-1.5">
          <Button
            v-for="course in item.related_courses"
            :key="course.id"
            variant="secondary"
            size="sm"
            shape="pill"
            class="h-7 px-2.5 text-xs"
            as-child
          >
            <NuxtLink :to="{ path: '/courses', query: { template: course.id } }">{{ course.title }}</NuxtLink>
          </Button>
        </div>
        <div class="flex flex-wrap gap-2">
          <template v-if="manage">
            <Button variant="outline" size="sm" shape="pill" :disabled="busy" @click="show(item)"
              >Bearbeiten</Button
            >
            <Button variant="outline" size="sm" shape="pill" :disabled="busy" @click="duplicateTopic(item)">
              <Copy class="size-3.5" aria-hidden="true" />
              Duplizieren
            </Button>
            <Button variant="ghost" size="sm" shape="pill" :disabled="busy" @click="show(item, true)">{{
              item.archived_at ? 'Wiederherstellen' : 'Archivieren'
            }}</Button>
            <Button
              v-if="canAssign && !item.archived_at"
              variant="outline"
              size="sm"
              shape="pill"
              :disabled="busy"
              @click="assigningTopics = [item]"
              >Dozent:in zuordnen</Button
            >
            <Button
              v-if="canDelete"
              variant="destructive"
              size="sm"
              shape="pill"
              :disabled="busy"
              @click="((deleteQueue = []), (deleting = item))"
              >Endgültig löschen</Button
            >
          </template>
          <Button variant="ghost" size="sm" shape="pill" @click="copyTopicId(item.id)">
            <Check v-if="copiedId === item.id" class="size-3.5" aria-hidden="true" />
            <Copy v-else class="size-3.5" aria-hidden="true" />
            {{ copiedId === item.id ? 'ID kopiert' : 'ID kopieren' }}
          </Button>
        </div>
      </Card>
      <InfiniteSentinel v-if="displayedItems.length > limit" :key="limit" @visible="limit += 30" />
    </template>
    <Dialog
      v-if="confirmBulk"
      :open="!!confirmBulk"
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
      <p class="text-sm text-muted-foreground">
        {{
          confirmBulk === 'archive'
            ? 'Die ausgewählten aktiven Einträge werden archiviert. Bestehende Verknüpfungen bleiben erhalten.'
            : 'Die ausgewählten archivierten Einträge werden wieder aktiviert.'
        }}
      </p>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <Button variant="outline" shape="pill" :disabled="busy" @click="confirmBulk = null"
            >Abbrechen</Button
          >
          <Button shape="pill" :disabled="busy" @click="runBulkArchive">
            {{ confirmBulk === 'archive' ? 'Archivieren bestätigen' : 'Wiederherstellen bestätigen' }}
          </Button>
        </div>
      </template>
    </Dialog>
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
    <Dialog
      v-if="manage && open"
      v-model:open="open"
      :title="archive ? 'Archivstatus ändern' : selected ? 'Eintrag bearbeiten' : 'Neuer Eintrag'"
      class="max-h-[92dvh] w-[min(44rem,calc(100%-2rem))]"
    >
      <form id="topic-catalogue-form" class="grid gap-3 text-sm" @submit.prevent="submit">
        <p v-if="archive">
          {{ selected?.label_de }} {{ selected?.archived_at ? 'wiederherstellen' : 'archivieren' }}?
          Bestehende Verknüpfungen bleiben erhalten.
        </p>
        <template v-else>
          <label class="grid gap-1 text-sm font-medium"
            >Name (Deutsch)<Input v-model="draft.label_de" required maxlength="120"
          /></label>
          <label class="grid gap-1 text-sm font-medium"
            >Name (Englisch)<Input v-model="draft.label_en" required maxlength="120"
          /></label>
          <label class="grid gap-1 text-sm font-medium"
            >Art<Select v-model="draft.kind"
              ><option v-for="(label, key) in topicLabels" :key="key" :value="key">
                {{ label }}
              </option></Select
            ></label
          >
          <label class="grid gap-1 text-sm font-medium"
            >Übergeordnet<Select v-model="draft.parent_id"
              ><option value="">Kein Eintrag</option>
              <option
                v-for="parent in parents.filter(
                  (p) => p.id !== selected?.id && (!p.archived_at || p.id === selected?.parent_id),
                )"
                :key="parent.id"
                :value="parent.id"
              >
                {{ parent.label_de }}
              </option></Select
            ></label
          >
          <label class="grid gap-1 text-sm font-medium"
            >Aliasse, mit Komma getrennt<Input v-model="draft.aliases" maxlength="2500"
          /></label>
          <label class="grid gap-1 text-sm font-medium"
            >Beschreibung (Deutsch)<Textarea v-model="draft.description_de" maxlength="4000"
          /></label>
          <label class="grid gap-1 text-sm font-medium"
            >Beschreibung (Englisch)<Textarea v-model="draft.description_en" maxlength="4000"
          /></label>
        </template>
        <Alert v-if="warning" tone="destructive">{{ warning }}</Alert>
      </form>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <Button type="button" variant="outline" shape="pill" :disabled="busy" @click="open = false"
            >Abbrechen</Button
          >
          <Button type="submit" form="topic-catalogue-form" shape="pill" :disabled="busy">{{
            archive ? 'Änderung bestätigen' : 'Speichern'
          }}</Button>
        </div>
      </template>
    </Dialog>
  </div>
</template>
