<script setup lang="ts">
import { Download, Trash2 } from 'lucide-vue-next'
import { computed, defineAsyncComponent, onScopeDispose, ref, shallowRef, watch } from 'vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import CompanyListCard from '~/components/organisms/CompanyListCard.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Select from '~/components/ui/Select.vue'
import ToggleGroup, { type ToggleGroupChoice } from '~/components/ui/ToggleGroup.vue'
import { useCompanyDirectory } from '~/composables/company/useCompanyDirectory'
import type { Company } from '~/lib/company-directory'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { deCollator } from '~/lib/format-cache'
import { invalidateQueryCache } from '~/lib/query-cache'

const CompanyEdit = defineAsyncComponent(() => import('~/components/templates/CompanyEdit.vue'))
const CompanyInspectorBody = defineAsyncComponent(
  () => import('~/components/templates/CompanyInspectorBody.vue'),
)
const CompanySelfService = defineAsyncComponent(() => import('~/components/templates/CompanySelfService.vue'))
const CompanyTransfer = defineAsyncComponent(() => import('~/components/templates/CompanyTransfer.vue'))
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
  loadContacts,
  loadMembers,
  loadMemberMeta,
  toggleCompanyBlock,
  bulkSetArchived,
  toggleSelect,
  clearSelection,
  setup,
  bulkSetup,
} = useCompanyDirectory()

const industryFilter = ref('')
const sortBy = ref<'name_asc' | 'name_desc' | 'city_asc' | 'status'>('name_asc')
const confirmBulk = ref<'block' | 'unblock' | null>(null)
const deleteQueue = shallowRef<Company[]>([])
const deleteTotal = ref(0)
const deleteDone = ref(0)
let advancingDelete = false
const activeDeleteTarget = computed(() => deleteQueue.value[0])
const deleteCtx = computed(() => directory.value)

onScopeDispose(() => {
  deleteQueue.value = []
})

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

watch(industryFilter, () => {
  const allowed = new Set(displayedRows.value.map((row) => row.id))
  const pruned = selectedIds.value.filter((id) => allowed.has(id))
  if (pruned.length !== selectedIds.value.length) selectedIds.value = pruned
})

function selectAllDisplayed() {
  selectedIds.value = displayedRows.value.map((row) => row.id)
}

const exportTargets = computed(() => {
  const idSet = new Set(selectedIds.value)
  return selectedIds.value.length
    ? displayedRows.value.filter((row) => idSet.has(row.id))
    : displayedRows.value
})

const statusItems = computed<ToggleGroupChoice[]>(() => [
  { value: 'all', label: 'Alle' },
  { value: 'active', label: 'Aktiv' },
  { value: 'blocked', label: blockedCount.value > 0 ? `Gesperrt (${blockedCount.value})` : 'Gesperrt' },
])

function onStatusChange(value: unknown) {
  if (value === 'all' || value === 'active' || value === 'blocked') statusFilter.value = value
}

function exportCompaniesCsv() {
  const targets = exportTargets.value
  if (!targets.length) return
  downloadCsv(
    'luminovia-unternehmen.csv',
    ['Name', 'Stadt', 'Land', 'Branche', 'Zeitzone', 'Tags', 'Status'],
    targets.map((row) => [
      row.name,
      row.city ?? '',
      row.country ?? '',
      row.industry ?? '',
      row.time_zone ?? '',
      row.tags.join(', '),
      row.archived_at ? 'Gesperrt' : 'Aktiv',
    ]),
  )
}

function exportCompaniesJson() {
  const targets = exportTargets.value
  if (!targets.length) return
  saveBlob(
    new Blob(
      [
        JSON.stringify(
          {
            exported_at: new Date().toISOString(),
            count: targets.length,
            companies: targets,
          },
          null,
          2,
        ),
      ],
      { type: 'application/json' },
    ),
    'luminovia-unternehmen.json',
  )
}

async function runBulkBlock() {
  const action = confirmBulk.value
  confirmBulk.value = null
  if (!action) return
  await bulkSetArchived(action === 'block')
}

function startBulkDelete() {
  if (!canDeleteCompanies.value || !selectedIds.value.length || bulkBusy.value || blocking.value) return
  const idSet = new Set(selectedIds.value)
  const targets = displayedRows.value.filter((row) => idSet.has(row.id))
  if (!targets.length) return
  notice.value = ''
  blockError.value = ''
  deleteTotal.value = targets.length
  deleteDone.value = 0
  advancingDelete = false
  deleteQueue.value = targets
}

async function finishBulkDelete(finished: number) {
  deleteQueue.value = []
  deleteTotal.value = 0
  deleteDone.value = 0
  if (!finished) return
  invalidateQueryCache('companies:')
  selected.value = undefined
  clearSelection()
  await saved(undefined, `${finished} Unternehmen endgültig gelöscht.`)
}

function onCompanyDeleted() {
  const current = deleteQueue.value[0]
  if (!current) return
  advancingDelete = true
  deleteDone.value++
  toggleSelect(current.id, false)
  const rest = deleteQueue.value.slice(1)
  deleteQueue.value = rest
  if (!rest.length) {
    void finishBulkDelete(deleteDone.value)
  }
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
          <div class="flex flex-wrap items-center gap-2">
            <Button
              variant="outline"
              size="sm"
              shape="pill"
              :disabled="page.loading || !displayedRows.length"
              @click="exportCompaniesCsv"
            >
              <Download class="size-4" aria-hidden="true" />
              CSV exportieren{{ selectedIds.length ? ` (${selectedIds.length})` : '' }}
            </Button>
            <Button
              variant="outline"
              size="sm"
              shape="pill"
              :disabled="page.loading || !displayedRows.length"
              @click="exportCompaniesJson"
            >
              <Download class="size-4" aria-hidden="true" />
              JSON exportieren{{ selectedIds.length ? ` (${selectedIds.length})` : '' }}
            </Button>
          </div>
        </template>
      </PageHeader>
      <Card accent="mint" class="flex flex-wrap items-center gap-3 rounded-2xl p-4">
        <SearchField
          v-model="search"
          class="w-full sm:min-w-56 sm:flex-1"
          label="Geladene Unternehmen durchsuchen"
          placeholder="Name, Ort oder Branche"
        />
        <Select
          v-if="industries.length"
          v-model="industryFilter"
          class="w-full sm:w-44"
          aria-label="Nach Branche filtern"
        >
          <option value="">Alle Branchen</option>
          <option v-for="industry in industries" :key="industry" :value="industry">
            {{ industry }}
          </option>
        </Select>
        <Select v-model="sortBy" class="w-full sm:w-44" aria-label="Unternehmen sortieren">
          <option value="name_asc">Name (A–Z)</option>
          <option value="name_desc">Name (Z–A)</option>
          <option value="city_asc">Stadt (A–Z)</option>
          <option value="status">Status (Aktiv zuerst)</option>
        </Select>
        <ToggleGroup
          :model-value="statusFilter"
          :items="statusItems"
          label="Unternehmensstatus filtern"
          @update:model-value="onStatusChange"
        />
      </Card>
      <CompanyListCard
        :filtered="displayedRows"
        :total-loaded="page.rows.length"
        :selected-id="selected?.id"
        :selected-ids="selectedIds"
        :selectable="displayedRows.length > 0"
        :busy="blocking || bulkBusy"
        :loading="page.loading"
        :failure="page.failure"
        :more="page.more"
        @select="selected = $event"
        @toggle-select="toggleSelect"
        @retry="loadCompanies"
        @load-more="loadCompanies"
      >
        <template #header-actions>
          <Alert v-if="notice" tone="success">{{ notice }}</Alert>
          <Alert v-if="blockError" tone="destructive">{{ blockError }}</Alert>
          <Alert v-if="activeDeleteTarget && deleteTotal > 1" tone="info" role="status">
            Löschfortschritt: {{ deleteDone }} / {{ deleteTotal }} abgeschlossen.
          </Alert>
          <div class="flex flex-wrap items-center gap-2">
            <Button shape="pill" :disabled="page.loading" @click="create = true">Unternehmen anlegen</Button>
            <CompanyTransfer v-if="directory" :ctx="directory" @changed="saved()" />
          </div>
          <div
            v-if="displayedRows.length"
            class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 px-3 py-2 text-xs"
            role="region"
            aria-label="Sammelaktionen für Unternehmen"
          >
            <span class="font-medium tabular-nums">{{ selectedIds.length }} ausgewählt</span>
            <Button
              size="sm"
              variant="outline"
              shape="pill"
              :disabled="blocking || bulkBusy || selectedIds.length === displayedRows.length"
              @click="selectAllDisplayed"
            >
              Alle auswählen
            </Button>
            <Button
              v-if="selectedIds.length"
              size="sm"
              variant="ghost"
              shape="pill"
              :disabled="blocking || bulkBusy"
              @click="clearSelection"
            >
              Auswahl aufheben
            </Button>
            <template v-if="selectedIds.length">
              <Button
                size="sm"
                variant="outline"
                shape="pill"
                :disabled="blocking || bulkBusy"
                @click="confirmBulk = 'unblock'"
              >
                Ausgewählte entsperren
              </Button>
              <Button
                size="sm"
                variant="outline"
                shape="pill"
                class="border-danger/40 text-danger hover:bg-danger/10"
                :disabled="blocking || bulkBusy"
                @click="confirmBulk = 'block'"
              >
                Ausgewählte sperren
              </Button>
              <Button
                v-if="canDeleteCompanies"
                size="sm"
                variant="destructive"
                shape="pill"
                :disabled="blocking || bulkBusy"
                @click="startBulkDelete"
              >
                <Trash2 class="size-3.5" aria-hidden="true" />
                Ausgewählte löschen
              </Button>
            </template>
          </div>
        </template>
      </CompanyListCard>
    </section>

    <Dialog
      v-if="create && directory"
      :open="create"
      title="Unternehmen anlegen"
      description="Neues Kundenunternehmen erfassen und optional direkt ein Firmenkonto anlegen oder einladen."
      class="max-h-[92dvh] w-[min(46rem,calc(100%-2rem))]"
      @update:open="!$event && closeEdit()"
    >
      <CompanyEdit :ctx="directory" @cancel="closeEdit" @saved="saved" />
    </Dialog>

    <Dialog
      :open="!!selected"
      :title="selected?.name ?? 'Unternehmen'"
      :description="[selected?.city, selected?.country].filter(Boolean).join(', ')"
      class="max-h-[92dvh] w-[min(72rem,calc(100%-2rem))]"
      @update:open="!$event && (selected = undefined)"
    >
      <div v-if="selected" class="grid gap-4">
        <div class="flex flex-wrap gap-2 border-b border-hairline/80 pb-3">
          <Badge :variant="selected.archived_at ? 'destructive' : 'success'">{{
            selected.archived_at ? 'Gesperrt' : 'Aktiv'
          }}</Badge>
          <Badge v-for="tag in selected.tags" :key="tag" variant="outline" class="wrap-anywhere">{{
            tag
          }}</Badge>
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
    </Dialog>

    <Dialog
      v-if="confirmBulk"
      :open="!!confirmBulk"
      :title="
        confirmBulk === 'block' ? 'Ausgewählte Unternehmen sperren' : 'Ausgewählte Unternehmen entsperren'
      "
      :description="`${selectedIds.length} ausgewählte Unternehmen.`"
      @update:open="!$event && !bulkBusy && (confirmBulk = null)"
    >
      <p class="text-sm text-muted-foreground">
        {{
          confirmBulk === 'block'
            ? 'Gesperrte Unternehmen bleiben im Verzeichnis sichtbar, sind jedoch für Buchungen und Self-Service deaktiviert.'
            : 'Die ausgewählten gesperrten Unternehmen werden wieder freigegeben.'
        }}
      </p>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <Button variant="outline" shape="pill" :disabled="bulkBusy" @click="confirmBulk = null">
            Abbrechen
          </Button>
          <Button
            :variant="confirmBulk === 'block' ? 'destructive' : 'default'"
            shape="pill"
            :disabled="bulkBusy"
            @click="runBulkBlock"
          >
            {{ confirmBulk === 'block' ? 'Sperren bestätigen' : 'Entsperren bestätigen' }}
          </Button>
        </div>
      </template>
    </Dialog>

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
      @update:open="onDeleteDialogOpen"
      @deleted="onCompanyDeleted"
    />
  </div>
</template>
