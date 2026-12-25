<script setup lang="ts">
import { dateTime } from '../../../shared/courses/dates'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import {
  isWorkTaskOverdue,
  WORK_TASK_STATE_COLORS,
  WORK_TASK_STATE_LABELS,
} from '~/composables/workbench/useWorkbenchTasks'
import { portalCardClass } from '~/lib/tones'
import type { WorkTaskItem, WorkTaskState } from '~/lib/work-tasks'

const search = defineModel<string>('search', { required: true })
const stateFilter = defineModel<'all' | WorkTaskState>('stateFilter', { required: true })
const onlyOverdue = defineModel<boolean>('onlyOverdue', { required: true })

defineProps<{
  tasksCount: number
  visibleTasks: readonly WorkTaskItem[]
  selectedIds: ReadonlySet<string>
  selectedRows: readonly WorkTaskItem[]
  stateCounts: { all: number; open: number; doing: number; done: number; cancelled: number }
  overdueCount: number
  hasMore: boolean
  loadingTasks: boolean
  busy: boolean
  taskError?: 'unavailable' | 'denied'
  notice: string
  actionError: string
}>()

const emit = defineEmits<{
  reload: []
  loadMore: []
  exportCsv: []
  exportJson: []
  selectAll: []
  clearSelection: []
  toggleSelect: [id: string]
  transition: [targets: WorkTaskItem[], nextState: WorkTaskState]
  edit: [row: WorkTaskItem]
}>()
</script>

<template>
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
        @click="emit('reload')"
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
        @click="emit('exportCsv')"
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
        @click="emit('exportJson')"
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
        @click="emit('selectAll')"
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
          @click="emit('transition', [...selectedRows], 'doing')"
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
          @click="emit('transition', [...selectedRows], 'done')"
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
          @click="emit('transition', [...selectedRows], 'open')"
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
          @click="emit('transition', [...selectedRows], 'cancelled')"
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
          @click="emit('clearSelection')"
        >
          Auswahl leeren
        </UButton>
      </template>
    </div>
    <UAlert v-if="notice" color="success" variant="subtle" role="status" :title="notice" />
    <UAlert v-if="actionError" color="error" variant="subtle" role="alert" :title="actionError" />
    <AsyncState v-if="taskError" :state="taskError" @retry="emit('reload')" />
    <AsyncState v-else-if="loadingTasks && !tasksCount" state="loading" />
    <AsyncState v-else-if="!visibleTasks.length" state="empty" message="Keine passenden Aufgaben gefunden." />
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
          @update:model-value="emit('toggleSelect', row.id)"
        />
        <div class="grid min-w-0 flex-1 gap-1">
          <div class="flex flex-wrap items-center gap-2">
            <h3 class="font-medium wrap-anywhere">{{ row.title }}</h3>
            <UBadge :color="WORK_TASK_STATE_COLORS[row.state]" variant="subtle">{{
              WORK_TASK_STATE_LABELS[row.state]
            }}</UBadge>
            <UBadge v-if="isWorkTaskOverdue(row)" color="error" variant="subtle">Überfällig</UBadge>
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
            @click="emit('edit', row)"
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
            @click="emit('transition', [row], 'cancelled')"
          >
            Abbrechen
          </UButton>
        </div>
      </article>
    </UCard>
    <UButton
      v-if="hasMore"
      type="button"
      color="neutral"
      variant="outline"
      class="justify-self-center rounded-full"
      :disabled="loadingTasks"
      @click="emit('loadMore')"
    >
      Weitere Aufgaben laden
    </UButton>
  </div>
</template>
