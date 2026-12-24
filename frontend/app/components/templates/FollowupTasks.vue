<script setup lang="ts">
import { ArrowLeft, Download } from 'lucide-vue-next'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { dateTime } from '../../../shared/courses/dates'
import { adminFailure, type AdminContext } from '~/lib/admin'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { invalidateDomainQueries } from '~/lib/query-client'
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
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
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

function stateVariant(value: keyof typeof states) {
  if (value === 'done') return 'success'
  if (value === 'cancelled') return 'destructive'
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
        <Button
          v-if="!taskId && visibleItems.length"
          type="button"
          variant="outline"
          shape="pill"
          :disabled="busy"
          @click="exportCsv"
        >
          <Download aria-hidden="true" />
          {{ selectedRows.length ? `Auswahl als CSV (${selectedRows.length})` : 'CSV exportieren' }}
        </Button>
        <Button
          v-if="!taskId && visibleItems.length"
          type="button"
          variant="outline"
          shape="pill"
          :disabled="busy"
          @click="exportJson"
        >
          <Download aria-hidden="true" />
          JSON
        </Button>
        <Button v-if="taskId" as-child variant="outline" shape="pill">
          <NuxtLink :to="escalation ? '/control-center' : '/workbench'">
            <ArrowLeft aria-hidden="true" />{{ escalation ? 'Zur Leitstelle' : 'Zur Aufgabenliste' }}
          </NuxtLink>
        </Button>
      </template>
    </PageHeader>
    <AsyncState v-if="error" :state="error" @retry="load()" />
    <Card v-else-if="task" :accent="escalation ? 'pink' : 'mint'" class="grid gap-3 rounded-2xl p-5 text-sm">
      <div class="flex flex-wrap items-center gap-2">
        <Badge :variant="stateVariant(task.state)">{{ states[task.state] }}</Badge>
        <span v-if="task.due_at" class="text-xs text-muted-foreground tabular-nums">
          Fällig am {{ dateTime(task.due_at, 'de', task.time_zone) }}
        </span>
      </div>
      <p v-if="task.description" class="leading-relaxed whitespace-pre-wrap wrap-anywhere">
        {{ task.description }}
      </p>
      <Button as-child variant="accent" shape="pill" size="sm" class="justify-self-start">
        <NuxtLink
          :to="
            escalation
              ? '/courses?run=' + task.course_run_id
              : '/courses/' + task.course_run_id + '/workspace#course-closeout'
          "
          >{{ escalation ? 'Zum Kurs' : 'Zum Kursabschluss' }}</NuxtLink
        >
      </Button>
      <Alert v-if="notice" tone="success">{{ notice }}</Alert>
      <div v-if="task.can_update" class="flex flex-wrap gap-2">
        <template v-for="(label, key) in actions" :key="key">
          <Button
            v-if="task.state !== key"
            :disabled="busy"
            :variant="key === 'done' ? 'default' : 'outline'"
            shape="pill"
            @click="change(key)"
            >{{ label }}</Button
          >
        </template>
      </div>
    </Card>
    <template v-else-if="page">
      <div v-if="page.items.length" class="space-y-3">
        <SearchField
          v-model="search"
          label="Aufgaben suchen"
          placeholder="Aufgabe oder Kurs suchen"
          maxlength="200"
        />
        <div role="group" aria-label="Aufgaben filtern" class="flex flex-wrap items-center gap-2">
          <Button
            v-for="chip in filterChips"
            :key="chip.id"
            type="button"
            size="sm"
            shape="pill"
            :variant="statusFilter === chip.id ? 'tinted' : 'outline'"
            :aria-pressed="statusFilter === chip.id"
            @click="statusFilter = chip.id"
          >
            {{ chip.label }}
            <span class="text-xs opacity-75 tabular-nums">{{ chip.count }}</span>
          </Button>
        </div>
        <div v-if="visibleItems.length" class="flex flex-wrap items-center gap-2">
          <Button
            v-if="!allSelected"
            type="button"
            variant="outline"
            size="sm"
            shape="pill"
            :disabled="busy"
            @click="selectAll"
            >Alle auswählen</Button
          >
          <template v-if="selectedRows.length">
            <span class="text-sm text-muted-foreground tabular-nums"
              >{{ selectedRows.length }} ausgewählt</span
            >
            <Button
              type="button"
              variant="outline"
              size="sm"
              shape="pill"
              :disabled="busy"
              @click="bulkChange('doing')"
              >In Bearbeitung nehmen</Button
            >
            <Button type="button" size="sm" shape="pill" :disabled="busy" @click="bulkChange('done')"
              >Als erledigt markieren</Button
            >
            <Button
              type="button"
              variant="outline"
              size="sm"
              shape="pill"
              :disabled="busy"
              @click="bulkChange('open')"
              >Wieder öffnen</Button
            >
            <Button
              type="button"
              variant="ghost"
              size="sm"
              shape="pill"
              :disabled="busy"
              @click="clearSelection"
              >Auswahl leeren</Button
            >
          </template>
        </div>
      </div>
      <Alert v-if="notice" tone="success">{{ notice }}</Alert>
      <Alert v-if="bulkError" tone="destructive">{{ bulkError }}</Alert>
      <AsyncState
        v-if="!visibleItems.length"
        state="empty"
        :message="
          page.items.length
            ? 'Keine Aufgaben für diesen Filter.'
            : 'Keine offenen Aufgaben zum Kursabschluss.'
        "
      />
      <Card
        v-else
        :accent="escalation ? 'pink' : 'mint'"
        class="divide-y divide-hairline/80 overflow-hidden rounded-2xl p-0"
      >
        <div
          v-for="row in visibleItems"
          :key="row.id"
          class="list-row-virtual flex items-center gap-2 px-4 transition-colors hover:bg-surface-muted/60"
        >
          <Checkbox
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
                <Badge v-if="isOverdue(row)" variant="destructive">Überfällig</Badge>
                <Badge :variant="stateVariant(row.state)">{{ states[row.state] }}</Badge>
              </div>
              <span v-if="row.due_at" class="text-xs text-muted-foreground tabular-nums">
                Fällig am {{ dateTime(row.due_at, 'de', row.time_zone) }}
              </span>
            </div>
          </NuxtLink>
        </div>
      </Card>
      <InfiniteSentinel v-if="page.next_cursor && !busy && !error" @visible="load(true)" />
    </template>
    <AsyncState v-else state="loading" />
  </div>
</template>
