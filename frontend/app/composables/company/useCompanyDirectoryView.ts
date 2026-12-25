import type { DropdownMenuItem } from '@nuxt/ui'
import { computed, onScopeDispose, ref, shallowRef, watch, type Ref } from 'vue'
import type { ToggleGroupChoice } from '~/components/atoms/PortalToggleGroup.vue'
import type { ActiveFilterChip } from '~/components/molecules/ActiveFilterChips.vue'
import type { MenuActionItem } from '~/components/molecules/BulkSelectionBar.vue'
import type { useCompanyDirectory } from '~/composables/company/useCompanyDirectory'
import type { useSelection } from '~/composables/useSelection'
import type { Company } from '~/lib/company-directory'
import { downloadCsv, downloadJson } from '~/lib/csv-export'
import { deCollator } from '~/lib/format-cache'
import { invalidatePortalQueries } from '~/lib/query-client'
import { selectItem } from '~/lib/select-items'

type CompanyDirectoryState = Pick<
  ReturnType<typeof useCompanyDirectory>,
  | 'search'
  | 'statusFilter'
  | 'blockedCount'
  | 'selected'
  | 'selectedIds'
  | 'edit'
  | 'contact'
  | 'notice'
  | 'blocking'
  | 'bulkBusy'
  | 'blockError'
  | 'canDeleteCompanies'
  | 'directory'
  | 'page'
  | 'filtered'
  | 'saved'
  | 'refreshCompanies'
  | 'toggleCompanyBlock'
  | 'bulkSetArchived'
>

type CompanyTransferHandle = { open: () => Promise<void>; busy: boolean; canImport: boolean }

export function useCompanyDirectoryView(
  dir: CompanyDirectoryState,
  selection: ReturnType<typeof useSelection>,
  transferRef: Ref<CompanyTransferHandle | undefined>,
) {
  function arraysEqual(a: readonly string[], b: readonly string[]): boolean {
    return a.length === b.length && a.every((item, index) => b[index] === item)
  }

  function syncSelectionToComposable() {
    if (!arraysEqual(selection.selected.value, dir.selectedIds.value)) {
      dir.selectedIds.value = [...selection.selected.value]
    }
  }

  watch(selection.selected, syncSelectionToComposable)
  watch(dir.selectedIds, (next) => {
    if (!arraysEqual(next, selection.selected.value)) {
      selection.setAll(next)
    }
  })

  const industryFilter = ref('')
  const sortBy = ref<'name_asc' | 'name_desc' | 'city_asc' | 'status'>('name_asc')
  const confirmBulk = ref<'block' | 'unblock' | null>(null)
  const confirmSingleBlock = shallowRef<Company>()
  const deleteQueue = shallowRef<Company[]>([])
  const deleteTotal = ref(0)
  const deleteDone = ref(0)
  let advancingDelete = false
  const activeDeleteTarget = computed(() => deleteQueue.value[0])
  const deleteCtx = computed(() => dir.directory.value)

  onScopeDispose(() => {
    deleteQueue.value = []
  })

  const sortLabels: Readonly<Record<typeof sortBy.value, string>> = {
    name_asc: 'Name (A–Z)',
    name_desc: 'Name (Z–A)',
    city_asc: 'Stadt (A–Z)',
    status: 'Status (Aktiv zuerst)',
  }

  const statusLabels: Readonly<Record<typeof dir.statusFilter.value, string>> = {
    all: 'Alle',
    active: 'Aktiv',
    blocked: 'Gesperrt',
  }

  const industries = computed(() => {
    const unique = new Set<string>()
    for (const row of dir.page.value.rows) {
      const val = row.industry?.trim()
      if (val) unique.add(val)
    }
    return [...unique].sort((a, b) => deCollator.compare(a, b))
  })

  const displayedRows = computed(() => {
    const ind = industryFilter.value
    const list = ind
      ? dir.filtered.value.filter((row) => (row.industry?.trim() ?? '') === ind)
      : [...dir.filtered.value]
    return list.sort((a, b) => {
      switch (sortBy.value) {
        case 'name_desc':
          return deCollator.compare(b.name, a.name)
        case 'city_asc':
          return deCollator.compare(a.city ?? '', b.city ?? '') || deCollator.compare(a.name, b.name)
        case 'status':
          return (
            Number(Boolean(a.archived_at)) - Number(Boolean(b.archived_at)) ||
            deCollator.compare(a.name, b.name)
          )
        default:
          return deCollator.compare(a.name, b.name)
      }
    })
  })

  watch([displayedRows], () => {
    const allowed = new Set(displayedRows.value.map((row) => row.id))
    const pruned = selection.selected.value.filter((id) => allowed.has(id))
    if (pruned.length !== selection.count.value) selection.setAll(pruned)
  })

  const activeFilterChips = computed<ActiveFilterChip[]>(() => {
    const chips: ActiveFilterChip[] = []
    if (dir.search.value.trim()) {
      chips.push({ key: 'search', label: `Suche: ${dir.search.value.trim()}` })
    }
    if (industryFilter.value) {
      chips.push({ key: 'industry', label: `Branche: ${industryFilter.value}` })
    }
    if (dir.statusFilter.value !== 'all') {
      chips.push({ key: 'status', label: `Status: ${statusLabels[dir.statusFilter.value]}` })
    }
    if (sortBy.value !== 'name_asc') {
      chips.push({ key: 'sort', label: `Sortierung: ${sortLabels[sortBy.value]}` })
    }
    return chips
  })

  function removeFilterChip(key: string) {
    if (key === 'search') dir.search.value = ''
    else if (key === 'industry') industryFilter.value = ''
    else if (key === 'status') dir.statusFilter.value = 'all'
    else if (key === 'sort') sortBy.value = 'name_asc'
  }

  function resetFilters() {
    dir.search.value = ''
    industryFilter.value = ''
    dir.statusFilter.value = 'all'
    sortBy.value = 'name_asc'
  }

  function selectAllDisplayed() {
    selection.setAll(displayedRows.value.map((row) => row.id))
  }

  function openCompany(company: Company, startEdit = false) {
    if (dir.selected.value?.id === company.id) {
      dir.contact.value = undefined
      dir.edit.value = startEdit
      return
    }
    dir.selected.value = company
    // useCompanyDirectory watches `selected` with flush: 'sync' and calls closeEdit().
    if (startEdit) dir.edit.value = true
  }

  const exportTargets = computed(() => {
    const idSet = selection.selectedSet.value
    return selection.count.value
      ? displayedRows.value.filter((row) => idSet.has(row.id))
      : displayedRows.value
  })

  const statusItems = computed<ToggleGroupChoice[]>(() => [
    { value: 'all', label: 'Alle' },
    { value: 'active', label: 'Aktiv' },
    {
      value: 'blocked',
      label: dir.blockedCount.value > 0 ? `Gesperrt (${dir.blockedCount.value})` : 'Gesperrt',
    },
  ])

  const transferCanImport = computed(() => Boolean(dir.directory.value && transferRef.value?.canImport))

  const industryItems = computed(() => [
    selectItem('Alle Branchen', ''),
    ...industries.value.map((industry) => selectItem(industry, industry)),
  ])

  const sortItems: Array<{ label: string; value: typeof sortBy.value }> = [
    { label: 'Name (A–Z)', value: 'name_asc' },
    { label: 'Name (Z–A)', value: 'name_desc' },
    { label: 'Stadt (A–Z)', value: 'city_asc' },
    { label: 'Status (Aktiv zuerst)', value: 'status' },
  ]

  function exportCompaniesCsv() {
    const targets = exportTargets.value
    if (!targets.length) return
    downloadCsv(
      'luminovia-unternehmen.csv',
      [
        'Name',
        'Stadt',
        'Land',
        'Branche',
        'Zeitzone',
        'Tags',
        'Status',
        'Ansprechperson',
        'Kontakt-E-Mail',
        'Kontakte',
        'Mitarbeitende',
        'Aktive Kurse',
        'Aktive Aufträge',
        'Aktive Verträge',
        'LMS',
      ],
      targets.map((row) => [
        row.name,
        row.city ?? '',
        row.country ?? '',
        row.industry ?? '',
        row.time_zone ?? '',
        row.tags.join(', '),
        row.archived_at ? 'Gesperrt' : 'Aktiv',
        row.primary_contact_name ?? '',
        row.primary_contact_email ?? '',
        row.contact_count ?? '',
        row.member_count ?? '',
        row.active_course_count ?? '',
        row.active_order_count ?? '',
        row.active_contract_count ?? '',
        row.lms_enabled === undefined ? '' : row.lms_enabled ? 'Aktiv' : 'Aus',
      ]),
    )
  }

  function exportCompaniesJson() {
    const targets = exportTargets.value
    if (!targets.length) return
    downloadJson(
      {
        exported_at: new Date().toISOString(),
        count: targets.length,
        companies: targets,
      },
      'luminovia-unternehmen.json',
    )
  }

  async function refreshCompanies() {
    await dir.refreshCompanies()
  }

  const headerActionItems = computed<DropdownMenuItem[][]>(() => {
    const suffix = selection.count.value ? ` (${selection.count.value})` : ''
    const primaryGroup: DropdownMenuItem[] = []
    if (transferCanImport.value) {
      primaryGroup.push({
        label: 'Unternehmen importieren',
        icon: 'i-lucide-upload',
        disabled: Boolean(transferRef.value?.busy || dir.page.value.loading),
        onSelect: () => {
          void transferRef.value?.open()
        },
      })
    }
    primaryGroup.push(
      {
        label: `CSV exportieren${suffix}`,
        icon: 'i-lucide-download',
        disabled: dir.page.value.loading || !displayedRows.value.length,
        onSelect: exportCompaniesCsv,
      },
      {
        label: `JSON exportieren${suffix}`,
        icon: 'i-lucide-download',
        disabled: dir.page.value.loading || !displayedRows.value.length,
        onSelect: exportCompaniesJson,
      },
    )
    const secondaryGroup: DropdownMenuItem[] = [
      {
        label: 'Alle auswählen',
        icon: 'i-lucide-square-check',
        disabled:
          dir.blocking.value ||
          dir.bulkBusy.value ||
          !displayedRows.value.length ||
          selection.count.value === displayedRows.value.length,
        onSelect: selectAllDisplayed,
      },
      {
        label: 'Aktualisieren',
        icon: 'i-lucide-refresh-cw',
        disabled: dir.page.value.loading,
        onSelect: () => {
          void refreshCompanies()
        },
      },
    ]
    return [primaryGroup, secondaryGroup]
  })

  const bulkActionItems = computed<MenuActionItem[]>(() => {
    const items: MenuActionItem[] = [
      {
        key: 'unblock',
        label: 'Ausgewählte entsperren',
        icon: 'i-lucide-circle-check',
        disabled: dir.blocking.value || dir.bulkBusy.value,
      },
      {
        key: 'block',
        label: 'Ausgewählte sperren',
        icon: 'i-lucide-ban',
        destructive: true,
        disabled: dir.blocking.value || dir.bulkBusy.value,
      },
    ]
    if (dir.canDeleteCompanies.value) {
      items.push({
        key: 'delete',
        label: 'Ausgewählte löschen',
        icon: 'i-lucide-trash-2',
        destructive: true,
        separatorBefore: true,
        disabled: dir.blocking.value || dir.bulkBusy.value,
      })
    }
    return items
  })

  function onStatusChange(value: unknown) {
    if (value === 'all' || value === 'active' || value === 'blocked') dir.statusFilter.value = value
  }

  function startDeleteQueue(targets: Company[]) {
    if (!dir.canDeleteCompanies.value || !targets.length || dir.bulkBusy.value || dir.blocking.value) return
    dir.notice.value = ''
    dir.blockError.value = ''
    deleteTotal.value = targets.length
    deleteDone.value = 0
    advancingDelete = false
    deleteQueue.value = targets
  }

  function startSingleDelete(company: Company) {
    startDeleteQueue([company])
  }

  function startBulkDelete() {
    if (!selection.count.value) return
    const idSet = selection.selectedSet.value
    const targets = displayedRows.value.filter((row) => idSet.has(row.id))
    startDeleteQueue(targets)
  }

  function onBulkAction(key: string) {
    if (key === 'block' || key === 'unblock') confirmBulk.value = key
    else if (key === 'delete') startBulkDelete()
  }

  async function runBulkBlock() {
    const action = confirmBulk.value
    confirmBulk.value = null
    if (!action) return
    syncSelectionToComposable()
    await dir.bulkSetArchived(action === 'block')
  }

  async function runSingleBlock() {
    const target = confirmSingleBlock.value
    confirmSingleBlock.value = undefined
    if (!target) return
    await dir.toggleCompanyBlock(target)
  }

  async function finishBulkDelete(finished: number) {
    deleteQueue.value = []
    deleteTotal.value = 0
    deleteDone.value = 0
    if (!finished) return
    invalidatePortalQueries('companies:')
    dir.selected.value = undefined
    selection.clear()
    syncSelectionToComposable()
    await dir.saved(undefined, `${finished} Unternehmen endgültig gelöscht.`)
  }

  function onCompanyDeleted() {
    const current = deleteQueue.value[0]
    if (!current) return
    advancingDelete = true
    deleteDone.value++
    selection.toggle(current.id, false)
    syncSelectionToComposable()
    const rest = deleteQueue.value.slice(1)
    deleteQueue.value = rest
    if (!rest.length) {
      void finishBulkDelete(deleteDone.value)
    }
  }

  function skipDeleteQueue() {
    if (!deleteQueue.value.length) return
    advancingDelete = false
    const rest = deleteQueue.value.slice(1)
    if (!rest.length) {
      void finishBulkDelete(deleteDone.value)
      return
    }
    deleteQueue.value = rest
  }

  function onDeleteDialogOpen(open: boolean) {
    if (open) return
    if (advancingDelete) {
      advancingDelete = false
      return
    }
    void finishBulkDelete(deleteDone.value)
  }

  return {
    industryFilter,
    sortBy,
    confirmBulk,
    confirmSingleBlock,
    deleteQueue,
    deleteTotal,
    deleteDone,
    activeDeleteTarget,
    deleteCtx,
    industries,
    displayedRows,
    activeFilterChips,
    removeFilterChip,
    resetFilters,
    selectAllDisplayed,
    openCompany,
    statusItems,
    industryItems,
    sortItems,
    headerActionItems,
    bulkActionItems,
    onStatusChange,
    onBulkAction,
    runBulkBlock,
    runSingleBlock,
    startSingleDelete,
    onCompanyDeleted,
    skipDeleteQueue,
    onDeleteDialogOpen,
  }
}
