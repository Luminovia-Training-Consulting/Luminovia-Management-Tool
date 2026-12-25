<script setup lang="ts">
import { defineAsyncComponent, ref } from 'vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import PortalToggleGroup from '~/components/atoms/PortalToggleGroup.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import ActiveFilterChips from '~/components/molecules/ActiveFilterChips.vue'
import BulkSelectionBar from '~/components/molecules/BulkSelectionBar.vue'
import CompanyDirectoryBlockModals from '~/components/organisms/CompanyDirectoryBlockModals.vue'
import CompanyListCard from '~/components/organisms/CompanyListCard.vue'
import CompanyTransfer from '~/components/templates/CompanyTransfer.vue'
import { useCompanyDirectory } from '~/composables/company/useCompanyDirectory'
import { useCompanyDirectoryView } from '~/composables/company/useCompanyDirectoryView'
import { useSelection } from '~/composables/useSelection'
import { fromSelectValue, toSelectValue } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'

const CompanyEdit = defineAsyncComponent(() => import('~/components/templates/CompanyEdit.vue'))
const CompanyInspectorBody = defineAsyncComponent(
  () => import('~/components/templates/CompanyInspectorBody.vue'),
)
const CompanySelfService = defineAsyncComponent(() => import('~/components/templates/CompanySelfService.vue'))
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)

const dir = useCompanyDirectory()
const {
  session,
  permissions,
  search,
  statusFilter,
  selected,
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
  setup,
  bulkSetup,
} = dir

const selection = useSelection()
const transferRef = ref<{ open: () => Promise<void>; busy: boolean; canImport: boolean }>()

const {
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
} = useCompanyDirectoryView(dir, selection, transferRef)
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
      :open="create && Boolean(directory)"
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
        <CompanyEdit v-if="create && directory" :ctx="directory" @cancel="closeEdit" @saved="saved" />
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

    <CompanyDirectoryBlockModals
      :confirm-single-block="confirmSingleBlock"
      :confirm-bulk="confirmBulk"
      :selected-count="selection.count.value"
      :blocking="blocking"
      :bulk-busy="bulkBusy"
      @cancel-single="confirmSingleBlock = undefined"
      @confirm-single="runSingleBlock"
      @cancel-bulk="confirmBulk = null"
      @confirm-bulk="runBulkBlock"
    />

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
