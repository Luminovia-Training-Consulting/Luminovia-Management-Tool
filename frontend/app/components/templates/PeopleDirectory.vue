<script setup lang="ts">
import { computed, defineAsyncComponent, ref } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import PeoplePagination from '~/components/molecules/PeoplePagination.vue'
import PeopleDirectoryHeader from '~/components/organisms/PeopleDirectoryHeader.vue'
import PeopleResultsList from '~/components/templates/PeopleResultsList.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Dialog from '~/components/ui/Dialog.vue'
import { usePeopleDirectory } from '~/composables/people/usePeopleDirectory'
import { downloadCsv } from '~/lib/csv-export'
import { accountLimit, peopleLimit } from '~/lib/people-directory'
import { canEditRoles, roleNames } from '~/lib/people-management'

const PeopleFeedback = defineAsyncComponent(() => import('~/components/templates/PeopleFeedback.vue'))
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
  confirmationFilter,
  topicFilter,
  topicOptions,
  editing,
  roleBusy,
  deletingAccount,
  canDeleteAccounts,
  notice,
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
  page,
  refresh,
  changeView,
  openBlockedAccounts,
  onAccountDeleted,
  activate,
  resend,
  toggleSelect,
  selectAllVisible,
  clearSelection,
  bulkChangeActivation,
  bulkResendSetup,
} = usePeopleDirectory()

const confirmBulkAction = ref<'activate' | 'deactivate' | null>(null)
const selectableCount = computed(
  () => filteredRows.value.filter((person) => person.id !== actor.value && person.account).length,
)

function exportDirectoryCsv() {
  if (!filteredRows.value.length) return
  if (accounts.value) {
    downloadCsv(
      'luminovia-accounts.csv',
      [
        'Name',
        'E-Mail',
        'Benutzer-ID',
        'Interne ID',
        'Land',
        'Rollen',
        'Status',
        'E-Mail bestätigt',
        'Einladungsstatus',
        'Zuletzt aktiv',
      ],
      filteredRows.value.map((person) => [
        person.display_name || '',
        person.account?.email ?? '',
        person.id,
        person.luminovia_user_id ?? '',
        person.country ?? '',
        (person.account?.roles ?? []).map((role) => roleNames[role] ?? role).join(', '),
        person.account ? (person.account.active ? 'Aktiv' : 'Gesperrt') : '',
        person.account?.email_confirmed_at ?? '',
        person.account?.invite_status ?? '',
        person.account?.last_sign_in_at ?? '',
      ]),
    )
  } else {
    downloadCsv(
      'luminovia-personen.csv',
      ['Name', 'Benutzer-ID', 'Interne ID', 'Land', 'Kurzprofil'],
      filteredRows.value.map((person) => [
        person.display_name || '',
        person.id,
        person.luminovia_user_id ?? '',
        person.country ?? '',
        person.bio_de?.trim() || person.bio_en?.trim() || '',
      ]),
    )
  }
}

async function executeBulkActivation() {
  const action = confirmBulkAction.value
  confirmBulkAction.value = null
  if (!action) return
  await bulkChangeActivation(action === 'activate')
}
</script>

<template>
  <Card accent="mint" class="overflow-hidden rounded-2xl p-0">
    <PeopleDirectoryHeader
      v-model:search="search"
      v-model:status-filter="statusFilter"
      v-model:confirmation-filter="confirmationFilter"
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
      :confirmed-count="confirmedCount"
      :pending-count="pendingCount"
      :failed-count="failedCount"
      :can-manage="canManage"
      :can-invite="accounts && !!ctx && canEditRoles(ctx)"
      :invite-open="editing === 'invite'"
      :show-mail-check="
        accounts && !!ctx && canEditRoles(ctx) && permissions.includes('mail.settings.manage')
      "
      :show-company-link="access.company && !accounts && !sending"
      :inspect="inspect"
      :has-readiness="rows.some((person) => person.readiness)"
      :show-export="!access.feedback || accounts"
      :export-disabled="!filteredRows.length"
      @refresh="refresh"
      @change-view="changeView"
      @toggle-invite="editing = 'invite'"
      @open-blocked="openBlockedAccounts"
      @export-csv="exportDirectoryCsv"
    />
    <Alert v-if="notice" tone="success" class="mx-5 mt-4">{{ notice }}</Alert>
    <Alert v-if="bulkNotice" tone="success" class="mx-5 mt-4">{{ bulkNotice }}</Alert>
    <Alert v-if="bulkError" tone="destructive" class="mx-5 mt-4">{{ bulkError }}</Alert>
    <div
      v-if="accounts && canManage && !loading && !failure && filteredRows.length"
      class="flex flex-wrap items-center gap-2 border-b border-hairline/80 bg-surface-muted/35 px-5 py-3 text-sm"
      role="region"
      aria-label="Sammelaktionen"
    >
      <span class="font-medium tabular-nums">{{ selectedIds.length }} ausgewählt</span>
      <Button
        variant="outline"
        size="sm"
        shape="pill"
        :disabled="blocked || selectableCount === 0 || selectedIds.length === selectableCount"
        @click="selectAllVisible"
      >
        Alle auswählen
      </Button>
      <Button
        v-if="selectedIds.length"
        variant="ghost"
        size="sm"
        shape="pill"
        :disabled="blocked"
        @click="clearSelection"
      >
        Auswahl aufheben
      </Button>
      <template v-if="selectedIds.length">
        <Button
          variant="outline"
          size="sm"
          shape="pill"
          :disabled="blocked"
          @click="confirmBulkAction = 'activate'"
        >
          Ausgewählte aktivieren
        </Button>
        <Button
          variant="destructive"
          size="sm"
          shape="pill"
          :disabled="blocked"
          @click="confirmBulkAction = 'deactivate'"
        >
          Ausgewählte deaktivieren
        </Button>
        <Button
          v-if="access.resend"
          variant="tinted"
          size="sm"
          shape="pill"
          :disabled="blocked"
          @click="bulkResendSetup"
        >
          Bestätigungsmail erneut senden
        </Button>
      </template>
    </div>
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
      :selected-ids="selectedIds"
      :selectable="accounts && canManage"
      :editing="editing"
      :sending="sending"
      :blocked="blocked"
      :activation-errors="activationErrors"
      :status="status"
      @toggle="selected = $event"
      @toggle-select="toggleSelect"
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
    <Dialog
      v-if="accounts && ctx && editing === 'invite'"
      :open="true"
      title="Konto einladen oder anlegen"
      description="Einladungslink per E-Mail senden oder Konto direkt erstellen und Zugangsmail verschicken."
      class="max-h-[92dvh] w-[min(46rem,calc(100%-2rem))]"
      @update:open="!$event && !roleBusy && (editing = '')"
    >
      <PeopleRoles
        :ctx="ctx"
        :company="companyId"
        in-dialog
        @busy="roleBusy = $event"
        @saved="load"
        @close="editing = ''"
      />
    </Dialog>
    <Dialog
      v-if="confirmBulkAction"
      :open="!!confirmBulkAction"
      :title="
        confirmBulkAction === 'activate' ? 'Ausgewählte Konten aktivieren' : 'Ausgewählte Konten deaktivieren'
      "
      :description="`${selectedIds.length} ausgewählte Konten (eigenes Konto ausgenommen).`"
      @update:open="!$event && !bulkBusy && (confirmBulkAction = null)"
    >
      <p class="text-sm text-muted-foreground">
        {{
          confirmBulkAction === 'activate'
            ? 'Der Portalzugang wird für die ausgewählten gesperrten Konten wieder freigegeben.'
            : 'Der Portalzugang wird für die ausgewählten aktiven Konten gesperrt.'
        }}
      </p>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <Button variant="outline" shape="pill" :disabled="bulkBusy" @click="confirmBulkAction = null">
            Abbrechen
          </Button>
          <Button
            :variant="confirmBulkAction === 'activate' ? 'default' : 'destructive'"
            shape="pill"
            :disabled="bulkBusy"
            @click="executeBulkActivation"
          >
            {{ confirmBulkAction === 'activate' ? 'Aktivieren bestätigen' : 'Deaktivieren bestätigen' }}
          </Button>
        </div>
      </template>
    </Dialog>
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
