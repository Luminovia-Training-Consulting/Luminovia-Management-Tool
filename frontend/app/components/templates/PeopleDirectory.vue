<script setup lang="ts">
import { computed, defineAsyncComponent, ref } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ConfirmDialog from '~/components/molecules/ConfirmDialog.vue'
import PeoplePagination from '~/components/molecules/PeoplePagination.vue'
import PeopleDirectoryAlerts from '~/components/organisms/PeopleDirectoryAlerts.vue'
import PeopleDirectoryBulkRoleModal from '~/components/organisms/PeopleDirectoryBulkRoleModal.vue'
import PeopleDirectoryHeader from '~/components/organisms/PeopleDirectoryHeader.vue'
import PeopleDirectorySelectionBar from '~/components/organisms/PeopleDirectorySelectionBar.vue'
import PeopleResultsList from '~/components/templates/PeopleResultsList.vue'
import { usePeopleDirectory } from '~/composables/people/usePeopleDirectory'
import { usePeopleDirectoryBulk } from '~/composables/people/usePeopleDirectoryBulk'
import { accountLimit, peopleLimit } from '~/lib/people-directory'
import { canEditRoles } from '~/lib/people-management'
import { portalCardClass } from '~/lib/tones'

const PeopleFeedback = defineAsyncComponent(() => import('~/components/templates/PeopleFeedback.vue'))
const PeopleManaged = defineAsyncComponent(() => import('~/components/templates/PeopleManaged.vue'))
const PeopleRoles = defineAsyncComponent(() => import('~/components/templates/PeopleRoles.vue'))
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)

const {
  actor,
  permissions,
  access,
  inspect,
  ctx,
  selected,
  selectedIds,
  accounts,
  statusFilter,
  roleFilter,
  confirmationFilter,
  filterActive,
  allLoaded,
  scanCapped,
  topicFilter,
  topicOptions,
  editing,
  roleBusy,
  deletingAccount,
  canDeleteAccounts,
  notice,
  noticeTone,
  bulkBusy,
  bulkNotice,
  bulkError,
  companyId,
  canManage,
  offset,
  total,
  search,
  rows,
  filteredRows,
  activeCount,
  blockedCount,
  confirmedCount,
  pendingCount,
  failedCount,
  loading,
  failure,
  sending,
  activationErrors,
  blocked,
  status,
  load,
  loadAllAccountsForCsv,
  page,
  refresh,
  resetFilters,
  changeView,
  openBlockedAccounts,
  onAccountDeleted,
  onSavedNotice,
  activate,
  resend,
  toggleSelect,
  selectAllVisible,
  clearSelection,
  bulkChangeActivation,
  bulkAssignRole,
  bulkResendSetup,
} = usePeopleDirectory()

const sortBy = ref<'name_asc' | 'name_desc' | 'recent_signin' | 'role_asc'>('name_asc')

const sortedRows = computed(() => {
  const list = [...filteredRows.value]
  switch (sortBy.value) {
    case 'name_desc':
      return list.sort((a, b) => (b.display_name || '').localeCompare(a.display_name || '', 'de'))
    case 'recent_signin':
      return list.sort((a, b) =>
        (b.account?.last_sign_in_at ?? '').localeCompare(a.account?.last_sign_in_at ?? ''),
      )
    case 'role_asc':
      return list.sort((a, b) => (a.account?.roles[0] ?? '').localeCompare(b.account?.roles[0] ?? '', 'de'))
    default:
      return list.sort((a, b) => (a.display_name || '').localeCompare(b.display_name || '', 'de'))
  }
})

const displayedRows = computed(() => {
  if (accounts.value && allLoaded.value && !filterActive.value && sortedRows.value.length > accountLimit) {
    return sortedRows.value.slice(offset.value, offset.value + accountLimit)
  }
  return sortedRows.value
})

const headerTotal = computed(() => {
  if (!accounts.value) return rows.value.length
  return filterActive.value ? filteredRows.value.length : total.value
})
const headerOffset = computed(() => (accounts.value && filterActive.value ? 0 : offset.value))
const showPagination = computed(
  () =>
    accounts.value &&
    !loading.value &&
    !failure.value &&
    !filterActive.value &&
    (offset.value > 0 || total.value > accountLimit),
)
const selectableCount = computed(
  () =>
    sortedRows.value.filter((person) =>
      accounts.value ? person.id !== actor.value && Boolean(person.account) : true,
    ).length,
)

const bulk = usePeopleDirectoryBulk({
  actor,
  ctx,
  accounts,
  blocked,
  canDeleteAccounts,
  deletingAccount,
  selectedIds,
  sortedRows,
  notice,
  noticeTone,
  bulkBusy,
  bulkNotice,
  bulkError,
  loadAllAccountsForCsv,
  bulkChangeActivation,
  bulkAssignRole,
  toggleSelect,
  clearSelection,
  load,
  onAccountDeleted,
  onSavedNotice,
})
</script>

<template>
  <div class="space-y-4">
    <UCard :class="portalCardClass({ accent: 'mint' })" class="overflow-hidden" :ui="{ body: 'p-0' }">
      <PeopleDirectoryHeader
        v-model:search="search"
        v-model:status-filter="statusFilter"
        v-model:role-filter="roleFilter"
        v-model:confirmation-filter="confirmationFilter"
        v-model:topic-filter="topicFilter"
        v-model:sort-by="sortBy"
        :topic-options="topicOptions"
        :accounts="accounts"
        :feedback="access.feedback"
        :loading="loading"
        :failure="!!failure"
        :offset="headerOffset"
        :row-count="displayedRows.length"
        :total="headerTotal"
        :people-limit="peopleLimit"
        :filter-active="filterActive"
        :all-loaded="allLoaded"
        :blocked="blocked || bulk.exportBusy.value"
        :active-count="activeCount"
        :blocked-count="blockedCount"
        :confirmed-count="confirmedCount"
        :pending-count="pendingCount"
        :failed-count="failedCount"
        :can-manage="canManage"
        :can-invite="accounts && !!ctx && canEditRoles(ctx)"
        :show-mail-check="
          accounts && !!ctx && canEditRoles(ctx) && permissions.includes('mail.settings.manage')
        "
        :show-company-link="access.company && !accounts && !sending"
        :inspect="inspect"
        :has-readiness="rows.some((person) => person.readiness)"
        :show-export="!access.feedback || accounts"
        :export-disabled="!sortedRows.length || bulk.exportBusy.value"
        :selected-count="bulk.selectedRows.value.length"
        @refresh="refresh"
        @reset-filters="resetFilters"
        @change-view="changeView"
        @toggle-invite="editing = 'invite'"
        @open-blocked="openBlockedAccounts"
        @export-csv="bulk.exportDirectoryCsv"
        @export-json="bulk.exportDirectoryJson"
      />
      <PeopleDirectoryAlerts
        :notice="notice"
        :notice-tone="noticeTone"
        :bulk-notice="bulkNotice"
        :bulk-error="bulkError"
        :scan-capped="scanCapped"
      />
      <div
        v-if="loading && rows.length && !(ctx && access.feedback && !accounts)"
        role="status"
        aria-live="polite"
        class="flex items-center gap-2 border-b border-default bg-elevated/40 px-5 py-2 text-xs text-muted"
      >
        <UIcon name="i-lucide-loader-circle" class="size-4 animate-spin text-primary" aria-hidden="true" />
        <span>Wird aktualisiert …</span>
      </div>
      <AsyncState
        v-if="loading && (!rows.length || Boolean(ctx && access.feedback && !accounts))"
        state="loading"
        variant="rows"
        class="p-5"
      />
      <AsyncState v-else-if="failure && (!loading || !rows.length)" :state="failure" @retry="load" />
      <PeopleFeedback v-else-if="ctx && access.feedback && !accounts" :ctx="ctx" :search="search" />
      <AsyncState v-else-if="!rows.length" state="empty" />
      <AsyncState
        v-else-if="!sortedRows.length"
        state="empty"
        message="Keine Konten für diesen Filter gefunden."
      />
      <PeopleResultsList
        v-else
        :class="loading ? 'opacity-70 transition-opacity' : undefined"
        :rows="displayedRows"
        :ctx="ctx"
        :inspect="inspect"
        :can-resend-allowed="access.resend"
        :can-delete-accounts="canDeleteAccounts"
        :actor="actor"
        :permissions="permissions"
        :selected="selected"
        :selected-ids="selectedIds"
        :selectable="!access.feedback || (accounts && canManage)"
        :editing="editing"
        :sending="sending"
        :blocked="blocked"
        :activation-errors="activationErrors"
        :status="status"
        @toggle="selected = $event"
        @toggle-select="toggleSelect"
        @activate="activate"
        @resend="resend"
        @refresh="refresh"
        @toggle-edit="editing = $event"
        @edit-profile="bulk.openQuickEditProfile"
        @delete-account="((bulk.deleteQueue.value = []), (deletingAccount = $event))"
        @busy="roleBusy = $event"
        @saved="(msg, tone) => onSavedNotice(msg, tone)"
      />
      <PeoplePagination
        v-if="showPagination"
        :offset="offset"
        :row-count="displayedRows.length"
        :total="total"
        :account-limit="accountLimit"
        :disabled="blocked"
        @page="page"
      />
      <UModal
        :open="Boolean(accounts && ctx && editing === 'invite')"
        title="Konto einladen oder anlegen"
        description="Einladungslink per E-Mail senden oder Konto direkt erstellen und Zugangsmail verschicken."
        :dismissible="!roleBusy"
        :ui="{ content: 'max-h-[92dvh] w-[min(46rem,calc(100%-2rem))] sm:max-w-none' }"
        @update:open="!$event && !roleBusy && (editing = '')"
      >
        <template #body>
          <PeopleRoles
            v-if="accounts && ctx && editing === 'invite'"
            :ctx="ctx"
            :company="companyId"
            in-dialog
            @busy="roleBusy = $event"
            @saved="(msg, tone) => onSavedNotice(msg, tone)"
            @close="editing = ''"
          />
        </template>
      </UModal>
      <PeopleDirectoryBulkRoleModal
        v-if="bulk.bulkRoleOpen.value"
        v-model:selected-role="bulk.bulkRoleSelected.value"
        v-model:mode="bulk.bulkRoleMode.value"
        v-model:org="bulk.bulkRoleOrg.value"
        :open="bulk.bulkRoleOpen.value"
        :selected-count="selectedIds.length"
        :loading="bulk.bulkRoleLoading.value"
        :busy="bulkBusy"
        :error="bulk.bulkRoleError.value"
        :role-items="bulk.bulkRoleItems.value"
        :mode-items="bulk.bulkRoleModeItems"
        :org-items="bulk.bulkRoleOrgItems.value"
        @close="bulk.bulkRoleOpen.value = false"
        @mode-change="bulk.onBulkRoleModeChange"
        @confirm="bulk.confirmBulkRole"
      />
      <ConfirmDialog
        :open="!!bulk.confirmBulkAction.value"
        :title="
          bulk.confirmBulkAction.value === 'activate'
            ? 'Ausgewählte Konten aktivieren'
            : 'Ausgewählte Konten deaktivieren'
        "
        :description="`${selectedIds.length} ausgewählte Konten (eigenes Konto ausgenommen).`"
        :variant="bulk.confirmBulkAction.value === 'activate' ? 'default' : 'destructive'"
        :confirm-label="
          bulk.confirmBulkAction.value === 'activate' ? 'Aktivieren bestätigen' : 'Deaktivieren bestätigen'
        "
        :busy="bulkBusy"
        @update:open="!$event && !bulkBusy && (bulk.confirmBulkAction.value = null)"
        @confirm="bulk.executeBulkActivation"
      >
        <p class="text-sm text-muted">
          {{
            bulk.confirmBulkAction.value === 'activate'
              ? 'Der Portalzugang wird für die ausgewählten gesperrten Konten wieder freigegeben.'
              : 'Der Portalzugang wird für die ausgewählten aktiven Konten gesperrt.'
          }}
        </p>
      </ConfirmDialog>
      <PermanentDeletionDialog
        v-if="ctx && bulk.activeDeleteTarget.value"
        :key="bulk.activeDeleteTarget.value.id"
        :open="!!bulk.activeDeleteTarget.value"
        :ctx="ctx"
        kind="account"
        :target-id="bulk.activeDeleteTarget.value.id"
        :target-label="
          bulk.deleteQueue.value.length > 1
            ? `${bulk.deleteDone.value + 1} / ${bulk.deleteTotal.value}: ${bulk.activeDeleteTarget.value.display_name || bulk.activeDeleteTarget.value.id}`
            : bulk.activeDeleteTarget.value.display_name || bulk.activeDeleteTarget.value.id
        "
        :can-skip="bulk.deleteQueue.value.length > 0"
        @update:open="bulk.onDeleteDialogOpen"
        @skip="bulk.skipDeleteQueue"
        @deleted="bulk.onDialogDeleted"
      />
      <UModal
        :open="Boolean(ctx && bulk.quickEditPerson.value)"
        title="Kontoprofil bearbeiten"
        description="Profilangaben, Kontaktdaten, Kurzprofil, Sprachen und Zeitzone dieses Kontos anpassen."
        :dismissible="!bulk.quickEditBusy.value"
        :ui="{ content: 'max-h-[92dvh] w-[min(42rem,calc(100%-2rem))] sm:max-w-none' }"
        @update:open="!$event && !bulk.quickEditBusy.value && (bulk.quickEditPerson.value = undefined)"
      >
        <template #body>
          <PeopleManaged
            v-if="ctx && bulk.quickEditPerson.value"
            :ctx="ctx"
            :person="bulk.quickEditPerson.value"
            in-dialog
            @busy="bulk.quickEditBusy.value = $event"
            @saved="bulk.onQuickEditSaved"
            @cancel="bulk.quickEditPerson.value = undefined"
          />
        </template>
      </UModal>
    </UCard>
    <PeopleDirectorySelectionBar
      v-if="(!access.feedback || (accounts && canManage)) && !failure && sortedRows.length"
      :count="selectedIds.length"
      :total="selectableCount"
      :busy="blocked"
      :has-emails="Boolean(bulk.selectedEmails.value.length)"
      :copied-bulk="bulk.copiedBulk.value"
      :accounts="accounts"
      :can-manage="canManage"
      :can-edit-roles="Boolean(ctx && canEditRoles(ctx))"
      :can-resend="access.resend"
      :can-delete-accounts="canDeleteAccounts"
      @select-all="selectAllVisible"
      @clear="clearSelection"
      @copy="bulk.copyBulk"
      @activate="bulk.confirmBulkAction.value = 'activate'"
      @deactivate="bulk.confirmBulkAction.value = 'deactivate'"
      @open-bulk-role="bulk.openBulkRoleDialog"
      @bulk-resend="bulkResendSetup"
      @bulk-delete="bulk.startBulkDelete"
    />
  </div>
</template>
