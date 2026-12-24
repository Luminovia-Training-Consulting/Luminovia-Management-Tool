<script setup lang="ts">
import type { DropdownMenuItem } from '@nuxt/ui'
import { computed, defineAsyncComponent, onScopeDispose, ref, shallowRef, watch } from 'vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import PortalToggleGroup, { type ToggleGroupChoice } from '~/components/atoms/PortalToggleGroup.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import ActiveFilterChips, { type ActiveFilterChip } from '~/components/molecules/ActiveFilterChips.vue'
import BulkSelectionBar, { type MenuActionItem } from '~/components/molecules/BulkSelectionBar.vue'
import CompanyListCard from '~/components/organisms/CompanyListCard.vue'
import CompanyTransfer from '~/components/templates/CompanyTransfer.vue'
import { useCompanyDirectory } from '~/composables/company/useCompanyDirectory'
import { useSelection } from '~/composables/useSelection'
import type { Company } from '~/lib/company-directory'
import { downloadCsv, downloadJson } from '~/lib/csv-export'
import { deCollator } from '~/lib/format-cache'
import { invalidatePortalQueries } from '~/lib/query-client'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'

const CompanyEdit = defineAsyncComponent(() => import('~/components/templates/CompanyEdit.vue'))
const CompanyInspectorBody = defineAsyncComponent(
  () => import('~/components/templates/CompanyInspectorBody.vue'),
)
const CompanySelfService = defineAsyncComponent(() => import('~/components/templates/CompanySelfService.vue'))
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)

const {
  session,
  permissions,
  search,
  statusFilter,
  blockedCount,
  selected,
  selectedIds,
  create,
  edit,
  contact,
  notice,
  blocking,
  bulkBusy,
  blockError,
  canView,
  canViewMembers,
  canDeleteCompanies,
  states,
  busy,
  memberMeta,
  memberMetaLoading,
  directory,
  detail,
  page,
  filtered,
  contacts,
  members,
  closeEdit,
  saved,
  refreshContacts,
  removeMemberLocal,
  dispatchTick,
  loadCompanies,
  refreshCompanies: resetAndLoadCompanies,
  loadContacts,
  loadMembers,
  loadMemberMeta,
  toggleCompanyBlock,
  bulkSetArchived,
  setup,
  bulkSetup,
} = useCompanyDirectory()

const selection = useSelection()
const transferRef = ref<{ open: () => Promise<void>; busy: boolean; canImport: boolean }>()

function arraysEqual(a: readonly string[], b: readonly string[]): boolean {
  return a.length === b.length && a.every((item, index) => b[index] === item)
}

function syncSelectionToComposable() {
  if (!arraysEqual(selection.selected.value, selectedIds.value)) {
    selectedIds.value = [...selection.selected.value]
  }
}

watch(selection.selected, syncSelectionToComposable)
watch(selectedIds, (next) => {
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
const deleteCtx = computed(() => directory.value)

onScopeDispose(() => {
  deleteQueue.value = []
})

const sortLabels: Readonly<Record<typeof sortBy.value, string>> = {
  name_asc: 'Name (A–Z)',
  name_desc: 'Name (Z–A)',
  city_asc: 'Stadt (A–Z)',
  status: 'Status (Aktiv zuerst)',
}

const statusLabels: Readonly<Record<typeof statusFilter.value, string>> = {
  all: 'Alle',
  active: 'Aktiv',
  blocked: 'Gesperrt',
}

const industries = computed(() => {
  const unique = new Set<string>()
  for (const row of page.value.rows) {
    const val = row.industry?.trim()
    if (val) unique.add(val)
  }
  return [...unique].sort((a, b) => deCollator.compare(a, b))
})

const displayedRows = computed(() => {
  const ind = industryFilter.value
  const list = ind
    ? filtered.value.filter((row) => (row.industry?.trim() ?? '') === ind)
    : [...filtered.value]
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
  if (search.value.trim()) {
    chips.push({ key: 'search', label: `Suche: ${search.value.trim()}` })
  }
  if (industryFilter.value) {
    chips.push({ key: 'industry', label: `Branche: ${industryFilter.value}` })
  }
  if (statusFilter.value !== 'all') {
    chips.push({ key: 'status', label: `Status: ${statusLabels[statusFilter.value]}` })
  }
  if (sortBy.value !== 'name_asc') {
    chips.push({ key: 'sort', label: `Sortierung: ${sortLabels[sortBy.value]}` })
  }
  return chips
})

function removeFilterChip(key: string) {
  if (key === 'search') search.value = ''
  else if (key === 'industry') industryFilter.value = ''
  else if (key === 'status') statusFilter.value = 'all'
  else if (key === 'sort') sortBy.value = 'name_asc'
}

function resetFilters() {
  search.value = ''
  industryFilter.value = ''
  statusFilter.value = 'all'
  sortBy.value = 'name_asc'
}

function selectAllDisplayed() {
  selection.setAll(displayedRows.value.map((row) => row.id))
}

function openCompany(company: Company, startEdit = false) {
  if (selected.value?.id === company.id) {
    contact.value = undefined
    edit.value = startEdit
    return
  }
  selected.value = company
  // useCompanyDirectory watches `selected` with flush: 'sync' and calls closeEdit().
  if (startEdit) edit.value = true
}

const exportTargets = computed(() => {
  const idSet = selection.selectedSet.value
  return selection.count.value ? displayedRows.value.filter((row) => idSet.has(row.id)) : displayedRows.value
})

const statusItems = computed<ToggleGroupChoice[]>(() => [
  { value: 'all', label: 'Alle' },
  { value: 'active', label: 'Aktiv' },
  { value: 'blocked', label: blockedCount.value > 0 ? `Gesperrt (${blockedCount.value})` : 'Gesperrt' },
])

const transferCanImport = computed(() => Boolean(directory.value && transferRef.value?.canImport))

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

const headerActionItems = computed<DropdownMenuItem[][]>(() => {
  const suffix = selection.count.value ? ` (${selection.count.value})` : ''
  const primaryGroup: DropdownMenuItem[] = []
  if (transferCanImport.value) {
    primaryGroup.push({
      label: 'Unternehmen importieren',
      icon: 'i-lucide-upload',
      disabled: Boolean(transferRef.value?.busy || page.value.loading),
      onSelect: () => {
        void transferRef.value?.open()
      },
    })
  }
  primaryGroup.push(
    {
      label: `CSV exportieren${suffix}`,
      icon: 'i-lucide-download',
      disabled: page.value.loading || !displayedRows.value.length,
      onSelect: exportCompaniesCsv,
    },
    {
      label: `JSON exportieren${suffix}`,
      icon: 'i-lucide-download',
      disabled: page.value.loading || !displayedRows.value.length,
      onSelect: exportCompaniesJson,
    },
  )
  const secondaryGroup: DropdownMenuItem[] = [
    {
      label: 'Alle auswählen',
      icon: 'i-lucide-square-check',
      disabled:
        blocking.value ||
        bulkBusy.value ||
        !displayedRows.value.length ||
        selection.count.value === displayedRows.value.length,
      onSelect: selectAllDisplayed,
    },
    {
      label: 'Aktualisieren',
      icon: 'i-lucide-refresh-cw',
      disabled: page.value.loading,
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
      disabled: blocking.value || bulkBusy.value,
    },
    {
      key: 'block',
      label: 'Ausgewählte sperren',
      icon: 'i-lucide-ban',
      destructive: true,
      disabled: blocking.value || bulkBusy.value,
    },
  ]
  if (canDeleteCompanies.value) {
    items.push({
      key: 'delete',
      label: 'Ausgewählte löschen',
      icon: 'i-lucide-trash-2',
      destructive: true,
      separatorBefore: true,
      disabled: blocking.value || bulkBusy.value,
    })
  }
  return items
})

function onStatusChange(value: unknown) {
  if (value === 'all' || value === 'active' || value === 'blocked') statusFilter.value = value
}

async function refreshCompanies() {
  await resetAndLoadCompanies()
}

function onBulkAction(key: string) {
  if (key === 'block' || key === 'unblock') confirmBulk.value = key
  else if (key === 'delete') startBulkDelete()
}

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

async function runBulkBlock() {
  const action = confirmBulk.value
  confirmBulk.value = null
  if (!action) return
  syncSelectionToComposable()
  await bulkSetArchived(action === 'block')
}

async function runSingleBlock() {
  const target = confirmSingleBlock.value
  confirmSingleBlock.value = undefined
  if (!target) return
  await toggleCompanyBlock(target)
}

function startDeleteQueue(targets: Company[]) {
  if (!canDeleteCompanies.value || !targets.length || bulkBusy.value || blocking.value) return
  notice.value = ''
  blockError.value = ''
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

async function finishBulkDelete(finished: number) {
  deleteQueue.value = []
  deleteTotal.value = 0
  deleteDone.value = 0
  if (!finished) return
  invalidatePortalQueries('companies:')
  selected.value = undefined
  selection.clear()
  syncSelectionToComposable()
  await saved(undefined, `${finished} Unternehmen endgültig gelöscht.`)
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
</script>

<template>
  <CompanySelfService v-if="!canView" />
  <div v-else class="grid min-w-0 gap-4">
    <section class="grid min-w-0 gap-4" aria-label="Unternehmensverzeichnis">
      <PageHeader
        :level="2"
        accent="mint"
        title="Unternehmen"
        description="Kundenorganisationen durchsuchen, bearbeiten und Kontakte verwalten."
      >
        <template #actions>
          <UButton
            color="primary"
            variant="solid"
            icon="i-lucide-plus"
            class="rounded-full"
            :disabled="page.loading"
            @click="create = true"
          >
            Unternehmen anlegen
          </UButton>
          <UDropdownMenu :items="headerActionItems" :content="{ align: 'end' }">
            <UButton
              color="neutral"
              variant="outline"
              trailing-icon="i-lucide-chevron-down"
              class="rounded-full"
            >
              Aktionen
            </UButton>
          </UDropdownMenu>
          <CompanyTransfer
            v-if="directory"
            ref="transferRef"
            :ctx="directory"
            hide-trigger
            @changed="saved()"
          />
        </template>
      </PageHeader>

      <UCard :class="portalCardClass({ accent: 'mint' })" :ui="{ body: 'grid gap-3 p-4 sm:p-4' }">
        <div class="flex flex-wrap items-center gap-3">
          <SearchField
            v-model="search"
            class="w-full sm:min-w-56 sm:flex-1"
            label="Geladene Unternehmen durchsuchen"
            placeholder="Name, Ort oder Branche"
          />
          <USelect
            v-if="industries.length"
            :model-value="toSelectValue(industryFilter)"
            :items="industryItems"
            value-key="value"
            label-key="label"
            class="w-full sm:w-44"
            aria-label="Nach Branche filtern"
            @update:model-value="industryFilter = fromSelectValue($event)"
          />
          <USelect
            v-model="sortBy"
            :items="sortItems"
            value-key="value"
            label-key="label"
            class="w-full sm:w-44"
            aria-label="Unternehmen sortieren"
          />
          <PortalToggleGroup
            :model-value="statusFilter"
            :items="statusItems"
            label="Unternehmensstatus filtern"
            @update:model-value="onStatusChange"
          />
        </div>
        <ActiveFilterChips :chips="activeFilterChips" @remove="removeFilterChip" @reset="resetFilters" />
      </UCard>

      <CompanyListCard
        :filtered="displayedRows"
        :total-loaded="page.rows.length"
        :selected-id="selected?.id"
        :selected-set="selection.selectedSet.value"
        :selectable="displayedRows.length > 0"
        :busy="blocking || bulkBusy"
        :can-delete="canDeleteCompanies"
        :loading="page.loading"
        :failure="page.failure"
        :more="page.more"
        @select="openCompany($event, false)"
        @edit="openCompany($event, true)"
        @toggle-block="confirmSingleBlock = $event"
        @delete="startSingleDelete"
        @toggle-select="selection.toggle"
        @retry="loadCompanies"
        @load-more="loadCompanies"
      >
        <template #header-actions>
          <UAlert v-if="notice" color="success" variant="subtle" role="status" :description="notice" />
          <UAlert v-if="blockError" color="error" variant="subtle" role="alert" :description="blockError" />
          <UAlert
            v-if="activeDeleteTarget && deleteTotal > 1"
            color="info"
            variant="subtle"
            role="status"
            :description="`Löschfortschritt: ${deleteDone} / ${deleteTotal} abgeschlossen.`"
          />
        </template>
      </CompanyListCard>

      <BulkSelectionBar
        :count="selection.count.value"
        :total="displayedRows.length"
        :busy="blocking || bulkBusy"
        :items="bulkActionItems"
        @select-all="selectAllDisplayed"
        @clear="selection.clear()"
        @action="onBulkAction"
      />
    </section>

    <UModal
      v-if="create && directory"
      :open="create"
      title="Unternehmen anlegen"
      description="Neues Kundenunternehmen erfassen und optional direkt ein Firmenkonto anlegen oder einladen."
      :ui="{
        content: 'max-h-[92dvh] w-[min(46rem,calc(100%-2rem))] max-w-none border-t-[3px] border-t-primary/70',
        header: 'surface-hero tone-blue',
        body: 'min-h-0 flex-1 overflow-y-auto overscroll-contain p-5',
      }"
      @update:open="!$event && closeEdit()"
    >
      <template #body>
        <CompanyEdit :ctx="directory" @cancel="closeEdit" @saved="saved" />
      </template>
    </UModal>

    <UModal
      :open="!!selected"
      :title="selected?.name ?? 'Unternehmen'"
      :description="[selected?.city, selected?.country].filter(Boolean).join(', ')"
      :ui="{
        content: 'max-h-[92dvh] w-[min(72rem,calc(100%-2rem))] max-w-none border-t-[3px] border-t-primary/70',
        header: 'surface-hero tone-blue',
        body: 'min-h-0 flex-1 overflow-y-auto overscroll-contain p-5',
      }"
      @update:open="!$event && (selected = undefined)"
    >
      <template #body>
        <div v-if="selected" class="grid gap-4">
          <div class="flex flex-wrap gap-2 border-b border-hairline/80 pb-3">
            <UBadge :color="selected.archived_at ? 'error' : 'success'" variant="subtle">{{
              selected.archived_at ? 'Gesperrt' : 'Aktiv'
            }}</UBadge>
            <UBadge
              v-for="tag in selected.tags"
              :key="tag"
              color="neutral"
              variant="outline"
              class="wrap-anywhere"
              >{{ tag }}</UBadge
            >
          </div>
          <CompanyInspectorBody
            :key="selected.id"
            :detail="detail"
            :selected="selected"
            :edit="edit"
            :contact="contact"
            :permissions="permissions"
            :actor="session?.user.id ?? ''"
            :can-view-members="canViewMembers"
            :can-delete-companies="canDeleteCompanies"
            :contacts-state="contacts.props.value"
            :members-state="members.props.value"
            :member-meta="memberMeta"
            :member-meta-loading="memberMetaLoading"
            :dispatch-tick="dispatchTick"
            :states="states"
            :busy="busy"
            :blocking="blocking"
            :block-error="blockError"
            @cancel="closeEdit"
            @saved="saved"
            @start-edit="edit = true"
            @toggle-block="toggleCompanyBlock(selected)"
            @refresh-contacts="refreshContacts"
            @load-contacts="loadContacts"
            @edit-contact="contact = $event"
            @load-members="loadMembers"
            @member-unlinked="removeMemberLocal"
            @refresh-member-meta="loadMemberMeta(true)"
            @setup="setup"
            @bulk-setup="bulkSetup"
          />
        </div>
      </template>
    </UModal>

    <UModal
      v-if="confirmSingleBlock"
      :open="!!confirmSingleBlock"
      :dismissible="!blocking"
      :title="confirmSingleBlock.archived_at ? 'Unternehmen entsperren' : 'Unternehmen sperren'"
      :description="confirmSingleBlock.name"
      :ui="{
        content: 'w-[min(32rem,calc(100%-2rem))] max-w-none border-t-[3px] border-t-primary/70',
        header: 'surface-hero tone-blue',
        body: 'min-h-0 flex-1 overflow-y-auto overscroll-contain p-5',
        footer: 'rounded-b-2xl border-t border-hairline bg-surface-muted/35 px-5 py-4',
      }"
      @update:open="!$event && !blocking && (confirmSingleBlock = undefined)"
    >
      <template #body>
        <p class="text-sm text-muted-foreground">
          {{
            confirmSingleBlock.archived_at
              ? `${confirmSingleBlock.name} wieder freigeben?`
              : 'Gesperrte Unternehmen bleiben im Verzeichnis sichtbar, sind jedoch für Buchungen und Self-Service deaktiviert.'
          }}
        </p>
      </template>
      <template #footer>
        <div class="flex w-full flex-wrap justify-end gap-2">
          <UButton
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="blocking"
            @click="confirmSingleBlock = undefined"
          >
            Abbrechen
          </UButton>
          <UButton
            :color="confirmSingleBlock.archived_at ? 'primary' : 'error'"
            variant="solid"
            class="rounded-full"
            :disabled="blocking"
            @click="runSingleBlock"
          >
            {{ confirmSingleBlock.archived_at ? 'Entsperrung bestätigen' : 'Sperrung bestätigen' }}
          </UButton>
        </div>
      </template>
    </UModal>

    <UModal
      v-if="confirmBulk"
      :open="!!confirmBulk"
      :dismissible="!bulkBusy"
      :title="
        confirmBulk === 'block' ? 'Ausgewählte Unternehmen sperren' : 'Ausgewählte Unternehmen entsperren'
      "
      :description="`${selection.count.value} ausgewählte Unternehmen.`"
      :ui="{
        content: 'w-[min(32rem,calc(100%-2rem))] max-w-none border-t-[3px] border-t-primary/70',
        header: 'surface-hero tone-blue',
        body: 'min-h-0 flex-1 overflow-y-auto overscroll-contain p-5',
        footer: 'rounded-b-2xl border-t border-hairline bg-surface-muted/35 px-5 py-4',
      }"
      @update:open="!$event && !bulkBusy && (confirmBulk = null)"
    >
      <template #body>
        <p class="text-sm text-muted-foreground">
          {{
            confirmBulk === 'block'
              ? 'Gesperrte Unternehmen bleiben im Verzeichnis sichtbar, sind jedoch für Buchungen und Self-Service deaktiviert.'
              : 'Die ausgewählten gesperrten Unternehmen werden wieder freigegeben.'
          }}
        </p>
      </template>
      <template #footer>
        <div class="flex w-full flex-wrap justify-end gap-2">
          <UButton
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="bulkBusy"
            @click="confirmBulk = null"
          >
            Abbrechen
          </UButton>
          <UButton
            :color="confirmBulk === 'block' ? 'error' : 'primary'"
            variant="solid"
            class="rounded-full"
            :disabled="bulkBusy"
            @click="runBulkBlock"
          >
            {{ confirmBulk === 'block' ? 'Sperren bestätigen' : 'Entsperren bestätigen' }}
          </UButton>
        </div>
      </template>
    </UModal>

    <PermanentDeletionDialog
      v-if="activeDeleteTarget && deleteCtx"
      :key="activeDeleteTarget.id"
      :open="true"
      :ctx="deleteCtx"
      kind="organisation"
      :target-id="activeDeleteTarget.id"
      :target-label="
        deleteTotal > 1
          ? `${deleteDone + 1} / ${deleteTotal}: ${activeDeleteTarget.name}`
          : activeDeleteTarget.name
      "
      :can-skip="deleteQueue.length > 0"
      @update:open="onDeleteDialogOpen"
      @skip="skipDeleteQueue"
      @deleted="onCompanyDeleted"
    />
  </div>
</template>
