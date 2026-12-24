<script setup lang="ts">
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { dateTime } from '../../../shared/courses/dates'
import { adminFailure, type AdminContext } from '~/lib/admin'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { invalidateDomainQueries } from '~/lib/query-client'
import { portalCardClass } from '~/lib/tones'
import {
  readTask,
  updateTask,
  listFollowups,
  states,
  actions,
  type Task,
  type Followups,
} from '~/lib/closeout'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'

type ListFilter = 'all' | 'open' | 'doing' | 'overdue' | 'done'

const props = defineProps<{ ctx: AdminContext; taskId?: string; escalation: boolean }>()
const controller = new AbortController()
onScopeDispose(() => controller.abort())
const getCtx = (): AdminContext => ({
  ...props.ctx,
  signal: AbortSignal.any([controller.signal, props.ctx.signal]),
})

const task = shallowRef<Task>()
const page = shallowRef<Followups>()
const search = ref('')
const statusFilter = ref<ListFilter>('all')
const selectedIds = shallowRef<ReadonlySet<string>>(new Set())
const busy = ref(false)
const error = ref<'unavailable' | 'denied'>()
const notice = ref('')
const bulkError = ref('')

function isOverdue(row: Followups['items'][number]) {
  return (
    !!row.due_at && row.state !== 'done' && row.state !== 'cancelled' && Date.parse(row.due_at) < Date.now()
  )
}

const filterChips = computed<{ id: ListFilter; label: string; count: number }[]>(() => {
  const items = page.value?.items ?? []
  return [
    { id: 'all', label: 'Alle', count: items.length },
    { id: 'open', label: 'Offen', count: items.filter((row) => row.state === 'open').length },
    { id: 'doing', label: 'In Bearbeitung', count: items.filter((row) => row.state === 'doing').length },
    { id: 'overdue', label: 'Überfällig', count: items.filter((row) => isOverdue(row)).length },
    { id: 'done', label: 'Erledigt', count: items.filter((row) => row.state === 'done').length },
  ]
})

const visibleItems = computed(() => {
  const items = page.value?.items ?? []
  const text = search.value.trim().toLocaleLowerCase('de')
  return items.filter((row) => {
    if (statusFilter.value === 'open' && row.state !== 'open') return false
    if (statusFilter.value === 'doing' && row.state !== 'doing') return false
    if (statusFilter.value === 'done' && row.state !== 'done') return false
    if (statusFilter.value === 'overdue' && !isOverdue(row)) return false
    if (!text) return true
    return (
      row.title.toLocaleLowerCase('de').includes(text) ||
      row.course_title.toLocaleLowerCase('de').includes(text)
    )
  })
})

const selectedRows = computed(() => visibleItems.value.filter((row) => selectedIds.value.has(row.id)))
const allSelected = computed(
  () => visibleItems.value.length > 0 && visibleItems.value.every((row) => selectedIds.value.has(row.id)),
)

watch(visibleItems, (items) => {
  if (!selectedIds.value.size) return
  const valid = new Set(items.map((row) => row.id))
  const next = new Set([...selectedIds.value].filter((id) => valid.has(id)))
  if (next.size !== selectedIds.value.size) selectedIds.value = next
})

function toggleSelect(id: string) {
  const next = new Set(selectedIds.value)
  if (next.has(id)) next.delete(id)
  else next.add(id)
  selectedIds.value = next
}

function selectAll() {
  selectedIds.value = new Set(visibleItems.value.map((row) => row.id))
}

function clearSelection() {
  selectedIds.value = new Set()
}

function exportCsv() {
  const rows = selectedRows.value.length ? selectedRows.value : visibleItems.value
  if (!rows.length) return
  downloadCsv(
    'nachbereitung-aufgaben.csv',
    ['Titel', 'Kurs', 'Status', 'Fällig am', 'Zeitzone'],
    rows.map((row) => [
      row.title,
      row.course_title,
      states[row.state],
      row.due_at ? dateTime(row.due_at, 'de', row.time_zone) : '',
      row.time_zone,
    ]),
  )
}

function exportJson() {
  const rows = selectedRows.value.length ? selectedRows.value : visibleItems.value
  if (!rows.length) return
  saveBlob(
    new Blob([JSON.stringify(rows, null, 2)], { type: 'application/json;charset=utf-8' }),
    'nachbereitung-aufgaben.json',
  )
}

function stateColor(value: keyof typeof states) {
  if (value === 'done') return 'success'
  if (value === 'cancelled') return 'error'
  if (value === 'doing') return 'info'
  return 'warning'
}

async function load(more = false) {
  const ctx = getCtx()
  if (busy.value || ctx.signal.aborted) return
  busy.value = true
  error.value = undefined
  if (!more) {
    notice.value = ''
    bulkError.value = ''
  }
  try {
    if (props.taskId) task.value = await readTask(ctx, props.taskId, props.escalation)
    else {
      const next = await listFollowups(ctx, more ? (page.value?.next_cursor ?? null) : null)
      if (!ctx.signal.aborted) {
        page.value = more && page.value ? { ...next, items: [...page.value.items, ...next.items] } : next
      }
    }
  } catch (e) {
    if (!ctx.signal.aborted) error.value = adminFailure(e)
  } finally {
    busy.value = false
  }
}

async function change(state: keyof typeof actions) {
  const ctx = getCtx()
  if (!task.value || !props.taskId || busy.value) return
  busy.value = true
  try {
    task.value = await updateTask(ctx, props.taskId, props.escalation, task.value, state)
    invalidateDomainQueries('dashboard', 'workbench')
    notice.value = 'Status gespeichert.'
  } catch (e) {
    error.value = adminFailure(e)
  } finally {
    busy.value = false
  }
}

async function bulkChange(state: keyof typeof actions) {
  const ctx = getCtx()
  const targets = [...selectedRows.value]
  if (!targets.length || busy.value || !page.value) return
  busy.value = true
  notice.value = ''
  bulkError.value = ''
  let updated = 0
  let skipped = 0
  let failed = 0
  const updatedStates = new Map<string, Task['state']>()
  try {
    for (const row of targets) {
      if (ctx.signal.aborted) return
      try {
        const fresh = await readTask(ctx, row.id, props.escalation)
        if (!fresh.can_update || fresh.state === state) {
          skipped++
          updatedStates.set(row.id, fresh.state)
          continue
        }
        const saved = await updateTask(ctx, row.id, props.escalation, fresh, state)
        updatedStates.set(row.id, saved.state)
        updated++
      } catch {
        failed++
      }
    }
    if (updatedStates.size && page.value) {
      page.value = {
        ...page.value,
        items: page.value.items.map((item) => {
          const nextState = updatedStates.get(item.id)
          return nextState ? { ...item, state: nextState } : item
        }),
      }
    }
    if (updated) invalidateDomainQueries('dashboard', 'workbench')
    clearSelection()
    if (updated) {
      notice.value = `${updated} Aufgabe(n) aktualisiert${skipped ? ` (${skipped} übersprungen)` : ''}.`
    } else if (skipped && !failed) {
      notice.value = `${skipped} Aufgabe(n) übersprungen (keine Änderung oder keine Berechtigung).`
    }
    if (failed) bulkError.value = `${failed} Aufgabe(n) konnten nicht aktualisiert werden.`
  } finally {
    busy.value = false
  }
}

watch(
  () => [props.taskId, props.escalation] as const,
  () => {
    task.value = undefined
    page.value = undefined
    search.value = ''
    statusFilter.value = 'all'
    clearSelection()
    void load()
  },
  { immediate: true },
)
</script>
<template>
  <div class="space-y-4">
    <PageHeader
      :level="2"
      :accent="escalation ? 'pink' : 'mint'"
      :eyebrow="escalation ? 'Leitstand' : 'Kursabschluss'"
      :title="
        error ? 'Aufgabe' : (task?.title ?? (escalation ? 'Eskalation' : 'Nachbereitung zum Kursabschluss'))
      "
    >
      <template #actions>
        <UButton
          v-if="!taskId && visibleItems.length"
          type="button"
          color="neutral"
          variant="outline"
          icon="i-lucide-download"
          class="rounded-full"
          :disabled="busy"
          @click="exportCsv"
        >
          {{ selectedRows.length ? `Auswahl als CSV (${selectedRows.length})` : 'CSV exportieren' }}
        </UButton>
        <UButton
          v-if="!taskId && visibleItems.length"
          type="button"
          color="neutral"
          variant="outline"
          icon="i-lucide-download"
          class="rounded-full"
          :disabled="busy"
          @click="exportJson"
        >
          JSON
        </UButton>
        <UButton
          v-if="taskId"
          :to="escalation ? '/control-center' : '/workbench'"
          color="neutral"
          variant="outline"
          icon="i-lucide-arrow-left"
          class="rounded-full"
        >
          {{ escalation ? 'Zur Leitstelle' : 'Zur Aufgabenliste' }}
        </UButton>
      </template>
    </PageHeader>
    <AsyncState v-if="error" :state="error" @retry="load()" />
    <UCard
      v-else-if="task"
      :class="[portalCardClass({ accent: escalation ? 'pink' : 'mint' }), 'rounded-2xl text-sm']"
      :ui="{ body: 'grid gap-3 p-5' }"
    >
      <div class="flex flex-wrap items-center gap-2">
        <UBadge :color="stateColor(task.state)" variant="soft">{{ states[task.state] }}</UBadge>
        <span v-if="task.due_at" class="text-xs text-muted-foreground tabular-nums">
          Fällig am {{ dateTime(task.due_at, 'de', task.time_zone) }}
        </span>
      </div>
      <p v-if="task.description" class="leading-relaxed whitespace-pre-wrap wrap-anywhere">
        {{ task.description }}
      </p>
      <UButton
        :to="
          escalation
            ? '/courses?run=' + task.course_run_id
            : '/courses/' + task.course_run_id + '/workspace#course-closeout'
        "
        color="neutral"
        variant="outline"
        size="sm"
        class="justify-self-start rounded-full border-calendar-peach/55 bg-calendar-peach/10 text-calendar-peach hover:border-calendar-peach hover:bg-calendar-peach/20"
      >
        {{ escalation ? 'Zum Kurs' : 'Zum Kursabschluss' }}
      </UButton>
      <UAlert v-if="notice" color="success" variant="soft" role="status" :title="notice" />
      <div v-if="task.can_update" class="flex flex-wrap gap-2">
        <template v-for="(label, key) in actions" :key="key">
          <UButton
            v-if="task.state !== key"
            :disabled="busy"
            :color="key === 'done' ? 'primary' : 'neutral'"
            :variant="key === 'done' ? 'solid' : 'outline'"
            class="rounded-full"
            @click="change(key)"
          >
            {{ label }}
          </UButton>
        </template>
      </div>
    </UCard>
    <template v-else-if="page">
      <div v-if="page.items.length" class="space-y-3">
        <SearchField
          v-model="search"
          label="Aufgaben suchen"
          placeholder="Aufgabe oder Kurs suchen"
          maxlength="200"
        />
        <div role="group" aria-label="Aufgaben filtern" class="flex flex-wrap items-center gap-2">
          <UButton
            v-for="chip in filterChips"
            :key="chip.id"
            type="button"
            size="sm"
            :color="statusFilter === chip.id ? 'primary' : 'neutral'"
            :variant="statusFilter === chip.id ? 'soft' : 'outline'"
            :class="['rounded-full', statusFilter === chip.id && 'ring-1 ring-inset ring-primary/25']"
            :aria-pressed="statusFilter === chip.id"
            @click="statusFilter = chip.id"
          >
            {{ chip.label }}
            <span class="text-xs opacity-75 tabular-nums">{{ chip.count }}</span>
          </UButton>
        </div>
        <div v-if="visibleItems.length" class="flex flex-wrap items-center gap-2">
          <UButton
            v-if="!allSelected"
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            class="rounded-full"
            :disabled="busy"
            @click="selectAll"
          >
            Alle auswählen
          </UButton>
          <template v-if="selectedRows.length">
            <span class="text-sm text-muted-foreground tabular-nums"
              >{{ selectedRows.length }} ausgewählt</span
            >
            <UButton
              type="button"
              color="neutral"
              variant="outline"
              size="sm"
              class="rounded-full"
              :disabled="busy"
              @click="bulkChange('doing')"
            >
              In Bearbeitung nehmen
            </UButton>
            <UButton
              type="button"
              color="primary"
              variant="solid"
              size="sm"
              class="rounded-full"
              :disabled="busy"
              @click="bulkChange('done')"
            >
              Als erledigt markieren
            </UButton>
            <UButton
              type="button"
              color="neutral"
              variant="outline"
              size="sm"
              class="rounded-full"
              :disabled="busy"
              @click="bulkChange('open')"
            >
              Wieder öffnen
            </UButton>
            <UButton
              type="button"
              color="neutral"
              variant="ghost"
              size="sm"
              class="rounded-full"
              :disabled="busy"
              @click="clearSelection"
            >
              Auswahl leeren
            </UButton>
          </template>
        </div>
      </div>
      <UAlert v-if="notice" color="success" variant="soft" role="status" :title="notice" />
      <UAlert v-if="bulkError" color="error" variant="soft" role="alert" :title="bulkError" />
      <AsyncState
        v-if="!visibleItems.length"
        state="empty"
        :message="
          page.items.length
            ? 'Keine Aufgaben für diesen Filter.'
            : 'Keine offenen Aufgaben zum Kursabschluss.'
        "
      />
      <UCard
        v-else
        :class="[portalCardClass({ accent: escalation ? 'pink' : 'mint' }), 'overflow-hidden rounded-2xl']"
        :ui="{ body: 'divide-y divide-hairline/80 p-0' }"
      >
        <div
          v-for="row in visibleItems"
          :key="row.id"
          class="list-row-virtual flex items-center gap-2 px-4 transition-colors hover:bg-surface-muted/60"
        >
          <UCheckbox
            class="shrink-0"
            :model-value="selectedIds.has(row.id)"
            :disabled="busy"
            :aria-label="'Aufgabe auswählen: ' + row.title"
            @update:model-value="toggleSelect(row.id)"
          />
          <NuxtLink
            :to="{ path: '/workbench', query: { task: row.id } }"
            class="flex min-w-0 flex-1 flex-wrap items-start justify-between gap-3 py-4 text-sm wrap-anywhere"
          >
            <div class="grid min-w-0 gap-1">
              <strong class="font-medium">{{ row.title }}</strong>
              <span class="text-xs text-muted-foreground">{{ row.course_title }}</span>
            </div>
            <div class="flex flex-col items-start gap-1 sm:items-end">
              <div class="flex flex-wrap items-center gap-1.5">
                <UBadge v-if="isOverdue(row)" color="error" variant="soft">Überfällig</UBadge>
                <UBadge :color="stateColor(row.state)" variant="soft">{{ states[row.state] }}</UBadge>
              </div>
              <span v-if="row.due_at" class="text-xs text-muted-foreground tabular-nums">
                Fällig am {{ dateTime(row.due_at, 'de', row.time_zone) }}
              </span>
            </div>
          </NuxtLink>
        </div>
      </UCard>
      <InfiniteSentinel v-if="page.next_cursor && !busy && !error" @visible="load(true)" />
    </template>
    <AsyncState v-else state="loading" />
  </div>
</template>
