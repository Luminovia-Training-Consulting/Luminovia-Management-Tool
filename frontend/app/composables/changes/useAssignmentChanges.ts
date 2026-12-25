import { computed, ref, shallowRef, watch, type ComputedRef, type Ref, type ShallowRef } from 'vue'
import { useScopedRead } from '~/composables/useScopedRead'
import {
  allowedDecisions,
  changeRights,
  changeStatus,
  createForm,
  decideChange,
  fetchCandidates,
  fetchCases,
  fetchChange,
  fetchWithdrawals,
  releaseStatus,
  saveChange,
  type AssignmentChange,
  type AssignmentChangeCaseCursor,
  type ChangeCandidate,
  type ChangeForm,
  type ChangeScope,
  type Decision,
} from '~/lib/assignment-changes'
import { downloadCsv } from '~/lib/csv-export'
import { deCollator } from '~/lib/format-cache'
import { canReadOrders } from '~/lib/orders'
import { commandFailure, requestKey, shortInstant } from '~/lib/review-command'
import type { ScopedRpc } from '~/lib/scoped-rpc'

export type AssignmentListSort = 'newest' | 'oldest' | 'title-asc' | 'status'
export type AssignmentChangeStatus = keyof typeof changeStatus
export type AssignmentReleaseStatus = keyof typeof releaseStatus
export type AssignmentFilterKey =
  | 'search'
  | 'status'
  | 'withdrawalStatus'
  | 'cancel'
  | 'coordination'
  | 'myDecision'

export interface AssignmentDecisionDialogState {
  action: 'approve' | 'reject'
  targets: AssignmentChange[]
  note: string
  consent: boolean
  error: string
}

export interface AssignmentChangesProps {
  scope: ChangeScope
  history: boolean
  begin: boolean
  cancel: boolean
}

export interface AssignmentChangesDeps {
  permissions: Ref<readonly string[]> | ComputedRef<readonly string[]>
  roles: Ref<readonly string[]> | ComputedRef<readonly string[]>
  request: ShallowRef<ScopedRpc | undefined>
  online: Ref<boolean> | ComputedRef<boolean>
  refresh: () => void
  navigate: (path: string) => Promise<unknown>
}

export function pendingAssignmentAction(
  detail: AssignmentChange | undefined,
): 'approve' | 'accept' | 'coordinate' | null {
  if (!detail) return null
  const allowed = allowedDecisions(detail)
  if (allowed.includes('approve')) return 'approve'
  if (allowed.includes('accept')) return 'accept'
  if (allowed.includes('coordinate')) return 'coordinate'
  return null
}

export function assignmentStatusColor(
  status: keyof typeof changeStatus,
): 'success' | 'error' | 'neutral' | 'warning' {
  if (status === 'accepted' || status === 'applied') return 'success'
  if (status === 'rejected') return 'error'
  if (status === 'withdrawn' || status === 'draft') return 'neutral'
  return 'warning'
}

export function useAssignmentChanges(props: AssignmentChangesProps, deps: AssignmentChangesDeps) {
  const { permissions, roles, request, refresh, navigate } = deps
  const manage = computed(() => permissions.value.includes('jobs.manage'))
  const canOpenOrders = computed(() => canReadOrders([...roles.value], [...permissions.value]))
  const canPrepareChanges = computed(() => manage.value || canOpenOrders.value)

  const selected = shallowRef<ChangeCandidate>()
  const form = ref<ChangeForm>()
  const filter = ref('')
  const listSearch = ref('')
  const statusFilter = ref<'all' | keyof typeof changeStatus>('all')
  const withdrawalStatusFilter = ref<'all' | keyof typeof releaseStatus>('all')
  const cancelOnly = ref(false)
  const coordinationOnly = ref(false)
  const myDecisionOnly = ref(false)
  const caseDetails = shallowRef<ReadonlyMap<string, AssignmentChange>>(new Map())
  const sortBy = ref<AssignmentListSort>('newest')
  const busy = ref(false)
  const failure = ref<ReturnType<typeof commandFailure>>()
  const notice = ref('')
  const selectedCaseIds = shallowRef<ReadonlySet<string>>(new Set())
  const selectedWithdrawalIds = shallowRef<ReadonlySet<string>>(new Set())
  const nextShiftKey = ref(false)
  const lastSelectedCaseId = ref('')
  const lastSelectedWithdrawalId = ref('')
  const bulkWithdrawOpen = ref(false)
  const bulkWithdrawLoading = ref(false)
  const bulkWithdrawNote = ref('')
  const bulkWithdrawError = ref('')
  const eligibleWithdrawals = shallowRef<AssignmentChange[]>([])
  const skippedWithdrawCount = ref(0)
  const decisionDialog = shallowRef<AssignmentDecisionDialogState | null>(null)

  function needsMyDecision(rowId: string): boolean {
    const detail = caseDetails.value.get(rowId)
    if (!detail) return false
    const allowed = allowedDecisions(detail)
    return (
      allowed.includes('approve') ||
      allowed.includes('accept') ||
      allowed.includes('reject') ||
      allowed.includes('coordinate')
    )
  }

  const statusFilterItems = [
    { label: 'Alle Status', value: 'all' as const },
    ...(Object.entries(changeStatus) as [keyof typeof changeStatus, string][]).map(([value, label]) => ({
      label,
      value,
    })),
  ]
  const withdrawalStatusFilterItems = [
    { label: 'Alle Status', value: 'all' as const },
    ...(Object.entries(releaseStatus) as [keyof typeof releaseStatus, string][]).map(([value, label]) => ({
      label,
      value,
    })),
  ]
  const sortByItems: Array<{ label: string; value: AssignmentListSort }> = [
    { label: 'Neueste zuerst', value: 'newest' },
    { label: 'Älteste zuerst', value: 'oldest' },
    { label: 'Titel (A–Z)', value: 'title-asc' },
    { label: 'Nach Status', value: 'status' },
  ]

  const picking = ref(props.begin)
  const releases = ref(false)
  const cursors = shallowRef<AssignmentChangeCaseCursor[]>([])
  const scopeKey = computed(() =>
    JSON.stringify([props.scope.job, props.scope.claim, props.history, props.begin, props.cancel]),
  )
  const page = computed(() => cursors.value.length + 1)
  const cursor = computed(() => cursors.value.at(-1))
  const rowKey = computed(() => scopeKey.value + JSON.stringify(cursor.value ?? null))
  const scoped = computed(() => !!(props.scope.job || props.scope.claim))
  let key = requestKey()

  watch(
    [request, scopeKey],
    () => {
      selected.value = form.value = failure.value = undefined
      picking.value = props.begin
      busy.value = releases.value = false
      cursors.value = []
      filter.value = ''
      listSearch.value = ''
      statusFilter.value = 'all'
      withdrawalStatusFilter.value = 'all'
      cancelOnly.value = false
      coordinationOnly.value = false
      myDecisionOnly.value = false
      caseDetails.value = new Map()
      notice.value = ''
      selectedCaseIds.value = new Set()
      selectedWithdrawalIds.value = new Set()
      bulkWithdrawOpen.value = false
      bulkWithdrawNote.value = ''
      bulkWithdrawError.value = ''
      eligibleWithdrawals.value = []
      skippedWithdrawCount.value = 0
      decisionDialog.value = null
      key = requestKey()
    },
    { flush: 'sync' },
  )

  const {
    value: cases,
    state: caseState,
    reload,
  } = useScopedRead(
    request,
    () => (releases.value || picking.value ? '' : rowKey.value),
    (rpc) => fetchCases(rpc, props.scope, props.history, cursor.value),
    30_000,
    { cacheKey: 'assignment-changes:cases' },
  )

  const inflightDetails = new Map<string, Promise<AssignmentChange | undefined>>()
  let detailGeneration = 0

  function isOpenChangeRow(row: { status: string }) {
    return row.status === 'submitted' || row.status === 'awaiting_response'
  }

  async function loadCaseDetail(
    rowId: string,
    rpcOverride?: ScopedRpc,
  ): Promise<AssignmentChange | undefined> {
    const existing = caseDetails.value.get(rowId)
    if (existing) return existing
    const pending = inflightDetails.get(rowId)
    if (pending) return pending
    const rpc = rpcOverride ?? request.value
    if (!rpc || props.history || releases.value || picking.value) return undefined
    const generation = detailGeneration
    const task = fetchChange(rpc, rowId)
      .then((detail) => {
        if (generation !== detailGeneration || rpc !== request.value) return undefined
        const next = new Map(caseDetails.value)
        next.set(detail.id, detail)
        caseDetails.value = next
        return detail
      })
      .catch(() => undefined)
      .finally(() => {
        if (inflightDetails.get(rowId) === task) inflightDetails.delete(rowId)
      })
    inflightDetails.set(rowId, task)
    return task
  }

  async function ensureDetailsBounded(ids: readonly string[], concurrency = 4) {
    const rpc = request.value
    if (!rpc || props.history || releases.value || picking.value) return
    const generation = detailGeneration
    const queue = ids.filter((id) => !caseDetails.value.has(id) && !inflightDetails.has(id))
    if (!queue.length) return
    let cursorIdx = 0
    const workers = Array.from({ length: Math.min(concurrency, queue.length) }, async () => {
      while (cursorIdx < queue.length) {
        if (generation !== detailGeneration || rpc !== request.value) return
        const id = queue[cursorIdx++]!
        await loadCaseDetail(id, rpc)
      }
    })
    await Promise.all(workers)
  }

  watch(
    [cases, request, () => props.history, releases, picking],
    ([, , isHistory, isReleases, isPicking]) => {
      detailGeneration++
      inflightDetails.clear()
      caseDetails.value = new Map()
      if (!isHistory && !isReleases && !isPicking && myDecisionOnly.value && cases.value?.items.length) {
        const openIds = cases.value.items.filter(isOpenChangeRow).map((row) => row.id)
        void ensureDetailsBounded(openIds, 4)
      }
    },
    { immediate: true },
  )

  watch(myDecisionOnly, (enabled) => {
    if (!enabled || props.history || releases.value || picking.value) return
    const openIds = (cases.value?.items ?? []).filter(isOpenChangeRow).map((row) => row.id)
    void ensureDetailsBounded(openIds, 4)
  })

  const {
    value: withdrawals,
    state: withdrawState,
    reload: reloadWithdrawals,
  } = useScopedRead(
    request,
    () => (releases.value ? rowKey.value : ''),
    (rpc) => fetchWithdrawals(rpc, props.history, cursor.value),
    0,
    { cacheKey: 'assignment-changes:withdrawals' },
  )
  const {
    value: options,
    state: pickerState,
    reload: reloadPicker,
  } = useScopedRead(
    request,
    () => (picking.value ? scopeKey.value : ''),
    (rpc) => fetchCandidates(rpc, props.scope),
    0,
    { cacheKey: 'assignment-changes:candidates' },
  )

  const visible = computed(() => {
    const match = filter.value.trim().toLocaleLowerCase('de')
    return (
      options.value?.filter(
        (opt) =>
          (!props.cancel || !opt.shared_schedule_only) &&
          [opt.title, opt.lecturer_name].some((text) => text.toLocaleLowerCase('de').includes(match)),
      ) ?? []
    )
  })
  const myDecisionCount = computed(
    () => (cases.value?.items ?? []).filter((row) => needsMyDecision(row.id)).length,
  )
  const filteredCases = computed(() => {
    const items = cases.value?.items ?? []
    const needle = listSearch.value.trim().toLocaleLowerCase('de')
    const matched = items.filter((row) => {
      if (statusFilter.value !== 'all' && row.status !== statusFilter.value) return false
      if (cancelOnly.value && !row.proposed.cancel) return false
      if (coordinationOnly.value && !row.awaiting_coordination) return false
      if (myDecisionOnly.value && !needsMyDecision(row.id)) return false
      if (!needle) return true
      return [row.original.title, row.lecturer_name ?? '', row.reason ?? ''].some((text) =>
        text.toLocaleLowerCase('de').includes(needle),
      )
    })
    return [...matched].sort((a, b) => {
      if (sortBy.value === 'title-asc') return deCollator.compare(a.original.title, b.original.title)
      if (sortBy.value === 'status') return deCollator.compare(changeStatus[a.status], changeStatus[b.status])
      const aMs = Date.parse(a.created_at)
      const bMs = Date.parse(b.created_at)
      return sortBy.value === 'oldest' ? aMs - bMs : bMs - aMs
    })
  })
  const filteredWithdrawals = computed(() => {
    const items = withdrawals.value?.items ?? []
    const needle = listSearch.value.trim().toLocaleLowerCase('de')
    const matched = items.filter((row) => {
      if (withdrawalStatusFilter.value !== 'all' && row.status !== withdrawalStatusFilter.value) return false
      if (!needle) return true
      return [row.job_title, row.lecturer_name, releaseStatus[row.status]].some((text) =>
        text.toLocaleLowerCase('de').includes(needle),
      )
    })
    return [...matched].sort((a, b) => {
      if (sortBy.value === 'title-asc') return deCollator.compare(a.job_title, b.job_title)
      if (sortBy.value === 'status')
        return deCollator.compare(releaseStatus[a.status], releaseStatus[b.status])
      const aMs = Date.parse(a.created_at)
      const bMs = Date.parse(b.created_at)
      return sortBy.value === 'oldest' ? aMs - bMs : bMs - aMs
    })
  })

  const activeFilters = computed(() => {
    const pills: Array<{ key: AssignmentFilterKey; label: string }> = []
    if (listSearch.value.trim()) pills.push({ key: 'search', label: `Suche: „${listSearch.value.trim()}“` })
    if (!releases.value && statusFilter.value !== 'all') {
      pills.push({ key: 'status', label: `Status: ${changeStatus[statusFilter.value]}` })
    }
    if (releases.value && withdrawalStatusFilter.value !== 'all') {
      pills.push({
        key: 'withdrawalStatus',
        label: `Status: ${releaseStatus[withdrawalStatusFilter.value]}`,
      })
    }
    if (!releases.value && cancelOnly.value) pills.push({ key: 'cancel', label: 'Nur Stornierungen' })
    if (!releases.value && coordinationOnly.value) {
      pills.push({ key: 'coordination', label: 'Abstimmung offen' })
    }
    if (!releases.value && myDecisionOnly.value) {
      pills.push({ key: 'myDecision', label: 'Meine Entscheidung offen' })
    }
    return pills
  })

  function clearFilter(keyName: AssignmentFilterKey) {
    if (keyName === 'search') listSearch.value = ''
    else if (keyName === 'status') statusFilter.value = 'all'
    else if (keyName === 'withdrawalStatus') withdrawalStatusFilter.value = 'all'
    else if (keyName === 'cancel') cancelOnly.value = false
    else if (keyName === 'coordination') coordinationOnly.value = false
    else myDecisionOnly.value = false
  }
  function resetFilters() {
    listSearch.value = ''
    statusFilter.value = 'all'
    withdrawalStatusFilter.value = 'all'
    cancelOnly.value = false
    coordinationOnly.value = false
    myDecisionOnly.value = false
  }

  const selectedCases = computed(() => filteredCases.value.filter((row) => selectedCaseIds.value.has(row.id)))
  const selectedApproveTargets = computed(() =>
    selectedCases.value
      .map((row) => caseDetails.value.get(row.id))
      .filter((detail): detail is AssignmentChange => Boolean(detail && pendingAssignmentAction(detail))),
  )
  const selectedRejectTargets = computed(() =>
    selectedCases.value
      .map((row) => caseDetails.value.get(row.id))
      .filter((detail): detail is AssignmentChange =>
        Boolean(detail && allowedDecisions(detail).includes('reject')),
      ),
  )

  function openDecisionDialog(action: 'approve' | 'reject', targets: AssignmentChange[]) {
    if (!targets.length || busy.value) return
    decisionDialog.value = { action, targets, note: '', consent: false, error: '' }
  }

  async function confirmDecisionDialog() {
    const rpc = request.value
    const dialog = decisionDialog.value
    if (!rpc || !dialog || busy.value) return
    const note = dialog.note.trim()
    if (dialog.action === 'reject' && Array.from(note).length < 5) {
      decisionDialog.value = {
        ...dialog,
        error: 'Bitte eine Begründung mit mindestens 5 Zeichen eingeben.',
      }
      return
    }
    if (Array.from(note).length > 2000) {
      decisionDialog.value = {
        ...dialog,
        error: 'Die Begründung darf höchstens 2.000 Zeichen lang sein.',
      }
      return
    }
    if (dialog.action === 'approve' && !dialog.consent) {
      decisionDialog.value = { ...dialog, error: 'Bitte bestätige die Prüfung der ausgewählten Änderungen.' }
      return
    }
    busy.value = true
    notice.value = ''
    let ok = 0
    let failedCount = 0
    try {
      for (const detail of dialog.targets) {
        if (rpc !== request.value) return
        const decision: Decision | null =
          dialog.action === 'reject' ? 'reject' : pendingAssignmentAction(detail)
        if (!decision) {
          failedCount++
          continue
        }
        try {
          await decideChange(
            rpc,
            detail,
            decision,
            note,
            dialog.action === 'approve' ? dialog.consent : false,
            key([detail.id, decision, detail.version, note]),
          )
          ok++
        } catch {
          failedCount++
        }
      }
      if (rpc !== request.value) return
      decisionDialog.value = null
      selectedCaseIds.value = new Set()
      const verb = dialog.action === 'approve' ? 'genehmigt / zugestimmt' : 'abgelehnt'
      notice.value =
        failedCount === 0
          ? `${ok} ${ok === 1 ? 'Änderung' : 'Änderungen'} ${verb}.`
          : `${ok} ${verb}, ${failedCount} fehlgeschlagen. Bitte Liste aktualisieren.`
      reload()
    } finally {
      if (rpc === request.value) busy.value = false
    }
  }

  const selectedWithdrawals = computed(() =>
    filteredWithdrawals.value.filter((row) => selectedWithdrawalIds.value.has(row.id)),
  )
  const currentSelectionCount = computed(() =>
    releases.value ? selectedWithdrawals.value.length : selectedCases.value.length,
  )

  function toggleSelectRow(id: string) {
    const shift = nextShiftKey.value
    nextShiftKey.value = false
    if (releases.value) {
      const ids = filteredWithdrawals.value.map((row) => row.id)
      const next = new Set(selectedWithdrawalIds.value)
      if (shift && lastSelectedWithdrawalId.value && ids.includes(lastSelectedWithdrawalId.value)) {
        const a = ids.indexOf(lastSelectedWithdrawalId.value)
        const b = ids.indexOf(id)
        const [start, end] = a < b ? [a, b] : [b, a]
        for (const itemId of ids.slice(start, end + 1)) next.add(itemId)
      } else if (next.has(id)) {
        next.delete(id)
      } else {
        next.add(id)
      }
      lastSelectedWithdrawalId.value = id
      selectedWithdrawalIds.value = next
      return
    }
    const ids = filteredCases.value.map((row) => row.id)
    const next = new Set(selectedCaseIds.value)
    const addedIds: string[] = []
    if (shift && lastSelectedCaseId.value && ids.includes(lastSelectedCaseId.value)) {
      const a = ids.indexOf(lastSelectedCaseId.value)
      const b = ids.indexOf(id)
      const [start, end] = a < b ? [a, b] : [b, a]
      for (const itemId of ids.slice(start, end + 1)) {
        if (!next.has(itemId)) addedIds.push(itemId)
        next.add(itemId)
      }
    } else if (next.has(id)) {
      next.delete(id)
    } else {
      next.add(id)
      addedIds.push(id)
    }
    lastSelectedCaseId.value = id
    selectedCaseIds.value = next
    if (addedIds.length && !props.history) {
      const openAdded = filteredCases.value
        .filter((row) => addedIds.includes(row.id) && isOpenChangeRow(row))
        .map((row) => row.id)
      if (openAdded.length) void ensureDetailsBounded(openAdded, 4)
    }
  }

  function selectAllVisible() {
    if (releases.value) {
      selectedWithdrawalIds.value = new Set(filteredWithdrawals.value.map((row) => row.id))
    } else {
      selectedCaseIds.value = new Set(filteredCases.value.map((row) => row.id))
      if (!props.history) {
        const openIds = filteredCases.value.filter(isOpenChangeRow).map((row) => row.id)
        if (openIds.length) void ensureDetailsBounded(openIds, 4)
      }
    }
  }
  function clearSelection() {
    if (releases.value) selectedWithdrawalIds.value = new Set()
    else selectedCaseIds.value = new Set()
  }

  const hasExportableRows = computed(() =>
    releases.value ? filteredWithdrawals.value.length > 0 : filteredCases.value.length > 0,
  )
  function exportCurrentCsv(onlySelected = false) {
    if (releases.value) {
      const items = onlySelected ? selectedWithdrawals.value : filteredWithdrawals.value
      if (!items.length) return
      downloadCsv(
        onlySelected ? 'luminovia-ruecktritte-auswahl.csv' : 'luminovia-ruecktritte.csv',
        ['Auftrag', 'Lehrkraft', 'Status', 'Erstellt am', 'Abgeschlossen am', 'ID'],
        items.map((row) => [
          row.job_title,
          row.lecturer_name,
          releaseStatus[row.status],
          row.created_at,
          row.resolved_at ?? '',
          row.id,
        ]),
      )
      return
    }
    const items = onlySelected ? selectedCases.value : filteredCases.value
    if (!items.length) return
    downloadCsv(
      onlySelected ? 'luminovia-auftragsaenderungen-auswahl.csv' : 'luminovia-auftragsaenderungen.csv',
      ['Titel', 'Lehrkraft', 'Status', 'Stornierung', 'Grund', 'Erstellt am', 'ID'],
      items.map((row) => [
        row.original.title,
        row.lecturer_name ?? '',
        changeStatus[row.status],
        row.proposed.cancel ? 'Ja' : 'Nein',
        row.reason ?? '',
        shortInstant(row.created_at, row.original.time_zone),
        row.id,
      ]),
    )
  }

  function reloadCurrentList() {
    if (releases.value) reloadWithdrawals()
    else reload()
  }

  async function openBulkWithdraw() {
    const rpc = request.value
    const targets = [...selectedCases.value]
    if (!rpc || !targets.length || busy.value) return
    bulkWithdrawOpen.value = true
    bulkWithdrawLoading.value = true
    bulkWithdrawError.value = ''
    bulkWithdrawNote.value = ''
    eligibleWithdrawals.value = []
    skippedWithdrawCount.value = 0
    const eligible: AssignmentChange[] = []
    let skipped = 0
    try {
      for (const row of targets) {
        if (rpc !== request.value) return
        try {
          const detail = caseDetails.value.get(row.id) ?? (await loadCaseDetail(row.id, rpc))
          if (detail && detail.can_withdraw && detail.review_mode !== 'management' && !detail.customer_view) {
            eligible.push(detail)
          } else {
            skipped++
          }
        } catch {
          skipped++
        }
      }
      if (rpc !== request.value) return
      eligibleWithdrawals.value = eligible
      skippedWithdrawCount.value = skipped
    } finally {
      if (rpc === request.value) bulkWithdrawLoading.value = false
    }
  }

  async function confirmBulkWithdraw() {
    const rpc = request.value
    const note = bulkWithdrawNote.value.trim()
    const targets = [...eligibleWithdrawals.value]
    if (!rpc || busy.value || !targets.length || Array.from(note).length < 5) return
    busy.value = true
    bulkWithdrawError.value = ''
    notice.value = ''
    let ok = 0
    let failedCount = 0
    try {
      for (const detail of targets) {
        if (rpc !== request.value) return
        try {
          await decideChange(
            rpc,
            detail,
            'withdraw',
            note,
            false,
            key([detail.id, 'withdraw', detail.version, note]),
          )
          ok++
        } catch {
          failedCount++
        }
      }
      if (rpc !== request.value) return
      selectedCaseIds.value = new Set()
      bulkWithdrawOpen.value = false
      notice.value =
        failedCount === 0
          ? `${ok} ${ok === 1 ? 'Änderungsantrag' : 'Änderungsanträge'} zurückgezogen.`
          : `${ok} zurückgezogen, ${failedCount} fehlgeschlagen. Bitte aktualisiere die Liste.`
      reload()
    } finally {
      if (rpc === request.value) busy.value = false
    }
  }

  const next = computed(() => (releases.value ? withdrawals.value : cases.value)?.next_cursor)

  function forward() {
    if (next.value) cursors.value = [...cursors.value, next.value]
  }
  function backward() {
    cursors.value = cursors.value.slice(0, -1)
  }
  function beginPicking() {
    picking.value = true
    releases.value = false
  }
  function changeTab(withdrawal: boolean) {
    cursors.value = []
    releases.value = withdrawal
    picking.value = false
    filter.value = ''
    resetFilters()
    selectedCaseIds.value = new Set()
    selectedWithdrawalIds.value = new Set()
    notice.value = ''
  }
  function start(opt: ChangeCandidate) {
    if (!changeRights(opt, manage.value).active || busy.value) return
    selected.value = opt
    form.value = createForm(opt)
    if (props.cancel && !opt.shared_schedule_only) form.value.cancel = true
    failure.value = undefined
  }
  watch(options, (list) => {
    if (props.begin && list?.length === 1 && (!props.cancel || !list[0]!.shared_schedule_only)) {
      start(list[0]!)
    }
  })
  async function submit() {
    const row = selected.value
    const data = form.value
    const rpc = request.value
    if (
      !row ||
      !data ||
      !rpc ||
      busy.value ||
      (failure.value && ['denied', 'conflict'].includes(failure.value.key))
    )
      return
    busy.value = true
    try {
      const id = await saveChange(rpc, row, data, manage.value, key([row.claim_id, data]))
      if (rpc === request.value && row === selected.value) await navigate('/changes/' + id)
    } catch (error) {
      if (rpc !== request.value || row !== selected.value) return
      failure.value = commandFailure(error)
      if (failure.value.key === 'denied') refresh()
    } finally {
      if (rpc === request.value) busy.value = false
    }
  }
  function review() {
    selected.value = undefined
    reloadPicker()
  }
  function location(all: boolean) {
    return {
      path: '/changes',
      query: {
        job: props.scope.job ?? undefined,
        claim: props.scope.claim ?? undefined,
        view: all ? 'history' : undefined,
      },
    }
  }

  return {
    manage,
    canOpenOrders,
    canPrepareChanges,
    selected,
    form,
    filter,
    listSearch,
    statusFilter,
    withdrawalStatusFilter,
    cancelOnly,
    coordinationOnly,
    myDecisionOnly,
    caseDetails,
    sortBy,
    busy,
    failure,
    notice,
    selectedCaseIds,
    selectedWithdrawalIds,
    nextShiftKey,
    bulkWithdrawOpen,
    bulkWithdrawLoading,
    bulkWithdrawNote,
    bulkWithdrawError,
    eligibleWithdrawals,
    skippedWithdrawCount,
    decisionDialog,
    needsMyDecision,
    statusFilterItems,
    withdrawalStatusFilterItems,
    sortByItems,
    picking,
    releases,
    page,
    scoped,
    cases,
    caseState,
    reload,
    withdrawals,
    withdrawState,
    reloadWithdrawals,
    options,
    pickerState,
    reloadPicker,
    visible,
    myDecisionCount,
    filteredCases,
    filteredWithdrawals,
    activeFilters,
    clearFilter,
    resetFilters,
    selectedCases,
    selectedApproveTargets,
    selectedRejectTargets,
    openDecisionDialog,
    confirmDecisionDialog,
    currentSelectionCount,
    toggleSelectRow,
    selectAllVisible,
    clearSelection,
    hasExportableRows,
    exportCurrentCsv,
    reloadCurrentList,
    openBulkWithdraw,
    confirmBulkWithdraw,
    next,
    forward,
    backward,
    beginPicking,
    changeTab,
    start,
    submit,
    review,
    location,
  }
}
