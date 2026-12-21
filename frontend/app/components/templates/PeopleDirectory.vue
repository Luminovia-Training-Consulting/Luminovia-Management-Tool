<script setup lang="ts">
import AsyncState from '~/components/molecules/AsyncState.vue'
import PeoplePagination from '~/components/molecules/PeoplePagination.vue'
import PeopleDirectoryHeader from '~/components/organisms/PeopleDirectoryHeader.vue'
import PeopleFeedback from '~/components/templates/PeopleFeedback.vue'
import PeopleResultsList from '~/components/templates/PeopleResultsList.vue'
import PeopleRoles from '~/components/templates/PeopleRoles.vue'
import Card from '~/components/ui/Card.vue'
import { usePeopleDirectory } from '~/composables/people/usePeopleDirectory'
import { accountLimit, peopleLimit } from '~/lib/people-directory'
import { canEditRoles } from '~/lib/people-management'

const {
  actor,
  permissions,
  access,
  inspect,
  ctx,
  selected,
  accounts,
  editing,
  roleBusy,
  companyId,
  canManage,
  offset,
  total,
  search,
  rows,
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
  activate,
  resend,
} = usePeopleDirectory()
</script>

<template>
  <Card class="overflow-hidden p-0">
    <PeopleDirectoryHeader
      v-model:search="search"
      :accounts="accounts"
      :feedback="access.feedback"
      :loading="loading"
      :failure="!!failure"
      :offset="offset"
      :row-count="rows.length"
      :total="total"
      :people-limit="peopleLimit"
      :blocked="blocked"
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
    >
      <template #invite>
        <PeopleRoles
          v-if="accounts && ctx && editing === 'invite'"
          :ctx="ctx"
          :company="companyId"
          @busy="roleBusy = $event"
        />
      </template>
    </PeopleDirectoryHeader>
    <AsyncState v-if="loading" state="loading" />
    <AsyncState v-else-if="failure" :state="failure" @retry="load" />
    <PeopleFeedback v-else-if="ctx && access.feedback && !accounts" :ctx="ctx" :search="search" />
    <AsyncState v-else-if="!rows.length" state="empty" />
    <PeopleResultsList
      v-else
      :rows="rows"
      :ctx="ctx"
      :inspect="inspect"
      :can-resend-allowed="access.resend"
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
  </Card>
</template>
