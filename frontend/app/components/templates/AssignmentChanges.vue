<script setup lang="ts">
import { useRouter } from '#app'
import { computed, ref, shallowRef, watch } from 'vue'
import { RouterLink } from 'vue-router'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CasePagination from '~/components/molecules/CasePagination.vue'
import AssignmentChangePicker from '~/components/organisms/AssignmentChangePicker.vue'
import { useInstallation } from '~/composables/useInstallation'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useScopedRead } from '~/composables/useScopedRead'
import { useScopedRpc } from '~/composables/useScopedRpc'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { canReadOrders } from '~/lib/orders'
import { portalCardClass } from '~/lib/tones'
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
import { commandFailure, requestKey, shortInstant } from '~/lib/review-command'

type ListSort = 'newest' | 'oldest' | 'title-asc' | 'status'

const props = defineProps<{ scope: ChangeScope; history: boolean; begin: boolean; cancel: boolean }>()
const router = useRouter()
const { permissions } = usePortalAuth()
const { roles } = useSessionRoles()
const { capabilities } = useInstallation()
const manage = computed(() => permissions.value.includes('jobs.manage'))
const canOpenOrders = computed(() => canReadOrders(roles.value, permissions.value))
const canPrepareChanges = computed(() => manage.value || canOpenOrders.value)
const { request, online, refresh } = useScopedRpc()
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
const sortBy = ref<ListSort>('newest')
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
const decisionDialog = shallowRef<{
  action: 'approve' | 'reject'
  targets: AssignmentChange[]
  note: string
  consent: boolean
  error: string
} | null>(null)

function pendingActionFor(detail: AssignmentChange | undefined): 'approve' | 'accept' | 'coordinate' | null {
  if (!detail) return null
  const allowed = allowedDecisions(detail)
  if (allowed.includes('approve')) return 'approve'
  if (allowed.includes('accept')) return 'accept'
  if (allowed.includes('coordinate')) return 'coordinate'
  return null
}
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

function statusColor(status: keyof typeof changeStatus): 'success' | 'error' | 'neutral' | 'warning' {
  if (status === 'accepted' || status === 'applied') return 'success'
  if (status === 'rejected') return 'error'
  if (status === 'withdrawn' || status === 'draft') return 'neutral'
  return 'warning'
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
const sortByItems: Array<{ label: string; value: ListSort }> = [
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

watch(
  [cases, request, () => props.history, releases, picking],
  async ([pageData, rpc, isHistory, isReleases, isPicking], _, cleanup) => {
    if (!pageData || !rpc || isHistory || isReleases || isPicking) {
      caseDetails.value = new Map()
      return
    }
    const openRows = pageData.items.filter(
      (row) => row.status === 'submitted' || row.status === 'awaiting_response',
    )
    if (!openRows.length) {
      caseDetails.value = new Map()
      return
    }
    let active = true
    cleanup(() => {
      active = false
    })
    const results = await Promise.allSettled(openRows.map((row) => fetchChange(rpc, row.id)))
    if (!active) return
    const next = new Map<string, AssignmentChange>()
    for (const res of results) {
      if (res.status === 'fulfilled') next.set(res.value.id, res.value)
    }
    caseDetails.value = next
  },
  { immediate: true },
)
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
    if (sortBy.value === 'status') return deCollator.compare(releaseStatus[a.status], releaseStatus[b.status])
    const aMs = Date.parse(a.created_at)
    const bMs = Date.parse(b.created_at)
    return sortBy.value === 'oldest' ? aMs - bMs : bMs - aMs
  })
})

const activeFilters = computed(() => {
  const pills: Array<{
    key: 'search' | 'status' | 'withdrawalStatus' | 'cancel' | 'coordination' | 'myDecision'
    label: string
  }> = []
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
function clearFilter(
  keyName: 'search' | 'status' | 'withdrawalStatus' | 'cancel' | 'coordination' | 'myDecision',
) {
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
    .filter((detail): detail is AssignmentChange => Boolean(detail && pendingActionFor(detail))),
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
  if (dialog.action === 'reject' && Array.from(note).length < 3) {
    decisionDialog.value = { ...dialog, error: 'Bitte eine Begründung (mind. 3 Zeichen) eingeben.' }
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
      const decision: Decision | null = dialog.action === 'reject' ? 'reject' : pendingActionFor(detail)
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
  if (shift && lastSelectedCaseId.value && ids.includes(lastSelectedCaseId.value)) {
    const a = ids.indexOf(lastSelectedCaseId.value)
    const b = ids.indexOf(id)
    const [start, end] = a < b ? [a, b] : [b, a]
    for (const itemId of ids.slice(start, end + 1)) next.add(itemId)
  } else if (next.has(id)) {
    next.delete(id)
  } else {
    next.add(id)
  }
  lastSelectedCaseId.value = id
  selectedCaseIds.value = next
}

function selectAllVisible() {
  if (releases.value) {
    selectedWithdrawalIds.value = new Set(filteredWithdrawals.value.map((row) => row.id))
  } else {
    selectedCaseIds.value = new Set(filteredCases.value.map((row) => row.id))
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
        const detail = await fetchChange(rpc, row.id)
        if (detail.can_withdraw && detail.review_mode !== 'management' && !detail.customer_view) {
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
    if (failedCount === 0) {
      notice.value = `${ok} ${ok === 1 ? 'Änderungsantrag' : 'Änderungsanträge'} zurückgezogen.`
    } else {
      notice.value = `${ok} zurückgezogen, ${failedCount} fehlgeschlagen. Bitte aktualisiere die Liste.`
    }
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
  if (props.begin && list?.length === 1 && (!props.cancel || !list[0]!.shared_schedule_only)) start(list[0]!)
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
    if (rpc === request.value && row === selected.value) await router.push('/changes/' + id)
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
  const query = {
    job: props.scope.job ?? undefined,
    claim: props.scope.claim ?? undefined,
    view: all ? 'history' : undefined,
  }
  return { path: '/changes', query }
}
</script>

<template>
  <div class="grid min-w-0 gap-4">
    <PageHeader
      :level="2"
      accent="yellow"
      eyebrow="Auftragsänderungen"
      title="Änderungen & Rücktritte"
      description="Termin- und Honoraränderungen abstimmen, vorbereiten und dokumentieren."
    >
      <template #actions>
        <UButton
          v-if="canPrepareChanges && !props.history && !picking"
          color="neutral"
          variant="outline"
          class="rounded-full border-calendar-peach/55 bg-calendar-peach/10 text-calendar-peach hover:border-calendar-peach hover:bg-calendar-peach/20"
          @click="beginPicking"
          >Änderung vorbereiten</UButton
        >
        <UButton v-if="scoped" color="neutral" variant="outline" class="rounded-full" to="/changes">
          Alle Änderungsanträge
        </UButton>
        <UButton v-if="canOpenOrders" color="neutral" variant="outline" class="rounded-full" to="/orders">
          Bestätigte Aufträge
        </UButton>
        <UButton
          v-if="capabilities?.lms"
          color="primary"
          variant="soft"
          class="rounded-full ring-1 ring-inset ring-primary/25"
          to="/delivery"
        >
          Klassenbuch
        </UButton>
      </template>
    </PageHeader>
    <UAlert v-if="notice" color="success" variant="subtle" role="status" :description="notice" />
    <div
      class="flex flex-wrap items-center justify-between gap-2 rounded-2xl border border-hairline/80 bg-surface-muted/40 p-2"
    >
      <div class="flex flex-wrap items-center gap-2">
        <UButton
          v-for="view in [false, true]"
          :key="String(view)"
          size="sm"
          class="rounded-full"
          :color="view === props.history && !picking && !releases ? 'primary' : 'neutral'"
          :variant="view === props.history && !picking && !releases ? 'solid' : 'ghost'"
          :to="location(view)"
          @click="changeTab(false)"
        >
          {{ view ? 'Verlauf' : 'Offene Änderungen' }}
        </UButton>
        <UButton
          v-if="!scoped"
          size="sm"
          class="rounded-full"
          :color="releases ? 'primary' : 'neutral'"
          :variant="releases ? 'solid' : 'ghost'"
          :aria-pressed="releases"
          @click="changeTab(!releases)"
          >Rücktritte</UButton
        >
      </div>
      <div v-if="!picking" class="flex flex-wrap items-center gap-2">
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-download"
          class="rounded-full"
          :disabled="!hasExportableRows"
          @click="exportCurrentCsv(false)"
        >
          CSV-Export
        </UButton>
        <UButton
          type="button"
          square
          color="primary"
          variant="soft"
          icon="i-lucide-refresh-cw"
          aria-label="Aktualisieren"
          class="size-11 justify-center rounded-full ring-1 ring-inset ring-primary/25"
          :disabled="busy"
          @click="reloadCurrentList"
        />
      </div>
    </div>
    <div v-if="online && !picking" class="grid gap-3">
      <div class="grid gap-3 sm:grid-cols-[minmax(0,1fr)_auto_auto]">
        <SearchField
          v-model="listSearch"
          label="Einträge durchsuchen"
          placeholder="Titel, Lehrkraft oder Grund suchen"
        />
        <USelect
          v-if="!releases"
          v-model="statusFilter"
          :items="statusFilterItems"
          value-key="value"
          label-key="label"
          aria-label="Status filtern"
          class="w-full"
        />
        <USelect
          v-else
          v-model="withdrawalStatusFilter"
          :items="withdrawalStatusFilterItems"
          value-key="value"
          label-key="label"
          aria-label="Rücktritt-Status filtern"
          class="w-full"
        />
        <USelect
          v-model="sortBy"
          :items="sortByItems"
          value-key="value"
          label-key="label"
          aria-label="Sortierung"
          class="w-full"
        />
      </div>
      <div v-if="!releases || activeFilters.length" class="flex flex-wrap items-center gap-2">
        <template v-if="!releases">
          <UButton
            v-if="!props.history"
            type="button"
            :color="myDecisionOnly ? 'primary' : 'neutral'"
            :variant="myDecisionOnly ? 'solid' : 'outline'"
            size="sm"
            class="h-7 min-h-7 rounded-full px-3 text-xs tabular-nums"
            :aria-pressed="myDecisionOnly"
            @click="myDecisionOnly = !myDecisionOnly"
          >
            Meine Entscheidung offen
            <span v-if="myDecisionCount > 0" class="ms-1 opacity-80">({{ myDecisionCount }})</span>
          </UButton>
          <UButton
            type="button"
            :color="cancelOnly ? 'primary' : 'neutral'"
            :variant="cancelOnly ? 'solid' : 'outline'"
            size="sm"
            class="h-7 min-h-7 rounded-full px-3 text-xs"
            :aria-pressed="cancelOnly"
            @click="cancelOnly = !cancelOnly"
          >
            Nur Stornierungen
          </UButton>
          <UButton
            type="button"
            :color="coordinationOnly ? 'primary' : 'neutral'"
            :variant="coordinationOnly ? 'solid' : 'outline'"
            size="sm"
            class="h-7 min-h-7 rounded-full px-3 text-xs"
            :aria-pressed="coordinationOnly"
            @click="coordinationOnly = !coordinationOnly"
          >
            Abstimmung offen
          </UButton>
        </template>
        <UButton
          v-for="pill in activeFilters"
          :key="pill.key"
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          trailing-icon="i-lucide-x"
          class="h-7 min-h-7 gap-1 rounded-full px-2.5 text-xs"
          @click="clearFilter(pill.key)"
        >
          {{ pill.label }}
        </UButton>
        <UButton
          v-if="activeFilters.length"
          type="button"
          color="neutral"
          variant="ghost"
          size="sm"
          class="h-7 min-h-7 rounded-full px-2.5 text-xs"
          @click="resetFilters"
        >
          Filter zurücksetzen
        </UButton>
      </div>
      <div
        v-if="hasExportableRows"
        role="region"
        aria-label="Mehrfachauswahl-Aktionen"
        class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-hairline/80 bg-surface-muted/40 px-3 py-2 text-xs"
      >
        <span class="font-medium tabular-nums">{{ currentSelectionCount }} ausgewählt</span>
        <div class="flex flex-wrap items-center gap-2">
          <UButton color="neutral" variant="outline" size="sm" :disabled="busy" @click="selectAllVisible">
            Alle auswählen
          </UButton>
          <UButton
            v-if="!releases && !props.history && selectedApproveTargets.length"
            color="primary"
            variant="soft"
            size="sm"
            class="ring-1 ring-inset ring-primary/25"
            :disabled="busy"
            @click="openDecisionDialog('approve', selectedApproveTargets)"
          >
            Genehmigen / Zustimmen ({{ selectedApproveTargets.length }})
          </UButton>
          <UButton
            v-if="!releases && !props.history && selectedRejectTargets.length"
            color="error"
            variant="solid"
            size="sm"
            :disabled="busy"
            @click="openDecisionDialog('reject', selectedRejectTargets)"
          >
            Ablehnen ({{ selectedRejectTargets.length }})
          </UButton>
          <UButton
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-download"
            :disabled="busy || currentSelectionCount === 0"
            @click="exportCurrentCsv(true)"
          >
            Auswahl CSV ({{ currentSelectionCount }})
          </UButton>
          <UButton
            v-if="!releases && !props.history"
            color="neutral"
            variant="outline"
            size="sm"
            :disabled="busy || selectedCases.length === 0"
            @click="openBulkWithdraw"
          >
            Zurückziehen ({{ selectedCases.length }})
          </UButton>
          <UButton
            color="neutral"
            variant="ghost"
            size="sm"
            :disabled="busy || currentSelectionCount === 0"
            @click="clearSelection"
          >
            Auswahl leeren
          </UButton>
        </div>
      </div>
    </div>
    <AsyncState
      v-if="!online"
      state="unavailable"
      message="Auftragsänderungen sind nur online verfügbar."
      @retry="refresh"
    />
    <AssignmentChangePicker
      v-else-if="picking"
      v-model:filter="filter"
      v-model:form="form"
      :options="options"
      :visible="visible"
      :picker-state="pickerState"
      :selected="selected"
      :manage="manage"
      :busy="busy"
      :failure="failure"
      @reload="reloadPicker"
      @start="start"
      @close="selected = undefined"
      @save="submit"
      @refresh="review"
    />
    <template v-else-if="releases">
      <AsyncState v-if="!withdrawals" :state="withdrawState" @retry="reloadWithdrawals" />
      <AsyncState v-else-if="!filteredWithdrawals.length" state="empty" message="Keine Rücktrittsanfragen." />
      <div v-else class="grid gap-3" @pointerdown.capture="nextShiftKey = $event.shiftKey">
        <UCard
          v-for="w in filteredWithdrawals"
          :key="w.id"
          :class="portalCardClass({ accent: 'peach' })"
          :ui="{ body: 'flex flex-wrap items-center justify-between gap-3' }"
        >
          <div class="flex min-w-0 items-start gap-2.5">
            <UCheckbox
              :model-value="selectedWithdrawalIds.has(w.id)"
              :disabled="busy"
              :aria-label="`Rücktritt auswählen: ${w.job_title}`"
              class="mt-0.5 min-h-6 gap-0"
              @update:model-value="toggleSelectRow(w.id)"
            />
            <div class="min-w-0 wrap-anywhere">
              <UBadge color="primary" variant="subtle">{{ releaseStatus[w.status] }}</UBadge>
              <h3 class="mt-2 font-semibold">{{ w.job_title }}</h3>
              <p class="text-sm text-muted-foreground">
                {{ w.lecturer_name }} · {{ shortInstant(w.created_at) }}
              </p>
            </div>
          </div>
          <UButton
            v-if="(w.can_review && manage) || canOpenOrders"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :to="
              w.can_review && manage
                ? { path: '/job-board', query: { job: w.job_id, withdrawal: w.id } }
                : { path: '/orders', query: { job: w.job_id } }
            "
          >
            Auftrag öffnen
          </UButton>
        </UCard>
      </div>
    </template>
    <AsyncState v-else-if="!cases" :state="caseState" @retry="reload" />
    <AsyncState
      v-else-if="!filteredCases.length"
      state="empty"
      message="Keine Auftragsänderungen in dieser Ansicht."
    />
    <UCard
      v-else
      :class="[portalCardClass({ accent: 'yellow' }), 'overflow-hidden']"
      :ui="{ body: 'divide-y divide-hairline/80 p-0 sm:p-0' }"
      @pointerdown.capture="nextShiftKey = $event.shiftKey"
    >
      <div
        v-for="row in filteredCases"
        :key="row.id"
        class="list-row-virtual flex flex-wrap items-start gap-3 px-5 py-4 transition-colors hover:bg-surface-muted/60"
      >
        <UCheckbox
          :model-value="selectedCaseIds.has(row.id)"
          :disabled="busy"
          :aria-label="`Änderung auswählen: ${row.original.title}`"
          class="mt-0.5 min-h-6 shrink-0 gap-0"
          @update:model-value="toggleSelectRow(row.id)"
        />
        <RouterLink :to="'/changes/' + row.id" class="grid min-w-0 flex-1 gap-1 wrap-anywhere">
          <div class="flex flex-wrap items-center gap-2">
            <UBadge :color="statusColor(row.status)" variant="subtle">{{ changeStatus[row.status] }}</UBadge>
            <UBadge v-if="row.proposed.cancel" color="error" variant="subtle">Stornierung</UBadge>
            <UBadge v-if="row.awaiting_coordination" color="neutral" variant="outline"
              >Abstimmung offen</UBadge
            >
            <UBadge v-if="!props.history && needsMyDecision(row.id)" color="info" variant="subtle">
              Entscheidung offen
            </UBadge>
            <span class="text-sm text-muted-foreground tabular-nums">{{
              shortInstant(row.created_at, row.original.time_zone)
            }}</span>
          </div>
          <strong>{{ row.original.title }}</strong>
          <p v-if="row.lecturer_name" class="text-sm text-muted-foreground">{{ row.lecturer_name }}</p>
          <p class="line-clamp-2 text-sm">{{ row.reason }}</p>
        </RouterLink>
        <div
          v-if="!props.history && caseDetails.get(row.id) && needsMyDecision(row.id)"
          class="flex shrink-0 flex-wrap items-center gap-1.5"
        >
          <UButton
            v-if="pendingActionFor(caseDetails.get(row.id))"
            size="sm"
            color="primary"
            variant="soft"
            class="rounded-full ring-1 ring-inset ring-primary/25"
            :disabled="busy"
            @click="openDecisionDialog('approve', [caseDetails.get(row.id)!])"
          >
            {{
              pendingActionFor(caseDetails.get(row.id)) === 'approve'
                ? 'Genehmigen'
                : pendingActionFor(caseDetails.get(row.id)) === 'coordinate'
                  ? 'Abstimmen'
                  : 'Zustimmen'
            }}
          </UButton>
          <UButton
            v-if="allowedDecisions(caseDetails.get(row.id)!).includes('reject')"
            size="sm"
            color="neutral"
            variant="outline"
            class="rounded-full text-danger hover:bg-danger/10"
            :disabled="busy"
            @click="openDecisionDialog('reject', [caseDetails.get(row.id)!])"
          >
            Ablehnen
          </UButton>
        </div>
      </div>
    </UCard>
    <CasePagination v-if="!picking" :page="page" :more="!!next" @previous="backward" @next="forward" />

    <UModal
      :open="!!decisionDialog"
      :dismissible="!busy"
      :title="
        decisionDialog?.action === 'approve' ? 'Änderungen genehmigen / zustimmen' : 'Änderungen ablehnen'
      "
      :description="`${decisionDialog?.targets.length ?? 0} ausgewählte Einträge.`"
      :ui="{
        content: 'w-[min(32rem,calc(100%-2rem))] max-w-none border-t-[3px] border-t-primary/70',
        header: 'surface-hero tone-blue',
        body: 'min-h-0 flex-1 overflow-y-auto overscroll-contain p-5',
        footer: 'rounded-b-2xl border-t border-hairline bg-surface-muted/35 px-5 py-4',
      }"
      @update:open="!$event && !busy && (decisionDialog = null)"
    >
      <template #body>
        <div v-if="decisionDialog" class="grid gap-3 text-sm">
          <UAlert
            v-if="decisionDialog.error"
            color="error"
            variant="subtle"
            role="alert"
            :description="decisionDialog.error"
          />
          <ul
            class="max-h-40 space-y-1 overflow-y-auto rounded-lg border border-hairline bg-surface-muted/40 p-3 text-xs"
          >
            <li v-for="detail in decisionDialog.targets" :key="detail.id" class="truncate">
              {{ detail.original.title }}
            </li>
          </ul>
          <label class="grid gap-1">
            {{
              decisionDialog.action === 'reject' ? 'Begründung (mindestens 5 Zeichen)' : 'Optionale Anmerkung'
            }}
            <UTextarea
              :model-value="decisionDialog.note"
              :rows="3"
              maxlength="2000"
              :disabled="busy"
              placeholder="Kurze Begründung oder Notiz …"
              class="w-full"
              @update:model-value="
                decisionDialog = { ...decisionDialog, note: String($event ?? ''), error: '' }
              "
            />
          </label>
          <UCheckbox
            v-if="decisionDialog.action === 'approve'"
            :model-value="decisionDialog.consent"
            :disabled="busy"
            label="Ich habe die ausgewählten Änderungen geprüft und stimme verbindlich zu."
            @update:model-value="decisionDialog = { ...decisionDialog, consent: $event === true, error: '' }"
          />
        </div>
      </template>
      <template #footer>
        <div class="flex w-full flex-wrap justify-end gap-2">
          <UButton color="neutral" variant="ghost" :disabled="busy" @click="decisionDialog = null"
            >Abbrechen</UButton
          >
          <UButton
            v-if="decisionDialog"
            :color="decisionDialog.action === 'reject' ? 'error' : 'primary'"
            variant="solid"
            :disabled="
              busy ||
              (decisionDialog.action === 'reject' && Array.from(decisionDialog.note.trim()).length < 5) ||
              (decisionDialog.action === 'approve' && !decisionDialog.consent)
            "
            @click="confirmDecisionDialog"
          >
            {{
              decisionDialog.action === 'reject'
                ? `${decisionDialog.targets.length} ablehnen`
                : `${decisionDialog.targets.length} bestätigen`
            }}
          </UButton>
        </div>
      </template>
    </UModal>

    <UModal
      :open="bulkWithdrawOpen"
      :dismissible="!busy"
      title="Eigene Änderungsanträge zurückziehen"
      description="Es werden nur Anträge zurückgezogen, für die du zum Rückzug berechtigt bist."
      :ui="{
        content: 'w-[min(32rem,calc(100%-2rem))] max-w-none border-t-[3px] border-t-primary/70',
        header: 'surface-hero tone-blue',
        body: 'min-h-0 flex-1 overflow-y-auto overscroll-contain p-5',
        footer: 'rounded-b-2xl border-t border-hairline bg-surface-muted/35 px-5 py-4',
      }"
      @update:open="!$event && !busy && (bulkWithdrawOpen = false)"
    >
      <template #body>
        <div class="grid gap-3 text-sm">
          <AsyncState v-if="bulkWithdrawLoading" state="loading" />
          <template v-else>
            <UAlert
              v-if="bulkWithdrawError"
              color="error"
              variant="subtle"
              role="alert"
              :description="bulkWithdrawError"
            />
            <UAlert
              v-if="!eligibleWithdrawals.length"
              color="info"
              variant="subtle"
              role="status"
              description="Keiner der ausgewählten Anträge kann von dir zurückgezogen werden."
            />
            <template v-else>
              <p>
                <strong>{{ eligibleWithdrawals.length }}</strong>
                {{ eligibleWithdrawals.length === 1 ? 'Antrag kann' : 'Anträge können' }} zurückgezogen
                werden.
                <span v-if="skippedWithdrawCount > 0" class="text-muted-foreground">
                  ({{ skippedWithdrawCount }} übersprungen)
                </span>
              </p>
              <ul
                class="max-h-40 space-y-1 overflow-y-auto rounded-lg border border-hairline bg-surface-muted/40 p-3 text-xs"
              >
                <li v-for="detail in eligibleWithdrawals" :key="detail.id" class="truncate">
                  {{ detail.original.title }}
                </li>
              </ul>
              <label class="grid gap-1">
                Begründung (mindestens 5 Zeichen)
                <UTextarea
                  v-model="bulkWithdrawNote"
                  :rows="3"
                  minlength="5"
                  maxlength="2000"
                  :disabled="busy"
                  placeholder="Warum werden die Anträge zurückgezogen?"
                  class="w-full"
                />
              </label>
            </template>
          </template>
        </div>
      </template>
      <template #footer>
        <div class="flex w-full flex-wrap justify-end gap-2">
          <UButton color="neutral" variant="ghost" :disabled="busy" @click="bulkWithdrawOpen = false"
            >Abbrechen</UButton
          >
          <UButton
            v-if="eligibleWithdrawals.length"
            color="error"
            variant="solid"
            :disabled="busy || bulkWithdrawLoading || Array.from(bulkWithdrawNote.trim()).length < 5"
            @click="confirmBulkWithdraw"
          >
            {{ eligibleWithdrawals.length }} zurückziehen
          </UButton>
        </div>
      </template>
    </UModal>
  </div>
</template>
