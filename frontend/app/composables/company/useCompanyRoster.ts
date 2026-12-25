import { computed, onBeforeUnmount, onMounted, onScopeDispose, ref, shallowRef, watch } from 'vue'
import type { ToggleGroupChoice } from '~/components/atoms/PortalToggleGroup.vue'
import type { ActiveCompany, CompanyContext } from '~/lib/company-directory'
import {
  changeRoster,
  isBlockConflict,
  readRoster,
  restrictions,
  setRestriction,
  type CompanyLecturerBlock,
  type Restrictions,
  type Roster,
} from '~/lib/company-roster'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { selectItem } from '~/lib/select-items'
import { abortSignalAny } from '~/lib/abort-signal'

export type RosterStatusFilter = 'all' | 'allowed' | 'blocked' | 'pool'
export type RosterBulkAction = 'block' | 'unblock' | null

export interface CompanyRosterProps {
  ctx: CompanyContext
  company: ActiveCompany
  autoLoadBlocks: boolean
  autoLoadRoster: boolean
  embedded: boolean
}

export function useCompanyRoster(props: CompanyRosterProps) {
  const ctrl = new AbortController()
  onScopeDispose(() => ctrl.abort())
  const ctx = { ...props.ctx, signal: abortSignalAny([ctrl.signal, props.ctx.signal]) }

  const roster = shallowRef<Roster>()
  const list = shallowRef<Restrictions>()
  const selected = shallowRef<CompanyLecturerBlock>()
  const candidate = ref('')
  const selectedCandidateIds = shallowRef<string[]>([])
  const poolSearch = ref('')
  const selectedMemberIds = shallowRef<string[]>([])
  const confirmBulkRemovePool = ref(false)
  const search = ref('')
  const applied = ref('')
  const statusFilter = ref<RosterStatusFilter>('all')
  const selectedIds = shallowRef<string[]>([])
  const confirmBulk = ref<RosterBulkAction>(null)
  const pending = ref('')
  const busy = ref(false)
  const notice = ref('')
  const noticeTone = ref<'info' | 'success' | 'destructive'>('info')
  const copiedKey = ref('')
  let copyTimer: ReturnType<typeof setTimeout> | undefined
  onBeforeUnmount(() => clearTimeout(copyTimer))

  async function copyLecturerId(key: string, id: string) {
    if (!id) return
    try {
      await navigator.clipboard.writeText(id)
      copiedKey.value = key
      clearTimeout(copyTimer)
      copyTimer = setTimeout(() => {
        if (copiedKey.value === key) copiedKey.value = ''
      }, 2000)
    } catch {
      copiedKey.value = ''
    }
  }

  const filteredMembers = computed(() => {
    const rows = roster.value?.members ?? []
    const term = poolSearch.value.trim().toLocaleLowerCase('de')
    if (!term) return rows
    return rows.filter(
      (row) => row.display_name.toLocaleLowerCase('de').includes(term) || row.id.toLowerCase().includes(term),
    )
  })
  const filteredCandidates = computed(() => {
    const rows = roster.value?.candidates ?? []
    const term = poolSearch.value.trim().toLocaleLowerCase('de')
    if (!term) return rows
    return rows.filter(
      (row) =>
        row.id === candidate.value ||
        row.display_name.toLocaleLowerCase('de').includes(term) ||
        row.id.toLowerCase().includes(term),
    )
  })
  watch(poolSearch, () => {
    const allowed = new Set(filteredMembers.value.map((row) => row.id))
    const pruned = selectedMemberIds.value.filter((id) => allowed.has(id))
    if (pruned.length !== selectedMemberIds.value.length) selectedMemberIds.value = pruned
    const allowedCand = new Set(filteredCandidates.value.map((row) => row.id))
    const prunedCand = selectedCandidateIds.value.filter((id) => allowedCand.has(id))
    if (prunedCand.length !== selectedCandidateIds.value.length) selectedCandidateIds.value = prunedCand
  })

  function toggleCandidateSelect(id: string, checked: boolean) {
    if (checked) {
      if (!selectedCandidateIds.value.includes(id))
        selectedCandidateIds.value = [...selectedCandidateIds.value, id]
    } else {
      selectedCandidateIds.value = selectedCandidateIds.value.filter((item) => item !== id)
    }
  }
  function selectAllCandidates() {
    selectedCandidateIds.value = filteredCandidates.value.map((row) => row.id)
  }
  function clearCandidateSelection() {
    selectedCandidateIds.value = []
  }
  function toggleMemberSelect(id: string, checked: boolean) {
    if (checked) {
      if (!selectedMemberIds.value.includes(id)) selectedMemberIds.value = [...selectedMemberIds.value, id]
    } else {
      selectedMemberIds.value = selectedMemberIds.value.filter((item) => item !== id)
    }
  }
  function selectAllMembers() {
    selectedMemberIds.value = filteredMembers.value.map((row) => row.id)
  }
  function clearMemberSelection() {
    selectedMemberIds.value = []
  }

  function exportPoolCsv() {
    const idSet = new Set(selectedMemberIds.value)
    const targets = selectedMemberIds.value.length
      ? filteredMembers.value.filter((row) => idSet.has(row.id))
      : filteredMembers.value
    if (!targets.length) return
    downloadCsv(
      `luminovia-dozentenpool-${props.company.id.slice(0, 8)}.csv`,
      ['Unternehmen', 'Lehrkraft', 'Lehrkraft-ID'],
      targets.map((row) => [props.company.name, row.display_name, row.id]),
    )
  }
  function exportPoolJson() {
    const idSet = new Set(selectedMemberIds.value)
    const targets = selectedMemberIds.value.length
      ? filteredMembers.value.filter((row) => idSet.has(row.id))
      : filteredMembers.value
    if (!targets.length) return
    saveBlob(
      new Blob(
        [
          JSON.stringify(
            {
              company_id: props.company.id,
              company_name: props.company.name,
              exported_at: new Date().toISOString(),
              count: targets.length,
              members: targets,
            },
            null,
            2,
          ),
        ],
        { type: 'application/json' },
      ),
      `luminovia-dozentenpool-${props.company.id.slice(0, 8)}.json`,
    )
  }

  const memberIds = computed(() => new Set((roster.value?.members ?? []).map((row) => row.id)))
  const blockedCount = computed(() => list.value?.rows.filter((row) => row.blocked).length ?? 0)
  const allowedCount = computed(() => list.value?.rows.filter((row) => !row.blocked).length ?? 0)
  const poolCount = computed(
    () => list.value?.rows.filter((row) => memberIds.value.has(row.lecturer_id)).length ?? 0,
  )
  const filterItems = computed<ToggleGroupChoice[]>(() => [
    { value: 'all', label: list.value ? `Alle (${list.value.rows.length})` : 'Alle' },
    { value: 'allowed', label: `Freigegeben (${allowedCount.value})` },
    { value: 'blocked', label: `Gesperrt (${blockedCount.value})` },
    { value: 'pool', label: `Im Pool (${poolCount.value})` },
  ])
  function onFilterChange(value: unknown) {
    if (value === 'all' || value === 'allowed' || value === 'blocked' || value === 'pool') {
      statusFilter.value = value
      selectedIds.value = []
    }
  }
  const clientFilterActive = computed(() => Boolean(list.value && !list.value.more && !applied.value.trim()))
  const visibleRows = computed(() => {
    const rows = list.value?.rows ?? []
    const term = clientFilterActive.value ? search.value.trim().toLocaleLowerCase('de') : ''
    return rows.filter((row) => {
      if (statusFilter.value === 'allowed' && row.blocked) return false
      if (statusFilter.value === 'blocked' && !row.blocked) return false
      if (statusFilter.value === 'pool' && !memberIds.value.has(row.lecturer_id)) return false
      if (term && !row.display_name.toLocaleLowerCase('de').includes(term)) return false
      return true
    })
  })

  function exportBlocksCsv() {
    const idSet = new Set(selectedIds.value)
    const targets = selectedIds.value.length
      ? visibleRows.value.filter((row) => idSet.has(row.lecturer_id))
      : visibleRows.value
    if (!targets.length) return
    downloadCsv(
      `luminovia-dozentensperren-${props.company.id.slice(0, 8)}.csv`,
      ['Unternehmen', 'Lehrkraft', 'Status', 'Im Pool', 'Lehrkraft-ID'],
      targets.map((row) => [
        props.company.name,
        row.display_name,
        row.blocked ? 'Gesperrt' : 'Freigegeben',
        memberIds.value.has(row.lecturer_id) ? 'Ja' : 'Nein',
        row.lecturer_id,
      ]),
    )
  }
  function exportBlocksJson() {
    const idSet = new Set(selectedIds.value)
    const targets = selectedIds.value.length
      ? visibleRows.value.filter((row) => idSet.has(row.lecturer_id))
      : visibleRows.value
    if (!targets.length) return
    saveBlob(
      new Blob(
        [
          JSON.stringify(
            {
              company_id: props.company.id,
              company_name: props.company.name,
              exported_at: new Date().toISOString(),
              count: targets.length,
              blocks: targets.map((row) => ({ ...row, in_pool: memberIds.value.has(row.lecturer_id) })),
            },
            null,
            2,
          ),
        ],
        { type: 'application/json' },
      ),
      `luminovia-dozentensperren-${props.company.id.slice(0, 8)}.json`,
    )
  }

  function toggleSelect(lecturerId: string, checked: boolean) {
    if (checked) {
      if (!selectedIds.value.includes(lecturerId)) selectedIds.value = [...selectedIds.value, lecturerId]
    } else {
      selectedIds.value = selectedIds.value.filter((item) => item !== lecturerId)
    }
  }
  function selectAllVisible() {
    selectedIds.value = visibleRows.value.map((row) => row.lecturer_id)
  }
  function clearSelection() {
    selectedIds.value = []
  }

  async function request(action: () => Promise<void>, mutation = false, onConflict?: () => Promise<void>) {
    if (busy.value) return
    busy.value = true
    notice.value = ''
    try {
      await action()
      if (mutation && !ctx.signal.aborted) {
        notice.value = 'Änderung bestätigt.'
        noticeTone.value = 'success'
      }
    } catch (error) {
      if (onConflict && isBlockConflict(error) && !ctx.signal.aborted) {
        try {
          await onConflict()
          if (!ctx.signal.aborted) {
            notice.value = 'Der Status hat sich geändert. Der aktuelle Stand wurde neu geladen.'
            noticeTone.value = 'info'
          }
          return
        } catch {
          // Fall through to full reset if reload also fails.
        }
      }
      if (!ctx.signal.aborted) {
        notice.value = 'Keine Bestätigung. Der zuletzt geladene Stand bleibt sichtbar; bitte aktualisieren.'
        noticeTone.value = 'destructive'
      }
    } finally {
      busy.value = false
      pending.value = ''
      selected.value = undefined
      candidate.value = ''
    }
  }

  async function loadRoster() {
    roster.value = await readRoster(ctx, props.company)
    selectedMemberIds.value = []
    selectedCandidateIds.value = []
  }
  async function loadList(preserveApplied = false) {
    if (!preserveApplied) applied.value = search.value
    list.value = await restrictions(ctx, props.company, applied.value)
    selectedIds.value = []
  }
  async function reloadBoth() {
    const [rosterResult, blocksResult] = await Promise.allSettled([loadRoster(), loadList(true)])
    if (rosterResult.status === 'rejected' && blocksResult.status === 'rejected') {
      throw rosterResult.reason
    }
  }

  function assign(id: string, remove: boolean) {
    const previous = roster.value
    if (!previous) return
    void request(async () => {
      await changeRoster(ctx, props.company, previous, id, remove)
      await reloadBoth()
    }, true)
  }

  async function runBulkAddPool() {
    const previous = roster.value
    if (!previous || !previous.can_add || busy.value || !selectedCandidateIds.value.length) return
    const idSet = new Set(selectedCandidateIds.value)
    const targets = previous.candidates.filter((row) => idSet.has(row.id))
    if (!targets.length) return
    busy.value = true
    notice.value = ''
    let ok = 0
    let failed = 0
    try {
      for (const entry of targets) {
        if (ctx.signal.aborted) return
        try {
          await changeRoster(ctx, props.company, previous, entry.id, false)
          ok++
        } catch {
          failed++
        }
      }
      if (ctx.signal.aborted) return
      await reloadBoth()
      if (ok && !failed) {
        notice.value = `${ok} Lehrkraft/Lehrkräfte dem Pool zugeordnet.`
        noticeTone.value = 'success'
      } else if (ok && failed) {
        notice.value = `${ok} zugeordnet, ${failed} konnten nicht zugeordnet werden. Liste wurde aktualisiert.`
        noticeTone.value = 'info'
      } else {
        notice.value = `${failed} Zuordnung(en) konnten nicht bestätigt werden.`
        noticeTone.value = 'destructive'
      }
    } finally {
      if (!ctx.signal.aborted) {
        busy.value = false
        selectedCandidateIds.value = []
      }
    }
  }

  async function runBulkRemovePool() {
    confirmBulkRemovePool.value = false
    const previous = roster.value
    if (!previous || busy.value || !selectedMemberIds.value.length) return
    const idSet = new Set(selectedMemberIds.value)
    const targets = previous.members.filter((row) => idSet.has(row.id))
    if (!targets.length) return
    busy.value = true
    notice.value = ''
    let ok = 0
    let failed = 0
    try {
      for (const member of targets) {
        if (ctx.signal.aborted) return
        try {
          await changeRoster(ctx, props.company, previous, member.id, true)
          ok++
        } catch {
          failed++
        }
      }
      if (ctx.signal.aborted) return
      await reloadBoth()
      if (ok && !failed) {
        notice.value = `${ok} Lehrkraft/Lehrkräfte aus dem Pool entfernt.`
        noticeTone.value = 'success'
      } else if (ok && failed) {
        notice.value = `${ok} entfernt, ${failed} konnten nicht entfernt werden. Liste wurde aktualisiert.`
        noticeTone.value = 'info'
      } else {
        notice.value = `${failed} Zuordnung(en) konnten nicht aufgehoben werden.`
        noticeTone.value = 'destructive'
      }
    } finally {
      if (!ctx.signal.aborted) {
        busy.value = false
        selectedMemberIds.value = []
      }
    }
  }

  function toggle(entry: CompanyLecturerBlock) {
    const previous = list.value
    if (!previous) return
    void request(
      async () => {
        await setRestriction(ctx, props.company, previous, entry)
        await reloadBoth()
      },
      true,
      reloadBoth,
    )
  }

  async function runBulkRestriction() {
    const action = confirmBulk.value
    confirmBulk.value = null
    const previous = list.value
    if (!action || !previous || !previous.can_write || busy.value || !selectedIds.value.length) return
    const targetBlocked = action === 'block'
    const idSet = new Set(selectedIds.value)
    const targets = previous.rows.filter((row) => idSet.has(row.lecturer_id) && row.blocked !== targetBlocked)
    if (!targets.length) {
      notice.value = targetBlocked
        ? 'Keine freigegebenen Lehrkräfte ausgewählt.'
        : 'Keine gesperrten Lehrkräfte ausgewählt.'
      noticeTone.value = 'info'
      return
    }
    busy.value = true
    notice.value = ''
    let succeeded = 0
    let failed = 0
    try {
      for (const entry of targets) {
        if (ctx.signal.aborted) return
        try {
          await setRestriction(ctx, props.company, previous, entry)
          succeeded++
        } catch {
          failed++
        }
      }
      if (ctx.signal.aborted) return
      await reloadBoth()
      if (succeeded && !failed) {
        notice.value = targetBlocked
          ? `${succeeded} Lehrkraft/Lehrkräfte gesperrt.`
          : `${succeeded} Lehrkraft/Lehrkräfte freigegeben.`
        noticeTone.value = 'success'
      } else if (succeeded && failed) {
        notice.value = `${succeeded} geändert, ${failed} konnten nicht bestätigt werden. Liste wurde aktualisiert.`
        noticeTone.value = 'info'
      } else {
        notice.value = `${failed} Änderung(en) konnten nicht bestätigt werden. Bitte prüfe den aktuellen Stand.`
        noticeTone.value = 'destructive'
      }
    } finally {
      if (!ctx.signal.aborted) {
        busy.value = false
        selectedIds.value = []
        selected.value = undefined
      }
    }
  }

  let searchTimer: ReturnType<typeof setTimeout> | undefined
  onScopeDispose(() => clearTimeout(searchTimer))
  watch(search, (value) => {
    clearTimeout(searchTimer)
    const visibleSet = new Set(visibleRows.value.map((row) => row.lecturer_id))
    const pruned = selectedIds.value.filter((id) => visibleSet.has(id))
    if (pruned.length !== selectedIds.value.length) selectedIds.value = pruned
    if (!list.value || value === applied.value || clientFilterActive.value) return
    searchTimer = setTimeout(() => {
      if (busy.value) return
      void request(loadList)
    }, 350)
  })

  const candidateItems = computed(() => [
    selectItem('Bitte auswählen', ''),
    ...filteredCandidates.value.map((row) => selectItem(row.display_name, row.id)),
  ])

  onMounted(() => {
    if (props.autoLoadBlocks && props.autoLoadRoster) void request(reloadBoth)
    else if (props.autoLoadBlocks) void request(loadList)
    else if (props.autoLoadRoster) void request(loadRoster)
  })

  return {
    roster,
    list,
    selected,
    candidate,
    selectedCandidateIds,
    poolSearch,
    selectedMemberIds,
    confirmBulkRemovePool,
    search,
    statusFilter,
    selectedIds,
    confirmBulk,
    pending,
    busy,
    notice,
    noticeTone,
    copiedKey,
    copyLecturerId,
    filteredMembers,
    filteredCandidates,
    toggleCandidateSelect,
    selectAllCandidates,
    clearCandidateSelection,
    toggleMemberSelect,
    selectAllMembers,
    clearMemberSelection,
    exportPoolCsv,
    exportPoolJson,
    memberIds,
    filterItems,
    onFilterChange,
    visibleRows,
    exportBlocksCsv,
    exportBlocksJson,
    toggleSelect,
    selectAllVisible,
    clearSelection,
    request,
    loadRoster,
    loadList,
    assign,
    runBulkAddPool,
    runBulkRemovePool,
    toggle,
    runBulkRestriction,
    candidateItems,
  }
}
