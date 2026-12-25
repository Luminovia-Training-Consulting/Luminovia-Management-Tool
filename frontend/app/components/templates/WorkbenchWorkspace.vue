<script setup lang="ts">
import type { TabsItem } from '@nuxt/ui'
import { useRoute } from '#app'
import { computed, ref, watch } from 'vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import WorkbenchCancelModal from '~/components/organisms/WorkbenchCancelModal.vue'
import WorkbenchTasksPanel from '~/components/organisms/WorkbenchTasksPanel.vue'
import AdminAccess from '~/components/templates/AdminAccess.vue'
import FollowupTasks from '~/components/templates/FollowupTasks.vue'
import { useWorkbenchTasks } from '~/composables/workbench/useWorkbenchTasks'
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import type { AdminContext } from '~/lib/admin'
import { taskScope } from '~/lib/closeout'
import { scopedRpc, type ScopedRpc } from '~/lib/scoped-rpc'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import type { WorkTaskScope, WorkTaskState } from '~/lib/work-tasks'
import type { WorkAssigneeOption } from '../../../shared/generated/rust'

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

const draftStateItems = [
  selectItem('Offen', 'open'),
  selectItem('In Bearbeitung', 'doing'),
  selectItem('Erledigt', 'done'),
  selectItem('Abgebrochen', 'cancelled'),
]
const draftScopeItems = [selectItem('Betrieb', 'operations'), selectItem('Privat', 'private')]

function makeRpc(ctx: AdminContext | undefined, signal: AbortSignal): ScopedRpc | undefined {
  const client = ctx?.client ?? portal
  const activeSession = ctx?.session ?? session.value
  if (!client || !activeSession) return undefined
  const activePermissions = ctx?.permissions ?? permissions.value
  return (method, ...args) =>
    scopedRpc({ client, session: activeSession, permissions: activePermissions, signal }, method, ...args)
}

async function fetchAssignees(rpc: ScopedRpc): Promise<WorkAssigneeOption[]> {
  const result = await rpc('training_escalation_assignees')
  return Array.isArray(result) ? result : []
}

const sessionUserId = computed(() => session.value?.user.id)
const sessionUserLabel = computed(
  () =>
    (typeof session.value?.user.user_metadata?.display_name === 'string' &&
      session.value.user.user_metadata.display_name.trim()) ||
    session.value?.user.email ||
    'Ich selbst',
)

const {
  tasks,
  nextCursor,
  loadingTasks,
  busy,
  taskError,
  notice,
  actionError,
  search,
  stateFilter,
  onlyOverdue,
  selectedIds,
  selectedRows,
  visibleTasks,
  stateCounts,
  overdueCount,
  cancelConfirmTargets,
  editorOpen,
  editingTask,
  draftTitle,
  draftDescription,
  draftState,
  draftScope,
  draftDueDate,
  draftAssigneeId,
  assigneeItems,
  assigneesLoading,
  loadTasks,
  toggleSelect,
  selectAllVisible,
  clearSelection,
  requestTransition,
  executeBulkState,
  openCreateDialog,
  openEditDialog,
  submitTask,
  exportTasksCsv,
  exportTasksJson,
} = useWorkbenchTasks({
  allowedBase,
  hasDetailQuery,
  activeTab,
  sessionUserId,
  sessionUserLabel,
  makeRpc,
  fetchAssignees,
})

function confirmCancelTargets() {
  const targets = [...cancelConfirmTargets.value]
  cancelConfirmTargets.value = []
  void executeBulkState(targets, 'cancelled')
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
          <WorkbenchTasksPanel
            v-model:search="search"
            v-model:state-filter="stateFilter"
            v-model:only-overdue="onlyOverdue"
            :tasks-count="tasks.length"
            :visible-tasks="visibleTasks"
            :selected-ids="selectedIds"
            :selected-rows="selectedRows"
            :state-counts="stateCounts"
            :overdue-count="overdueCount"
            :has-more="Boolean(nextCursor)"
            :loading-tasks="loadingTasks"
            :busy="busy"
            :task-error="taskError"
            :notice="notice"
            :action-error="actionError"
            @reload="loadTasks(false, ctx)"
            @load-more="loadTasks(true, ctx)"
            @export-csv="exportTasksCsv"
            @export-json="exportTasksJson"
            @select-all="selectAllVisible"
            @clear-selection="clearSelection"
            @toggle-select="toggleSelect"
            @transition="requestTransition"
            @edit="openEditDialog"
          />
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
    <WorkbenchCancelModal
      :count="cancelConfirmTargets.length"
      :busy="busy"
      @cancel="cancelConfirmTargets = []"
      @confirm="confirmCancelTargets"
    />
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
