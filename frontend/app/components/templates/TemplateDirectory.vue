<script setup lang="ts">
import { useRoute } from '#app'
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import {
  Archive,
  Bookmark,
  CheckSquare,
  Copy,
  Download,
  FileJson,
  MoreHorizontal,
  Plus,
  Trash2,
  X,
} from 'lucide-vue-next'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import TemplateRemovalNotices from '~/components/molecules/TemplateRemovalNotices.vue'
import TemplateRow from '~/components/molecules/TemplateRow.vue'
import TemplateDirectoryList from '~/components/organisms/TemplateDirectoryList.vue'
const TemplateDirectoryInspector = defineAsyncComponent(
  () => import('~/components/templates/TemplateDirectoryInspector.vue'),
)
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Dialog from '~/components/ui/Dialog.vue'
import DropdownMenu, { type MenuActionItem } from '~/components/ui/DropdownMenu.vue'
import Input from '~/components/ui/Input.vue'
import Popover from '~/components/ui/Popover.vue'
import Select from '~/components/ui/Select.vue'
import {
  useTemplateDirectory,
  type BulkTemplateDeleteItem,
} from '~/composables/templates/useTemplateDirectory'
import { downloadCsv } from '~/lib/csv-export'
import { jobId } from '~/lib/jobs'
import {
  deleteFilterPreset,
  loadFilterPresets,
  saveFilterPreset,
  type FilterPreset,
} from '~/lib/saved-presets'
import { templateName, type CourseTemplate } from '~/lib/template-library'

const route = useRoute()

const {
  actorId,
  canPlan,
  canManage,
  canBulkManage,
  roles,
  editor,
  search,
  rows,
  more,
  loading,
  refreshing,
  exporting,
  listFailure,
  selected,
  pending,
  uncertain,
  reviewing,
  checking,
  saving,
  duplicating,
  acknowledged,
  confirmation,
  plan,
  linked,
  reviewError,
  operationError,
  success,
  accessError,
  retry,
  owners,
  visible,
  listItems,
  canShowActions,
  saved,
  cancelReview,
  select,
  load,
  removable,
  preview,
  confirm,
  execute,
  duplicateTemplate,
  duplicateTemplates,
  exportTemplatesJson,
  archiveTemplates,
  reviewBulkTemplates,
  confirmBulkTemplates,
} = useTemplateDirectory(() => (typeof route.query.search === 'string' ? route.query.search : ''))

// --- Filters & sort ---
const statusFilter = ref<'all' | 'active' | 'archived'>('all')
const examFilter = ref<'all' | 'required' | 'optional'>('all')
const ownerFilter = ref('all')
const sortBy = ref<'title' | 'status' | 'owner'>('title')

type TemplateFilterPreset = {
  search: string
  status: 'all' | 'active' | 'archived'
  exam: 'all' | 'required' | 'optional'
  owner: string
  sort: 'title' | 'status' | 'owner'
}
const presetScope = 'template-directory'
const filterPresets = shallowRef<FilterPreset<TemplateFilterPreset>[]>([])
const presetName = ref('')
const presetOpen = ref(false)

watch(
  actorId,
  (id) => {
    filterPresets.value = id ? loadFilterPresets<TemplateFilterPreset>(presetScope, id) : []
  },
  { immediate: true },
)

function saveCurrentPreset() {
  const trimmed = presetName.value.trim()
  if (!trimmed || !actorId.value) return
  filterPresets.value = saveFilterPreset<TemplateFilterPreset>(presetScope, actorId.value, trimmed, {
    search: search.value,
    status: statusFilter.value,
    exam: examFilter.value,
    owner: ownerFilter.value,
    sort: sortBy.value,
  })
  presetName.value = ''
}

function applyPreset(preset: FilterPreset<TemplateFilterPreset>) {
  search.value = preset.filters.search
  statusFilter.value = preset.filters.status
  examFilter.value = preset.filters.exam
  ownerFilter.value = preset.filters.owner
  sortBy.value = preset.filters.sort
  presetOpen.value = false
}

function removePreset(id: string) {
  if (!actorId.value) return
  filterPresets.value = deleteFilterPreset<TemplateFilterPreset>(presetScope, actorId.value, id)
}

const ownerOptions = computed(() => {
  const seen = new Map<string, string>()
  for (const row of rows.value) {
    if (row.owner_organisation_id) {
      seen.set(row.owner_organisation_id, owners.value.get(row.owner_organisation_id) ?? 'Unternehmen')
    }
  }
  return [...seen.entries()]
    .map(([id, name]) => ({ id, name }))
    .sort((a, b) => a.name.localeCompare(b.name, 'de'))
})

const hasPlatformTemplates = computed(() => rows.value.some((row) => !row.owner_organisation_id))

const filteredListItems = computed(() => {
  const matched = listItems.value.filter((item) => {
    const row = item.row
    if (statusFilter.value === 'active' && row.archived_at) return false
    if (statusFilter.value === 'archived' && !row.archived_at) return false
    if (examFilter.value === 'required' && !row.exam_required) return false
    if (examFilter.value === 'optional' && row.exam_required) return false
    if (ownerFilter.value === 'platform' && row.owner_organisation_id) return false
    if (
      ownerFilter.value !== 'all' &&
      ownerFilter.value !== 'platform' &&
      row.owner_organisation_id !== ownerFilter.value
    ) {
      return false
    }
    return true
  })
  return [...matched].sort((a, b) => {
    if (sortBy.value === 'status') {
      const aArch = a.row.archived_at ? 1 : 0
      const bArch = b.row.archived_at ? 1 : 0
      if (aArch !== bArch) return aArch - bArch
    } else if (sortBy.value === 'owner') {
      const aOwner = a.row.owner_organisation_id
        ? (owners.value.get(a.row.owner_organisation_id) ?? 'Unternehmen')
        : 'Plattform'
      const bOwner = b.row.owner_organisation_id
        ? (owners.value.get(b.row.owner_organisation_id) ?? 'Unternehmen')
        : 'Plattform'
      const cmp = aOwner.localeCompare(bOwner, 'de')
      if (cmp !== 0) return cmp
    }
    return templateName(a.row).localeCompare(templateName(b.row), 'de')
  })
})
const filteredVisible = computed(() => filteredListItems.value.map((item) => item.row))

const activeFilters = computed(() => {
  const pills: Array<{ key: string; label: string; clear: () => void }> = []
  if (search.value.trim()) {
    pills.push({ key: 'search', label: `Suche: ${search.value.trim()}`, clear: () => (search.value = '') })
  }
  if (statusFilter.value !== 'all') {
    pills.push({
      key: 'status',
      label: `Status: ${statusFilter.value === 'active' ? 'Aktiv' : 'Archiviert'}`,
      clear: () => (statusFilter.value = 'all'),
    })
  }
  if (examFilter.value !== 'all') {
    pills.push({
      key: 'exam',
      label: `Prüfung: ${examFilter.value === 'required' ? 'Mit Prüfung' : 'Ohne Prüfung'}`,
      clear: () => (examFilter.value = 'all'),
    })
  }
  if (ownerFilter.value !== 'all') {
    const label =
      ownerFilter.value === 'platform' ? 'Plattform' : (owners.value.get(ownerFilter.value) ?? 'Unternehmen')
    pills.push({
      key: 'owner',
      label: `Eigentümer: ${label}`,
      clear: () => (ownerFilter.value = 'all'),
    })
  }
  if (sortBy.value !== 'title') {
    pills.push({
      key: 'sort',
      label: `Sortierung: ${sortBy.value === 'status' ? 'Status' : 'Eigentümer'}`,
      clear: () => (sortBy.value = 'title'),
    })
  }
  return pills
})

function resetAllFilters() {
  search.value = ''
  statusFilter.value = 'all'
  examFilter.value = 'all'
  ownerFilter.value = 'all'
  sortBy.value = 'title'
}

// --- Deep-link ?template=<uuid> ---
let appliedTemplateLink = ''
watch(
  [() => jobId(route.query.template), rows],
  ([targetId, loadedRows]) => {
    if (!targetId) {
      appliedTemplateLink = ''
      return
    }
    if (appliedTemplateLink === targetId) return
    const match = loadedRows.find((row) => row.id === targetId)
    if (match) {
      appliedTemplateLink = targetId
      select(match)
    }
  },
  { immediate: true },
)

// --- Duplicate template prompt ---
const duplicateTarget = shallowRef<CourseTemplate>()
const duplicateTitle = ref('')
const duplicateError = ref('')

function openDuplicate(row: CourseTemplate) {
  duplicateTarget.value = row
  duplicateTitle.value = `${templateName(row)} (Kopie)`.slice(0, 200)
  duplicateError.value = ''
}

async function submitDuplicate() {
  const target = duplicateTarget.value
  const title = duplicateTitle.value.trim()
  if (!target || duplicating.value) return
  if (!title || title.length > 200) {
    duplicateError.value = 'Bitte einen gültigen Titel (1–200 Zeichen) eingeben.'
    return
  }
  duplicateError.value = ''
  const ok = await duplicateTemplate(target, title)
  if (ok) duplicateTarget.value = undefined
}

// --- Archive confirmation dialog ---
const archiveConfirm = shallowRef<{ targets: CourseTemplate[]; archived: boolean }>()
function openArchiveConfirm(targets: CourseTemplate[], archived: boolean) {
  if (!targets.length || saving.value) return
  archiveConfirm.value = { targets, archived }
}
async function confirmArchiveAction() {
  const pendingArchive = archiveConfirm.value
  if (!pendingArchive || saving.value) return
  archiveConfirm.value = undefined
  const result = await archiveTemplates(pendingArchive.targets, pendingArchive.archived)
  if (result.updated > 0) {
    selectedIds.value = new Set()
    lastSelectedId.value = ''
    bulkMode.value = false
  }
}

// --- CSV export ---
function exportTemplatesCsv(selectedOnly = false) {
  const source = selectedOnly
    ? filteredVisible.value.filter((row) => selectedIds.value.has(row.id))
    : filteredVisible.value
  if (!source.length) return
  const data = source.map((row) => [
    templateName(row),
    row.owner_organisation_id ? (owners.value.get(row.owner_organisation_id) ?? 'Unternehmen') : 'Plattform',
    row.archived_at ? 'Archiviert' : 'Aktiv',
    row.exam_required ? 'Mit Prüfung' : 'Ohne Prüfung',
    row.id,
  ])
  downloadCsv(
    selectedOnly ? 'luminovia-kursvorlagen-auswahl.csv' : 'luminovia-kursvorlagen.csv',
    ['Titel', 'Eigentümer', 'Status', 'Prüfung', 'Vorlagen-ID'],
    data,
  )
}

// --- Multi-select bulk actions (admin & management) ---
const canBulkSelect = computed(() => canBulkManage.value && (bulkMode.value || rows.value.length > 0))
const bulkMode = ref(false)
const selectedIds = shallowRef<ReadonlySet<string>>(new Set())
const lastSelectedId = ref('')
const bulkDialogOpen = ref(false)
const bulkLoading = ref(false)
const bulkItems = shallowRef<BulkTemplateDeleteItem[]>([])
const bulkAck = ref(false)
const bulkConfirmText = ref('')
const bulkNotice = ref('')

const selectedTemplates = computed(() => listItems.value.filter((item) => selectedIds.value.has(item.row.id)))
const selectedTemplateRows = computed(() => selectedTemplates.value.map((item) => item.row))
const selectedActiveTemplates = computed(() =>
  selectedTemplates.value.filter((item) => !item.row.archived_at).map((item) => item.row),
)
const selectedArchivedTemplates = computed(() =>
  selectedTemplates.value.filter((item) => !!item.row.archived_at).map((item) => item.row),
)
const selectedRemovableTargets = computed(() =>
  selectedTemplates.value.filter((item) => item.removable).map((item) => item.row),
)
const confirmableBulkItems = computed(() =>
  bulkItems.value.filter((item) => item.status === 'pending' && item.plan),
)
const canConfirmBulk = computed(
  () =>
    !bulkLoading.value &&
    !saving.value &&
    confirmableBulkItems.value.length > 0 &&
    bulkAck.value &&
    bulkConfirmText.value.trim() === 'DELETE',
)
const showBulkBar = computed(() => canBulkManage.value && (bulkMode.value || selectedIds.value.size > 0))

watch(bulkMode, (enabled) => {
  if (!enabled) clearSelection()
})
watch(retry, () => {
  selectedIds.value = new Set()
  lastSelectedId.value = ''
})

function canEditTemplate(row: CourseTemplate) {
  if (canPlan.value) return true
  if (!canManage.value) return false
  return Boolean(
    row.owner_organisation_id && (owners.value.size === 0 || owners.value.has(row.owner_organisation_id)),
  )
}

function openEdit(row: CourseTemplate) {
  select(row)
  editor.value = 'edit'
}

function toggleSelect(id: string, shiftKey = false) {
  const next = new Set(selectedIds.value)
  const shouldSelect = !next.has(id)
  if (shiftKey && lastSelectedId.value && lastSelectedId.value !== id) {
    const ordered = filteredListItems.value.map((item) => item.row.id)
    const startIdx = ordered.indexOf(lastSelectedId.value)
    const endIdx = ordered.indexOf(id)
    if (startIdx >= 0 && endIdx >= 0) {
      const [from, to] = startIdx < endIdx ? [startIdx, endIdx] : [endIdx, startIdx]
      for (let i = from; i <= to; i++) {
        const rangeId = ordered[i]
        if (!rangeId) continue
        if (shouldSelect) next.add(rangeId)
        else next.delete(rangeId)
      }
      selectedIds.value = next
      lastSelectedId.value = id
      return
    }
  }
  if (shouldSelect) next.add(id)
  else next.delete(id)
  selectedIds.value = next
  lastSelectedId.value = id
}
function selectAllVisible() {
  selectedIds.value = new Set(filteredListItems.value.map((item) => item.row.id))
}
function clearSelection() {
  selectedIds.value = new Set()
  lastSelectedId.value = ''
}
function exitBulkMode() {
  bulkMode.value = false
  clearSelection()
}
async function runBulkDuplicate() {
  const targets = selectedTemplateRows.value
  if (!targets.length || saving.value || duplicating.value) return
  const result = await duplicateTemplates(targets)
  if (result.created > 0) {
    clearSelection()
    bulkMode.value = false
  }
}
async function runBulkJsonExport() {
  const targets = selectedTemplateRows.value
  if (!targets.length || exporting.value) return
  await exportTemplatesJson(targets)
}
function requestBulkArchive(archived: boolean) {
  const targets = archived ? selectedActiveTemplates.value : selectedArchivedTemplates.value
  if (!targets.length || saving.value) return
  openArchiveConfirm(targets, archived)
}
async function openBulkDelete() {
  const targets = selectedRemovableTargets.value
  if (!targets.length || saving.value) return
  bulkDialogOpen.value = true
  bulkLoading.value = true
  bulkAck.value = false
  bulkConfirmText.value = ''
  bulkNotice.value = ''
  bulkItems.value = []
  try {
    bulkItems.value = await reviewBulkTemplates(targets)
  } finally {
    bulkLoading.value = false
  }
}
async function executeBulkDelete() {
  if (!canConfirmBulk.value) return
  const result = await confirmBulkTemplates(bulkItems.value, bulkAck.value, bulkConfirmText.value)
  bulkItems.value = result.items
  if (result.failed === 0) {
    bulkDialogOpen.value = false
    selectedIds.value = new Set()
    lastSelectedId.value = ''
    bulkMode.value = false
  } else {
    bulkNotice.value = `${result.deleted} gelöscht, ${result.failed} fehlgeschlagen.`
  }
}

const bulkMenuItems = computed<MenuActionItem[]>(() => [
  ...(selectedIds.value.size > 0
    ? [
        {
          key: 'duplicate',
          label: `Duplizieren (${selectedIds.value.size})`,
          icon: Copy,
          disabled: Boolean(saving.value || duplicating.value),
        } satisfies MenuActionItem,
        {
          key: 'json',
          label: `Auswahl JSON (${selectedIds.value.size})`,
          icon: FileJson,
          disabled: Boolean(saving.value || exporting.value),
        } satisfies MenuActionItem,
        {
          key: 'csv',
          label: `Auswahl CSV (${selectedIds.value.size})`,
          icon: Download,
          disabled: Boolean(saving.value),
        } satisfies MenuActionItem,
      ]
    : []),
  ...(selectedActiveTemplates.value.length > 0
    ? [
        {
          key: 'archive',
          label: `Archivieren (${selectedActiveTemplates.value.length})`,
          icon: Archive,
          disabled: Boolean(saving.value),
          separatorBefore: true,
        } satisfies MenuActionItem,
      ]
    : []),
  ...(selectedArchivedTemplates.value.length > 0
    ? [
        {
          key: 'restore',
          label: `Wiederherstellen (${selectedArchivedTemplates.value.length})`,
          icon: Archive,
          disabled: Boolean(saving.value),
        } satisfies MenuActionItem,
      ]
    : []),
  ...(selectedRemovableTargets.value.length > 0
    ? [
        {
          key: 'delete',
          label: `Endgültig löschen (${selectedRemovableTargets.value.length})`,
          icon: Trash2,
          destructive: true,
          disabled: Boolean(saving.value),
          separatorBefore: true,
        } satisfies MenuActionItem,
      ]
    : []),
])

function handleBulkMenu(key: string) {
  if (key === 'duplicate') void runBulkDuplicate()
  else if (key === 'json') void runBulkJsonExport()
  else if (key === 'csv') exportTemplatesCsv(true)
  else if (key === 'archive') requestBulkArchive(true)
  else if (key === 'restore') requestBulkArchive(false)
  else if (key === 'delete') void openBulkDelete()
}
</script>

<template>
  <div class="flex items-start gap-6">
    <section class="grid min-w-0 flex-1 gap-5" aria-label="Kursvorlagen">
      <PageHeader
        accent="lilac"
        :level="2"
        title="Kursvorlagen"
        description="Vorlagen anlegen, strukturieren und für neue Durchführungen wiederverwenden."
      >
        <template #actions>
          <template v-if="canManage">
            <Button shape="pill" :disabled="saving || reviewing" @click="editor = 'new'">
              <Plus aria-hidden="true" />
              Vorlage anlegen
            </Button>
            <Button variant="outline" shape="pill" as-child>
              <NuxtLink to="/courses/exchange">
                <FileJson aria-hidden="true" />
                JSON-Import / Export
              </NuxtLink>
            </Button>
          </template>
          <Button
            v-if="canBulkSelect"
            :variant="bulkMode ? 'brand' : 'outline'"
            size="sm"
            shape="pill"
            :disabled="saving || reviewing"
            :aria-pressed="bulkMode"
            @click="bulkMode = !bulkMode"
          >
            <CheckSquare aria-hidden="true" />
            Mehrfachauswahl
          </Button>
          <Button
            variant="outline"
            size="sm"
            shape="pill"
            :disabled="!visible.length || !filteredVisible.length"
            @click="exportTemplatesCsv(false)"
          >
            <Download aria-hidden="true" />
            CSV-Export
          </Button>
          <Popover v-if="actorId" v-model:open="presetOpen" align="end" class="w-80">
            <template #trigger>
              <Button variant="outline" size="sm" shape="pill" :aria-expanded="presetOpen">
                <Bookmark class="size-4" aria-hidden="true" />
                Ansichten
                <Badge
                  v-if="filterPresets.length"
                  variant="secondary"
                  class="ml-0.5 px-1.5 py-0 text-[0.65rem] tabular-nums"
                >
                  {{ filterPresets.length }}
                </Badge>
              </Button>
            </template>
            <div class="grid gap-3 text-sm">
              <p class="font-semibold">Gespeicherte Ansichten</p>
              <form class="flex items-center gap-1.5" @submit.prevent="saveCurrentPreset">
                <Input
                  v-model="presetName"
                  placeholder="Name der Ansicht"
                  maxlength="80"
                  aria-label="Filteransicht benennen"
                  class="h-8 min-w-0 flex-1 text-xs"
                />
                <Button type="submit" size="sm" variant="outline" shape="pill" :disabled="!presetName.trim()">
                  Speichern
                </Button>
              </form>
              <p v-if="!filterPresets.length" class="text-xs text-muted-foreground">
                Noch keine gespeicherten Filteransichten.
              </p>
              <div v-else class="flex flex-wrap gap-1.5">
                <div
                  v-for="preset in filterPresets"
                  :key="preset.id"
                  class="inline-flex items-center gap-0.5 rounded-full border border-hairline bg-surface-muted/40 py-0.5 pl-2 pr-1"
                >
                  <Button
                    type="button"
                    size="sm"
                    variant="ghost"
                    shape="pill"
                    class="h-6 px-1.5 text-xs"
                    @click="applyPreset(preset)"
                  >
                    {{ preset.name }}
                  </Button>
                  <Button
                    type="button"
                    size="icon"
                    variant="ghost"
                    shape="pill"
                    class="size-5"
                    :aria-label="preset.name + ' löschen'"
                    @click="removePreset(preset.id)"
                  >
                    <X class="size-3" aria-hidden="true" />
                  </Button>
                </div>
              </div>
            </div>
          </Popover>
        </template>
      </PageHeader>
      <div
        class="grid gap-3 sm:grid-cols-2 lg:grid-cols-[minmax(0,1fr)_auto_auto_auto] xl:grid-cols-[minmax(0,1fr)_auto_auto_auto_auto]"
      >
        <SearchField
          v-model="search"
          label="Geladene Vorlagen durchsuchen"
          placeholder="Titel, Beschreibung oder Eigentümer"
        />
        <Select v-model="statusFilter" aria-label="Status filtern">
          <option value="all">Alle Status</option>
          <option value="active">Aktiv</option>
          <option value="archived">Archiviert</option>
        </Select>
        <Select v-model="examFilter" aria-label="Prüfung filtern">
          <option value="all">Alle Prüfungsarten</option>
          <option value="required">Mit Prüfung</option>
          <option value="optional">Ohne Prüfung</option>
        </Select>
        <Select v-model="ownerFilter" aria-label="Eigentümer filtern">
          <option value="all">Alle Eigentümer</option>
          <option v-if="hasPlatformTemplates" value="platform">Plattform</option>
          <option v-for="owner in ownerOptions" :key="owner.id" :value="owner.id">
            {{ owner.name }}
          </option>
        </Select>
        <Select v-model="sortBy" aria-label="Sortierung">
          <option value="title">Titel (A–Z)</option>
          <option value="status">Status</option>
          <option value="owner">Eigentümer</option>
        </Select>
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
      <TemplateRemovalNotices
        :access-error="accessError"
        :success="success"
        :operation-error="operationError"
        :saving="saving"
        :uncertain="uncertain"
        :pending="pending"
        @retry-access="retry++"
        @retry-attempt="execute()"
        @resume="execute"
      />
      <div
        v-if="showBulkBar"
        role="region"
        aria-label="Mehrfachauswahl-Aktionen"
        class="sticky bottom-4 z-40 flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-primary/35 bg-card/95 px-4 py-3 shadow-md backdrop-blur-sm"
      >
        <span class="text-sm font-semibold tabular-nums">
          {{ selectedIds.size }} {{ selectedIds.size === 1 ? 'Vorlage' : 'Vorlagen' }} ausgewählt
        </span>
        <div class="flex flex-wrap items-center gap-2">
          <Button
            variant="outline"
            size="sm"
            shape="pill"
            :disabled="saving || !filteredListItems.length"
            @click="selectAllVisible"
          >
            Alle auswählen
          </Button>
          <DropdownMenu
            v-if="bulkMenuItems.length"
            :items="bulkMenuItems"
            label="Aktionen"
            @select="handleBulkMenu"
          >
            <template #trigger>
              <Button variant="outline" size="sm" shape="pill" class="sm:hidden" :disabled="saving">
                <MoreHorizontal aria-hidden="true" />
                Aktionen
              </Button>
            </template>
          </DropdownMenu>
          <Button
            v-if="selectedIds.size > 0"
            variant="outline"
            size="sm"
            shape="pill"
            class="max-sm:hidden"
            :disabled="saving || duplicating"
            @click="runBulkDuplicate"
          >
            <Copy aria-hidden="true" />
            Duplizieren ({{ selectedIds.size }})
          </Button>
          <Button
            v-if="selectedIds.size > 0"
            variant="outline"
            size="sm"
            shape="pill"
            class="max-sm:hidden"
            :disabled="saving || exporting"
            @click="runBulkJsonExport"
          >
            <FileJson aria-hidden="true" />
            Auswahl JSON ({{ selectedIds.size }})
          </Button>
          <Button
            v-if="selectedIds.size > 0"
            variant="outline"
            size="sm"
            shape="pill"
            class="max-sm:hidden"
            :disabled="saving"
            @click="exportTemplatesCsv(true)"
          >
            <Download aria-hidden="true" />
            Auswahl CSV ({{ selectedIds.size }})
          </Button>
          <Button
            v-if="selectedActiveTemplates.length > 0"
            variant="outline"
            size="sm"
            shape="pill"
            class="max-sm:hidden"
            :disabled="saving"
            @click="requestBulkArchive(true)"
          >
            <Archive aria-hidden="true" />
            Archivieren ({{ selectedActiveTemplates.length }})
          </Button>
          <Button
            v-if="selectedArchivedTemplates.length > 0"
            variant="outline"
            size="sm"
            shape="pill"
            class="max-sm:hidden"
            :disabled="saving"
            @click="requestBulkArchive(false)"
          >
            <Archive aria-hidden="true" />
            Wiederherstellen ({{ selectedArchivedTemplates.length }})
          </Button>
          <Button
            v-if="selectedRemovableTargets.length > 0"
            variant="outline"
            size="sm"
            shape="pill"
            class="max-sm:hidden text-danger hover:border-danger/60 hover:bg-danger/10"
            :disabled="saving"
            @click="openBulkDelete"
          >
            <Trash2 aria-hidden="true" />
            Endgültig löschen ({{ selectedRemovableTargets.length }})
          </Button>
          <Button
            variant="ghost"
            size="sm"
            shape="pill"
            :disabled="saving || selectedIds.size === 0"
            @click="clearSelection"
          >
            Auswahl aufheben
          </Button>
          <Button
            variant="ghost"
            size="icon"
            shape="pill"
            aria-label="Mehrfachauswahl beenden"
            :disabled="saving"
            @click="exitBulkMode"
          >
            <X aria-hidden="true" />
          </Button>
        </div>
      </div>
      <section v-if="canBulkManage" class="min-w-0 space-y-4" aria-label="Geladene Kursvorlagen">
        <header class="flex flex-wrap items-center justify-between gap-2 px-1">
          <h3 class="font-display text-lg font-semibold tracking-tight">Geladene Vorlagen</h3>
          <span class="text-xs text-muted-foreground" aria-live="polite">
            {{ filteredListItems.length }} von {{ rows.length }} geladenen Vorlagen
          </span>
        </header>
        <ul
          v-if="filteredListItems.length"
          class="grid grid-cols-[repeat(auto-fill,minmax(min(100%,17rem),1fr))] gap-4"
        >
          <TemplateRow
            v-for="item in filteredListItems"
            :key="item.row.id"
            :item="item.row"
            :selected="selected?.id === item.row.id"
            :removable="item.removable"
            :editable="canEditTemplate(item.row)"
            :selectable="true"
            :checked="selectedIds.has(item.row.id)"
            :busy="saving"
            :owner-name="
              item.row.owner_organisation_id ? owners.get(item.row.owner_organisation_id) : undefined
            "
            @toggle-select="toggleSelect"
            @select="bulkMode ? toggleSelect(item.row.id, false) : select(item.row)"
            @edit="openEdit(item.row)"
            @review="preview(item.row)"
            @duplicate="openDuplicate(item.row)"
            @toggle-archive="openArchiveConfirm([item.row], !item.row.archived_at)"
          />
        </ul>
        <AsyncState v-if="loading" state="loading" />
        <AsyncState v-else-if="listFailure" :state="listFailure" @retry="load" />
        <AsyncState
          v-else-if="!filteredListItems.length"
          state="empty"
          message="Keine passenden Vorlagen geladen."
        />
        <InfiniteSentinel v-if="more && !loading && !listFailure" @visible="load" />
      </section>
      <TemplateDirectoryList
        v-else
        :total="rows.length"
        :items="filteredListItems"
        :selected-id="selected?.id"
        :loading="loading"
        :list-failure="listFailure"
        :more="more"
        :saving="saving"
        :owners="owners"
        @select="select"
        @review="preview"
        @load="load"
      />
    </section>
    <TemplateDirectoryInspector
      v-model:editor="editor"
      v-model:acknowledged="acknowledged"
      v-model:confirmation="confirmation"
      :selected="selected"
      :owners="owners"
      :roles="roles"
      :can-plan="canPlan"
      :show-actions="canShowActions"
      :reviewing="reviewing"
      :removable="selected ? removable(selected) : false"
      :saving="saving"
      :duplicating="duplicating"
      :checking="checking"
      :plan="plan"
      :linked="linked"
      :review-error="reviewError"
      @deselect="select()"
      @confirm="confirm"
      @cancel-review="cancelReview"
      @preview="preview"
      @duplicate="openDuplicate"
      @saved="saved"
    />

    <Dialog
      :open="!!duplicateTarget"
      title="Vorlage duplizieren"
      :description="duplicateTarget ? templateName(duplicateTarget) : undefined"
      @update:open="!$event && !duplicating && (duplicateTarget = undefined)"
    >
      <form class="grid gap-3 text-sm" @submit.prevent="submitDuplicate">
        <label class="grid gap-1.5 font-medium">
          Titel der neuen Vorlage
          <Input v-model="duplicateTitle" maxlength="200" required :disabled="duplicating" />
        </label>
        <Alert v-if="duplicateError" tone="destructive">{{ duplicateError }}</Alert>
        <div class="flex flex-wrap justify-end gap-2">
          <Button
            type="button"
            variant="outline"
            :disabled="duplicating"
            @click="duplicateTarget = undefined"
          >
            Abbrechen
          </Button>
          <Button type="submit" :disabled="duplicating || !duplicateTitle.trim()">
            {{ duplicating ? 'Wird dupliziert …' : 'Duplizieren' }}
          </Button>
        </div>
      </form>
    </Dialog>

    <Dialog
      :open="bulkDialogOpen"
      class="max-h-[90dvh] w-[min(46rem,calc(100%-2rem))]"
      title="Kursvorlagen endgültig löschen"
      description="Prüfung verknüpfter Durchführungen und schrittweise Löschung."
      @update:open="!$event && !saving && (bulkDialogOpen = false)"
    >
      <div class="grid gap-4 text-sm">
        <AsyncState v-if="bulkLoading" state="loading" />
        <template v-else>
          <Alert v-if="bulkNotice" tone="warning">{{ bulkNotice }}</Alert>
          <ul class="grid max-h-60 gap-2 overflow-y-auto">
            <li
              v-for="item in bulkItems"
              :key="item.row.id"
              class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-hairline bg-surface-muted/40 p-3"
            >
              <div class="min-w-0">
                <p class="font-medium wrap-anywhere">{{ templateName(item.row) }}</p>
                <p v-if="item.linkedCount > 0" class="text-xs text-muted-foreground">
                  {{ item.linkedCount }} verknüpfte Durchführung(en) verhindern die Löschung.
                </p>
              </div>
              <Badge
                :variant="
                  item.status === 'pending'
                    ? 'warning'
                    : item.status === 'deleted'
                      ? 'success'
                      : 'destructive'
                "
              >
                {{
                  item.status === 'pending'
                    ? 'Löschbar'
                    : item.status === 'deleted'
                      ? 'Gelöscht'
                      : item.status === 'blocked'
                        ? 'Blockiert'
                        : item.status === 'denied'
                          ? 'Kein Zugriff'
                          : 'Fehlgeschlagen'
                }}
              </Badge>
            </li>
          </ul>
          <div v-if="confirmableBulkItems.length" class="grid gap-3">
            <Alert tone="destructive">
              {{ confirmableBulkItems.length }}
              {{ confirmableBulkItems.length === 1 ? 'Vorlage wird' : 'Vorlagen werden' }}
              unwiderruflich gelöscht.
            </Alert>
            <Checkbox v-model="bulkAck" :disabled="saving">
              Ich verstehe, dass diese Löschung unwiderruflich ist.
            </Checkbox>
            <label class="grid gap-1 text-xs text-muted-foreground">
              Zur Bestätigung DELETE eingeben
              <Input
                v-model="bulkConfirmText"
                placeholder="DELETE"
                autocomplete="off"
                autocapitalize="off"
                :spellcheck="false"
                :disabled="saving"
              />
            </label>
          </div>
          <Alert v-else tone="info">Keine der ausgewählten Vorlagen ist derzeit löschbar.</Alert>
        </template>
      </div>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <Button variant="outline" :disabled="saving" @click="bulkDialogOpen = false">Schließen</Button>
          <Button
            v-if="confirmableBulkItems.length"
            variant="destructive"
            :disabled="!canConfirmBulk"
            @click="executeBulkDelete"
          >
            {{ confirmableBulkItems.length }} endgültig löschen
          </Button>
        </div>
      </template>
    </Dialog>

    <Dialog
      :open="!!archiveConfirm"
      :title="archiveConfirm?.archived ? 'Vorlagen archivieren?' : 'Vorlagen wiederherstellen?'"
      :description="
        archiveConfirm
          ? `${archiveConfirm.targets.length} ${archiveConfirm.targets.length === 1 ? 'Vorlage' : 'Vorlagen'}`
          : undefined
      "
      @update:open="!$event && !saving && (archiveConfirm = undefined)"
    >
      <div v-if="archiveConfirm" class="grid gap-3 text-sm">
        <p>
          {{
            archiveConfirm.archived
              ? 'Die ausgewählten Vorlagen werden archiviert und aus der aktiven Standardansicht entfernt.'
              : 'Die ausgewählten Vorlagen werden wiederhergestellt und sind erneut aktiv verfügbar.'
          }}
        </p>
        <ul
          class="max-h-48 space-y-1 overflow-y-auto rounded-lg border border-hairline/70 bg-surface-muted/40 p-3 text-xs"
        >
          <li v-for="row in archiveConfirm.targets.slice(0, 10)" :key="row.id" class="truncate">
            {{ templateName(row) }}
          </li>
          <li v-if="archiveConfirm.targets.length > 10" class="text-muted-foreground">
            + {{ archiveConfirm.targets.length - 10 }} weitere
          </li>
        </ul>
      </div>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <Button variant="outline" :disabled="saving" @click="archiveConfirm = undefined">Abbrechen</Button>
          <Button :disabled="saving" @click="confirmArchiveAction">
            {{ archiveConfirm?.archived ? 'Archivieren bestätigen' : 'Wiederherstellen bestätigen' }}
          </Button>
        </div>
      </template>
    </Dialog>
  </div>
</template>
