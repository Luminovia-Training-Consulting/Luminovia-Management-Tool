import { useRoute, useRuntimeConfig } from '#app'
import { computed, onScopeDispose, ref, shallowRef, toValue, watch, type MaybeRefOrGetter } from 'vue'
import { z } from 'zod'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { membershipCompanies, type ContractCompany } from '~/lib/company-contracts'
import { companyFailure, type CompanyContext } from '~/lib/company-directory'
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
import { abortSignalAny } from '~/lib/abort-signal'
import { safeRandomUuid } from '~/lib/random-uuid'

export type ContractStatusFilter = 'all' | 'active' | 'expiring' | 'inactive' | 'expired'
export type ContractKindFilter = 'all' | 'master' | 'addendum'
export type ContractAckFilter = 'all' | 'acknowledged' | 'pending'
export type ContractSortBy = 'newest' | 'oldest' | 'title' | 'expiry' | 'person'
export type ContractBulkMode = 'activate' | 'deactivate' | 'acknowledge'

export interface ContractFilterPreset {
  query: string
  statusFilter: ContractStatusFilter
  kindFilter: ContractKindFilter
  ackFilter: ContractAckFilter
  sortBy: ContractSortBy
  mine: boolean
}

export interface ContractFilterPill {
  key: string
  label: string
  clear: () => void
}

export interface ContractKpis {
  total: number
  active: number
  expiring: number
  pendingAck: number
}

const EXPIRING_SOON_MS = 30 * 86_400_000

/** Manages contract directory loading, filtering, presets, previews, bulk actions, files, and deletion queues. */
export function useContractsWorkspace(embedded: MaybeRefOrGetter<boolean>) {
  const route = useRoute()
  const client = usePortal()
  const { session, permissions } = usePortalAuth()
  const { roles, loaded: rolesLoaded, error: rolesError, retry: retryRoles } = useSessionRoles()
  const config = useRuntimeConfig().public
  const currentUserId = computed(() => session.value?.user.id)
  const manager = computed(
    () =>
      !toValue(embedded) &&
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
  const confirmBulk = ref<ContractBulkMode | null>(null)
  const query = ref('')
  const statusFilter = ref<ContractStatusFilter>('all')
  const kindFilter = ref<ContractKindFilter>('all')
  const ackFilter = ref<ContractAckFilter>('all')
  const sortBy = ref<ContractSortBy>('newest')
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
      const signal = abortSignalAny([context.signal, ctrl.signal])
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
    [() => currentUserId.value ?? '', presetScope],
    ([userId, scopeName]) => {
      presets.value = userId ? loadFilterPresets<ContractFilterPreset>(scopeName, userId) : []
    },
    { immediate: true },
  )

  function saveCurrentPreset() {
    const userId = currentUserId.value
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
    const userId = currentUserId.value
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
      row.user_id === currentUserId.value &&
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
    return all.filter((row) => row.user_id === currentUserId.value)
  })

  const kpis = computed<ContractKpis>(() => {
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

  const visibleContracts = computed(() => filtered.value.slice(0, limit.value))
  const visibleSelectableCount = computed(() => visibleContracts.value.filter(isSelectable).length)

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

  const activeFilters = computed<ContractFilterPill[]>(() => {
    const pills: ContractFilterPill[] = []
    if (query.value.trim()) {
      pills.push({
        key: 'query',
        label: `Suche: ${query.value.trim()}`,
        clear: () => {
          query.value = ''
        },
      })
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
        clear: () => {
          statusFilter.value = 'all'
        },
      })
    }
    if (kindFilter.value !== 'all') {
      pills.push({
        key: 'kind',
        label: `Art: ${kindFilter.value === 'master' ? 'Hauptvertrag' : 'Nachtrag'}`,
        clear: () => {
          kindFilter.value = 'all'
        },
      })
    }
    if (ackFilter.value !== 'all') {
      pills.push({
        key: 'ack',
        label: `Bestätigung: ${ackFilter.value === 'acknowledged' ? 'Bestätigt' : 'Ausstehend'}`,
        clear: () => {
          ackFilter.value = 'all'
        },
      })
    }
    if (mine.value) {
      pills.push({
        key: 'mine',
        label: 'Nur meine Verträge',
        clear: () => {
          mine.value = false
        },
      })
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
        clear: () => {
          sortBy.value = 'newest'
        },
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
    [() => currentUserId.value ?? '', permissions, () => route.fullPath, retry],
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
      const scopedCtx = { ...context, signal: abortSignalAny([ctrl.signal, context.signal]) }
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

  async function run(action: (context: CompanyContext) => Promise<void>) {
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
    const selectableIds = visibleContracts.value.filter(isSelectable).map((row) => row.id)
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
    selectedIds.value = visibleContracts.value.filter(isSelectable).map((row) => row.id)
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
            const request = receipts.get(row.id) ?? safeRandomUuid()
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
      const prefetched =
        uniqueUsers.size === 1
          ? await contractRecords(context, true, [...uniqueUsers][0], true)
          : await contractRecords(context, true, undefined, true)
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
        const request = receipts.get(row.id) ?? safeRandomUuid()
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
    advancingDelete = false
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

  return {
    currentUserId,
    manager,
    target,
    ctx,
    records,
    files,
    companies,
    failure,
    filesFailed,
    companyFailed,
    busy,
    refreshing,
    registration,
    filterOpen,
    uploadResetKey,
    canDeleteContract,
    deleteQueue,
    deleteTotal,
    deleteDone,
    activeDeleteTarget,
    previewOpen,
    previewContract,
    previewUrl,
    previewBusy,
    previewError,
    selectedIds,
    nextShiftKey,
    confirmBulk,
    query,
    statusFilter,
    kindFilter,
    ackFilter,
    sortBy,
    limit,
    mine,
    presets,
    presetName,
    confirm,
    error,
    notice,
    popoverFilterCount,
    showPersonalSections,
    kpis,
    filtered,
    visibleContracts,
    visibleSelectableCount,
    eligibleActivate,
    eligibleDeactivate,
    eligibleAcknowledge,
    eligibleDownload,
    showBulkBar,
    activeFilters,
    isSelectable,
    openPreview,
    closePreview,
    saveCurrentPreset,
    applyPreset,
    removePreset,
    resetAllFilters,
    triggerRetry,
    toggleSelect,
    selectAllVisible,
    clearSelection,
    exportContractsCsv,
    downloadSelectedPdfs,
    runBulkAction,
    update,
    download,
    upload,
    downloadFile,
    removeContractFile,
    onRegistrationSaved,
    openContractDeletion,
    startBulkDelete,
    onContractDeleted,
    skipDeleteQueue,
    onDeleteDialogOpen,
  }
}
