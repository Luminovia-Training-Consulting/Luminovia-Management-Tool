<script setup lang="ts">
import type { TabsItem } from '@nuxt/ui'
import { useRoute } from '#app'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { dateTime } from '../../../shared/courses/dates'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import AdminAccess from '~/components/templates/AdminAccess.vue'
import FollowupTasks from '~/components/templates/FollowupTasks.vue'
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import { adminFailure, type AdminContext } from '~/lib/admin'
import { taskScope } from '~/lib/closeout'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { invalidateDomainQueries } from '~/lib/query-client'
import { scopedRpc, type ScopedRpc } from '~/lib/scoped-rpc'
import {
  bulkUpdateWorkTaskState,
  listWorkTasks,
  saveWorkTask,
  type WorkTaskItem,
  type WorkTaskScope,
  type WorkTaskState,
} from '~/lib/work-tasks'
import type { WorkAssigneeOption } from '../../../shared/generated/rust'
import { safeRandomUuid } from '~/lib/random-uuid'

const route = useRoute()
const portal = usePortal()
const { session, permissions } = usePortalAuth()
const { capabilities, state, refresh } = useInstallation()

const hasDetailQuery = computed(() => 'task' in route.query || 'escalation' in route.query)
const scope = computed(() =>
  capabilities.value && !capabilities.value.academy ? taskScope(route.query, true) : null,
)
const allowedBase = computed(() => Boolean(capabilities.value && !capabilities.value.academy))

const tabItems = computed<TabsItem[]>(() =>
  capabilities.value?.lms
    ? [
        { value: 'closeout', slot: 'closeout', label: 'Kursabschluss' },
        { value: 'tasks', slot: 'tasks', label: 'Aufgaben & Eskalationen' },
      ]
    : [{ value: 'tasks', slot: 'tasks', label: 'Aufgaben & Eskalationen' }],
)
const activeTab = ref<string>('tasks')
watch(
  () => capabilities.value?.lms,
  (hasLms) => {
    if (hasLms === false) activeTab.value = 'tasks'
  },
  { immediate: true },
)

const stateLabels: Record<WorkTaskState, string> = {
  open: 'Offen',
  doing: 'In Bearbeitung',
  done: 'Erledigt',
  cancelled: 'Abgebrochen',
}
const stateColors: Record<WorkTaskState, 'warning' | 'info' | 'success' | 'error'> = {
  open: 'warning',
  doing: 'info',
  done: 'success',
  cancelled: 'error',
}
const draftStateItems = [
  selectItem('Offen', 'open'),
  selectItem('In Bearbeitung', 'doing'),
  selectItem('Erledigt', 'done'),
  selectItem('Abgebrochen', 'cancelled'),
]
const draftScopeItems = [selectItem('Betrieb', 'operations'), selectItem('Privat', 'private')]

const tasks = shallowRef<WorkTaskItem[]>([])
const nextCursor = shallowRef<{ before_at: string; before_id: string } | null>(null)
const loadingTasks = ref(false)
const busy = ref(false)
const taskError = ref<'unavailable' | 'denied'>()
const notice = ref('')
const actionError = ref('')
const search = ref('')
const stateFilter = ref<'all' | WorkTaskState>('all')
const onlyOverdue = ref(false)
const selectedIds = shallowRef<ReadonlySet<string>>(new Set())
const cancelConfirmTargets = shallowRef<WorkTaskItem[]>([])
const editorOpen = ref(false)
const editingTask = shallowRef<WorkTaskItem>()
const draftTitle = ref('')
const draftDescription = ref('')
const draftState = ref<WorkTaskState>('open')
const draftScope = ref<WorkTaskScope>('operations')
const draftDueDate = ref('')
const draftAssigneeId = ref('')
const assigneeOptions = shallowRef<WorkAssigneeOption[]>([])
const assigneesLoaded = ref(false)
const assigneesLoading = ref(false)

let loadController: AbortController | undefined
let actionController: AbortController | undefined
let assigneeController: AbortController | undefined
onScopeDispose(() => {
  loadController?.abort()
  actionController?.abort()
  assigneeController?.abort()
})

function makeRpc(ctx: AdminContext | undefined, signal: AbortSignal): ScopedRpc | undefined {
  const client = ctx?.client ?? portal
  const activeSession = ctx?.session ?? session.value
  if (!client || !activeSession) return undefined
  const activePermissions = ctx?.permissions ?? permissions.value
  return (method, ...args) =>
    scopedRpc({ client, session: activeSession, permissions: activePermissions, signal }, method, ...args)
}

function isOverdue(row: WorkTaskItem): boolean {
  return (
    Boolean(row.due_at) &&
    row.state !== 'done' &&
    row.state !== 'cancelled' &&
    Date.parse(row.due_at!) < Date.now()
  )
}

const visibleTasks = computed(() => {
  const term = search.value.trim().toLocaleLowerCase('de')
  return tasks.value.filter((row) => {
    if (stateFilter.value !== 'all' && row.state !== stateFilter.value) return false
    if (onlyOverdue.value && !isOverdue(row)) return false
    if (!term) return true
    return [row.title, row.description, row.assignee_name ?? row.display_name ?? '', row.kind ?? '']
      .join(' ')
      .toLocaleLowerCase('de')
      .includes(term)
  })
})

const selectedRows = computed(() => visibleTasks.value.filter((row) => selectedIds.value.has(row.id)))
const stateCounts = computed(() => ({
  all: tasks.value.length,
  open: tasks.value.filter((row) => row.state === 'open').length,
  doing: tasks.value.filter((row) => row.state === 'doing').length,
  done: tasks.value.filter((row) => row.state === 'done').length,
  cancelled: tasks.value.filter((row) => row.state === 'cancelled').length,
}))
const overdueCount = computed(() => tasks.value.filter(isOverdue).length)

watch(visibleTasks, (list) => {
  if (!selectedIds.value.size) return
  const valid = new Set(list.map((item) => item.id))
  const next = new Set([...selectedIds.value].filter((id) => valid.has(id)))
  if (next.size !== selectedIds.value.size) selectedIds.value = next
})

async function loadTasks(append = false, ctx?: AdminContext) {
  if (!allowedBase.value || hasDetailQuery.value) return
  const keepStale = !append && tasks.value.length > 0 && !taskError.value
  loadController?.abort()
  const controller = new AbortController()
  loadController = controller
  const rpc = makeRpc(ctx, controller.signal)
  if (!rpc) {
    tasks.value = []
    taskError.value = 'denied'
    return
  }
  loadingTasks.value = true
  taskError.value = undefined
  if (!append) actionError.value = ''
  try {
    const cursor = append ? nextCursor.value : null
    const page = await listWorkTasks(rpc, {
      state: stateFilter.value === 'all' ? null : stateFilter.value,
      beforeAt: cursor?.before_at ?? null,
      beforeId: cursor?.before_id ?? null,
      limit: 50,
    })
    if (controller.signal.aborted) return
    if (append) {
      const seen = new Set(tasks.value.map((item) => item.id))
      tasks.value = [...tasks.value, ...page.items.filter((item) => !seen.has(item.id))]
    } else {
      tasks.value = page.items
    }
    nextCursor.value = page.next
  } catch (error) {
    if (controller.signal.aborted) return
    const kind = adminFailure(error)
    if (kind === 'denied' || !keepStale) {
      tasks.value = []
      taskError.value = kind
    } else {
      actionError.value = 'Aktualisierung fehlgeschlagen. Bestehende Aufgaben bleiben sichtbar.'
    }
  } finally {
    if (loadController === controller) {
      loadController = undefined
      loadingTasks.value = false
    }
  }
}

watch(
  [
    () => allowedBase.value,
    () => hasDetailQuery.value,
    () => activeTab.value,
    () => session.value?.user.id,
    stateFilter,
  ],
  ([allowed, detailMode, tab, userId]) => {
    if (!allowed || detailMode || tab !== 'tasks' || !userId) return
    void loadTasks(false)
  },
  { immediate: true },
)

function toggleSelect(id: string) {
  const next = new Set(selectedIds.value)
  if (next.has(id)) next.delete(id)
  else next.add(id)
  selectedIds.value = next
}

function selectAllVisible() {
  selectedIds.value = new Set(visibleTasks.value.map((row) => row.id))
}

function clearSelection() {
  selectedIds.value = new Set()
}

function requestTransition(targets: WorkTaskItem[], nextState: WorkTaskState) {
  if (!targets.length || busy.value) return
  if (nextState === 'cancelled') {
    cancelConfirmTargets.value = targets
    return
  }
  void executeBulkState(targets, nextState)
}

async function executeBulkState(targets: WorkTaskItem[], nextState: WorkTaskState) {
  if (!targets.length || busy.value) return
  actionController?.abort()
  const controller = new AbortController()
  actionController = controller
  const rpc = makeRpc(undefined, controller.signal)
  if (!rpc) return
  busy.value = true
  notice.value = ''
  actionError.value = ''
  try {
    const updated = await bulkUpdateWorkTaskState(
      rpc,
      targets.map((item) => ({ id: item.id, version: item.version })),
      nextState,
    )
    if (controller.signal.aborted) return
    invalidateDomainQueries('dashboard', 'workbench', 'tasks')
    clearSelection()
    notice.value = `${updated} Aufgabe(n) auf „${stateLabels[nextState]}“ gesetzt.`
    await loadTasks(false)
  } catch (error) {
    if (!controller.signal.aborted) {
      actionError.value =
        adminFailure(error) === 'denied'
          ? 'Keine Berechtigung für diese Aufgabenänderung.'
          : 'Statusänderung konnte nicht gespeichert werden.'
    }
  } finally {
    if (actionController === controller) {
      actionController = undefined
      busy.value = false
    }
  }
}

const assigneeItems = computed(() => {
  const userId = session.value?.user.id
  const userName =
    (typeof session.value?.user.user_metadata?.display_name === 'string' &&
      session.value.user.user_metadata.display_name.trim()) ||
    session.value?.user.email ||
    'Ich selbst'
  const items = new Map<string, string>()
  for (const option of assigneeOptions.value) {
    items.set(option.id, option.name)
  }
  const existing = editingTask.value
  if (existing?.assignee_id && !items.has(existing.assignee_id)) {
    items.set(existing.assignee_id, existing.assignee_name || existing.display_name || 'Zugewiesene Person')
  }
  if (userId && !items.has(userId)) {
    items.set(userId, userName)
  }
  return [...items.entries()].map(([id, label]) => selectItem(label, id))
})

async function loadAssignees() {
  if (assigneesLoaded.value || assigneesLoading.value) return
  assigneeController?.abort()
  const controller = new AbortController()
  assigneeController = controller
  const rpc = makeRpc(undefined, controller.signal)
  if (!rpc) return
  assigneesLoading.value = true
  try {
    const result = await rpc('training_escalation_assignees')
    if (controller.signal.aborted) return
    assigneeOptions.value = Array.isArray(result) ? result : []
    assigneesLoaded.value = true
  } catch {
    if (!controller.signal.aborted) {
      assigneeOptions.value = []
      assigneesLoaded.value = true
    }
  } finally {
    if (assigneeController === controller) {
      assigneeController = undefined
      assigneesLoading.value = false
    }
  }
}

function openCreateDialog() {
  editingTask.value = undefined
  draftTitle.value = ''
  draftDescription.value = ''
  draftState.value = 'open'
  draftScope.value = 'operations'
  draftDueDate.value = ''
  draftAssigneeId.value = session.value?.user.id ?? ''
  actionError.value = ''
  editorOpen.value = true
  void loadAssignees()
}

function openEditDialog(row: WorkTaskItem) {
  editingTask.value = row
  draftTitle.value = row.title
  draftDescription.value = row.description
  draftState.value = row.state
  draftScope.value = row.scope
  draftDueDate.value = row.due_at ? row.due_at.slice(0, 10) : ''
  draftAssigneeId.value = row.assignee_id || session.value?.user.id || ''
  actionError.value = ''
  editorOpen.value = true
  void loadAssignees()
}

async function submitTask() {
  const userId = session.value?.user.id
  const title = draftTitle.value.trim()
  if (!userId || !title || busy.value) return
  const existing = editingTask.value
  actionController?.abort()
  const controller = new AbortController()
  actionController = controller
  const rpc = makeRpc(undefined, controller.signal)
  if (!rpc) return
  busy.value = true
  notice.value = ''
  actionError.value = ''
  try {
    const dueIso = draftDueDate.value ? `${draftDueDate.value}T17:00:00Z` : null
    await saveWorkTask(rpc, {
      id: existing?.id ?? null,
      expectedVersion: existing?.version ?? 0,
      clientId: existing ? null : safeRandomUuid(),
      payload: {
        title,
        description: draftDescription.value.trim(),
        state: draftState.value,
        due_at: dueIso,
        time_zone: existing?.time_zone || Intl.DateTimeFormat().resolvedOptions().timeZone || 'Europe/Berlin',
        scope: draftScope.value,
        assignee_id: draftAssigneeId.value || existing?.assignee_id || userId,
        source_message_id: existing?.source_message_id ?? null,
      },
    })
    if (controller.signal.aborted) return
    invalidateDomainQueries('dashboard', 'workbench', 'tasks')
    editorOpen.value = false
    notice.value = existing ? 'Aufgabe aktualisiert.' : 'Aufgabe angelegt.'
    await loadTasks(false)
  } catch (error) {
    if (!controller.signal.aborted) {
      actionError.value =
        adminFailure(error) === 'denied'
          ? 'Keine Berechtigung zum Speichern dieser Aufgabe.'
          : 'Aufgabe konnte nicht gespeichert werden.'
    }
  } finally {
    if (actionController === controller) {
      actionController = undefined
      busy.value = false
    }
  }
}

function exportTasksCsv() {
  const rows = selectedRows.value.length ? selectedRows.value : visibleTasks.value
  if (!rows.length) return
  downloadCsv(
    'luminovia-aufgaben.csv',
    ['Titel', 'Status', 'Bereich', 'Fällig am', 'Zeitzone', 'Beschreibung', 'ID'],
    rows.map((row) => [
      row.title,
      stateLabels[row.state],
      row.scope === 'private' ? 'Privat' : 'Betrieb',
      row.due_at ? dateTime(row.due_at, 'de', row.time_zone) : '',
      row.time_zone,
      row.description,
      row.id,
    ]),
  )
}

function exportTasksJson() {
  const rows = selectedRows.value.length ? selectedRows.value : visibleTasks.value
  if (!rows.length) return
  saveBlob(
    new Blob([JSON.stringify(rows, null, 2)], { type: 'application/json;charset=utf-8' }),
    'luminovia-aufgaben.json',
  )
}
</script>
<template>
  <AsyncState v-if="state !== 'ready'" :state="state" @retry="refresh" />
  <AsyncState v-else-if="hasDetailQuery && !scope" state="denied" />
  <AsyncState v-else-if="!allowedBase" state="denied" />
  <AdminAccess v-else v-slot="{ ctx }">
    <FollowupTasks
      v-if="hasDetailQuery && scope"
      :key="route.fullPath"
      :ctx="ctx"
      :task-id="scope.id"
      :escalation="scope.escalation"
    />
    <div v-else class="grid min-w-0 gap-4">
      <PageHeader
        :level="2"
        accent="mint"
        eyebrow="Arbeitsbereich"
        title="Aufgaben & Nachbereitung"
        description="Zentrale Aufgaben, Eskalationen und Kursabschluss-Nachbereitung verwalten."
      >
        <template #actions>
          <UButton
            v-if="activeTab === 'tasks'"
            type="button"
            color="primary"
            variant="solid"
            icon="i-lucide-plus"
            class="rounded-full btn-brand-gradient text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
            :disabled="busy"
            @click="openCreateDialog"
          >
            Neue Aufgabe
          </UButton>
        </template>
      </PageHeader>
      <UTabs
        :model-value="activeTab"
        :items="tabItems"
        aria-label="Arbeitsbereich-Ansichten"
        class="w-full min-w-0"
        :ui="{ content: 'min-w-0 pt-2' }"
        @update:model-value="activeTab = String($event)"
      >
        <template #tasks>
          <div class="grid min-w-0 gap-3 pt-2">
            <div class="flex flex-wrap items-center gap-2">
              <SearchField
                v-model="search"
                class="min-w-48 flex-1"
                label="Aufgaben durchsuchen"
                placeholder="Titel, Beschreibung oder Typ suchen …"
              />
              <UButton
                type="button"
                color="neutral"
                variant="outline"
                size="sm"
                class="rounded-full"
                :disabled="loadingTasks"
                @click="loadTasks(false, ctx)"
              >
                <UIcon
                  name="i-lucide-refresh-cw"
                  class="size-3.5"
                  :class="{ 'animate-spin': loadingTasks }"
                  aria-hidden="true"
                />
                Aktualisieren
              </UButton>
              <UButton
                v-if="visibleTasks.length"
                type="button"
                color="neutral"
                variant="outline"
                size="sm"
                icon="i-lucide-download"
                class="rounded-full"
                @click="exportTasksCsv"
              >
                CSV
              </UButton>
              <UButton
                v-if="visibleTasks.length"
                type="button"
                color="neutral"
                variant="outline"
                size="sm"
                icon="i-lucide-download"
                class="rounded-full"
                @click="exportTasksJson"
              >
                JSON
              </UButton>
            </div>
            <div role="group" aria-label="Aufgabenstatus filtern" class="flex flex-wrap items-center gap-1.5">
              <UButton
                v-for="pill in [
                  { value: 'all', label: 'Alle', count: stateCounts.all },
                  { value: 'open', label: 'Offen', count: stateCounts.open },
                  { value: 'doing', label: 'In Bearbeitung', count: stateCounts.doing },
                  { value: 'done', label: 'Erledigt', count: stateCounts.done },
                  { value: 'cancelled', label: 'Abgebrochen', count: stateCounts.cancelled },
                ] as const"
                :key="pill.value"
                type="button"
                size="sm"
                :color="stateFilter === pill.value ? 'primary' : 'neutral'"
                :variant="stateFilter === pill.value ? 'soft' : 'outline'"
                class="rounded-full"
                :aria-pressed="stateFilter === pill.value"
                @click="stateFilter = pill.value"
              >
                {{ pill.label }}
                <span
                  v-if="stateFilter === 'all' || stateFilter === pill.value"
                  class="text-xs opacity-75 tabular-nums"
                  >{{ pill.count }}</span
                >
              </UButton>
              <UButton
                type="button"
                size="sm"
                :color="onlyOverdue ? 'error' : 'neutral'"
                :variant="onlyOverdue ? 'solid' : 'outline'"
                class="rounded-full"
                :aria-pressed="onlyOverdue"
                @click="onlyOverdue = !onlyOverdue"
              >
                Überfällig
                <span class="text-xs opacity-75 tabular-nums">{{ overdueCount }}</span>
              </UButton>
            </div>
            <div
              v-if="visibleTasks.length"
              class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/30 px-3 py-2 text-xs"
            >
              <span class="font-medium tabular-nums">{{ selectedRows.length }} ausgewählt</span>
              <UButton
                type="button"
                size="sm"
                color="neutral"
                variant="outline"
                class="rounded-full"
                :disabled="busy"
                @click="selectAllVisible"
              >
                Alle auswählen
              </UButton>
              <template v-if="selectedRows.length">
                <UButton
                  type="button"
                  size="sm"
                  color="neutral"
                  variant="outline"
                  class="rounded-full"
                  :disabled="busy"
                  @click="requestTransition(selectedRows, 'doing')"
                >
                  In Bearbeitung
                </UButton>
                <UButton
                  type="button"
                  size="sm"
                  color="primary"
                  variant="solid"
                  class="rounded-full"
                  :disabled="busy"
                  @click="requestTransition(selectedRows, 'done')"
                >
                  Erledigt
                </UButton>
                <UButton
                  type="button"
                  size="sm"
                  color="neutral"
                  variant="outline"
                  class="rounded-full"
                  :disabled="busy"
                  @click="requestTransition(selectedRows, 'open')"
                >
                  Wieder öffnen
                </UButton>
                <UButton
                  type="button"
                  size="sm"
                  color="error"
                  variant="solid"
                  class="rounded-full"
                  :disabled="busy"
                  @click="requestTransition(selectedRows, 'cancelled')"
                >
                  Abbrechen
                </UButton>
                <UButton
                  type="button"
                  size="sm"
                  color="neutral"
                  variant="ghost"
                  class="rounded-full"
                  :disabled="busy"
                  @click="clearSelection"
                >
                  Auswahl leeren
                </UButton>
              </template>
            </div>
            <UAlert v-if="notice" color="success" variant="subtle" role="status" :title="notice" />
            <UAlert v-if="actionError" color="error" variant="subtle" role="alert" :title="actionError" />
            <AsyncState v-if="taskError" :state="taskError" @retry="loadTasks(false, ctx)" />
            <AsyncState v-else-if="loadingTasks && !tasks.length" state="loading" />
            <AsyncState
              v-else-if="!visibleTasks.length"
              state="empty"
              message="Keine passenden Aufgaben gefunden."
            />
            <UCard
              v-else
              :class="['overflow-hidden', portalCardClass({ accent: 'mint' })]"
              :ui="{ body: 'divide-y divide-hairline/80 p-0' }"
            >
              <article
                v-for="row in visibleTasks"
                :key="row.id"
                class="list-row-virtual flex flex-wrap items-start gap-3 px-4 py-3.5 text-sm transition-colors hover:bg-surface-muted/40"
              >
                <UCheckbox
                  class="mt-0.5 shrink-0"
                  :model-value="selectedIds.has(row.id)"
                  :disabled="busy"
                  :aria-label="'Aufgabe auswählen: ' + row.title"
                  @update:model-value="toggleSelect(row.id)"
                />
                <div class="grid min-w-0 flex-1 gap-1">
                  <div class="flex flex-wrap items-center gap-2">
                    <h3 class="font-medium wrap-anywhere">{{ row.title }}</h3>
                    <UBadge :color="stateColors[row.state]" variant="subtle">{{
                      stateLabels[row.state]
                    }}</UBadge>
                    <UBadge v-if="isOverdue(row)" color="error" variant="subtle">Überfällig</UBadge>
                    <UBadge color="neutral" variant="outline">{{
                      row.scope === 'private' ? 'Privat' : 'Betrieb'
                    }}</UBadge>
                  </div>
                  <p v-if="row.description" class="line-clamp-2 text-xs text-muted wrap-anywhere">
                    {{ row.description }}
                  </p>
                  <p v-if="row.due_at" class="text-xs text-muted tabular-nums">
                    Fällig am {{ dateTime(row.due_at, 'de', row.time_zone) }}
                  </p>
                </div>
                <div class="flex flex-wrap items-center gap-1.5">
                  <UButton
                    type="button"
                    color="neutral"
                    variant="outline"
                    size="sm"
                    class="rounded-full"
                    :disabled="busy"
                    @click="openEditDialog(row)"
                  >
                    Bearbeiten
                  </UButton>
                  <UButton
                    v-if="row.state !== 'cancelled'"
                    type="button"
                    color="error"
                    variant="ghost"
                    size="sm"
                    class="rounded-full text-danger hover:bg-danger/10"
                    :disabled="busy"
                    @click="requestTransition([row], 'cancelled')"
                  >
                    Abbrechen
                  </UButton>
                </div>
              </article>
            </UCard>
            <UButton
              v-if="nextCursor"
              type="button"
              color="neutral"
              variant="outline"
              class="justify-self-center rounded-full"
              :disabled="loadingTasks"
              @click="loadTasks(true, ctx)"
            >
              Weitere Aufgaben laden
            </UButton>
          </div>
        </template>
        <template #closeout>
          <div class="pt-2">
            <FollowupTasks v-if="capabilities?.lms" :ctx="ctx" :escalation="false" />
            <AsyncState
              v-else
              state="empty"
              message="Kursabschluss-Nachbereitung ist nur mit aktiviertem LMS verfügbar."
            />
          </div>
        </template>
      </UTabs>
    </div>
    <UModal
      :open="cancelConfirmTargets.length > 0"
      :dismissible="!busy"
      :close="!busy"
      title="Aufgaben abbrechen"
      :description="`${cancelConfirmTargets.length} Aufgabe(n) werden als abgebrochen markiert.`"
      @update:open="!$event && !busy && (cancelConfirmTargets = [])"
    >
      <template #body>
        <p class="text-sm text-muted">
          Möchtest du {{ cancelConfirmTargets.length }} Aufgabe(n) wirklich abbrechen?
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
            @click="cancelConfirmTargets = []"
          >
            Zurück
          </UButton>
          <UButton
            type="button"
            color="error"
            variant="solid"
            class="rounded-full"
            :disabled="busy"
            @click="
              () => {
                const targets = [...cancelConfirmTargets]
                cancelConfirmTargets = []
                void executeBulkState(targets, 'cancelled')
              }
            "
          >
            Abbrechen bestätigen
          </UButton>
        </div>
      </template>
    </UModal>
    <UModal
      :open="editorOpen"
      :dismissible="!busy"
      :close="!busy"
      :title="editingTask ? 'Aufgabe bearbeiten' : 'Neue Aufgabe'"
      description="Titel, Beschreibung, Zuständigkeit und Fälligkeit der Aufgabe pflegen."
      @update:open="!$event && !busy && (editorOpen = false)"
    >
      <template #body>
        <form class="grid gap-3 text-sm" @submit.prevent="submitTask">
          <label class="grid gap-1">
            Titel
            <UInput
              :model-value="draftTitle"
              required
              maxlength="200"
              :disabled="busy"
              class="w-full"
              @update:model-value="draftTitle = String($event ?? '')"
            />
          </label>
          <label class="grid gap-1">
            Beschreibung
            <UTextarea
              :model-value="draftDescription"
              :rows="3"
              maxlength="2000"
              :disabled="busy"
              class="w-full"
              @update:model-value="draftDescription = String($event ?? '')"
            />
          </label>
          <div class="grid gap-3 sm:grid-cols-2">
            <label class="grid gap-1">
              Status
              <USelect
                :model-value="draftState"
                :items="draftStateItems"
                value-key="value"
                label-key="label"
                :disabled="busy"
                class="w-full"
                @update:model-value="draftState = String($event ?? 'open') as WorkTaskState"
              />
            </label>
            <label class="grid gap-1">
              Bereich
              <USelect
                :model-value="draftScope"
                :items="draftScopeItems"
                value-key="value"
                label-key="label"
                :disabled="busy"
                class="w-full"
                @update:model-value="draftScope = String($event ?? 'operations') as WorkTaskScope"
              />
            </label>
          </div>
          <div class="grid gap-3 sm:grid-cols-2">
            <label class="grid gap-1">
              Fälligkeitsdatum
              <UInput
                :model-value="draftDueDate"
                type="date"
                :disabled="busy"
                class="w-full"
                @update:model-value="draftDueDate = String($event ?? '')"
              />
            </label>
            <label class="grid gap-1">
              Zuständige Person
              <USelect
                :model-value="toSelectValue(draftAssigneeId)"
                :items="assigneeItems"
                value-key="value"
                label-key="label"
                :loading="assigneesLoading"
                :disabled="busy"
                aria-label="Zuständige Person"
                class="w-full"
                @update:model-value="draftAssigneeId = fromSelectValue($event)"
              />
            </label>
          </div>
          <UAlert v-if="actionError" color="error" variant="subtle" role="alert" :title="actionError" />
          <div class="flex flex-wrap justify-end gap-2 pt-1">
            <UButton
              type="button"
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="busy"
              @click="editorOpen = false"
            >
              Schließen
            </UButton>
            <UButton
              type="submit"
              color="primary"
              variant="solid"
              class="rounded-full"
              :disabled="busy || !draftTitle.trim()"
            >
              {{ editingTask ? 'Speichern' : 'Anlegen' }}
            </UButton>
          </div>
        </form>
      </template>
    </UModal>
  </AdminAccess>
</template>
