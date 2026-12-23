<script setup lang="ts">
import { defineAsyncComponent } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import PeoplePagination from '~/components/molecules/PeoplePagination.vue'
import PeopleDirectoryHeader from '~/components/organisms/PeopleDirectoryHeader.vue'
import PeopleFeedback from '~/components/templates/PeopleFeedback.vue'
import PeopleResultsList from '~/components/templates/PeopleResultsList.vue'
import PeopleRoles from '~/components/templates/PeopleRoles.vue'
import Alert from '~/components/ui/Alert.vue'
import Card from '~/components/ui/Card.vue'
import { usePeopleDirectory } from '~/composables/people/usePeopleDirectory'
import { accountLimit, peopleLimit } from '~/lib/people-directory'
import { canEditRoles } from '~/lib/people-management'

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
  accounts,
  statusFilter,
  topicFilter,
  topicOptions,
  editing,
  roleBusy,
  deletingAccount,
  canDeleteAccounts,
  notice,
  companyId,
  canManage,
  offset,
  total,
  search,
  rows,
  filteredRows,
  blockedCount,
  loading,
  failure,
  sending,
  activationErrors,
  blocked,
  status,
  load,
  page,
  refresh,
  changeView,
  openBlockedAccounts,
  onAccountDeleted,
  activate,
  resend,
} = usePeopleDirectory()
</script>

<template>
  <Card accent="mint" class="overflow-hidden rounded-2xl p-0">
    <PeopleDirectoryHeader
      v-model:search="search"
      v-model:status-filter="statusFilter"
      v-model:topic-filter="topicFilter"
      :topic-options="topicOptions"
      :accounts="accounts"
      :feedback="access.feedback"
      :loading="loading"
      :failure="!!failure"
      :offset="offset"
      :row-count="rows.length"
      :total="total"
      :people-limit="peopleLimit"
      :blocked="blocked"
      :blocked-count="blockedCount"
      :can-manage="canManage"
      :can-invite="accounts && !!ctx && canEditRoles(ctx)"
      :invite-open="editing === 'invite'"
      :show-mail-check="
        accounts && !!ctx && canEditRoles(ctx) && permissions.includes('mail.settings.manage')
      "
      :show-company-link="access.company && !accounts && !sending"
      :inspect="inspect"
      :has-readiness="rows.some((person) => person.readiness)"
      @refresh="refresh"
      @change-view="changeView"
      @toggle-invite="editing = editing === 'invite' ? '' : 'invite'"
      @open-blocked="openBlockedAccounts"
    >
      <template #invite>
        <PeopleRoles
          v-if="accounts && ctx && editing === 'invite'"
          :ctx="ctx"
          :company="companyId"
          @busy="roleBusy = $event"
          @close="editing = ''"
        />
      </template>
    </PeopleDirectoryHeader>
    <Alert v-if="notice" tone="success" class="mx-5 mt-4">{{ notice }}</Alert>
    <AsyncState v-if="loading" state="loading" />
    <AsyncState v-else-if="failure" :state="failure" @retry="load" />
    <PeopleFeedback v-else-if="ctx && access.feedback && !accounts" :ctx="ctx" :search="search" />
    <AsyncState v-else-if="!rows.length" state="empty" />
    <AsyncState
      v-else-if="!filteredRows.length"
      state="empty"
      message="Keine Konten für diesen Filter auf dieser Seite."
    />
    <PeopleResultsList
      v-else
      :rows="filteredRows"
      :ctx="ctx"
      :inspect="inspect"
      :can-resend-allowed="access.resend"
      :can-delete-accounts="canDeleteAccounts"
      :actor="actor"
      :permissions="permissions"
      :selected="selected"
      :editing="editing"
      :sending="sending"
      :blocked="blocked"
      :activation-errors="activationErrors"
      :status="status"
      @toggle="selected = $event"
      @activate="activate"
      @resend="resend"
      @toggle-edit="editing = $event"
      @delete-account="deletingAccount = $event"
      @busy="roleBusy = $event"
      @saved="load"
    />
    <PeoplePagination
      v-if="accounts && !loading && !failure && (offset || total > accountLimit)"
      :offset="offset"
      :row-count="rows.length"
      :total="total"
      :account-limit="accountLimit"
      :disabled="blocked"
      @page="page"
    />
    <PermanentDeletionDialog
      v-if="ctx && deletingAccount"
      :open="!!deletingAccount"
      :ctx="ctx"
      kind="account"
      :target-id="deletingAccount.id"
      :target-label="deletingAccount.display_name || deletingAccount.id"
      @update:open="!$event && (deletingAccount = undefined)"
      @deleted="onAccountDeleted"
    />
  </Card>
</template>
