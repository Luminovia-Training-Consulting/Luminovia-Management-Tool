import { computed, ref, shallowRef, type ComputedRef, type Ref } from 'vue'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import {
  fetchDirectory,
  fetchEnquiries,
  nextEnquiryStatuses,
  statuses,
  type EnquiryContext,
} from '~/lib/enquiry-desk'
import { safeRandomUuid } from '~/lib/random-uuid'
import { shortInstant } from '~/lib/review-command'
import type { ScopedRpc } from '~/lib/scoped-rpc'
import { selectItem, type PortalSelectItem } from '~/lib/select-items'

export type EnquiryInboxItem = Awaited<ReturnType<typeof fetchEnquiries>>['items'][number]
export type EnquiryBulkMode = 'assign' | 'status' | 'note' | null

export function useEnquiriesInboxBulk(opts: {
  request: Ref<ScopedRpc | undefined>
  actorId: ComputedRef<string>
  visibleItems: ComputedRef<EnquiryInboxItem[]>
  reload: () => void
}) {
  const selectedIds = shallowRef<string[]>([])
  const directory = shallowRef<EnquiryContext>()
  const bulkMode = ref<EnquiryBulkMode>(null)
  const bulkAssignee = ref('')
  const bulkStatus = ref('')
  const bulkReason = ref('')
  const bulkNote = ref('')
  const bulkBusy = ref(false)
  const bulkNotice = ref('')
  const bulkError = ref('')
  const assigningId = ref('')

  function resetBulk() {
    selectedIds.value = []
    directory.value = undefined
    bulkMode.value = null
    bulkNote.value = ''
    bulkNotice.value = bulkError.value = ''
    assigningId.value = ''
  }

  function pruneSelection(items: readonly EnquiryInboxItem[]) {
    if (!selectedIds.value.length) return
    const valid = new Set(items.map((row) => row.id))
    const next = selectedIds.value.filter((item) => valid.has(item))
    if (next.length !== selectedIds.value.length) selectedIds.value = next
  }

  async function quickAssignSelf(row: { id: string; version: number }) {
    const rpc = opts.request.value
    const uid = opts.actorId.value
    if (!rpc || !uid || assigningId.value || bulkBusy.value) return
    assigningId.value = row.id
    bulkError.value = ''
    bulkNotice.value = ''
    try {
      await rpc('manage_enquiry', {
        p_enquiry_id: row.id,
        p_action: 'assign',
        p_payload: { user_id: uid },
        p_expected_version: row.version,
        p_request_id: safeRandomUuid(),
      })
      bulkNotice.value = 'Anfrage dir zugewiesen.'
      opts.reload()
    } catch {
      bulkError.value = 'Anfrage konnte nicht zugewiesen werden (ggf. veralteter Stand).'
    } finally {
      assigningId.value = ''
    }
  }

  function toggleSelect(rowId: string, checked: boolean) {
    if (checked) {
      if (!selectedIds.value.includes(rowId)) selectedIds.value = [...selectedIds.value, rowId]
    } else {
      selectedIds.value = selectedIds.value.filter((item) => item !== rowId)
    }
  }

  function selectAllVisible() {
    selectedIds.value = opts.visibleItems.value.map((row) => row.id)
  }

  function clearSelection() {
    selectedIds.value = []
  }

  function exportTargets() {
    if (!selectedIds.value.length) return opts.visibleItems.value
    const idSet = new Set(selectedIds.value)
    return opts.visibleItems.value.filter((row) => idSet.has(row.id))
  }

  function exportEnquiriesCsv() {
    const items = exportTargets()
    if (!items.length) return
    downloadCsv(
      'luminovia-anfragen.csv',
      ['Unternehmen', 'Thema', 'Status', 'Zuständig', 'Eingegangen', 'Aktualisiert'],
      items.map((row) => [
        row.company_name,
        row.topic,
        statuses[row.status],
        row.responsible_name || 'Nicht zugewiesen',
        shortInstant(row.received_at),
        shortInstant(row.updated_at),
      ]),
    )
  }

  function exportEnquiriesJson() {
    const items = exportTargets()
    if (!items.length) return
    const payload = items.map((row) => ({
      id: row.id,
      company_name: row.company_name,
      topic: row.topic,
      status: row.status,
      status_label: statuses[row.status],
      responsible_name: row.responsible_name,
      version: row.version,
      received_at: row.received_at,
      updated_at: row.updated_at,
    }))
    saveBlob(
      new Blob([JSON.stringify(payload, null, 2)], { type: 'application/json;charset=utf-8' }),
      'luminovia-anfragen.json',
    )
  }

  async function openBulkAssign() {
    const rpc = opts.request.value
    if (!rpc || !selectedIds.value.length) return
    bulkError.value = ''
    bulkNotice.value = ''
    bulkAssignee.value = ''
    bulkMode.value = 'assign'
    if (!directory.value) {
      bulkBusy.value = true
      try {
        directory.value = await fetchDirectory(rpc)
      } catch {
        bulkError.value = 'Mitarbeitendenliste konnte nicht geladen werden.'
      } finally {
        bulkBusy.value = false
      }
    }
  }

  function openBulkStatus() {
    if (!selectedIds.value.length) return
    bulkError.value = ''
    bulkNotice.value = ''
    bulkStatus.value = ''
    bulkReason.value = ''
    bulkMode.value = 'status'
  }

  function openBulkNote() {
    if (!selectedIds.value.length) return
    bulkError.value = ''
    bulkNotice.value = ''
    bulkNote.value = ''
    bulkMode.value = 'note'
  }

  const commonNextStatuses = computed(() => {
    const items = opts.visibleItems.value
    const idSet = new Set(selectedIds.value)
    const selectedRows = items.filter((row) => idSet.has(row.id))
    if (!selectedRows.length) return []
    const first = nextEnquiryStatuses(selectedRows[0]!.status)
    return first.filter((candidate) =>
      selectedRows.every((row) => nextEnquiryStatuses(row.status).some((item) => item === candidate)),
    )
  })

  async function submitBulkTriage() {
    const rpc = opts.request.value
    const items = opts.visibleItems.value
    const mode = bulkMode.value
    if (!rpc || !mode || bulkBusy.value) return
    const idSet = new Set(selectedIds.value)
    const targets = items.filter((row) => idSet.has(row.id))
    if (!targets.length) return
    if (mode === 'status') {
      const reason = bulkReason.value.trim()
      if (!bulkStatus.value || !reason || reason.length > 4000) {
        bulkError.value = 'Bitte Zielstatus und Begründung (1–4000 Zeichen) angeben.'
        return
      }
    } else if (mode === 'note') {
      const note = bulkNote.value.trim()
      if (!note || note.length > 4000) {
        bulkError.value = 'Bitte eine Notiz (1–4000 Zeichen) eingeben.'
        return
      }
    }
    bulkBusy.value = true
    bulkError.value = ''
    bulkNotice.value = ''
    let ok = 0
    let failed = 0
    try {
      for (const row of targets) {
        try {
          if (mode === 'assign') {
            await rpc('manage_enquiry', {
              p_enquiry_id: row.id,
              p_action: 'assign',
              p_payload: { user_id: bulkAssignee.value },
              p_expected_version: row.version,
              p_request_id: safeRandomUuid(),
            })
          } else if (mode === 'note') {
            await rpc('manage_enquiry', {
              p_enquiry_id: row.id,
              p_action: 'note',
              p_payload: { note: bulkNote.value.trim() },
              p_expected_version: row.version,
              p_request_id: safeRandomUuid(),
            })
          } else {
            await rpc('manage_enquiry', {
              p_enquiry_id: row.id,
              p_action: 'status',
              p_payload: { status: bulkStatus.value, reason: bulkReason.value.trim() },
              p_expected_version: row.version,
              p_request_id: safeRandomUuid(),
            })
          }
          ok++
        } catch {
          failed++
        }
      }
      bulkMode.value = null
      bulkNote.value = ''
      selectedIds.value = []
      if (ok) bulkNotice.value = `${ok} Anfrage(n) aktualisiert.`
      if (failed) {
        bulkError.value = `${failed} Anfrage(n) konnten nicht aktualisiert werden (ggf. veralteter Stand oder ungültiger Statuswechsel).`
      }
      opts.reload()
    } finally {
      bulkBusy.value = false
    }
  }

  const bulkAssigneeItems = computed<PortalSelectItem[]>(() => [
    selectItem('Nicht zugewiesen', ''),
    ...(directory.value?.staff ?? []).map((person) => selectItem(person.label, person.id)),
  ])
  const bulkStatusItems = computed<PortalSelectItem[]>(() => [
    selectItem('Status auswählen', ''),
    ...commonNextStatuses.value.map((nextStatus) => selectItem(statuses[nextStatus], nextStatus)),
  ])

  return {
    selectedIds,
    bulkMode,
    bulkAssignee,
    bulkStatus,
    bulkReason,
    bulkNote,
    bulkBusy,
    bulkNotice,
    bulkError,
    assigningId,
    commonNextStatuses,
    bulkAssigneeItems,
    bulkStatusItems,
    resetBulk,
    pruneSelection,
    quickAssignSelf,
    toggleSelect,
    selectAllVisible,
    clearSelection,
    exportEnquiriesCsv,
    exportEnquiriesJson,
    openBulkAssign,
    openBulkStatus,
    openBulkNote,
    submitBulkTriage,
  }
}
