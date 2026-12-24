<script setup lang="ts">
import { computed, defineAsyncComponent, onBeforeUnmount, ref, shallowRef } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import BulkSelectionBar from '~/components/molecules/BulkSelectionBar.vue'
import ConfirmDialog from '~/components/molecules/ConfirmDialog.vue'
import PeoplePagination from '~/components/molecules/PeoplePagination.vue'
import PeopleDirectoryHeader from '~/components/organisms/PeopleDirectoryHeader.vue'
import PeopleResultsList from '~/components/templates/PeopleResultsList.vue'
import { useClipboardCopy } from '~/composables/useClipboardCopy'
import { usePeopleDirectory } from '~/composables/people/usePeopleDirectory'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { accountLimit, peopleLimit, readAccounts, type Person } from '~/lib/people-directory'
import { editProfileAllowed } from '~/lib/managed-account'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import {
  accountCompanies,
  accountRoles,
  canEditRoles,
  roleChange,
  roleNames,
  type AccountCompany,
} from '~/lib/people-management'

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

const confirmBulkAction = ref<'activate' | 'deactivate' | null>(null)
const exportBusy = ref(false)
const sortBy = ref<'name_asc' | 'name_desc' | 'recent_signin' | 'role_asc'>('name_asc')
const { copiedKey: copiedBulk, copy } = useClipboardCopy()
const quickEditPerson = shallowRef<Person>()
const quickEditBusy = ref(false)
let quickEditController: AbortController | undefined
onBeforeUnmount(() => {
  quickEditController?.abort()
})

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

// Bulk Permanent Delete Queue
const deleteQueue = shallowRef<Person[]>([])
const deleteTotal = ref(0)
const deleteDone = ref(0)
let advancingDelete = false
const activeDeleteTarget = computed(() => deleteQueue.value[0] ?? deletingAccount.value)

// Bulk Role Assignment Modal
const bulkRoleOpen = ref(false)
const bulkRoleLoading = ref(false)
const bulkRoleOptions = shallowRef<string[]>([])
const bulkRoleSelected = ref('')
const bulkRoleMode = ref<'add' | 'replace' | 'remove'>('add')
const bulkRoleCompanies = shallowRef<AccountCompany[]>([])
const bulkRoleOrg = ref('')
const bulkRoleError = ref('')

const bulkRoleItems = computed(() => [
  selectItem('Bitte auswählen', ''),
  ...bulkRoleOptions.value.map((role) => selectItem(roleNames[role] ?? role, role)),
])
const bulkRoleModeItems = [
  selectItem('Rolle hinzufügen', 'add'),
  selectItem('Vorhandene Rollen ersetzen', 'replace'),
  selectItem('Einzelne Rolle entfernen', 'remove'),
]
const bulkRoleOrgItems = computed(() => [
  selectItem('Bitte auswählen', ''),
  ...bulkRoleCompanies.value.map((company) => selectItem(company.name, company.id)),
])
function onBulkRoleModeChange(value: unknown) {
  const next = fromSelectValue(value)
  if (next === 'add' || next === 'replace' || next === 'remove') bulkRoleMode.value = next
}

const selectableCount = computed(
  () =>
    sortedRows.value.filter((person) =>
      accounts.value ? person.id !== actor.value && Boolean(person.account) : true,
    ).length,
)

const selectedRows = computed(() => {
  const idSet = new Set(selectedIds.value)
  return sortedRows.value.filter((person) => idSet.has(person.id))
})

const selectedEmails = computed(() =>
  selectedRows.value.map((person) => person.account?.email?.trim() ?? '').filter(Boolean),
)

async function copyBulk(kind: 'emails' | 'ids') {
  const values =
    kind === 'emails'
      ? selectedEmails.value
      : selectedRows.value.map((person) => person.luminovia_user_id ?? person.id)
  if (!values.length) return
  const ok = await copy(values.join('\n'), kind)
  if (!ok) {
    bulkError.value = 'Kopieren nicht möglich. Bitte manuell kopieren.'
  }
}

async function exportDirectoryCsv() {
  if (!sortedRows.value.length || exportBusy.value) return
  const selection = selectedRows.value
  if (accounts.value) {
    exportBusy.value = true
    try {
      const result = selection.length ? { rows: selection, capped: false } : await loadAllAccountsForCsv()
      if (!result.rows.length) return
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
        result.rows.map((person) => [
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
      if (result.capped) {
        bulkNotice.value = 'Export auf die ersten 1.000 Konten begrenzt. Bitte Suche eingrenzen.'
      }
    } catch {
      bulkError.value = 'Vollständiger CSV-Export fehlgeschlagen. Bitte erneut versuchen.'
    } finally {
      exportBusy.value = false
    }
  } else {
    const targetRows = selection.length ? selection : sortedRows.value
    downloadCsv(
      'luminovia-personen.csv',
      ['Name', 'Benutzer-ID', 'Interne ID', 'Land', 'Zeitzone', 'Sprachen', 'Themen', 'Kurzprofil'],
      targetRows.map((person) => [
        person.display_name || '',
        person.id,
        person.luminovia_user_id ?? '',
        person.country ?? '',
        person.time_zone ?? '',
        (person.languages ?? []).join(', '),
        (person.topics ?? [])
          .filter((topic) => topic.verified)
          .map((topic) => topic.label_de || topic.label_en || topic.id)
          .join(', '),
        person.bio_de?.trim() || person.bio_en?.trim() || '',
      ]),
    )
  }
}

async function exportDirectoryJson() {
  if (!sortedRows.value.length || exportBusy.value) return
  const selection = selectedRows.value
  if (accounts.value && !selection.length) {
    exportBusy.value = true
    try {
      const result = await loadAllAccountsForCsv()
      if (!result.rows.length) return
      saveBlob(
        new Blob([JSON.stringify(result.rows, null, 2)], { type: 'application/json;charset=utf-8' }),
        'luminovia-accounts.json',
      )
      if (result.capped) {
        bulkNotice.value = 'Export auf die ersten 1.000 Konten begrenzt. Bitte Suche eingrenzen.'
      }
    } catch {
      bulkError.value = 'Vollständiger JSON-Export fehlgeschlagen. Bitte erneut versuchen.'
    } finally {
      exportBusy.value = false
    }
    return
  }
  const targetRows = selection.length ? selection : sortedRows.value
  saveBlob(
    new Blob([JSON.stringify(targetRows, null, 2)], { type: 'application/json;charset=utf-8' }),
    accounts.value ? 'luminovia-accounts.json' : 'luminovia-personen.json',
  )
}

async function executeBulkActivation() {
  const action = confirmBulkAction.value
  confirmBulkAction.value = null
  if (!action) return
  await bulkChangeActivation(action === 'activate')
}

function isHigherPrivilegeTarget(person: Person): boolean {
  if (!ctx.value || !person.account) return false
  if (ctx.value.roles.some((role) => role === 'admin' || role === 'owner')) return false
  return person.account.roles.some((role) => role === 'admin' || role === 'owner' || role === 'management')
}

async function openQuickEditProfile(target: Person) {
  const currentCtx = ctx.value
  if (!currentCtx || !actor.value || target.id === actor.value || blocked.value) return
  quickEditController?.abort()
  const controller = new AbortController()
  quickEditController = controller
  bulkError.value = ''
  try {
    const pageData = await readAccounts(
      currentCtx.client,
      currentCtx.session,
      target.id,
      0,
      AbortSignal.any([currentCtx.signal, controller.signal]),
    )
    if (controller.signal.aborted || currentCtx.signal.aborted) return
    const account = pageData.rows.find((row) => row.id === target.id)
    if (!account || !editProfileAllowed(currentCtx, account)) {
      bulkError.value = 'Dieses Konto kann mit deinen aktuellen Rechten nicht bearbeitet werden.'
      return
    }
    quickEditPerson.value = account
  } catch {
    if (!controller.signal.aborted && !currentCtx.signal.aborted) {
      bulkError.value = 'Kontodaten konnten nicht geladen werden.'
    }
  }
}

function onQuickEditSaved(message?: string) {
  quickEditPerson.value = undefined
  onSavedNotice(message ?? 'Kontoprofil gespeichert.')
}

function startBulkDelete() {
  if (!canDeleteAccounts.value || !selectedIds.value.length || blocked.value) return
  const idSet = new Set(selectedIds.value)
  const targets = sortedRows.value.filter(
    (person) => idSet.has(person.id) && person.id !== actor.value && !isHigherPrivilegeTarget(person),
  )
  if (!targets.length) return
  deletingAccount.value = undefined
  deleteTotal.value = targets.length
  deleteDone.value = 0
  advancingDelete = false
  deleteQueue.value = targets
}

function finishDeleteQueue(finished: number) {
  deleteQueue.value = []
  deleteTotal.value = 0
  deleteDone.value = 0
  deletingAccount.value = undefined
  advancingDelete = false
  if (finished > 0) {
    noticeTone.value = 'success'
    notice.value = finished === 1 ? 'Account endgültig gelöscht.' : `${finished} Accounts endgültig gelöscht.`
    clearSelection()
    void load({ keepNotice: true })
  }
}

function skipDeleteQueue() {
  if (!deleteQueue.value.length) return
  advancingDelete = false
  const rest = deleteQueue.value.slice(1)
  if (!rest.length) finishDeleteQueue(deleteDone.value)
  else deleteQueue.value = rest
}

function onDialogDeleted() {
  if (deleteQueue.value.length) {
    const current = deleteQueue.value[0]
    advancingDelete = true
    deleteDone.value++
    if (current) toggleSelect(current.id, false)
    const rest = deleteQueue.value.slice(1)
    if (!rest.length) finishDeleteQueue(deleteDone.value)
    else deleteQueue.value = rest
    return
  }
  onAccountDeleted()
}

function onDeleteDialogOpen(open: boolean) {
  if (open) return
  if (advancingDelete) {
    advancingDelete = false
    return
  }
  if (deleteQueue.value.length) finishDeleteQueue(deleteDone.value)
  else deletingAccount.value = undefined
}

async function openBulkRoleDialog() {
  const currentCtx = ctx.value
  if (!currentCtx || !canEditRoles(currentCtx) || !selectedIds.value.length || blocked.value) return
  bulkRoleOpen.value = true
  bulkRoleError.value = ''
  bulkRoleSelected.value = ''
  bulkRoleOrg.value = ''
  bulkRoleMode.value = 'add'
  bulkRoleLoading.value = true
  try {
    const [available, companies] = await Promise.all([
      accountRoles(currentCtx),
      accountCompanies(currentCtx).catch(() => []),
    ])
    if (currentCtx.signal.aborted) return
    bulkRoleOptions.value = available
    bulkRoleCompanies.value = companies
  } catch {
    if (!currentCtx.signal.aborted) bulkRoleError.value = 'Rollenkatalog konnte nicht geladen werden.'
  } finally {
    if (!currentCtx.signal.aborted) bulkRoleLoading.value = false
  }
}

async function confirmBulkRole() {
  if (!bulkRoleSelected.value || bulkBusy.value) return
  if (bulkRoleSelected.value === 'client' && bulkRoleMode.value !== 'remove' && !bulkRoleOrg.value) {
    bulkRoleError.value = 'Bitte ein Unternehmen für die Rolle „Unternehmen“ auswählen.'
    return
  }
  const role = bulkRoleSelected.value
  const mode = bulkRoleMode.value
  const org = bulkRoleOrg.value
  bulkRoleOpen.value = false
  if (mode === 'remove') {
    const context = ctx.value
    if (!context || !accounts.value || !selectedIds.value.length) return
    const idSet = new Set(selectedIds.value)
    const targets = sortedRows.value.filter(
      (person) =>
        idSet.has(person.id) &&
        person.id !== actor.value &&
        person.account &&
        person.account.can_assign_roles,
    )
    if (!targets.length) {
      bulkNotice.value = ''
      bulkError.value = 'Keine auswählbaren Konten für Rollenänderungen markiert.'
      return
    }
    bulkBusy.value = true
    bulkNotice.value = ''
    bulkError.value = ''
    let succeeded = 0
    let skipped = 0
    let failed = 0
    try {
      for (const person of targets) {
        if (context.signal.aborted) return
        const currentRoles = person.account!.roles
        const nextRoles = currentRoles.filter((item) => item !== role)
        if (nextRoles.length === currentRoles.length || !nextRoles.length) {
          skipped++
          continue
        }
        try {
          await roleChange(context, person, nextRoles, '')
          succeeded++
        } catch {
          failed++
        }
      }
      if (context.signal.aborted) return
      await load({ keepNotice: true, keepStatus: true })
      if (succeeded) {
        const suffix = skipped ? ` (${skipped} übersprungen)` : ''
        bulkNotice.value = `Rolle für ${succeeded} Konto/Konten entfernt${suffix}.`
      } else if (skipped && !failed) {
        bulkNotice.value = `${skipped} Konto/Konten unverändert (Rolle nicht vorhanden oder einzige Rolle).`
      }
      if (failed) bulkError.value = `${failed} Rollenänderung(en) fehlgeschlagen.`
    } finally {
      if (!context.signal.aborted) bulkBusy.value = false
    }
    return
  }
  await bulkAssignRole(role, mode, org)
}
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
        :blocked="blocked || exportBusy"
        :active-count="activeCount"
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
        :export-disabled="!sortedRows.length || exportBusy"
        :selected-count="selectedRows.length"
        @refresh="refresh"
        @reset-filters="resetFilters"
        @change-view="changeView"
        @toggle-invite="editing = 'invite'"
        @open-blocked="openBlockedAccounts"
        @export-csv="exportDirectoryCsv"
        @export-json="exportDirectoryJson"
      />
      <UAlert
        v-if="notice"
        :color="noticeTone"
        variant="subtle"
        role="status"
        :description="notice"
        class="mx-5 mt-4"
      />
      <UAlert
        v-if="bulkNotice"
        color="success"
        variant="subtle"
        role="status"
        :description="bulkNotice"
        class="mx-5 mt-4"
      />
      <UAlert
        v-if="bulkError"
        color="error"
        variant="subtle"
        role="alert"
        :description="bulkError"
        class="mx-5 mt-4"
      />
      <UAlert
        v-if="scanCapped"
        color="warning"
        variant="subtle"
        role="status"
        description="Es wurden die ersten 1.000 Konten durchsucht. Bitte grenze die Suche ein, um weitere Einträge zu prüfen."
        class="mx-5 mt-4"
      />
      <AsyncState v-if="loading" state="loading" variant="rows" class="p-5" />
      <AsyncState v-else-if="failure" :state="failure" @retry="load" />
      <PeopleFeedback v-else-if="ctx && access.feedback && !accounts" :ctx="ctx" :search="search" />
      <AsyncState v-else-if="!rows.length" state="empty" />
      <AsyncState
        v-else-if="!sortedRows.length"
        state="empty"
        message="Keine Konten für diesen Filter gefunden."
      />
      <PeopleResultsList
        v-else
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
        @edit-profile="openQuickEditProfile"
        @delete-account="((deleteQueue = []), (deletingAccount = $event))"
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
        v-if="accounts && ctx && editing === 'invite'"
        :open="true"
        title="Konto einladen oder anlegen"
        description="Einladungslink per E-Mail senden oder Konto direkt erstellen und Zugangsmail verschicken."
        :dismissible="!roleBusy"
        :ui="{ content: 'max-h-[92dvh] w-[min(46rem,calc(100%-2rem))] sm:max-w-none' }"
        @update:open="!$event && !roleBusy && (editing = '')"
      >
        <template #body>
          <PeopleRoles
            :ctx="ctx"
            :company="companyId"
            in-dialog
            @busy="roleBusy = $event"
            @saved="(msg, tone) => onSavedNotice(msg, tone)"
            @close="editing = ''"
          />
        </template>
      </UModal>
      <UModal
        v-if="bulkRoleOpen"
        :open="bulkRoleOpen"
        title="Rollen für ausgewählte Konten anpassen"
        :description="`${selectedIds.length} ausgewählte Konten (eigenes Konto ausgenommen).`"
        :dismissible="!bulkBusy"
        @update:open="!$event && !bulkBusy && (bulkRoleOpen = false)"
      >
        <template #body>
          <AsyncState v-if="bulkRoleLoading" state="loading" />
          <form v-else id="bulk-role-form" class="grid gap-3 text-sm" @submit.prevent="confirmBulkRole">
            <label class="grid gap-1 font-medium">
              Rolle
              <USelect
                :model-value="toSelectValue(bulkRoleSelected)"
                :items="bulkRoleItems"
                value-key="value"
                label-key="label"
                :disabled="bulkBusy"
                class="w-full"
                @update:model-value="bulkRoleSelected = fromSelectValue($event)"
              />
            </label>
            <label class="grid gap-1 font-medium">
              Modus
              <USelect
                :model-value="toSelectValue(bulkRoleMode)"
                :items="bulkRoleModeItems"
                value-key="value"
                label-key="label"
                :disabled="bulkBusy"
                class="w-full"
                @update:model-value="onBulkRoleModeChange"
              />
            </label>
            <label
              v-if="bulkRoleSelected === 'client' && bulkRoleMode !== 'remove'"
              class="grid gap-1 font-medium"
            >
              Unternehmen (für neue Kundenkonten)
              <USelect
                :model-value="toSelectValue(bulkRoleOrg)"
                :items="bulkRoleOrgItems"
                value-key="value"
                label-key="label"
                :disabled="bulkBusy"
                class="w-full"
                @update:model-value="bulkRoleOrg = fromSelectValue($event)"
              />
            </label>
            <UAlert
              v-if="bulkRoleError"
              color="error"
              variant="subtle"
              role="alert"
              :description="bulkRoleError"
            />
          </form>
        </template>
        <template #footer>
          <div class="flex w-full flex-wrap justify-end gap-2">
            <UButton
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="bulkBusy"
              @click="bulkRoleOpen = false"
            >
              Abbrechen
            </UButton>
            <UButton
              type="submit"
              form="bulk-role-form"
              color="primary"
              variant="solid"
              class="rounded-full"
              :disabled="bulkBusy || bulkRoleLoading || !bulkRoleSelected"
            >
              Rollen anwenden
            </UButton>
          </div>
        </template>
      </UModal>
      <ConfirmDialog
        :open="!!confirmBulkAction"
        :title="
          confirmBulkAction === 'activate'
            ? 'Ausgewählte Konten aktivieren'
            : 'Ausgewählte Konten deaktivieren'
        "
        :description="`${selectedIds.length} ausgewählte Konten (eigenes Konto ausgenommen).`"
        :variant="confirmBulkAction === 'activate' ? 'default' : 'destructive'"
        :confirm-label="
          confirmBulkAction === 'activate' ? 'Aktivieren bestätigen' : 'Deaktivieren bestätigen'
        "
        :busy="bulkBusy"
        @update:open="!$event && !bulkBusy && (confirmBulkAction = null)"
        @confirm="executeBulkActivation"
      >
        <p class="text-sm text-muted-foreground">
          {{
            confirmBulkAction === 'activate'
              ? 'Der Portalzugang wird für die ausgewählten gesperrten Konten wieder freigegeben.'
              : 'Der Portalzugang wird für die ausgewählten aktiven Konten gesperrt.'
          }}
        </p>
      </ConfirmDialog>
      <PermanentDeletionDialog
        v-if="ctx && activeDeleteTarget"
        :key="activeDeleteTarget.id"
        :open="!!activeDeleteTarget"
        :ctx="ctx"
        kind="account"
        :target-id="activeDeleteTarget.id"
        :target-label="
          deleteQueue.length > 1
            ? `${deleteDone + 1} / ${deleteTotal}: ${activeDeleteTarget.display_name || activeDeleteTarget.id}`
            : activeDeleteTarget.display_name || activeDeleteTarget.id
        "
        :can-skip="deleteQueue.length > 0"
        @update:open="onDeleteDialogOpen"
        @skip="skipDeleteQueue"
        @deleted="onDialogDeleted"
      />
      <UModal
        v-if="ctx && quickEditPerson"
        :open="true"
        title="Kontoprofil bearbeiten"
        description="Profilangaben, Kontaktdaten, Kurzprofil, Sprachen und Zeitzone dieses Kontos anpassen."
        :dismissible="!quickEditBusy"
        :ui="{ content: 'max-h-[92dvh] w-[min(42rem,calc(100%-2rem))] sm:max-w-none' }"
        @update:open="!$event && !quickEditBusy && (quickEditPerson = undefined)"
      >
        <template #body>
          <PeopleManaged
            :ctx="ctx"
            :person="quickEditPerson"
            in-dialog
            @busy="quickEditBusy = $event"
            @saved="onQuickEditSaved"
            @cancel="quickEditPerson = undefined"
          />
        </template>
      </UModal>
    </UCard>
    <BulkSelectionBar
      v-if="(!access.feedback || (accounts && canManage)) && !loading && !failure && sortedRows.length"
      :count="selectedIds.length"
      :total="selectableCount"
      :busy="blocked"
      always-show
      @select-all="selectAllVisible"
      @clear="clearSelection"
    >
      <template #actions>
        <template v-if="selectedIds.length">
          <UButton
            v-if="selectedEmails.length"
            color="neutral"
            variant="outline"
            size="sm"
            :icon="copiedBulk === 'emails' ? 'i-lucide-check' : 'i-lucide-copy'"
            class="min-h-9 rounded-full"
            :disabled="blocked"
            @click="copyBulk('emails')"
          >
            {{ copiedBulk === 'emails' ? 'Kopiert' : 'E-Mails kopieren' }}
          </UButton>
          <UButton
            color="neutral"
            variant="outline"
            size="sm"
            :icon="copiedBulk === 'ids' ? 'i-lucide-check' : 'i-lucide-copy'"
            class="min-h-9 rounded-full"
            :disabled="blocked"
            @click="copyBulk('ids')"
          >
            {{ copiedBulk === 'ids' ? 'Kopiert' : 'IDs kopieren' }}
          </UButton>
          <template v-if="accounts && canManage">
            <UButton
              color="neutral"
              variant="outline"
              size="sm"
              class="min-h-9 rounded-full"
              :disabled="blocked"
              @click="confirmBulkAction = 'activate'"
            >
              Ausgewählte aktivieren
            </UButton>
            <UButton
              color="error"
              variant="solid"
              size="sm"
              class="min-h-9 rounded-full"
              :disabled="blocked"
              @click="confirmBulkAction = 'deactivate'"
            >
              Ausgewählte deaktivieren
            </UButton>
            <UButton
              v-if="ctx && canEditRoles(ctx)"
              color="neutral"
              variant="outline"
              size="sm"
              class="min-h-9 rounded-full"
              :disabled="blocked"
              @click="openBulkRoleDialog"
            >
              Rolle zuweisen
            </UButton>
            <UButton
              v-if="access.resend"
              color="primary"
              variant="soft"
              size="sm"
              class="min-h-9 rounded-full"
              :disabled="blocked"
              @click="bulkResendSetup"
            >
              Bestätigungsmail erneut senden
            </UButton>
            <UButton
              v-if="canDeleteAccounts"
              color="error"
              variant="solid"
              size="sm"
              class="min-h-9 rounded-full"
              :disabled="blocked"
              @click="startBulkDelete"
            >
              Endgültig löschen ({{ selectedIds.length }})
            </UButton>
          </template>
        </template>
      </template>
    </BulkSelectionBar>
  </div>
</template>
