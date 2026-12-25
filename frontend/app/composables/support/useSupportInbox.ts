import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { adminFailure } from '~/lib/admin'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import {
  invalidateDomainQueries,
  peekPortalQuery,
  portalDomainKey,
  SWR_STALE_WINDOW_MS,
  swrPortalQuery,
} from '~/lib/query-client'
import { scopedRpc } from '~/lib/scoped-rpc'
import { selectItem } from '~/lib/select-items'
import {
  availableStatusTargets,
  categories,
  inbox,
  needsAdminOverride,
  priorities,
  states,
  supportFailure,
  type Cursor,
  type Desk,
  type Inbox,
} from '~/lib/support'
import type { ActiveFilterChip } from '~/components/molecules/ActiveFilterChips.vue'
import { abortSignalAny } from '~/lib/abort-signal'
import { safeRandomUuid } from '~/lib/random-uuid'

export type SupportInboxItem = Inbox['items'][number]
export type SupportInboxSort = 'updated' | 'priority' | 'title'
export type SupportBulkMode = 'status' | 'priority' | 'assign' | 'reopen' | 'delete'

export interface SupportInboxProps {
  ctx: Desk
  base: string
  initialInbox?: Inbox
  initialQueryKey?: string
}

export interface SupportInboxOptions {
  initialSearchQuery: string
  initialStatusQuery: string
  replaceQuery: (query: { q?: string; status: string }) => void
}

const INBOX_TTL_MS = 15_000
const PRIORITY_RANK: Record<keyof typeof priorities, number> = {
  urgent: 4,
  high: 3,
  normal: 2,
  low: 1,
}

export function supportStatusBadge(state: keyof typeof states): {
  color: 'success' | 'neutral' | 'warning' | 'info' | 'primary'
  variant: 'subtle' | 'soft'
} {
  if (state === 'resolved') return { color: 'success', variant: 'subtle' }
  if (state === 'closed') return { color: 'neutral', variant: 'soft' }
  if (state === 'waiting_for_user') return { color: 'warning', variant: 'subtle' }
  if (state === 'in_progress') return { color: 'info', variant: 'subtle' }
  return { color: 'primary', variant: 'subtle' }
}

export function useSupportInbox(props: SupportInboxProps, options: SupportInboxOptions) {
  const choices: Record<string, string> = props.ctx.staff
    ? { active: 'Aktiv', finished: 'Abgeschlossen', ...states }
    : states
  const initialSearch = options.initialSearchQuery.slice(0, 200)
  const initialStatus =
    options.initialStatusQuery === '' || Object.hasOwn(choices, options.initialStatusQuery)
      ? options.initialStatusQuery
      : props.ctx.staff
        ? 'active'
        : ''

  const draft = ref({ search: initialSearch, status: initialStatus })
  const applied = ref({ search: initialSearch, status: initialStatus })
  const categoryFilter = ref('')
  const priorityFilter = ref('')
  const assigneeFilter = ref('')
  const sortBy = ref<SupportInboxSort>('updated')
  const filterOpen = ref(false)
  const stack = shallowRef<NonNullable<Cursor>[]>([])
  const data = shallowRef<Inbox>()
  const selectedIds = shallowRef<ReadonlySet<string>>(new Set())
  const error = ref<'unavailable' | 'denied'>()
  const busy = ref(false)
  const triageBusyId = ref('')
  const triageTarget = shallowRef<SupportInboxItem>()
  const triageStatus = ref<keyof typeof states>('in_progress')
  const triageReason = ref('')
  const bulkBusy = ref(false)
  const bulkMessage = ref('')
  const bulkError = ref('')
  const bulkMode = ref<SupportBulkMode>()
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
  const selfStaffEntry = computed(() =>
    props.ctx.context.staff.find((m) => m.id === props.ctx.session.user.id),
  )
  const canAssignSelf = computed(() => canBulkManage.value && Boolean(selfStaffEntry.value))

  function isAssignedToMe(item: SupportInboxItem): boolean {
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
      { value: 'active', label: 'Aktiv', count: hasReport ? reportTotals.value.outstanding : undefined },
      { value: 'waiting_for_user', label: 'Rückmeldung', count: waitingCount || undefined },
      {
        value: 'finished',
        label: 'Abgeschlossen',
        count: hasReport ? reportTotals.value.finished : undefined,
      },
      { value: '', label: 'Alle', count: hasReport ? reportTotals.value.total : undefined },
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
    if (applied.value.search) chips.push({ key: 'search', label: `Suche: ${applied.value.search}` })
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
          PRIORITY_RANK[b.priority] - PRIORITY_RANK[a.priority] ||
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
  const bulkStatusChoices = computed(() =>
    (['in_progress', 'waiting_for_user', 'resolved', 'closed'] as const).map((status) => ({
      status,
      overrideEligible:
        Boolean(props.ctx.isAdmin) &&
        selectedRows.value.some((item) => needsAdminOverride(item.status, status)),
    })),
  )
  const eligibleReopenRows = computed(() =>
    selectedRows.value.filter((item) => item.status === 'resolved' || item.status === 'closed'),
  )
  const triageStatusOptions = computed(() =>
    triageTarget.value ? availableStatusTargets(props.ctx, triageTarget.value) : [],
  )
  const triageStatusItems = computed(() =>
    triageStatusOptions.value.map((option) =>
      selectItem(
        `${states[option.status]}${option.override ? ' (Admin-Überschreibung)' : ''}`,
        option.status,
      ),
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
    item: SupportInboxItem,
    action: 'assign' | 'priority' | 'status',
    payload: Record<string, string>,
    override = false,
  ) {
    if (!canBulkManage.value || triageBusyId.value || bulkBusy.value) return false
    const signal = abortSignalAny([scopeCtrl.signal, props.ctx.signal])
    const signature = JSON.stringify(
      override ? [item.id, item.version, action, payload, true] : [item.id, item.version, action, payload],
    )
    const reqId = requestKeys.get(signature) ?? safeRandomUuid()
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

  function assignToMe(item: SupportInboxItem) {
    if (!canAssignSelf.value) return
    void runQuickTriage(item, 'assign', { user_id: props.ctx.session.user.id })
  }

  function changeRowPriority(item: SupportInboxItem, value: string | undefined) {
    if (!value || value === item.priority || !(value in priorities)) return
    void runQuickTriage(item, 'priority', { priority: value })
  }

  function openTriageStatus(item: SupportInboxItem) {
    const statusOpts = availableStatusTargets(props.ctx, item)
    if (!statusOpts.length) return
    triageTarget.value = item
    triageStatus.value = statusOpts[0]!.status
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

  function openBulk(mode: SupportBulkMode) {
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
    const signal = abortSignalAny([scopeCtrl.signal, props.ctx.signal])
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
        const reqId = requestKeys.get(signature) ?? safeRandomUuid()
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
    const signal = abortSignalAny([scopeCtrl.signal, props.ctx.signal, requestCtrl.signal])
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
        (sharedSignal) =>
          inbox({ ...props.ctx, signal: sharedSignal }, search, status, cursors.at(-1) ?? null),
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
      if (!signal.aborted && id === run && !data.value) {
        clearSelection()
        error.value = adminFailure(cause)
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
    options.replaceQuery({ q: applied.value.search || undefined, status: applied.value.status })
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
    Boolean(
      categoryFilter.value || priorityFilter.value || assigneeFilter.value || sortBy.value !== 'updated',
    ),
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

  return {
    draft,
    applied,
    categoryFilter,
    priorityFilter,
    assigneeFilter,
    sortBy,
    filterOpen,
    stack,
    data,
    selectedIds,
    error,
    busy,
    triageBusyId,
    triageTarget,
    triageStatus,
    triageReason,
    bulkBusy,
    bulkMessage,
    bulkError,
    bulkMode,
    bulkStatus,
    bulkPriority,
    bulkAssignee,
    bulkReason,
    bulkConfirmDelete,
    canBulkManage,
    canAssignSelf,
    isAssignedToMe,
    summaryPills,
    popoverFilterCount,
    activeFilterChips,
    removeChip,
    statusFilterItems,
    categoryFilterItems,
    priorityFilterItems,
    priorityItems,
    assigneeFilterItems,
    sortFilterItems,
    visibleItems,
    selectedRows,
    allSelected,
    eligibleStatusRows,
    eligibleReopenRows,
    triageStatusItems,
    bulkStatusItems,
    bulkAssigneeItems,
    triageSelectedIsOverride,
    clearSelection,
    toggleSelect,
    selectAll,
    exportCsv,
    exportJson,
    assignToMe,
    changeRowPriority,
    openTriageStatus,
    confirmTriageStatus,
    openBulk,
    confirmBulk,
    load,
    apply,
    reset,
    filtered,
    empty,
  }
}
