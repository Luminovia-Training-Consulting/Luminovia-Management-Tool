<script setup lang="ts">
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import { useRoute, useRouter } from '#app'
import { computed, ref, shallowRef, watch, onScopeDispose } from 'vue'
import { adminFailure } from '~/lib/admin'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { formatDateTimeDe } from '~/lib/format-cache'
import {
  invalidateDomainQueries,
  peekPortalQuery,
  portalDomainKey,
  SWR_STALE_WINDOW_MS,
  swrPortalQuery,
} from '~/lib/query-client'
import { scopedRpc } from '~/lib/scoped-rpc'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import {
  availableStatusTargets,
  categories,
  needsAdminOverride,
  priorities,
  states,
  supportFailure,
  supportReasonPresets,
  inbox,
  type Desk,
  type Cursor,
  type Inbox,
} from '~/lib/support'
import SearchField from '~/components/atoms/SearchField.vue'
import ActiveFilterChips, { type ActiveFilterChip } from '~/components/molecules/ActiveFilterChips.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'

type InboxItem = Inbox['items'][number]
const props = defineProps<{
  ctx: Desk
  base: string
  initialInbox?: Inbox
  initialQueryKey?: string
}>()
const route = useRoute()
const router = useRouter()
const INBOX_TTL_MS = 15_000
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
const filterOpen = ref(false)
const stack = shallowRef<NonNullable<Cursor>[]>([])
const data = shallowRef<Inbox>()
const selectedIds = shallowRef<ReadonlySet<string>>(new Set())
const error = ref<'unavailable' | 'denied'>()
const busy = ref(false)
const triageBusyId = ref('')
const triageTarget = shallowRef<InboxItem>()
const triageStatus = ref<keyof typeof states>('in_progress')
const triageReason = ref('')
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

const scopeName = computed(() => (props.ctx.staff ? 'staff' : 'own'))
const canBulkManage = computed(
  () => props.ctx.staff && props.ctx.permissions.includes('support.manage') && props.ctx.context.can_manage,
)
const selfStaffEntry = computed(() => props.ctx.context.staff.find((m) => m.id === props.ctx.session.user.id))
const canAssignSelf = computed(() => canBulkManage.value && Boolean(selfStaffEntry.value))
function isAssignedToMe(item: InboxItem): boolean {
  return Boolean(selfStaffEntry.value && item.assigned_name === selfStaffEntry.value.name)
}

function inboxLogicalKey(search: string, status: string, cursors: readonly NonNullable<Cursor>[]) {
  const before = cursors.at(-1)
  const cursorPart = before ? `${before.at}:${before.id}` : ''
  return `support:inbox:${scopeName.value}:${search.trim()}:${status}:${cursorPart}`
}

const currentLogicalKey = computed(() =>
  inboxLogicalKey(applied.value.search, applied.value.status, stack.value),
)

const reportTotals = computed(() => {
  let outstanding = 0
  let total = 0
  for (const row of props.ctx.context.report) {
    outstanding += row.outstanding
    total += row.total
  }
  return { outstanding, total, finished: Math.max(0, total - outstanding) }
})

const staffSummaryPills = computed(() => {
  const hasReport = props.ctx.context.report.length > 0
  const items = data.value?.items ?? []
  const waitingCount = items.filter((item) => item.status === 'waiting_for_user').length
  return [
    {
      value: 'active',
      label: 'Aktiv',
      count: hasReport ? reportTotals.value.outstanding : undefined,
    },
    {
      value: 'waiting_for_user',
      label: 'Rückmeldung',
      count: waitingCount || undefined,
    },
    {
      value: 'finished',
      label: 'Abgeschlossen',
      count: hasReport ? reportTotals.value.finished : undefined,
    },
    {
      value: '',
      label: 'Alle',
      count: hasReport ? reportTotals.value.total : undefined,
    },
  ] as const
})

const ownSummaryPills = computed(() => {
  const items = data.value?.items ?? []
  return [
    { value: '', label: 'Alle', count: items.length || undefined },
    {
      value: 'open',
      label: states.open,
      count: items.filter((i) => i.status === 'open').length || undefined,
    },
    {
      value: 'in_progress',
      label: states.in_progress,
      count: items.filter((i) => i.status === 'in_progress').length || undefined,
    },
    {
      value: 'waiting_for_user',
      label: 'Rückmeldung',
      count: items.filter((i) => i.status === 'waiting_for_user').length || undefined,
    },
    {
      value: 'resolved',
      label: states.resolved,
      count: items.filter((i) => i.status === 'resolved').length || undefined,
    },
  ] as const
})

const summaryPills = computed(() => (props.ctx.staff ? staffSummaryPills.value : ownSummaryPills.value))

const popoverFilterCount = computed(() => {
  let count = 0
  if (draft.value.status && !(props.ctx.staff && draft.value.status === 'active')) count++
  if (categoryFilter.value) count++
  if (priorityFilter.value) count++
  if (assigneeFilter.value) count++
  if (sortBy.value !== 'updated') count++
  return count
})

const activeFilterChips = computed<ActiveFilterChip[]>(() => {
  const chips: ActiveFilterChip[] = []
  if (applied.value.search) {
    chips.push({ key: 'search', label: `Suche: ${applied.value.search}` })
  }
  if (applied.value.status) {
    chips.push({ key: 'status', label: `Status: ${choices[applied.value.status] ?? applied.value.status}` })
  }
  if (categoryFilter.value) {
    chips.push({
      key: 'category',
      label: `Kategorie: ${categories[categoryFilter.value as keyof typeof categories] ?? categoryFilter.value}`,
    })
  }
  if (priorityFilter.value) {
    chips.push({
      key: 'priority',
      label: `Priorität: ${priorities[priorityFilter.value as keyof typeof priorities] ?? priorityFilter.value}`,
    })
  }
  if (assigneeFilter.value) {
    chips.push({
      key: 'assignee',
      label:
        assigneeFilter.value === '__unassigned__'
          ? 'Zuweisung: Nicht zugewiesen'
          : `Zuweisung: ${assigneeFilter.value}`,
    })
  }
  if (sortBy.value !== 'updated') {
    chips.push({
      key: 'sort',
      label: sortBy.value === 'priority' ? 'Sortierung: Priorität' : 'Sortierung: Titel',
    })
  }
  return chips
})

function removeChip(key: string) {
  if (key === 'search') draft.value.search = ''
  else if (key === 'status') draft.value.status = ''
  else if (key === 'category') categoryFilter.value = ''
  else if (key === 'priority') priorityFilter.value = ''
  else if (key === 'assignee') assigneeFilter.value = ''
  else if (key === 'sort') sortBy.value = 'updated'
}

const assigneeOptions = computed(() => {
  const names = new Set<string>()
  for (const item of data.value?.items ?? []) {
    if (item.assigned_name) names.add(item.assigned_name)
  }
  return [...names].sort((a, b) => a.localeCompare(b, 'de'))
})
const statusFilterItems = [
  selectItem('Alle Status', ''),
  ...Object.entries(choices).map(([value, label]) => selectItem(label, value)),
]
const categoryFilterItems = [
  selectItem('Alle Kategorien', ''),
  ...Object.entries(categories).map(([value, label]) => selectItem(label, value)),
]
const priorityFilterItems = [
  selectItem('Alle Prioritäten', ''),
  ...Object.entries(priorities).map(([value, label]) => selectItem(label, value)),
]
const priorityItems = Object.entries(priorities).map(([value, label]) => selectItem(label, value))
const assigneeFilterItems = computed(() => [
  selectItem('Alle Zuständigen', ''),
  selectItem('Nicht zugewiesen', '__unassigned__'),
  ...assigneeOptions.value.map((name) => selectItem(name, name)),
])
const sortFilterItems = [
  selectItem('Zuletzt aktualisiert', 'updated'),
  selectItem('Priorität (höchste zuerst)', 'priority'),
  selectItem('Titel (A–Z)', 'title'),
]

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
  selectedRows.value.filter((item) =>
    availableStatusTargets(props.ctx, item).some((target) => target.status === bulkStatus.value),
  ),
)
const bulkStatusChoices = computed(() => {
  const targets: Array<{ status: keyof typeof states; overrideEligible: boolean }> = (
    ['in_progress', 'waiting_for_user', 'resolved', 'closed'] as const
  ).map((status) => ({
    status,
    overrideEligible:
      Boolean(props.ctx.isAdmin) &&
      selectedRows.value.some((item) => needsAdminOverride(item.status, status)),
  }))
  return targets
})
const eligibleReopenRows = computed(() =>
  selectedRows.value.filter((item) => item.status === 'resolved' || item.status === 'closed'),
)
const triageStatusOptions = computed(() =>
  triageTarget.value ? availableStatusTargets(props.ctx, triageTarget.value) : [],
)
const triageStatusItems = computed(() =>
  triageStatusOptions.value.map((option) =>
    selectItem(`${states[option.status]}${option.override ? ' (Admin-Überschreibung)' : ''}`, option.status),
  ),
)
const bulkStatusItems = computed(() =>
  bulkStatusChoices.value.map((option) =>
    selectItem(
      `${states[option.status]}${option.overrideEligible ? ' (inkl. Admin-Überschreibung)' : ''}`,
      option.status,
    ),
  ),
)
const bulkAssigneeItems = computed(() => [
  selectItem('Nicht zugewiesen', ''),
  ...props.ctx.context.staff.map((member) => selectItem(member.name, member.id)),
])
const triageSelectedIsOverride = computed(() =>
  triageTarget.value ? needsAdminOverride(triageTarget.value.status, triageStatus.value) : false,
)

watch([categoryFilter, priorityFilter, assigneeFilter], () => {
  const valid = new Set(visibleItems.value.map((item) => item.id))
  const next = new Set([...selectedIds.value].filter((id) => valid.has(id)))
  if (next.size !== selectedIds.value.size) selectedIds.value = next
})

watch(
  () => props.initialInbox,
  (fresh) => {
    if (fresh && props.initialQueryKey && props.initialQueryKey === currentLogicalKey.value) {
      data.value = fresh
    }
  },
)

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

async function runQuickTriage(
  item: InboxItem,
  action: 'assign' | 'priority' | 'status',
  payload: Record<string, string>,
  override = false,
) {
  if (!canBulkManage.value || triageBusyId.value || bulkBusy.value) return false
  const signal = AbortSignal.any([scopeCtrl.signal, props.ctx.signal])
  const signature = JSON.stringify(
    override ? [item.id, item.version, action, payload, true] : [item.id, item.version, action, payload],
  )
  const reqId = requestKeys.get(signature) ?? crypto.randomUUID()
  requestKeys.set(signature, reqId)
  triageBusyId.value = item.id
  bulkError.value = ''
  bulkMessage.value = ''
  try {
    const result = await scopedRpc({ ...props.ctx, signal }, 'update_support_ticket', {
      p_ticket_id: item.id,
      p_expected_version: item.version,
      p_request_id: reqId,
      p_action: action,
      p_payload: payload,
      ...(override ? { p_admin_override: true } : {}),
    })
    if (signal.aborted) return false
    if (result !== item.id) throw new Error('changed')
    invalidateDomainQueries('support:')
    bulkMessage.value =
      action === 'assign'
        ? `„${item.title}“ wurde dir zugewiesen.`
        : action === 'priority'
          ? `Priorität für „${item.title}“ aktualisiert.`
          : `Status für „${item.title}“ aktualisiert.`
    await load(stack.value, true)
    return true
  } catch (cause) {
    if (!signal.aborted) bulkError.value = supportFailure(cause)
    return false
  } finally {
    if (!signal.aborted) triageBusyId.value = ''
  }
}

function assignToMe(item: InboxItem) {
  if (!canAssignSelf.value) return
  void runQuickTriage(item, 'assign', { user_id: props.ctx.session.user.id })
}

function changeRowPriority(item: InboxItem, value: string | undefined) {
  if (!value || value === item.priority) return
  if (!(value in priorities)) return
  void runQuickTriage(item, 'priority', { priority: value })
}

function openTriageStatus(item: InboxItem) {
  const options = availableStatusTargets(props.ctx, item)
  if (!options.length) return
  triageTarget.value = item
  triageStatus.value = options[0]!.status
  triageReason.value = ''
}

async function confirmTriageStatus() {
  const row = triageTarget.value
  const reason = triageReason.value.trim()
  if (!row || !reason) return
  const override = needsAdminOverride(row.status, triageStatus.value)
  if (override && !props.ctx.isAdmin) return
  triageTarget.value = undefined
  await runQuickTriage(row, 'status', { status: triageStatus.value, reason }, override)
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
      const useOverride = mode === 'status' && needsAdminOverride(row.status, bulkStatus.value)
      if (useOverride && !props.ctx.isAdmin) {
        failed++
        continue
      }
      const signature = JSON.stringify(
        useOverride ? [row.id, row.version, mode, payload, true] : [row.id, row.version, mode, payload],
      )
      const reqId = requestKeys.get(signature) ?? crypto.randomUUID()
      requestKeys.set(signature, reqId)
      try {
        const result = await scopedRpc({ ...props.ctx, signal }, 'update_support_ticket', {
          p_ticket_id: row.id,
          p_expected_version: row.version,
          p_request_id: reqId,
          p_action: mode,
          p_payload: payload,
          ...(useOverride ? { p_admin_override: true } : {}),
        })
        if (result === row.id) done++
        else failed++
      } catch {
        failed++
      }
    }
    if (signal.aborted) return
    invalidateDomainQueries('support:')
    clearSelection()
    await load(resetToFirstPage ? [] : stack.value, true)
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

async function load(cursors = stack.value, force = false) {
  activeRequest?.abort()
  const requestCtrl = new AbortController()
  activeRequest = requestCtrl
  const id = ++run
  const signal = AbortSignal.any([scopeCtrl.signal, props.ctx.signal, requestCtrl.signal])
  const { search, status } = applied.value
  const logicalKey = inboxLogicalKey(search, status, cursors)
  const entryKey = portalDomainKey(props.ctx.session.user.id, logicalKey)
  error.value = undefined
  if (!force) {
    const cached = peekPortalQuery<Inbox>(entryKey, INBOX_TTL_MS + SWR_STALE_WINDOW_MS)
    if (cached) {
      data.value = cached
      stack.value = cursors
    }
  } else {
    invalidateDomainQueries('support:inbox:')
  }
  busy.value = true
  try {
    const result = await swrPortalQuery(
      entryKey,
      INBOX_TTL_MS,
      (sharedSignal) => inbox({ ...props.ctx, signal: sharedSignal }, search, status, cursors.at(-1) ?? null),
      (fresh) => {
        if (signal.aborted || id !== run) return
        data.value = fresh
        stack.value = cursors
      },
      signal,
    )
    if (signal.aborted || id !== run) return
    data.value = result
    stack.value = cursors
    const valid = new Set(result.items.map((item) => item.id))
    const remaining = new Set([...selectedIds.value].filter((key) => valid.has(key)))
    if (remaining.size !== selectedIds.value.size) selectedIds.value = remaining
  } catch (cause) {
    if (!signal.aborted && id === run) {
      if (!data.value) {
        clearSelection()
        error.value = adminFailure(cause)
      }
    }
  } finally {
    if (id === run) busy.value = false
  }
}

const initialKey = inboxLogicalKey(applied.value.search, applied.value.status, [])
if (props.initialInbox && props.initialQueryKey === initialKey) {
  data.value = props.initialInbox
} else {
  void load()
}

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
  sortBy.value = 'updated'
  draft.value = { search: '', status: '' }
}
const hasClientFilters = computed(() =>
  Boolean(categoryFilter.value || priorityFilter.value || assigneeFilter.value || sortBy.value !== 'updated'),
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
function statusBadge(state: keyof typeof states): {
  color: 'success' | 'neutral' | 'warning' | 'info' | 'primary'
  variant: 'subtle' | 'soft'
} {
  if (state === 'resolved') return { color: 'success', variant: 'subtle' }
  if (state === 'closed') return { color: 'neutral', variant: 'soft' }
  if (state === 'waiting_for_user') return { color: 'warning', variant: 'subtle' }
  if (state === 'in_progress') return { color: 'info', variant: 'subtle' }
  return { color: 'primary', variant: 'subtle' }
}
</script>
<template>
  <PortalDisclosure
    v-if="ctx.staff && ctx.context.report.length"
    trigger-class="py-2.5 text-sm font-medium"
    label="Auswertung nach Kategorie"
  >
    <ul class="grid gap-1 py-1 text-sm">
      <li v-for="row in ctx.context.report" :key="row.category">
        {{ categories[row.category] }} · {{ row.outstanding }} von {{ row.total }} offen
        <span v-if="row.resolution_hours !== null"
          >· Ø {{ row.resolution_hours }} Stunden bis zur Lösung</span
        >
      </li>
    </ul>
  </PortalDisclosure>
  <UCard :class="portalCardClass({ accent: 'pink' })" :ui="{ body: 'grid gap-2.5 p-3 sm:p-4' }">
    <div class="flex flex-wrap items-center gap-1.5" role="group" aria-label="Statusübersicht">
      <UButton
        v-for="pill in summaryPills"
        :key="pill.value || 'all'"
        type="button"
        size="sm"
        :color="draft.status === pill.value ? 'primary' : 'neutral'"
        :variant="draft.status === pill.value ? 'solid' : 'outline'"
        :aria-pressed="draft.status === pill.value"
        class="min-h-0 h-7 rounded-full px-2.5 text-xs tabular-nums"
        @click="draft.status = pill.value"
      >
        {{ pill.label }}<template v-if="pill.count !== undefined">: {{ pill.count }}</template>
      </UButton>
    </div>
    <form
      class="flex flex-wrap items-center gap-2"
      role="search"
      aria-label="Tickets filtern"
      @submit.prevent="apply"
    >
      <SearchField
        v-model="draft.search"
        class="min-w-44 flex-1"
        label="Tickets suchen"
        maxlength="200"
        placeholder="Tickets suchen"
      />
      <UPopover
        v-model:open="filterOpen"
        :content="{ align: 'end', side: 'bottom', sideOffset: 6 }"
        :ui="{ content: 'w-80 max-w-[calc(100vw-2rem)] p-4' }"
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
          Filter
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
                v-if="filtered"
                type="button"
                color="neutral"
                variant="ghost"
                size="sm"
                class="min-h-0 h-auto px-2 py-1 text-xs"
                @click="reset"
              >
                Zurücksetzen
              </UButton>
            </div>
            <label class="grid gap-1 text-xs font-medium text-muted-foreground">
              Status
              <USelect
                :model-value="toSelectValue(draft.status)"
                :items="statusFilterItems"
                value-key="value"
                label-key="label"
                aria-label="Status"
                class="w-full"
                @update:model-value="draft.status = fromSelectValue($event)"
              />
            </label>
            <label class="grid gap-1 text-xs font-medium text-muted-foreground">
              Kategorie
              <USelect
                :model-value="toSelectValue(categoryFilter)"
                :items="categoryFilterItems"
                value-key="value"
                label-key="label"
                aria-label="Kategorie filtern"
                class="w-full"
                @update:model-value="categoryFilter = fromSelectValue($event)"
              />
            </label>
            <label class="grid gap-1 text-xs font-medium text-muted-foreground">
              Priorität
              <USelect
                :model-value="toSelectValue(priorityFilter)"
                :items="priorityFilterItems"
                value-key="value"
                label-key="label"
                aria-label="Priorität filtern"
                class="w-full"
                @update:model-value="priorityFilter = fromSelectValue($event)"
              />
            </label>
            <label v-if="ctx.staff" class="grid gap-1 text-xs font-medium text-muted-foreground">
              Zuständige Person
              <USelect
                :model-value="toSelectValue(assigneeFilter)"
                :items="assigneeFilterItems"
                value-key="value"
                label-key="label"
                aria-label="Zuweisung filtern"
                class="w-full"
                @update:model-value="assigneeFilter = fromSelectValue($event)"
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
                @update:model-value="sortBy = String($event ?? 'updated') as 'updated' | 'priority' | 'title'"
              />
            </label>
          </div>
        </template>
      </UPopover>
      <UButton
        v-if="visibleItems.length"
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="bulkBusy"
        @click="exportCsv"
      >
        {{ selectedIds.size ? `CSV (${selectedIds.size})` : 'CSV' }}
      </UButton>
      <UButton
        v-if="visibleItems.length"
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="bulkBusy"
        @click="exportJson"
      >
        {{ selectedIds.size ? `JSON (${selectedIds.size})` : 'JSON' }}
      </UButton>
      <UButton
        type="button"
        color="primary"
        variant="soft"
        size="sm"
        square
        icon="i-lucide-refresh-cw"
        class="rounded-full"
        aria-label="Tickets aktualisieren"
        :disabled="busy || bulkBusy"
        @click="load(stack, true)"
      />
    </form>
    <ActiveFilterChips :chips="activeFilterChips" @remove="removeChip" @reset="reset" />
    <div v-if="canBulkManage && visibleItems.length" class="flex flex-wrap items-center gap-2 pt-0.5">
      <UButton
        v-if="!allSelected"
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="bulkBusy"
        @click="selectAll"
        >Alle auswählen</UButton
      >
      <template v-if="selectedIds.size">
        <span class="text-xs font-medium text-muted-foreground tabular-nums"
          >{{ selectedIds.size }} ausgewählt</span
        >
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          :disabled="bulkBusy"
          @click="openBulk('status')"
          >Status ändern</UButton
        >
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          :disabled="bulkBusy"
          @click="openBulk('priority')"
          >Priorität ändern</UButton
        >
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          :disabled="bulkBusy"
          @click="openBulk('assign')"
          >Zuweisen</UButton
        >
        <UButton
          v-if="eligibleReopenRows.length"
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          :disabled="bulkBusy"
          @click="openBulk('reopen')"
          >Erneut öffnen</UButton
        >
        <UButton
          type="button"
          color="error"
          variant="solid"
          size="sm"
          class="rounded-full"
          :disabled="bulkBusy"
          @click="openBulk('delete')"
          >Löschen</UButton
        >
        <UButton
          type="button"
          color="neutral"
          variant="ghost"
          size="sm"
          class="rounded-full"
          :disabled="bulkBusy"
          @click="clearSelection"
          >Auswahl leeren</UButton
        >
      </template>
    </div>
  </UCard>
  <UAlert v-if="bulkMessage" color="success" variant="subtle" role="status" :title="bulkMessage" />
  <UAlert v-if="bulkError" color="error" variant="subtle" role="alert" :title="bulkError" />
  <AsyncState v-if="error" :state="error" @retry="load(stack, true)" />
  <AsyncState v-else-if="!data" state="loading" variant="rows" :count="5" />
  <div v-else-if="!visibleItems.length" class="grid justify-items-center gap-2">
    <AsyncState state="empty" :message="empty" />
    <UButton
      v-if="filtered"
      type="button"
      color="neutral"
      variant="outline"
      class="rounded-full"
      @click="reset"
      >Filter zurücksetzen</UButton
    >
  </div>
  <UCard
    v-else
    :class="[
      'overflow-hidden transition-opacity',
      portalCardClass({ accent: 'pink' }),
      { 'opacity-60': busy || bulkBusy },
    ]"
    :ui="{ body: 'p-0' }"
    :aria-busy="busy || bulkBusy"
    ><ul class="divide-y divide-hairline/80">
      <li
        v-for="item in visibleItems"
        :key="item.id"
        class="list-row-virtual flex flex-wrap items-center gap-2 pe-3"
      >
        <UCheckbox
          v-if="canBulkManage"
          :model-value="selectedIds.has(item.id)"
          :disabled="bulkBusy"
          :aria-label="'Ticket auswählen: ' + item.title"
          class="ms-4 shrink-0"
          @update:model-value="toggleSelect(item.id)"
        />
        <UButton
          :to="{
            path: base + '/' + item.id,
            query: { q: applied.search || undefined, status: applied.status },
          }"
          color="neutral"
          variant="ghost"
          class="h-auto min-w-52 flex-1 justify-start rounded-none p-4 text-left whitespace-normal"
        >
          <span class="grid min-w-0 flex-1 gap-1 wrap-anywhere"
            ><strong class="font-display">{{ item.title }}</strong>
            <span class="text-xs font-normal text-muted-foreground tabular-nums"
              >{{ item.requester_name }} · {{ categories[item.category] }} · {{ priorities[item.priority] }} ·
              {{ formatDateTimeDe(item.updated_at) }}</span
            >
            <span v-if="ctx.staff && item.assigned_name" class="text-xs text-muted-foreground">{{
              item.assigned_name
            }}</span> </span
          ><UBadge :color="statusBadge(item.status).color" :variant="statusBadge(item.status).variant">{{
            states[item.status]
          }}</UBadge>
        </UButton>
        <div
          v-if="canBulkManage"
          class="flex flex-wrap items-center gap-1.5 ps-4 pb-3 sm:ps-0 sm:pb-0"
          role="group"
          :aria-label="'Schnellbearbeitung: ' + item.title"
        >
          <UButton
            v-if="canAssignSelf && !isAssignedToMe(item)"
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-user-check"
            class="rounded-full"
            :disabled="bulkBusy || Boolean(triageBusyId)"
            @click="assignToMe(item)"
          >
            Mir zuweisen
          </UButton>
          <USelect
            :model-value="item.priority"
            :items="priorityItems"
            value-key="value"
            label-key="label"
            :disabled="bulkBusy || Boolean(triageBusyId)"
            :aria-label="'Priorität ändern: ' + item.title"
            class="min-h-0 h-8 w-28 text-xs"
            @update:model-value="changeRowPriority(item, $event ? String($event) : undefined)"
          />
          <UButton
            v-if="availableStatusTargets(ctx, item).length"
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            class="rounded-full"
            :disabled="bulkBusy || Boolean(triageBusyId)"
            @click="openTriageStatus(item)"
          >
            Status
          </UButton>
        </div>
      </li>
    </ul></UCard
  >
  <div v-if="data" class="flex flex-wrap items-center gap-2">
    <UButton
      type="button"
      color="neutral"
      variant="outline"
      class="rounded-full"
      :disabled="!stack.length || busy || bulkBusy"
      @click="load(stack.slice(0, -1))"
      >Zurück</UButton
    >
    <UButton
      type="button"
      color="primary"
      variant="soft"
      class="rounded-full"
      :disabled="busy || bulkBusy"
      @click="load(stack, true)"
      >Aktualisieren</UButton
    >
    <UButton
      type="button"
      color="neutral"
      variant="outline"
      class="rounded-full"
      :disabled="!data.next_cursor || busy || bulkBusy"
      @click="data.next_cursor && load([...stack, data.next_cursor])"
      >Weiter</UButton
    >
  </div>
  <UModal
    :open="Boolean(triageTarget)"
    :dismissible="!triageBusyId"
    :close="!triageBusyId"
    :title="triageTarget ? 'Status ändern: ' + triageTarget.title : 'Status ändern'"
    :description="
      triageTarget
        ? `Aktueller Status: ${states[triageTarget.status]} · Version ${triageTarget.version}`
        : undefined
    "
    @update:open="(value: boolean) => !value && (triageTarget = undefined)"
  >
    <template #body>
      <div v-if="triageTarget" class="grid gap-3 text-sm">
        <label class="grid gap-1 font-medium">
          Zielstatus
          <USelect
            :model-value="triageStatus"
            :items="triageStatusItems"
            value-key="value"
            label-key="label"
            :disabled="Boolean(triageBusyId)"
            class="w-full"
            @update:model-value="triageStatus = String($event ?? 'in_progress') as keyof typeof states"
          />
        </label>
        <UAlert
          v-if="triageSelectedIsOverride"
          color="warning"
          variant="subtle"
          role="status"
          title="Dieser Statuswechsel nutzt die Admin-Überschreibung und überspringt Zwischenschritte."
        />
        <div class="flex flex-wrap items-center gap-1.5" role="group" aria-label="Begründungsvorlagen">
          <span class="text-xs font-medium text-muted-foreground">Vorlagen:</span>
          <UButton
            v-for="preset in supportReasonPresets"
            :key="preset"
            type="button"
            size="sm"
            color="neutral"
            variant="outline"
            class="min-h-0 h-auto rounded-full px-2.5 py-1 text-xs"
            :disabled="Boolean(triageBusyId)"
            @click="triageReason = preset"
          >
            {{ preset }}
          </UButton>
        </div>
        <label class="grid gap-1 font-medium">
          Begründung
          <UTextarea
            :model-value="triageReason"
            maxlength="2000"
            :disabled="Boolean(triageBusyId)"
            class="w-full"
            @update:model-value="triageReason = String($event ?? '')"
          />
        </label>
      </div>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          :disabled="Boolean(triageBusyId)"
          @click="triageTarget = undefined"
        >
          Abbrechen
        </UButton>
        <UButton
          type="button"
          color="primary"
          variant="solid"
          :disabled="Boolean(triageBusyId) || !triageReason.trim()"
          @click="confirmTriageStatus"
        >
          Status speichern
        </UButton>
      </div>
    </template>
  </UModal>
  <UModal
    :open="!!bulkMode"
    :dismissible="!bulkBusy"
    :close="!bulkBusy"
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
    <template #body>
      <div v-if="bulkMode === 'priority'" class="grid gap-3 text-sm">
        <label class="grid gap-1">
          Neue Priorität
          <USelect
            :model-value="bulkPriority"
            :items="priorityItems"
            value-key="value"
            label-key="label"
            :disabled="bulkBusy"
            class="w-full"
            @update:model-value="bulkPriority = String($event ?? 'normal') as keyof typeof priorities"
          />
        </label>
      </div>
      <div v-else-if="bulkMode === 'assign'" class="grid gap-3 text-sm">
        <label class="grid gap-1">
          Zuständige Person
          <USelect
            :model-value="toSelectValue(bulkAssignee)"
            :items="bulkAssigneeItems"
            value-key="value"
            label-key="label"
            :disabled="bulkBusy"
            class="w-full"
            @update:model-value="bulkAssignee = fromSelectValue($event)"
          />
        </label>
      </div>
      <div v-else-if="bulkMode === 'reopen'" class="grid gap-3 text-sm">
        <p class="text-xs text-muted-foreground">
          {{ eligibleReopenRows.length }} von {{ selectedRows.length }} Ticket(s) sind gelöst oder geschlossen
          und können erneut geöffnet werden.
        </p>
        <div class="flex flex-wrap items-center gap-1.5" role="group" aria-label="Begründungsvorlagen">
          <span class="text-xs font-medium text-muted-foreground">Vorlagen:</span>
          <UButton
            v-for="preset in supportReasonPresets"
            :key="preset"
            type="button"
            size="sm"
            color="neutral"
            variant="outline"
            class="min-h-0 h-auto rounded-full px-2.5 py-1 text-xs"
            :disabled="bulkBusy"
            @click="bulkReason = preset"
          >
            {{ preset }}
          </UButton>
        </div>
        <label class="grid gap-1">
          Begründung
          <UTextarea
            :model-value="bulkReason"
            maxlength="2000"
            :disabled="bulkBusy"
            class="w-full"
            @update:model-value="bulkReason = String($event ?? '')"
          />
        </label>
      </div>
      <div v-else-if="bulkMode === 'status'" class="grid gap-3 text-sm">
        <label class="grid gap-1">
          Zielstatus
          <USelect
            :model-value="bulkStatus"
            :items="bulkStatusItems"
            value-key="value"
            label-key="label"
            :disabled="bulkBusy"
            class="w-full"
            @update:model-value="bulkStatus = String($event ?? 'in_progress') as keyof typeof states"
          />
        </label>
        <p class="text-xs text-muted-foreground">
          {{ eligibleStatusRows.length }} von {{ selectedRows.length }} Ticket(s) erlauben diesen
          Statusübergang.
        </p>
        <div class="flex flex-wrap items-center gap-1.5" role="group" aria-label="Begründungsvorlagen">
          <span class="text-xs font-medium text-muted-foreground">Vorlagen:</span>
          <UButton
            v-for="preset in supportReasonPresets"
            :key="preset"
            type="button"
            size="sm"
            color="neutral"
            variant="outline"
            class="min-h-0 h-auto rounded-full px-2.5 py-1 text-xs"
            :disabled="bulkBusy"
            @click="bulkReason = preset"
          >
            {{ preset }}
          </UButton>
        </div>
        <label class="grid gap-1">
          Begründung
          <UTextarea
            :model-value="bulkReason"
            maxlength="2000"
            :disabled="bulkBusy"
            class="w-full"
            @update:model-value="bulkReason = String($event ?? '')"
          />
        </label>
      </div>
      <div v-else-if="bulkMode === 'delete'" class="grid gap-3 text-sm">
        <p class="text-muted-foreground">
          Diese Aktion löscht die ausgewählten Tickets dauerhaft. Bitte gib eine Begründung an.
        </p>
        <label class="grid gap-1">
          Begründung (mindestens 5 Zeichen)
          <UTextarea
            :model-value="bulkReason"
            maxlength="2000"
            :disabled="bulkBusy"
            class="w-full"
            @update:model-value="bulkReason = String($event ?? '')"
          />
        </label>
        <UCheckbox
          :model-value="bulkConfirmDelete"
          :disabled="bulkBusy"
          label="Endgültige Löschung bestätigen"
          @update:model-value="bulkConfirmDelete = $event === true"
        />
      </div>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          :disabled="bulkBusy"
          @click="bulkMode = undefined"
          >Abbrechen</UButton
        >
        <UButton
          type="button"
          :color="bulkMode === 'delete' ? 'error' : 'primary'"
          variant="solid"
          :disabled="
            bulkBusy ||
            (bulkMode === 'status' && (!bulkReason.trim() || !eligibleStatusRows.length)) ||
            (bulkMode === 'reopen' && (!bulkReason.trim() || !eligibleReopenRows.length)) ||
            (bulkMode === 'delete' && (bulkReason.trim().length < 5 || !bulkConfirmDelete))
          "
          @click="confirmBulk"
        >
          {{ bulkMode === 'delete' ? 'Tickets endgültig löschen' : 'Bestätigen' }}
        </UButton>
      </div>
    </template>
  </UModal>
</template>
