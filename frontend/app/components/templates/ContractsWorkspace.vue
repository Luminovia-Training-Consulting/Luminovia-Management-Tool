<script setup lang="ts">
import { defineAsyncComponent } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ContractCard from '~/components/molecules/ContractCard.vue'
import ContractFilesCard from '~/components/molecules/ContractFilesCard.vue'
import ContractsWorkspaceBulkModal from '~/components/organisms/ContractsWorkspaceBulkModal.vue'
import ContractsWorkspaceControls from '~/components/organisms/ContractsWorkspaceControls.vue'
import ContractsWorkspacePreviewModal from '~/components/organisms/ContractsWorkspacePreviewModal.vue'
import { useContractsWorkspace } from '~/composables/contracts/useContractsWorkspace'
import { portalCardClass } from '~/lib/tones'

const props = withDefaults(defineProps<{ embedded?: boolean }>(), { embedded: false })

const CompanyContracts = defineAsyncComponent(() => import('~/components/templates/CompanyContracts.vue'))
const ContractRegistration = defineAsyncComponent(
  () => import('~/components/templates/ContractRegistration.vue'),
)
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)

const {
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
} = useContractsWorkspace(() => props.embedded)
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
        <UButton
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-download"
          class="rounded-full"
          :disabled="busy || !filtered.length"
          @click="exportContractsCsv(false)"
        >
          CSV exportieren
        </UButton>
        <UButton
          v-if="manager"
          color="primary"
          variant="solid"
          icon="i-lucide-file-plus-2"
          class="rounded-full bg-linear-110 from-brand to-brand-deep text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
          :disabled="busy"
          @click="registration = true"
          >Vertrag registrieren</UButton
        >
      </template>
    </PageHeader>
    <div v-else class="flex flex-wrap items-center justify-end gap-2">
      <UButton
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-download"
        class="rounded-full"
        :disabled="busy || !filtered.length"
        @click="exportContractsCsv(false)"
      >
        CSV exportieren
      </UButton>
    </div>
    <AsyncState v-if="failure" :state="failure" @retry="triggerRetry" />
    <AsyncState v-else-if="!ctx || !records" state="loading" variant="cards" />
    <template v-else>
      <ContractsWorkspaceControls
        :kpis="kpis"
        :refreshing="refreshing"
        :query="query"
        :filtered-count="filtered.length"
        :target="target"
        :manager="manager"
        :mine="mine"
        :busy="busy"
        :filter-open="filterOpen"
        :popover-filter-count="popoverFilterCount"
        :status-filter="statusFilter"
        :kind-filter="kindFilter"
        :ack-filter="ackFilter"
        :sort-by="sortBy"
        :has-user="Boolean(currentUserId)"
        :preset-name="presetName"
        :presets="presets"
        :active-filters="activeFilters"
        :show-bulk-bar="showBulkBar"
        :selected-count="selectedIds.length"
        :visible-selectable-count="visibleSelectableCount"
        :eligible-download-count="eligibleDownload.length"
        :eligible-acknowledge-count="eligibleAcknowledge.length"
        :eligible-activate-count="eligibleActivate.length"
        :eligible-deactivate-count="eligibleDeactivate.length"
        :can-delete-contract="canDeleteContract"
        :error="error"
        :notice="notice"
        @update:query="query = $event"
        @update:filter-open="filterOpen = $event"
        @update:status-filter="statusFilter = $event"
        @update:kind-filter="kindFilter = $event"
        @update:ack-filter="ackFilter = $event"
        @update:sort-by="sortBy = $event"
        @update:preset-name="presetName = $event"
        @reset-limit="limit = 25"
        @toggle-mine="mine = !mine"
        @retry="triggerRetry"
        @reset-all-filters="resetAllFilters"
        @save-preset="saveCurrentPreset"
        @apply-preset="applyPreset"
        @remove-preset="removePreset"
        @select-all="selectAllVisible"
        @clear-selection="clearSelection"
        @export-csv="exportContractsCsv"
        @download-selected="downloadSelectedPdfs"
        @request-bulk="confirmBulk = $event"
        @start-bulk-delete="startBulkDelete"
      />
      <UAlert
        v-if="filesFailed && showPersonalSections"
        color="error"
        variant="subtle"
        orientation="horizontal"
        role="alert"
        description="Eigene Vertragsdateien konnten nicht geladen werden."
      >
        <template #actions>
          <UButton size="sm" color="neutral" variant="outline" class="rounded-full" @click="triggerRetry">
            Erneut versuchen
          </UButton>
        </template>
      </UAlert>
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
      <UAlert
        v-if="companyFailed && showPersonalSections"
        color="error"
        variant="subtle"
        orientation="horizontal"
        role="alert"
        description="Rahmenverträge deiner Unternehmen konnten nicht geladen werden."
      >
        <template #actions>
          <UButton size="sm" color="neutral" variant="outline" class="rounded-full" @click="triggerRetry">
            Erneut versuchen
          </UButton>
        </template>
      </UAlert>
      <UCard
        v-if="companies.length && showPersonalSections"
        :class="portalCardClass({ accent: 'mint' })"
        :ui="{ body: 'grid min-w-0 gap-3 p-5' }"
      >
        <h3 class="font-display font-semibold">Rahmenverträge meiner Unternehmen</h3>
        <CompanyContracts v-for="company in companies" :key="company.id" :ctx="ctx" :company="company" />
      </UCard>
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
        <UButton
          v-if="activeFilters.length"
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          @click="resetAllFilters"
        >
          Filter zurücksetzen
        </UButton>
      </div>
      <div
        v-if="filtered.length"
        class="grid min-w-0 gap-4"
        @pointerdown.capture="nextShiftKey = $event.shiftKey"
      >
        <ContractCard
          v-for="row in visibleContracts"
          :key="row.id"
          :contract="row"
          :manager="manager"
          :mine="mine"
          :is-own="row.user_id === currentUserId"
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
      <UModal
        v-if="manager && registration"
        :open="registration"
        title="Unterzeichneten Vertrag registrieren"
        description="Prüfe das PDF und die Laufzeitdaten, bevor der Vertrag registriert wird."
        :ui="{
          content: 'max-h-[92dvh] w-[min(46rem,calc(100%-2rem))] max-w-none',
          body: 'min-h-0 flex-1 overflow-y-auto overscroll-contain p-5',
        }"
        @update:open="!$event && (registration = false)"
      >
        <template #body>
          <ContractRegistration
            :ctx="ctx"
            :target="target"
            :records="records"
            @close="registration = false"
            @saved="onRegistrationSaved"
          />
        </template>
      </UModal>
      <ContractsWorkspaceBulkModal
        v-if="confirmBulk"
        :mode="confirmBulk"
        :busy="busy"
        :eligible-activate-count="eligibleActivate.length"
        :eligible-acknowledge-count="eligibleAcknowledge.length"
        :eligible-deactivate-count="eligibleDeactivate.length"
        @close="confirmBulk = null"
        @confirm="runBulkAction"
      />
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
      <ContractsWorkspacePreviewModal
        v-if="previewOpen"
        :open="previewOpen"
        :contract="previewContract"
        :url="previewUrl"
        :busy="busy"
        :preview-busy="previewBusy"
        :preview-error="previewError"
        @update:open="closePreview"
        @download="download"
      />
    </template>
  </div>
</template>
