<script setup lang="ts">
import Disclosure from '~/components/ui/Disclosure.vue'
import { useRoute, useRouter } from '#app'
import { computed, ref, shallowRef, watch, onScopeDispose } from 'vue'
import { adminFailure } from '~/lib/admin'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { formatDateTimeDe } from '~/lib/format-cache'
import { scopedRpc } from '~/lib/scoped-rpc'
import {
  categories,
  priorities,
  states,
  transitions,
  inbox,
  type Desk,
  type Cursor,
  type Inbox,
} from '~/lib/support'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Select from '~/components/ui/Select.vue'
import Textarea from '~/components/ui/Textarea.vue'
import Card from '~/components/ui/Card.vue'
import Badge from '~/components/ui/Badge.vue'
import Tabs from '~/components/ui/Tabs.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ ctx: Desk; base: string }>()
const route = useRoute()
const router = useRouter()
const queues = [
  { value: 'active', label: 'Aktiv' },
  { value: 'waiting_for_user', label: 'Rückmeldung ausstehend' },
  { value: 'finished', label: 'Abgeschlossen' },
  { value: 'all', label: 'Alle Tickets' },
] as const
const priorityRank: Record<keyof typeof priorities, number> = {
  urgent: 4,
  high: 3,
  normal: 2,
  low: 1,
}
const choices: Record<string, string> = props.ctx.staff
  ? { active: 'Aktiv', finished: 'Abgeschlossen', ...states }
  : states
const initialSearch = typeof route.query.q === 'string' ? route.query.q.slice(0, 200) : ''
const initialStatus =
  typeof route.query.status === 'string' &&
  (route.query.status === '' || Object.hasOwn(choices, route.query.status))
    ? route.query.status
    : props.ctx.staff
      ? 'active'
      : ''
const draft = ref({ search: initialSearch, status: initialStatus })
const applied = ref({ search: initialSearch, status: initialStatus })
const categoryFilter = ref('')
const priorityFilter = ref('')
const assigneeFilter = ref('')
const sortBy = ref<'updated' | 'priority' | 'title'>('updated')
const stack = shallowRef<NonNullable<Cursor>[]>([])
const data = shallowRef<Inbox>()
const selectedIds = shallowRef<ReadonlySet<string>>(new Set())
const error = ref<'unavailable' | 'denied'>()
const busy = ref(false)
const bulkBusy = ref(false)
const bulkMessage = ref('')
const bulkError = ref('')
const bulkMode = ref<'status' | 'priority' | 'assign' | 'reopen' | 'delete'>()
const bulkStatus = ref<keyof typeof states>('in_progress')
const bulkPriority = ref<keyof typeof priorities>('normal')
const bulkAssignee = ref('')
const bulkReason = ref('')
const bulkConfirmDelete = ref(false)
const requestKeys = new Map<string, string>()
const scopeCtrl = new AbortController()
let activeRequest: AbortController | undefined
let run = 0
let timer: ReturnType<typeof setTimeout> | undefined
onScopeDispose(() => {
  clearTimeout(timer)
  activeRequest?.abort()
  scopeCtrl.abort()
})
const canBulkManage = computed(
  () => props.ctx.staff && props.ctx.permissions.includes('support.manage') && props.ctx.context.can_manage,
)
const assigneeOptions = computed(() => {
  const names = new Set<string>()
  for (const item of data.value?.items ?? []) {
    if (item.assigned_name) names.add(item.assigned_name)
  }
  return [...names].sort((a, b) => a.localeCompare(b, 'de'))
})
const visibleItems = computed(() => {
  const items = data.value?.items ?? []
  const filteredRows = items.filter((item) => {
    if (categoryFilter.value && item.category !== categoryFilter.value) return false
    if (priorityFilter.value && item.priority !== priorityFilter.value) return false
    if (assigneeFilter.value === '__unassigned__' && item.assigned_name) return false
    if (
      assigneeFilter.value &&
      assigneeFilter.value !== '__unassigned__' &&
      item.assigned_name !== assigneeFilter.value
    ) {
      return false
    }
    return true
  })
  const sorted = [...filteredRows]
  if (sortBy.value === 'priority') {
    sorted.sort(
      (a, b) =>
        priorityRank[b.priority] - priorityRank[a.priority] ||
        Date.parse(b.updated_at) - Date.parse(a.updated_at),
    )
  } else if (sortBy.value === 'title') {
    sorted.sort((a, b) => a.title.localeCompare(b.title, 'de'))
  } else {
    sorted.sort((a, b) => Date.parse(b.updated_at) - Date.parse(a.updated_at))
  }
  return sorted
})
const selectedRows = computed(() => visibleItems.value.filter((item) => selectedIds.value.has(item.id)))
const allSelected = computed(
  () => !!visibleItems.value.length && visibleItems.value.every((item) => selectedIds.value.has(item.id)),
)
const eligibleStatusRows = computed(() =>
  selectedRows.value.filter((item) => transitions[item.status].includes(bulkStatus.value)),
)
const eligibleReopenRows = computed(() =>
  selectedRows.value.filter((item) => item.status === 'resolved' || item.status === 'closed'),
)
watch([categoryFilter, priorityFilter, assigneeFilter], () => {
  const valid = new Set(visibleItems.value.map((item) => item.id))
  const next = new Set([...selectedIds.value].filter((id) => valid.has(id)))
  if (next.size !== selectedIds.value.size) selectedIds.value = next
})
function clearSelection() {
  selectedIds.value = new Set()
}
function toggleSelect(id: string) {
  const next = new Set(selectedIds.value)
  if (next.has(id)) next.delete(id)
  else next.add(id)
  selectedIds.value = next
}
function selectAll() {
  selectedIds.value = new Set(visibleItems.value.map((item) => item.id))
}
function exportCsv() {
  const targets = selectedRows.value.length ? selectedRows.value : visibleItems.value
  if (!targets.length) return
  downloadCsv(
    'support-tickets.csv',
    [
      'ID',
      'Titel',
      'Antragstellende Person',
      'Kategorie',
      'Priorität',
      'Status',
      'Zugewiesen an',
      'Version',
      'Aktualisiert am',
    ],
    targets.map((item) => [
      item.id,
      item.title,
      item.requester_name,
      categories[item.category],
      priorities[item.priority],
      states[item.status],
      item.assigned_name ?? '',
      item.version,
      item.updated_at,
    ]),
  )
}
function exportJson() {
  const targets = selectedRows.value.length ? selectedRows.value : visibleItems.value
  if (!targets.length) return
  const payload = targets.map((item) => ({
    id: item.id,
    title: item.title,
    requester_name: item.requester_name,
    category: item.category,
    category_label: categories[item.category],
    priority: item.priority,
    priority_label: priorities[item.priority],
    status: item.status,
    status_label: states[item.status],
    assigned_name: item.assigned_name ?? null,
    version: item.version,
    updated_at: item.updated_at,
  }))
  saveBlob(
    new Blob([JSON.stringify(payload, null, 2)], { type: 'application/json;charset=utf-8' }),
    'support-tickets.json',
  )
}
function openBulk(mode: 'status' | 'priority' | 'assign' | 'reopen' | 'delete') {
  bulkError.value = ''
  bulkMessage.value = ''
  bulkReason.value = ''
  bulkAssignee.value = ''
  bulkConfirmDelete.value = false
  bulkMode.value = mode
}
async function confirmBulk() {
  const mode = bulkMode.value
  if (!mode || !canBulkManage.value || bulkBusy.value || !selectedRows.value.length) return
  const reason = bulkReason.value.trim()
  if (mode === 'status' && (!reason || !eligibleStatusRows.value.length)) return
  if (mode === 'reopen' && (!reason || !eligibleReopenRows.value.length)) return
  if (mode === 'delete' && (reason.length < 5 || !bulkConfirmDelete.value)) return
  const targets =
    mode === 'status'
      ? [...eligibleStatusRows.value]
      : mode === 'reopen'
        ? [...eligibleReopenRows.value]
        : [...selectedRows.value]
  const skipped = selectedRows.value.length - targets.length
  const resetToFirstPage =
    mode === 'delete' ||
    (mode === 'status' && (bulkStatus.value === 'resolved' || bulkStatus.value === 'closed'))
  const signal = AbortSignal.any([scopeCtrl.signal, props.ctx.signal])
  bulkMode.value = undefined
  bulkBusy.value = true
  bulkError.value = ''
  bulkMessage.value = ''
  let done = 0
  let failed = 0
  try {
    for (const row of targets) {
      if (signal.aborted) return
      const payload: Record<string, string> =
        mode === 'priority'
          ? { priority: bulkPriority.value }
          : mode === 'assign'
            ? { user_id: bulkAssignee.value }
            : mode === 'reopen'
              ? { status: 'open', reason }
              : mode === 'status'
                ? { status: bulkStatus.value, reason }
                : { reason }
      const signature = JSON.stringify([row.id, row.version, mode, payload])
      const reqId = requestKeys.get(signature) ?? crypto.randomUUID()
      requestKeys.set(signature, reqId)
      try {
        const result = await scopedRpc({ ...props.ctx, signal }, 'update_support_ticket', {
          p_ticket_id: row.id,
          p_expected_version: row.version,
          p_request_id: reqId,
          p_action: mode,
          p_payload: payload,
        })
        if (result === row.id) done++
        else failed++
      } catch {
        failed++
      }
    }
    if (signal.aborted) return
    clearSelection()
    await load(resetToFirstPage ? [] : stack.value)
    if (done) {
      const suffix = skipped ? ` (${skipped} übersprungen)` : ''
      bulkMessage.value =
        mode === 'delete'
          ? `${done} Ticket(s) gelöscht${suffix}.`
          : mode === 'reopen'
            ? `${done} Ticket(s) erneut geöffnet${suffix}.`
            : mode === 'assign'
              ? `${done} Ticket(s) zugewiesen${suffix}.`
              : `${done} Ticket(s) aktualisiert${suffix}.`
    }
    if (failed) bulkError.value = `${failed} Ticket(s) konnten nicht aktualisiert werden.`
  } finally {
    if (!signal.aborted) bulkBusy.value = false
  }
}
async function load(cursors = stack.value) {
  activeRequest?.abort()
  const requestCtrl = new AbortController()
  activeRequest = requestCtrl
  const id = ++run
  busy.value = true
  error.value = undefined
  const signal = AbortSignal.any([scopeCtrl.signal, props.ctx.signal, requestCtrl.signal])
  try {
    const { search, status } = applied.value
    const result = await inbox({ ...props.ctx, signal }, search, status, cursors.at(-1) ?? null)
    if (signal.aborted || id !== run) return
    data.value = result
    stack.value = cursors
    const valid = new Set(result.items.map((item) => item.id))
    const remaining = new Set([...selectedIds.value].filter((key) => valid.has(key)))
    if (remaining.size !== selectedIds.value.size) selectedIds.value = remaining
  } catch (cause) {
    if (!signal.aborted && id === run) {
      data.value = undefined
      clearSelection()
      error.value = adminFailure(cause)
    }
  } finally {
    if (id === run) busy.value = false
  }
}
void load()
function apply() {
  clearTimeout(timer)
  const search = draft.value.search.trim()
  const status = draft.value.status
  if (search === applied.value.search && status === applied.value.status) return
  applied.value = { search, status }
  clearSelection()
  void router.replace({
    path: props.base,
    query: { q: applied.value.search || undefined, status: applied.value.status },
  })
  void load([])
}
// Filters apply instantly: status changes at once, typing settles after a short pause.
watch(
  () => draft.value.status,
  () => apply(),
)
watch(
  () => draft.value.search,
  () => {
    clearTimeout(timer)
    timer = setTimeout(apply, 250)
  },
)
function reset() {
  categoryFilter.value = ''
  priorityFilter.value = ''
  assigneeFilter.value = ''
  draft.value = { search: '', status: '' }
}
const queue = computed({
  get: () => {
    const status = draft.value.status
    if (!status) return 'all'
    if (status === 'open' || status === 'in_progress' || status === 'active') return 'active'
    if (status === 'waiting_for_user') return 'waiting_for_user'
    if (status === 'resolved' || status === 'closed' || status === 'finished') return 'finished'
    return 'all'
  },
  set: (value: string | undefined) => {
    draft.value.status = !value || value === 'all' ? '' : value
  },
})
const hasClientFilters = computed(() =>
  Boolean(categoryFilter.value || priorityFilter.value || assigneeFilter.value),
)
const filtered = computed(
  () => Boolean(applied.value.search) || Boolean(applied.value.status) || hasClientFilters.value,
)
const empty = computed(() => {
  const { search, status } = applied.value
  if (hasClientFilters.value && data.value?.items.length)
    return 'Keine Tickets auf dieser Seite entsprechen den Zusatzfiltern.'
  if (search)
    return `Keine Tickets zu „${search}“ gefunden. Prüfe die Schreibweise oder wähle einen anderen Status.`
  if (status === 'active') return 'Keine aktiven Tickets – das Team ist auf dem neuesten Stand.'
  if (status === 'waiting_for_user') return 'Aktuell wartet kein Ticket auf eine Rückmeldung.'
  if (status === 'finished') return 'Noch keine abgeschlossenen Tickets.'
  if (status) return `Keine Tickets mit dem Status „${choices[status]}“.`
  return 'Es gibt noch keine Tickets.'
})
function statusVariant(state: keyof typeof states) {
  if (state === 'resolved') return 'success'
  if (state === 'closed') return 'secondary'
  if (state === 'waiting_for_user') return 'warning'
  if (state === 'in_progress') return 'info'
  return 'default'
}
</script>
<template>
  <Disclosure
    v-if="ctx.staff && ctx.context.report.length"
    trigger-class="font-medium"
    label="Auswertung nach Kategorie"
  >
    <ul class="grid gap-1 py-2 text-sm">
      <li v-for="row in ctx.context.report" :key="row.category">
        {{ categories[row.category] }} · {{ row.outstanding }} von {{ row.total }} offen
        <span v-if="row.resolution_hours !== null"
          >· Ø {{ row.resolution_hours }} Stunden bis zur Lösung</span
        >
      </li>
    </ul>
  </Disclosure>
  <Card accent="pink" class="rounded-2xl p-4">
    <form class="grid min-w-0 gap-3" role="search" aria-label="Tickets filtern" @submit.prevent="apply">
      <Tabs
        v-if="ctx.staff"
        v-model="queue"
        label="Ticket-Warteschlange"
        :items="queues"
        list-class="w-full sm:w-auto"
      />
      <div class="grid min-w-0 gap-2 sm:grid-cols-2 lg:grid-cols-3">
        <SearchField
          v-model="draft.search"
          label="Tickets suchen"
          maxlength="200"
          placeholder="Tickets suchen"
        />
        <Select v-model="draft.status" :class="ctx.staff ? 'hidden sm:block' : undefined" aria-label="Status"
          ><option value="">Alle Status</option>
          <option v-for="(label, key) in choices" :key="key" :value="key">{{ label }}</option></Select
        >
        <Select v-model="categoryFilter" aria-label="Kategorie filtern">
          <option value="">Alle Kategorien</option>
          <option v-for="(label, key) in categories" :key="key" :value="key">{{ label }}</option>
        </Select>
        <Select v-model="priorityFilter" aria-label="Priorität filtern">
          <option value="">Alle Prioritäten</option>
          <option v-for="(label, key) in priorities" :key="key" :value="key">{{ label }}</option>
        </Select>
        <Select v-if="ctx.staff" v-model="assigneeFilter" aria-label="Zuweisung filtern">
          <option value="">Alle Zuständigen</option>
          <option value="__unassigned__">Nicht zugewiesen</option>
          <option v-for="name in assigneeOptions" :key="name" :value="name">{{ name }}</option>
        </Select>
        <Select v-model="sortBy" aria-label="Sortierung">
          <option value="updated">Zuletzt aktualisiert</option>
          <option value="priority">Priorität (höchste zuerst)</option>
          <option value="title">Titel (A–Z)</option>
        </Select>
        <Button
          v-if="filtered"
          type="button"
          variant="ghost"
          shape="pill"
          class="justify-self-start"
          :disabled="busy || bulkBusy"
          @click="reset"
        >
          Filter zurücksetzen
        </Button>
      </div>
    </form>
    <div v-if="visibleItems.length" class="mt-3 flex flex-wrap items-center gap-2">
      <Button variant="outline" size="sm" shape="pill" :disabled="bulkBusy" @click="exportCsv">{{
        selectedIds.size ? `Auswahl als CSV (${selectedIds.size})` : 'CSV-Export'
      }}</Button>
      <Button variant="outline" size="sm" shape="pill" :disabled="bulkBusy" @click="exportJson">{{
        selectedIds.size ? `Auswahl als JSON (${selectedIds.size})` : 'JSON-Export'
      }}</Button>
      <template v-if="canBulkManage">
        <Button
          v-if="!allSelected"
          variant="outline"
          size="sm"
          shape="pill"
          :disabled="bulkBusy"
          @click="selectAll"
          >Alle auswählen</Button
        >
        <template v-if="selectedIds.size">
          <span class="text-sm text-muted-foreground tabular-nums">{{ selectedIds.size }} ausgewählt</span>
          <Button variant="outline" size="sm" shape="pill" :disabled="bulkBusy" @click="openBulk('status')"
            >Status ändern</Button
          >
          <Button variant="outline" size="sm" shape="pill" :disabled="bulkBusy" @click="openBulk('priority')"
            >Priorität ändern</Button
          >
          <Button variant="outline" size="sm" shape="pill" :disabled="bulkBusy" @click="openBulk('assign')"
            >Zuweisen</Button
          >
          <Button
            v-if="eligibleReopenRows.length"
            variant="outline"
            size="sm"
            shape="pill"
            :disabled="bulkBusy"
            @click="openBulk('reopen')"
            >Erneut öffnen</Button
          >
          <Button
            variant="destructive"
            size="sm"
            shape="pill"
            :disabled="bulkBusy"
            @click="openBulk('delete')"
            >Löschen</Button
          >
          <Button variant="ghost" size="sm" shape="pill" :disabled="bulkBusy" @click="clearSelection"
            >Auswahl leeren</Button
          >
        </template>
      </template>
    </div>
  </Card>
  <Alert v-if="bulkMessage" tone="success">{{ bulkMessage }}</Alert>
  <Alert v-if="bulkError" tone="destructive">{{ bulkError }}</Alert>
  <AsyncState v-if="error" :state="error" @retry="load()" />
  <AsyncState v-else-if="!data" state="loading" />
  <div v-else-if="!visibleItems.length" class="grid justify-items-center gap-2">
    <AsyncState state="empty" :message="empty" />
    <Button v-if="filtered" variant="outline" shape="pill" @click="reset">Filter zurücksetzen</Button>
  </div>
  <Card
    v-else
    accent="pink"
    class="min-w-0 overflow-hidden rounded-2xl p-0 transition-opacity"
    :class="{ 'opacity-60': busy || bulkBusy }"
    :aria-busy="busy || bulkBusy"
    ><ul class="divide-y divide-hairline/80">
      <li v-for="item in visibleItems" :key="item.id" class="list-row-virtual flex items-center">
        <Checkbox
          v-if="canBulkManage"
          :model-value="selectedIds.has(item.id)"
          :disabled="bulkBusy"
          :aria-label="'Ticket auswählen: ' + item.title"
          class="ms-4 shrink-0"
          @update:model-value="toggleSelect(item.id)"
        />
        <Button
          as-child
          variant="ghost"
          class="h-auto min-w-0 flex-1 justify-start rounded-none p-4 text-left whitespace-normal"
        >
          <NuxtLink
            :to="{
              path: base + '/' + item.id,
              query: { q: applied.search || undefined, status: applied.status },
            }"
          >
            <span class="grid min-w-0 flex-1 gap-1 wrap-anywhere"
              ><strong class="font-display">{{ item.title }}</strong>
              <span class="text-xs font-normal text-muted-foreground tabular-nums"
                >{{ item.requester_name }} · {{ categories[item.category] }} ·
                {{ priorities[item.priority] }} · {{ formatDateTimeDe(item.updated_at) }}</span
              >
              <span v-if="ctx.staff && item.assigned_name" class="text-sm">{{
                item.assigned_name
              }}</span> </span
            ><Badge :variant="statusVariant(item.status)">{{ states[item.status] }}</Badge>
          </NuxtLink></Button
        >
      </li>
    </ul></Card
  >
  <div v-if="data" class="flex flex-wrap items-center gap-2">
    <Button
      variant="outline"
      shape="pill"
      :disabled="!stack.length || busy || bulkBusy"
      @click="load(stack.slice(0, -1))"
      >Zurück</Button
    >
    <Button variant="tinted" shape="pill" :disabled="busy || bulkBusy" @click="load()">Aktualisieren</Button>
    <Button
      variant="outline"
      shape="pill"
      :disabled="!data.next_cursor || busy || bulkBusy"
      @click="data.next_cursor && load([...stack, data.next_cursor])"
      >Weiter</Button
    >
  </div>
  <Dialog
    :open="!!bulkMode"
    :title="
      bulkMode === 'status'
        ? 'Status für Auswahl ändern'
        : bulkMode === 'priority'
          ? 'Priorität für Auswahl ändern'
          : bulkMode === 'assign'
            ? 'Auswahl zuweisen'
            : bulkMode === 'reopen'
              ? 'Ausgewählte Tickets erneut öffnen'
              : 'Ausgewählte Tickets löschen?'
    "
    :description="selectedRows.length + ' Ticket(s) ausgewählt.'"
    @update:open="(value: boolean) => !value && (bulkMode = undefined)"
  >
    <div v-if="bulkMode === 'priority'" class="grid gap-3 text-sm">
      <label class="grid gap-1">
        Neue Priorität
        <Select v-model="bulkPriority" :disabled="bulkBusy">
          <option v-for="(label, key) in priorities" :key="key" :value="key">{{ label }}</option>
        </Select>
      </label>
    </div>
    <div v-else-if="bulkMode === 'assign'" class="grid gap-3 text-sm">
      <label class="grid gap-1">
        Zuständige Person
        <Select v-model="bulkAssignee" :disabled="bulkBusy">
          <option value="">Nicht zugewiesen</option>
          <option v-for="member in ctx.context.staff" :key="member.id" :value="member.id">
            {{ member.name }}
          </option>
        </Select>
      </label>
    </div>
    <div v-else-if="bulkMode === 'reopen'" class="grid gap-3 text-sm">
      <p class="text-xs text-muted-foreground">
        {{ eligibleReopenRows.length }} von {{ selectedRows.length }} Ticket(s) sind gelöst oder geschlossen
        und können erneut geöffnet werden.
      </p>
      <label class="grid gap-1">
        Begründung
        <Textarea v-model="bulkReason" maxlength="2000" :disabled="bulkBusy" />
      </label>
    </div>
    <div v-else-if="bulkMode === 'status'" class="grid gap-3 text-sm">
      <label class="grid gap-1">
        Zielstatus
        <Select v-model="bulkStatus" :disabled="bulkBusy">
          <option
            v-for="key in ['in_progress', 'waiting_for_user', 'resolved', 'closed'] as const"
            :key="key"
            :value="key"
          >
            {{ states[key] }}
          </option>
        </Select>
      </label>
      <p class="text-xs text-muted-foreground">
        {{ eligibleStatusRows.length }} von {{ selectedRows.length }} Ticket(s) erlauben diesen
        Statusübergang.
      </p>
      <label class="grid gap-1">
        Begründung
        <Textarea v-model="bulkReason" maxlength="2000" :disabled="bulkBusy" />
      </label>
    </div>
    <div v-else-if="bulkMode === 'delete'" class="grid gap-3 text-sm">
      <p class="text-muted-foreground">
        Diese Aktion löscht die ausgewählten Tickets dauerhaft. Bitte gib eine Begründung an.
      </p>
      <label class="grid gap-1">
        Begründung (mindestens 5 Zeichen)
        <Textarea v-model="bulkReason" maxlength="2000" :disabled="bulkBusy" />
      </label>
      <Checkbox v-model="bulkConfirmDelete" :disabled="bulkBusy">Endgültige Löschung bestätigen</Checkbox>
    </div>
    <template #footer>
      <div class="flex flex-wrap justify-end gap-2">
        <Button variant="outline" :disabled="bulkBusy" @click="bulkMode = undefined">Abbrechen</Button>
        <Button
          :variant="bulkMode === 'delete' ? 'destructive' : 'default'"
          :disabled="
            bulkBusy ||
            (bulkMode === 'status' && (!bulkReason.trim() || !eligibleStatusRows.length)) ||
            (bulkMode === 'reopen' && (!bulkReason.trim() || !eligibleReopenRows.length)) ||
            (bulkMode === 'delete' && (bulkReason.trim().length < 5 || !bulkConfirmDelete))
          "
          @click="confirmBulk"
        >
          {{ bulkMode === 'delete' ? 'Tickets endgültig löschen' : 'Bestätigen' }}
        </Button>
      </div>
    </template>
  </Dialog>
</template>
