<script setup lang="ts">
import { Bookmark, CheckCheck, Download, FilePlus2, SlidersHorizontal, Trash2, X } from 'lucide-vue-next'
import { useRoute, useRuntimeConfig } from '#app'
import { ref, computed, defineAsyncComponent, onScopeDispose, shallowRef, watch } from 'vue'
import { z } from 'zod'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import BulkSelectionBar from '~/components/molecules/BulkSelectionBar.vue'
import ContractCard from '~/components/molecules/ContractCard.vue'
import ContractFilesCard from '~/components/molecules/ContractFilesCard.vue'
import ContractToolbar from '~/components/molecules/ContractToolbar.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Input from '~/components/ui/Input.vue'
import Popover from '~/components/ui/Popover.vue'
import Select from '~/components/ui/Select.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { companyFailure, type CompanyContext } from '~/lib/company-directory'
import { membershipCompanies, type ContractCompany } from '~/lib/company-contracts'
import {
  acknowledge,
  authorizedPdf,
  contractRecords,
  contractStatusLabel,
  ownContractFiles,
  readContractPdf,
  setContractStatus,
  type Contract,
  type ContractFile,
} from '~/lib/contracts'
import { downloadCsv } from '~/lib/csv-export'
import { downloadContract, downloadDocument } from '~/lib/document-download'
import { uploadDocument, uploadFailure } from '~/lib/document-upload'
import { deletionAccess } from '~/lib/entity-removal'
import { formatDateTimeDe } from '~/lib/format-cache'
import {
  deleteFilterPreset,
  loadFilterPresets,
  saveFilterPreset,
  type FilterPreset,
} from '~/lib/saved-presets'
import { scopedRpc } from '~/lib/scoped-rpc'

interface ContractFilterPreset {
  query: string
  statusFilter: 'all' | 'active' | 'expiring' | 'inactive' | 'expired'
  kindFilter: 'all' | 'master' | 'addendum'
  ackFilter: 'all' | 'acknowledged' | 'pending'
  sortBy: 'newest' | 'oldest' | 'title' | 'expiry' | 'person'
  mine: boolean
}

const props = withDefaults(defineProps<{ embedded?: boolean }>(), { embedded: false })

const CompanyContracts = defineAsyncComponent(() => import('~/components/templates/CompanyContracts.vue'))
const ContractRegistration = defineAsyncComponent(
  () => import('~/components/templates/ContractRegistration.vue'),
)
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)

const EXPIRING_SOON_MS = 30 * 86_400_000

const route = useRoute()
const client = usePortal()
const { session, permissions } = usePortalAuth()
const { roles, loaded: rolesLoaded, error: rolesError, retry: retryRoles } = useSessionRoles()
const config = useRuntimeConfig().public
const manager = computed(
  () =>
    !props.embedded &&
    (route.path === '/admin/contracts' ||
      (route.path === '/contracts' && permissions.value.includes('contracts.manage'))),
)
const target = computed(() => (manager.value ? z.uuid().safeParse(route.query.user).data : undefined))
const ctx = shallowRef<CompanyContext>()
const records = shallowRef<Contract[]>()
const files = shallowRef<ContractFile[]>()
const companies = shallowRef<ContractCompany[]>([])
const failure = ref<'unavailable' | 'denied'>()
const filesFailed = ref(false)
const companyFailed = ref(false)
const busy = ref(false)
const refreshing = ref(false)
const registration = ref(false)
const filterOpen = ref(false)
const uploadResetKey = ref(0)
const canDeleteContract = ref(false)
const deleteQueue = shallowRef<Contract[]>([])
const deleteTotal = ref(0)
const deleteDone = ref(0)
let advancingDelete = false
let activeScopeKey = ''
const activeDeleteTarget = computed(() => deleteQueue.value[0])
const previewOpen = ref(false)
const previewContract = shallowRef<Contract>()
const previewUrl = ref('')
const previewBusy = ref(false)
const previewError = ref('')
let previewController: AbortController | undefined
const selectedIds = shallowRef<string[]>([])
const nextShiftKey = ref(false)
const lastSelectedId = ref('')
const confirmBulk = ref<'activate' | 'deactivate' | 'acknowledge' | null>(null)
const query = ref('')
const statusFilter = ref<'all' | 'active' | 'expiring' | 'inactive' | 'expired'>('all')
const kindFilter = ref<'all' | 'master' | 'addendum'>('all')
const ackFilter = ref<'all' | 'acknowledged' | 'pending'>('all')
const sortBy = ref<'newest' | 'oldest' | 'title' | 'expiry' | 'person'>('newest')
const limit = ref(25)
const mine = ref(false)
const presets = shallowRef<FilterPreset<ContractFilterPreset>[]>([])
const presetName = ref('')
const confirm = ref('')
const error = ref('')
const notice = ref('')
const retry = ref(0)
let nextNotice = ''
const receipts = new Map<string, string>()

function revokePreview() {
  if (previewUrl.value) {
    URL.revokeObjectURL(previewUrl.value)
    previewUrl.value = ''
  }
}
async function openPreview(row: Contract) {
  const context = ctx.value
  if (!context || !hasPdf(row)) return
  previewController?.abort()
  const ctrl = new AbortController()
  previewController = ctrl
  revokePreview()
  previewContract.value = row
  previewError.value = ''
  previewBusy.value = true
  previewOpen.value = true
  try {
    const signal = AbortSignal.any([context.signal, ctrl.signal])
    const blob = await readContractPdf({ ...context, signal }, config, row)
    if (ctrl.signal.aborted) return
    if (typeof navigator !== 'undefined' && navigator.pdfViewerEnabled === false) {
      previewError.value = 'Dein Browser unterstützt keine eingebettete PDF-Vorschau.'
      return
    }
    previewUrl.value = URL.createObjectURL(blob)
  } catch {
    if (!ctrl.signal.aborted) previewError.value = 'Die PDF-Vorschau konnte nicht geladen werden.'
  } finally {
    if (previewController === ctrl) {
      previewController = undefined
      if (!ctrl.signal.aborted) previewBusy.value = false
    }
  }
}
function closePreview(open: boolean) {
  previewOpen.value = open
  if (!open) {
    previewController?.abort()
    previewController = undefined
    previewBusy.value = false
    previewContract.value = undefined
    previewError.value = ''
    revokePreview()
  }
}
onScopeDispose(() => {
  previewController?.abort()
  revokePreview()
})

const popoverFilterCount = computed(() => {
  let count = 0
  if (statusFilter.value !== 'all') count++
  if (kindFilter.value !== 'all') count++
  if (ackFilter.value !== 'all') count++
  if (sortBy.value !== 'newest') count++
  return count
})

const presetScope = computed(() => (manager.value ? 'contracts-manager' : 'contracts-self'))
watch(
  [() => session.value?.user.id ?? '', presetScope],
  ([userId, scopeName]) => {
    presets.value = userId ? loadFilterPresets<ContractFilterPreset>(scopeName, userId) : []
  },
  { immediate: true },
)
function saveCurrentPreset() {
  const userId = session.value?.user.id
  const name = presetName.value.trim()
  if (!userId || !name) return
  presets.value = saveFilterPreset<ContractFilterPreset>(presetScope.value, userId, name, {
    query: query.value,
    statusFilter: statusFilter.value,
    kindFilter: kindFilter.value,
    ackFilter: ackFilter.value,
    sortBy: sortBy.value,
    mine: mine.value,
  })
  presetName.value = ''
}
function applyPreset(preset: FilterPreset<ContractFilterPreset>) {
  query.value = preset.filters.query
  statusFilter.value = preset.filters.statusFilter
  kindFilter.value = preset.filters.kindFilter
  ackFilter.value = preset.filters.ackFilter
  sortBy.value = preset.filters.sortBy
  mine.value = preset.filters.mine
  filterOpen.value = false
}
function removePreset(id: string) {
  const userId = session.value?.user.id
  if (!userId) return
  presets.value = deleteFilterPreset<ContractFilterPreset>(presetScope.value, userId, id)
}

function isExpiringSoon(row: Contract, now = Date.now()): boolean {
  if (row.status !== 'active' || !row.expires_at) return false
  const expiresMs = Date.parse(row.expires_at)
  return Number.isFinite(expiresMs) && expiresMs > now && expiresMs - now <= EXPIRING_SOON_MS
}

function hasPdf(row: Contract): boolean {
  return Boolean(row.sha256 && row.document_id && row.document_version_id)
}

function canAcknowledge(row: Contract): boolean {
  return (
    row.user_id === session.value?.user.id &&
    Boolean(row.document_version_id) &&
    !row.acknowledged_at &&
    Boolean(row.sha256)
  )
}

function isSelectable(row: Contract): boolean {
  return (manager.value && !mine.value) || canAcknowledge(row) || hasPdf(row)
}

const showPersonalSections = computed(() => !manager.value || mine.value)

const scopedRecords = computed(() => {
  const all = records.value ?? []
  if (!mine.value) return all
  return all.filter((row) => row.user_id === session.value?.user.id)
})

const kpis = computed(() => {
  const all = scopedRecords.value
  const now = Date.now()
  let active = 0
  let expiring = 0
  let pendingAck = 0
  for (const row of all) {
    if (row.status === 'active') active++
    if (isExpiringSoon(row, now)) expiring++
    if (!row.acknowledged_at) pendingAck++
  }
  return { total: all.length, active, expiring, pendingAck }
})

const filtered = computed(() => {
  const term = query.value.trim().toLocaleLowerCase('de')
  const now = Date.now()
  const items = scopedRecords.value.filter((row) => {
    if (statusFilter.value === 'active' && row.status !== 'active') return false
    if (statusFilter.value === 'expiring' && !isExpiringSoon(row, now)) return false
    if (statusFilter.value === 'expired' && row.status !== 'expired') return false
    if (statusFilter.value === 'inactive' && row.status === 'active') return false
    if (kindFilter.value !== 'all' && row.kind !== kindFilter.value) return false
    if (ackFilter.value === 'acknowledged' && !row.acknowledged_at) return false
    if (ackFilter.value === 'pending' && row.acknowledged_at) return false
    if (!term) return true
    return [row.title, row.user_name].some((value) => value?.toLocaleLowerCase('de').includes(term))
  })
  const sorted = [...items]
  sorted.sort((left, right) => {
    if (sortBy.value === 'oldest') return Date.parse(left.created_at) - Date.parse(right.created_at)
    if (sortBy.value === 'title') return left.title.localeCompare(right.title, 'de')
    if (sortBy.value === 'person') return (left.user_name ?? '').localeCompare(right.user_name ?? '', 'de')
    if (sortBy.value === 'expiry') {
      const a = left.expires_at ? Date.parse(left.expires_at) : Number.POSITIVE_INFINITY
      const b = right.expires_at ? Date.parse(right.expires_at) : Number.POSITIVE_INFINITY
      return a - b
    }
    return Date.parse(right.created_at) - Date.parse(left.created_at)
  })
  return sorted
})

const selectedRows = computed(() => {
  const idSet = new Set(selectedIds.value)
  return filtered.value.filter((row) => idSet.has(row.id))
})

const eligibleActivate = computed(() => {
  const now = Date.now()
  return selectedRows.value.filter(
    (row) => row.status !== 'active' && (!row.expires_at || Date.parse(row.expires_at) > now),
  )
})

const eligibleDeactivate = computed(() => selectedRows.value.filter((row) => row.status === 'active'))

const eligibleAcknowledge = computed(() => selectedRows.value.filter(canAcknowledge))

const eligibleDownload = computed(() => selectedRows.value.filter(hasPdf))

const showBulkBar = computed(() => filtered.value.length > 0 && filtered.value.some(isSelectable))

const activeFilters = computed(() => {
  const pills: Array<{ key: string; label: string; clear: () => void }> = []
  if (query.value.trim()) {
    pills.push({ key: 'query', label: `Suche: ${query.value.trim()}`, clear: () => (query.value = '') })
  }
  if (statusFilter.value !== 'all') {
    const labels: Record<string, string> = {
      active: 'Aktiv',
      expiring: 'Bald ablaufend (≤ 30 Tage)',
      inactive: 'Inaktiv / Abgelaufen',
      expired: 'Nur abgelaufen',
    }
    pills.push({
      key: 'status',
      label: `Status: ${labels[statusFilter.value] ?? statusFilter.value}`,
      clear: () => (statusFilter.value = 'all'),
    })
  }
  if (kindFilter.value !== 'all') {
    pills.push({
      key: 'kind',
      label: `Art: ${kindFilter.value === 'master' ? 'Hauptvertrag' : 'Nachtrag'}`,
      clear: () => (kindFilter.value = 'all'),
    })
  }
  if (ackFilter.value !== 'all') {
    pills.push({
      key: 'ack',
      label: `Bestätigung: ${ackFilter.value === 'acknowledged' ? 'Bestätigt' : 'Ausstehend'}`,
      clear: () => (ackFilter.value = 'all'),
    })
  }
  if (mine.value) {
    pills.push({ key: 'mine', label: 'Nur meine Verträge', clear: () => (mine.value = false) })
  }
  if (sortBy.value !== 'newest') {
    const labels: Record<string, string> = {
      oldest: 'Älteste zuerst',
      title: 'Titel A–Z',
      expiry: 'Ablaufdatum',
      person: 'Person A–Z',
    }
    pills.push({
      key: 'sort',
      label: `Sortierung: ${labels[sortBy.value] ?? sortBy.value}`,
      clear: () => (sortBy.value = 'newest'),
    })
  }
  return pills
})

function resetAllFilters() {
  query.value = ''
  statusFilter.value = 'all'
  kindFilter.value = 'all'
  ackFilter.value = 'all'
  mine.value = false
  sortBy.value = 'newest'
  limit.value = 25
}

watch([query, mine, statusFilter, kindFilter, ackFilter, records], () => {
  const visible = new Set(filtered.value.map((row) => row.id))
  const pruned = selectedIds.value.filter((id) => visible.has(id))
  if (pruned.length !== selectedIds.value.length) selectedIds.value = pruned
})

function triggerRetry() {
  if (rolesError.value) retryRoles()
  retry.value++
}

watch(
  [() => session.value?.user.id ?? '', permissions, () => route.fullPath, retry],
  async ([userId, , fullPath, currentRetry], previousValues, cleanup) => {
    const currentSession = session.value
    const ctrl = new AbortController()
    cleanup(() => ctrl.abort())
    const signal = ctrl.signal
    const scopeKey = JSON.stringify([userId, fullPath, manager.value, target.value ?? ''])
    const isRetryOnly =
      previousValues !== undefined &&
      activeScopeKey === scopeKey &&
      previousValues[3] !== currentRetry &&
      records.value !== undefined
    activeScopeKey = scopeKey
    ctx.value = undefined
    confirmBulk.value = null
    confirm.value = ''
    error.value = ''
    notice.value = nextNotice
    nextNotice = ''
    if (!isRetryOnly) {
      records.value = files.value = undefined
      companies.value = []
      selectedIds.value = []
      lastSelectedId.value = ''
      failure.value = undefined
      registration.value =
        busy.value =
        refreshing.value =
        filesFailed.value =
        companyFailed.value =
        mine.value =
        canDeleteContract.value =
          false
      deleteQueue.value = []
      deleteTotal.value = 0
      deleteDone.value = 0
      advancingDelete = false
      query.value = ''
      statusFilter.value = 'all'
      kindFilter.value = 'all'
      ackFilter.value = 'all'
      sortBy.value = 'newest'
      limit.value = 25
      receipts.clear()
    } else {
      refreshing.value = true
      failure.value = undefined
      filesFailed.value = false
      companyFailed.value = false
    }
    if (!client || !currentSession || !userId) {
      records.value = undefined
      refreshing.value = false
      failure.value = 'denied'
      return
    }
    const context = { client, session: currentSession, permissions: permissions.value, signal }
    ctx.value = context
    try {
      const rows = await contractRecords(context, manager.value, target.value, isRetryOnly)
      if (signal.aborted) return
      records.value = rows
    } catch (cause) {
      if (!signal.aborted) {
        notice.value = ''
        if (isRetryOnly && records.value) {
          error.value = 'Aktualisierung fehlgeschlagen. Bestehende Verträge bleiben sichtbar.'
        } else {
          failure.value = companyFailure(cause)
        }
      }
      if (!signal.aborted) refreshing.value = false
      return
    } finally {
      if (!signal.aborted && rolesLoaded.value) refreshing.value = false
    }
  },
  { immediate: true, flush: 'sync' },
)

watch(
  [ctx, rolesLoaded, rolesError, () => roles.value.join(',')],
  async ([context, isRolesLoaded, currentRolesError], _, cleanup) => {
    if (!context || context.signal.aborted) return
    if (currentRolesError) {
      canDeleteContract.value = false
      filesFailed.value = true
      companyFailed.value = true
      refreshing.value = false
      return
    }
    if (!isRolesLoaded) return
    const ctrl = new AbortController()
    cleanup(() => ctrl.abort())
    const scopedCtx = { ...context, signal: AbortSignal.any([ctrl.signal, context.signal]) }
    const roleList = roles.value
    const tasks: Promise<void>[] = []
    if (manager.value && roleList.some((role) => role === 'admin' || role === 'owner')) {
      tasks.push(
        deletionAccess(scopedCtx)
          .then((access) => {
            if (!scopedCtx.signal.aborted) canDeleteContract.value = access.kinds.includes('contract')
          })
          .catch(() => {
            if (!scopedCtx.signal.aborted) canDeleteContract.value = false
          }),
      )
    } else {
      canDeleteContract.value = false
    }
    if (roleList.includes('client')) {
      tasks.push(
        membershipCompanies(scopedCtx)
          .then((rows) => {
            if (!scopedCtx.signal.aborted) {
              companies.value = rows
              companyFailed.value = false
            }
          })
          .catch(() => {
            if (!scopedCtx.signal.aborted) companyFailed.value = true
          }),
      )
    } else {
      companies.value = []
      companyFailed.value = false
    }
    if (roleList.some((role) => role === 'lecturer' || role === 'senior_lecturer')) {
      tasks.push(
        ownContractFiles(scopedCtx)
          .then((rows) => {
            if (!scopedCtx.signal.aborted) {
              files.value = rows
              filesFailed.value = false
            }
          })
          .catch(() => {
            if (!scopedCtx.signal.aborted) filesFailed.value = true
          }),
      )
    } else {
      files.value = undefined
      filesFailed.value = false
    }
    try {
      await Promise.all(tasks)
    } finally {
      if (!scopedCtx.signal.aborted && records.value !== undefined) refreshing.value = false
    }
  },
  { immediate: true },
)

async function run(action: (ctx: CompanyContext) => Promise<void>) {
  const context = ctx.value
  if (!context || context.signal.aborted || busy.value) return
  busy.value = true
  error.value = notice.value = ''
  try {
    await action(context)
  } catch (cause) {
    if (!context.signal.aborted)
      error.value =
        cause instanceof Error && cause.message === 'expired'
          ? 'Ein abgelaufener Vertrag kann nicht erneut aktiviert werden.'
          : 'Aktion nicht bestätigt. Bitte aktualisiere die Ansicht.'
  } finally {
    if (!context.signal.aborted) busy.value = false
  }
}
function toggleSelect(contractId: string, checked: boolean) {
  const shift = nextShiftKey.value
  nextShiftKey.value = false
  const selectableIds = filtered.value
    .slice(0, limit.value)
    .filter(isSelectable)
    .map((row) => row.id)
  const next = new Set(selectedIds.value)
  if (
    shift &&
    lastSelectedId.value &&
    selectableIds.includes(lastSelectedId.value) &&
    selectableIds.includes(contractId)
  ) {
    const a = selectableIds.indexOf(lastSelectedId.value)
    const b = selectableIds.indexOf(contractId)
    const [start, end] = a < b ? [a, b] : [b, a]
    for (const itemId of selectableIds.slice(start, end + 1)) {
      if (checked) next.add(itemId)
      else next.delete(itemId)
    }
  } else if (checked) {
    next.add(contractId)
  } else {
    next.delete(contractId)
  }
  lastSelectedId.value = contractId
  selectedIds.value = [...next]
}
function selectAllVisible() {
  selectedIds.value = filtered.value
    .slice(0, limit.value)
    .filter(isSelectable)
    .map((row) => row.id)
}
function clearSelection() {
  selectedIds.value = []
}
function exportContractsCsv(onlySelected = false) {
  const list = onlySelected ? selectedRows.value : filtered.value
  if (!list.length) return
  downloadCsv(
    onlySelected ? 'luminovia-vertraege-auswahl.csv' : 'luminovia-vertraege.csv',
    ['Titel', 'Person', 'Typ', 'Version', 'Status', 'Gültig ab', 'Gültig bis', 'Empfang bestätigt'],
    list.map((row) => [
      row.title,
      row.user_name ?? '',
      row.kind === 'master' ? 'Hauptvertrag' : 'Nachtrag',
      row.version,
      contractStatusLabel(row.status),
      formatDateTimeDe(row.effective_from),
      row.expires_at ? formatDateTimeDe(row.expires_at) : 'Unbefristet',
      row.acknowledged_at ? formatDateTimeDe(row.acknowledged_at) : '',
    ]),
  )
}
function downloadSelectedPdfs() {
  const targets = eligibleDownload.value
  if (!targets.length) return
  void run(async (context) => {
    let ok = 0
    let failed = 0
    for (const row of targets) {
      if (context.signal.aborted) return
      try {
        await downloadContract({ ...context, config, ...(await authorizedPdf(context, row)) })
        ok++
      } catch {
        failed++
      }
    }
    if (!context.signal.aborted) {
      if (failed && ok) {
        notice.value = `${ok} PDF(s) heruntergeladen.`
        error.value = `${failed} PDF(s) konnten nicht geladen werden.`
      } else if (failed) {
        error.value = `${failed} PDF(s) konnten nicht geladen werden.`
      } else {
        notice.value = `${ok} PDF(s) heruntergeladen.`
      }
    }
  })
}
function runBulkAction() {
  const mode = confirmBulk.value
  confirmBulk.value = null
  if (!mode) return
  if (mode === 'acknowledge') {
    const targets = eligibleAcknowledge.value
    if (!targets.length) {
      error.value = 'Keine unbestätigten eigenen Verträge ausgewählt.'
      return
    }
    void run(async (context) => {
      let ok = 0
      let failed = 0
      for (const row of targets) {
        if (context.signal.aborted) return
        try {
          const request = receipts.get(row.id) ?? crypto.randomUUID()
          receipts.set(row.id, request)
          await acknowledge(context, row, request)
          ok++
        } catch {
          failed++
        }
      }
      if (!context.signal.aborted) {
        selectedIds.value = []
        nextNotice = failed
          ? `${ok} Empfangsbestätigung(en) gespeichert, ${failed} fehlgeschlagen.`
          : `${ok} Vertrag/Verträge bestätigt.`
        retry.value++
      }
    })
    return
  }
  if (!manager.value || mine.value) return
  const wantActive = mode === 'activate'
  const targets = wantActive ? eligibleActivate.value : eligibleDeactivate.value
  if (!targets.length) {
    error.value = wantActive
      ? 'Keine aktivierbaren Verträge ausgewählt.'
      : 'Keine aktiven Verträge ausgewählt.'
    return
  }
  void run(async (context) => {
    const uniqueUsers = new Set(targets.map((row) => row.user_id))
    let prefetched: Contract[] = []
    if (uniqueUsers.size === 1) {
      const [onlyUser] = [...uniqueUsers]
      prefetched = await contractRecords(context, true, onlyUser, true)
    } else {
      prefetched = await contractRecords(context, true, undefined, true)
    }
    let ok = 0
    let failed = 0
    for (const row of targets) {
      if (context.signal.aborted) return
      try {
        await setContractStatus(context, row, prefetched)
        ok++
      } catch {
        failed++
      }
    }
    if (!context.signal.aborted) {
      selectedIds.value = []
      nextNotice = failed
        ? `${ok} Vertrag/Verträge aktualisiert, ${failed} fehlgeschlagen (ggf. abgelaufen oder geändert).`
        : wantActive
          ? `${ok} Vertrag/Verträge aktiviert.`
          : `${ok} Vertrag/Verträge beendet.`
      retry.value++
    }
  })
}
function update(row: Contract, action: 'status' | 'receipt') {
  const key = action + row.id
  if (confirm.value !== key) {
    confirm.value = key
    return
  }
  void run(async (context) => {
    if (action === 'status') await setContractStatus(context, row)
    else {
      const request = receipts.get(row.id) ?? crypto.randomUUID()
      receipts.set(row.id, request)
      await acknowledge(context, row, request)
    }
    if (!context.signal.aborted) retry.value++
  })
}
function download(row: Contract) {
  void run(async (context) =>
    downloadContract({ ...context, config, ...(await authorizedPdf(context, row)) }),
  )
}
function upload(file: File, request: string) {
  void run(async (context) => {
    if (!files.value || !showPersonalSections.value) return
    try {
      await uploadDocument(
        context.client,
        context.session,
        config,
        { scope: 'personal', kind: 'contract' },
        file,
        request,
        context.signal,
      )
    } catch (cause) {
      if (!context.signal.aborted) error.value = uploadFailure(cause)
      return
    }
    const rows = await ownContractFiles(context)
    if (!context.signal.aborted) {
      files.value = rows
      uploadResetKey.value++
      notice.value = 'PDF hochgeladen. Die Registrierung erfolgt durch die Verwaltung.'
    }
  })
}
function downloadFile(file: ContractFile) {
  if (!file.current_version_id || file.status !== 'clean') return
  void run((context) =>
    downloadDocument({
      ...context,
      config,
      ownerId: context.session.user.id,
      documentId: file.id,
      expectedVersionId: file.current_version_id!,
    }),
  )
}
function removeContractFile(file: ContractFile) {
  void run(async (context) => {
    if (!files.value || !showPersonalSections.value) return
    try {
      await scopedRpc(context, 'rename_document', {
        p_id: file.id,
        p_name: file.original_name,
        p_delete: true,
      })
    } catch {
      if (!context.signal.aborted) {
        error.value =
          'Die Datei konnte nicht gelöscht werden. Verknüpfte Vertragsdateien können nicht entfernt werden.'
      }
      return
    }
    const rows = await ownContractFiles(context)
    if (!context.signal.aborted) {
      files.value = rows
      notice.value = 'Vertragsdatei gelöscht.'
    }
  })
}
function onRegistrationSaved() {
  registration.value = false
  nextNotice = 'Vertrag registriert.'
  retry.value++
}
function openContractDeletion(row: Contract) {
  if (!canDeleteContract.value || mine.value || busy.value) return
  confirm.value = ''
  error.value = notice.value = ''
  deleteTotal.value = 1
  deleteDone.value = 0
  advancingDelete = false
  deleteQueue.value = [row]
}
function startBulkDelete() {
  if (!canDeleteContract.value || mine.value || busy.value || !selectedIds.value.length) return
  const idSet = new Set(selectedIds.value)
  const targets = filtered.value.filter((row) => idSet.has(row.id))
  if (!targets.length) return
  confirm.value = ''
  error.value = notice.value = ''
  deleteTotal.value = targets.length
  deleteDone.value = 0
  advancingDelete = false
  deleteQueue.value = targets
}
function finishDeleteQueue(finished: number) {
  deleteQueue.value = []
  deleteTotal.value = 0
  deleteDone.value = 0
  advancingDelete = false
  if (!finished) return
  selectedIds.value = []
  nextNotice = finished === 1 ? 'Vertrag endgültig gelöscht.' : `${finished} Verträge endgültig gelöscht.`
  retry.value++
}
function onContractDeleted() {
  const current = deleteQueue.value[0]
  if (!current) return
  advancingDelete = true
  deleteDone.value++
  selectedIds.value = selectedIds.value.filter((id) => id !== current.id)
  const rest = deleteQueue.value.slice(1)
  deleteQueue.value = rest
  if (!rest.length) {
    finishDeleteQueue(deleteDone.value)
  }
}
function skipDeleteQueue() {
  const rest = deleteQueue.value.slice(1)
  advancingDelete = rest.length > 0
  deleteQueue.value = rest
  if (!rest.length) {
    finishDeleteQueue(deleteDone.value)
  }
}
function onDeleteDialogOpen(open: boolean) {
  if (open) return
  if (advancingDelete) {
    advancingDelete = false
    return
  }
  finishDeleteQueue(deleteDone.value)
}
</script>
<template>
  <div :class="embedded ? 'grid min-w-0 gap-4' : 'mx-auto grid w-full max-w-5xl min-w-0 gap-4'">
    <PageHeader
      v-if="!embedded"
      :level="2"
      accent="mint"
      :title="manager ? 'Vertragsverwaltung' : 'Meine Verträge'"
      :description="
        manager
          ? 'Registrierte Verträge prüfen, aktualisieren und neue Dokumente hinterlegen.'
          : 'Eigene Verträge, Vertragsdateien und Rahmenverträge einsehen.'
      "
    >
      <template #actions>
        <Button
          variant="outline"
          size="sm"
          shape="pill"
          :disabled="busy || !filtered.length"
          @click="exportContractsCsv(false)"
        >
          <Download class="size-4" aria-hidden="true" />
          CSV exportieren
        </Button>
        <Button v-if="manager" variant="brand" shape="pill" :disabled="busy" @click="registration = true"
          ><FilePlus2 aria-hidden="true" />Vertrag registrieren</Button
        >
      </template>
    </PageHeader>
    <div v-else class="flex flex-wrap items-center justify-end gap-2">
      <Button
        variant="outline"
        size="sm"
        shape="pill"
        :disabled="busy || !filtered.length"
        @click="exportContractsCsv(false)"
      >
        <Download class="size-4" aria-hidden="true" />
        CSV exportieren
      </Button>
    </div>
    <AsyncState v-if="failure" :state="failure" @retry="triggerRetry" />
    <AsyncState v-else-if="!ctx || !records" state="loading" variant="cards" />
    <template v-else>
      <Card accent="mint" class="grid min-w-0 gap-3 rounded-2xl">
        <div class="flex flex-wrap items-center gap-2" role="group" aria-label="Vertragskennzahlen">
          <Button
            size="sm"
            shape="pill"
            class="h-7 px-2.5 text-xs tabular-nums"
            :variant="statusFilter === 'all' && ackFilter === 'all' ? 'default' : 'outline'"
            :aria-pressed="statusFilter === 'all' && ackFilter === 'all'"
            @click="
              () => {
                statusFilter = 'all'
                ackFilter = 'all'
              }
            "
          >
            Gesamt: {{ kpis.total }}
          </Button>
          <Button
            size="sm"
            shape="pill"
            class="h-7 px-2.5 text-xs tabular-nums"
            :variant="statusFilter === 'active' ? 'tinted' : 'outline'"
            :aria-pressed="statusFilter === 'active'"
            @click="statusFilter = statusFilter === 'active' ? 'all' : 'active'"
          >
            Aktiv: {{ kpis.active }}
          </Button>
          <Button
            size="sm"
            shape="pill"
            class="h-7 px-2.5 text-xs tabular-nums"
            :variant="statusFilter === 'expiring' ? 'tinted' : 'outline'"
            :aria-pressed="statusFilter === 'expiring'"
            @click="statusFilter = statusFilter === 'expiring' ? 'all' : 'expiring'"
          >
            Bald ablaufend (≤ 30 Tage): {{ kpis.expiring }}
          </Button>
          <Button
            size="sm"
            shape="pill"
            class="h-7 px-2.5 text-xs tabular-nums"
            :variant="ackFilter === 'pending' ? 'tinted' : 'outline'"
            :aria-pressed="ackFilter === 'pending'"
            @click="ackFilter = ackFilter === 'pending' ? 'all' : 'pending'"
          >
            Bestätigung offen: {{ kpis.pendingAck }}
          </Button>
          <Badge v-if="refreshing" variant="neutral">Aktualisiert …</Badge>
        </div>
        <div class="flex flex-wrap items-center gap-3">
          <div class="min-w-0 flex-1 space-y-2">
            <ContractToolbar
              v-model:query="query"
              :count="filtered.length"
              :target="target"
              :manager="manager"
              :mine="mine"
              :busy="busy || refreshing"
              @reset-limit="limit = 25"
              @toggle-mine="mine = !mine"
              @retry="triggerRetry"
            />
          </div>
          <Popover v-model:open="filterOpen" align="end" class="w-80 sm:w-96">
            <template #trigger>
              <Button
                type="button"
                :variant="popoverFilterCount > 0 ? 'tinted' : 'outline'"
                size="sm"
                shape="pill"
                class="shrink-0 gap-1.5"
                :aria-expanded="filterOpen"
              >
                <SlidersHorizontal class="size-4" aria-hidden="true" />
                Filter &amp; Sortierung
                <Badge
                  v-if="popoverFilterCount > 0"
                  variant="info"
                  class="ml-0.5 px-1.5 py-0 text-[0.65rem] tabular-nums"
                >
                  {{ popoverFilterCount }}
                </Badge>
              </Button>
            </template>
            <div class="grid gap-3">
              <div class="flex items-center justify-between">
                <p class="text-sm font-semibold">Filter &amp; Sortierung</p>
                <Button
                  v-if="popoverFilterCount > 0"
                  type="button"
                  variant="ghost"
                  size="sm"
                  class="h-auto px-2 py-1 text-xs"
                  @click="resetAllFilters"
                >
                  Zurücksetzen
                </Button>
              </div>
              <label class="grid gap-1 text-xs font-medium text-muted-foreground">
                Status
                <Select v-model="statusFilter" aria-label="Vertragsstatus filtern" :disabled="busy">
                  <option value="all">Alle Status</option>
                  <option value="active">Aktiv</option>
                  <option value="expiring">Bald ablaufend (≤ 30 Tage)</option>
                  <option value="inactive">Inaktiv / Abgelaufen</option>
                  <option value="expired">Nur abgelaufen</option>
                </Select>
              </label>
              <label class="grid gap-1 text-xs font-medium text-muted-foreground">
                Art
                <Select v-model="kindFilter" aria-label="Vertragsart filtern" :disabled="busy">
                  <option value="all">Alle Arten</option>
                  <option value="master">Hauptvertrag</option>
                  <option value="addendum">Nachtrag</option>
                </Select>
              </label>
              <label class="grid gap-1 text-xs font-medium text-muted-foreground">
                Bestätigung
                <Select v-model="ackFilter" aria-label="Bestätigungsstatus filtern" :disabled="busy">
                  <option value="all">Alle Bestätigungen</option>
                  <option value="acknowledged">Bestätigt</option>
                  <option value="pending">Ausstehend</option>
                </Select>
              </label>
              <label class="grid gap-1 text-xs font-medium text-muted-foreground">
                Sortierung
                <Select v-model="sortBy" aria-label="Verträge sortieren" :disabled="busy">
                  <option value="newest">Neueste zuerst</option>
                  <option value="oldest">Älteste zuerst</option>
                  <option value="title">Titel (A–Z)</option>
                  <option value="expiry">Ablaufdatum</option>
                  <option value="person">Person (A–Z)</option>
                </Select>
              </label>
              <div v-if="session?.user.id" class="grid gap-2 border-t border-hairline/70 pt-3">
                <p class="flex items-center gap-1.5 text-xs font-semibold text-muted-foreground">
                  <Bookmark class="size-3.5" aria-hidden="true" />
                  Gespeicherte Ansichten
                </p>
                <form class="flex items-center gap-1.5" @submit.prevent="saveCurrentPreset">
                  <Input
                    v-model="presetName"
                    placeholder="Name der Ansicht"
                    aria-label="Name der Filteransicht"
                    maxlength="80"
                    class="h-8 min-w-0 flex-1 text-xs"
                  />
                  <Button
                    type="submit"
                    size="sm"
                    variant="outline"
                    shape="pill"
                    :disabled="!presetName.trim()"
                  >
                    Speichern
                  </Button>
                </form>
                <div v-if="presets.length" class="flex flex-wrap gap-1.5">
                  <div
                    v-for="preset in presets"
                    :key="preset.id"
                    class="inline-flex items-center overflow-hidden rounded-full border border-hairline bg-surface-muted/40"
                  >
                    <Button
                      size="sm"
                      variant="ghost"
                      class="h-7 rounded-none px-2.5 text-xs"
                      @click="applyPreset(preset)"
                    >
                      {{ preset.name }}
                    </Button>
                    <Button
                      size="icon-sm"
                      variant="ghost"
                      class="size-7 rounded-none px-1.5 text-muted-foreground hover:text-danger"
                      :aria-label="`Filteransicht ${preset.name} löschen`"
                      @click="removePreset(preset.id)"
                    >
                      <X class="size-3" aria-hidden="true" />
                    </Button>
                  </div>
                </div>
              </div>
            </div>
          </Popover>
        </div>
        <div v-if="activeFilters.length" class="flex flex-wrap items-center gap-1.5">
          <Button
            v-for="pill in activeFilters"
            :key="pill.key"
            size="sm"
            variant="secondary"
            shape="pill"
            class="h-7 gap-1 px-2.5 text-xs"
            :disabled="busy"
            @click="pill.clear()"
          >
            {{ pill.label }}
            <X class="size-3" aria-hidden="true" />
          </Button>
          <Button
            v-if="activeFilters.length > 1"
            size="sm"
            variant="ghost"
            shape="pill"
            class="h-7 px-2.5 text-xs"
            :disabled="busy"
            @click="resetAllFilters"
          >
            Filter zurücksetzen
          </Button>
        </div>
        <BulkSelectionBar
          v-if="showBulkBar"
          :count="selectedIds.length"
          :total="filtered.slice(0, limit).filter(isSelectable).length"
          :busy="busy"
          always-show
          @select-all="selectAllVisible"
          @clear="clearSelection"
        >
          <template v-if="selectedIds.length" #actions>
            <Button
              size="sm"
              variant="outline"
              shape="pill"
              :disabled="busy"
              @click="exportContractsCsv(true)"
            >
              <Download class="size-3.5" aria-hidden="true" />
              Auswahl CSV ({{ selectedIds.length }})
            </Button>
            <Button
              v-if="eligibleDownload.length"
              size="sm"
              variant="outline"
              shape="pill"
              :disabled="busy"
              @click="downloadSelectedPdfs"
            >
              <Download class="size-3.5" aria-hidden="true" />
              Auswahl PDF ({{ eligibleDownload.length }})
            </Button>
            <Button
              v-if="eligibleAcknowledge.length"
              size="sm"
              variant="brand"
              shape="pill"
              :disabled="busy"
              @click="confirmBulk = 'acknowledge'"
            >
              <CheckCheck class="size-3.5" aria-hidden="true" />
              Empfang bestätigen ({{ eligibleAcknowledge.length }})
            </Button>
            <template v-if="manager && !mine">
              <Button
                size="sm"
                variant="outline"
                shape="pill"
                :disabled="busy || !eligibleActivate.length"
                @click="confirmBulk = 'activate'"
              >
                Aktivieren ({{ eligibleActivate.length }})
              </Button>
              <Button
                size="sm"
                variant="destructive"
                shape="pill"
                :disabled="busy || !eligibleDeactivate.length"
                @click="confirmBulk = 'deactivate'"
              >
                Beenden ({{ eligibleDeactivate.length }})
              </Button>
              <Button
                v-if="canDeleteContract"
                size="sm"
                variant="destructive"
                shape="pill"
                :disabled="busy"
                @click="startBulkDelete"
              >
                <Trash2 class="size-3.5" aria-hidden="true" />
                Endgültig löschen ({{ selectedIds.length }})
              </Button>
            </template>
          </template>
        </BulkSelectionBar>
        <Alert v-if="error" tone="destructive">{{ error }}</Alert>
        <Alert v-if="notice" tone="success">{{ notice }}</Alert>
      </Card>
      <Alert
        v-if="filesFailed && showPersonalSections"
        tone="destructive"
        class="flex flex-wrap items-center justify-between gap-2"
      >
        <span>Eigene Vertragsdateien konnten nicht geladen werden.</span>
        <Button size="sm" variant="outline" shape="pill" @click="triggerRetry">Erneut versuchen</Button>
      </Alert>
      <ContractFilesCard
        v-if="files && showPersonalSections"
        :files="files"
        :busy="busy"
        :deletable="true"
        :upload-reset-key="uploadResetKey"
        @upload="upload"
        @download-file="downloadFile"
        @remove-file="removeContractFile"
      />
      <Alert
        v-if="companyFailed && showPersonalSections"
        tone="destructive"
        class="flex flex-wrap items-center justify-between gap-2"
      >
        <span>Rahmenverträge deiner Unternehmen konnten nicht geladen werden.</span>
        <Button size="sm" variant="outline" shape="pill" @click="triggerRetry">Erneut versuchen</Button>
      </Alert>
      <Card
        v-if="companies.length && showPersonalSections"
        accent="mint"
        class="grid min-w-0 gap-3 rounded-2xl"
        ><h3 class="font-display font-semibold">Rahmenverträge meiner Unternehmen</h3>
        <CompanyContracts v-for="company in companies" :key="company.id" :ctx="ctx" :company="company" />
      </Card>
      <div
        v-if="!filtered.length && !(showPersonalSections && companies.length)"
        class="grid justify-items-center gap-3 py-4"
      >
        <AsyncState
          state="empty"
          :message="
            activeFilters.length
              ? 'Keine Verträge entsprechen den aktuellen Filtern.'
              : 'Keine registrierten Verträge gefunden.'
          "
        />
        <Button v-if="activeFilters.length" variant="outline" size="sm" shape="pill" @click="resetAllFilters">
          Filter zurücksetzen
        </Button>
      </div>
      <div
        v-if="filtered.length"
        class="grid min-w-0 gap-4"
        @pointerdown.capture="nextShiftKey = $event.shiftKey"
      >
        <ContractCard
          v-for="row in filtered.slice(0, limit)"
          :key="row.id"
          :contract="row"
          :manager="manager"
          :mine="mine"
          :is-own="row.user_id === session?.user.id"
          :busy="busy"
          :confirm-key="confirm"
          :deletable="canDeleteContract && !mine"
          :selectable="isSelectable(row)"
          :selected="selectedIds.includes(row.id)"
          @preview="openPreview"
          @download="download"
          @update="update"
          @cancel-confirm="confirm = ''"
          @remove="openContractDeletion"
          @toggle-select="toggleSelect"
        />
      </div>
      <InfiniteSentinel v-if="filtered.length > limit" @visible="limit += 25" />
      <Dialog
        v-if="manager && registration"
        :open="registration"
        title="Unterzeichneten Vertrag registrieren"
        description="Prüfe das PDF und die Laufzeitdaten, bevor der Vertrag registriert wird."
        class="max-h-[92dvh] w-[min(46rem,calc(100%-2rem))]"
        @update:open="!$event && (registration = false)"
      >
        <ContractRegistration
          :ctx="ctx"
          :target="target"
          :records="records"
          @close="registration = false"
          @saved="onRegistrationSaved"
        />
      </Dialog>
      <Dialog
        v-if="confirmBulk"
        :open="!!confirmBulk"
        :title="
          confirmBulk === 'activate'
            ? 'Ausgewählte Verträge aktivieren'
            : confirmBulk === 'acknowledge'
              ? 'Empfang gesammelt bestätigen'
              : 'Ausgewählte Verträge beenden'
        "
        :description="
          confirmBulk === 'activate'
            ? `${eligibleActivate.length} aktivierbare Verträge.`
            : confirmBulk === 'acknowledge'
              ? `${eligibleAcknowledge.length} unbestätigte eigene Verträge.`
              : `${eligibleDeactivate.length} aktive Verträge.`
        "
        @update:open="!$event && !busy && (confirmBulk = null)"
      >
        <p class="text-sm text-muted-foreground">
          {{
            confirmBulk === 'activate'
              ? 'Nicht abgelaufene inaktive Verträge in der Auswahl werden aktiviert.'
              : confirmBulk === 'acknowledge'
                ? 'Der Empfang der ausgewählten eigenen Vertragsversionen wird bestätigt.'
                : 'Die ausgewählten aktiven Verträge werden auf „Abgelaufen“ gesetzt.'
          }}
        </p>
        <template #footer>
          <div class="flex flex-wrap justify-end gap-2">
            <Button variant="outline" shape="pill" :disabled="busy" @click="confirmBulk = null"
              >Abbrechen</Button
            >
            <Button
              :variant="confirmBulk === 'deactivate' ? 'destructive' : 'default'"
              shape="pill"
              :disabled="busy"
              @click="runBulkAction"
            >
              {{
                confirmBulk === 'activate'
                  ? 'Aktivieren bestätigen'
                  : confirmBulk === 'acknowledge'
                    ? 'Empfang bestätigen'
                    : 'Beenden bestätigen'
              }}
            </Button>
          </div>
        </template>
      </Dialog>
      <PermanentDeletionDialog
        v-if="ctx && activeDeleteTarget"
        :key="activeDeleteTarget.id"
        :open="true"
        :ctx="ctx"
        kind="contract"
        :target-id="activeDeleteTarget.id"
        :target-label="
          deleteTotal > 1
            ? `${deleteDone + 1} / ${deleteTotal}: ${activeDeleteTarget.title}`
            : activeDeleteTarget.title
        "
        :can-skip="deleteQueue.length > 1"
        @update:open="onDeleteDialogOpen"
        @deleted="onContractDeleted"
        @skip="skipDeleteQueue"
      />
      <Dialog
        v-if="previewOpen"
        :open="previewOpen"
        :title="previewContract?.title || 'Vertragsvorschau'"
        description="Signierte PDF-Vorschau des Vertrags."
        class="max-h-[92dvh] w-[min(60rem,calc(100%-2rem))]"
        @update:open="closePreview"
      >
        <div class="grid gap-3">
          <AsyncState v-if="previewBusy" state="loading" />
          <Alert v-else-if="previewError" tone="destructive">{{ previewError }}</Alert>
          <iframe
            v-else-if="previewUrl"
            :src="previewUrl"
            :title="previewContract?.title || 'Vertragsvorschau'"
            class="h-[min(70dvh,44rem)] w-full rounded-xl border border-hairline bg-card"
          />
        </div>
        <template #footer>
          <div class="flex flex-wrap justify-end gap-2">
            <Button variant="outline" shape="pill" @click="closePreview(false)">Schließen</Button>
            <Button
              v-if="previewContract"
              variant="brand"
              shape="pill"
              :disabled="busy"
              @click="download(previewContract)"
            >
              <Download class="size-4" aria-hidden="true" />
              PDF herunterladen
            </Button>
          </div>
        </template>
      </Dialog>
    </template>
  </div>
</template>
