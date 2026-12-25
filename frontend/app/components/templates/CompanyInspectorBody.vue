<script setup lang="ts">
import { defineAsyncComponent } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import CompanyContacts from '~/components/molecules/CompanyContacts.vue'
import CompanyInspectorActions from '~/components/organisms/CompanyInspectorActions.vue'
import CompanyInspectorMembersTab from '~/components/organisms/CompanyInspectorMembersTab.vue'
import CompanyTransfer from '~/components/templates/CompanyTransfer.vue'
import { useCompanyInspector } from '~/composables/company/useCompanyInspector'
import type {
  Company,
  CompanyContact,
  CompanyContext,
  CompanyEmployee,
  CompanySetup,
} from '~/lib/company-directory'
import type { AccountStatusMeta } from '~/lib/people-directory'

const CompanyVenuesPanel = defineAsyncComponent(() => import('~/components/organisms/CompanyVenuesPanel.vue'))
const CompanyContracts = defineAsyncComponent(() => import('~/components/templates/CompanyContracts.vue'))
const CompanyDispatch = defineAsyncComponent(() => import('~/components/templates/CompanyDispatch.vue'))
const CompanyEdit = defineAsyncComponent(() => import('~/components/templates/CompanyEdit.vue'))
const CompanyIntegrations = defineAsyncComponent(
  () => import('~/components/templates/CompanyIntegrations.vue'),
)
const CompanyParticipants = defineAsyncComponent(
  () => import('~/components/templates/CompanyParticipants.vue'),
)
const CompanyRoster = defineAsyncComponent(() => import('~/components/templates/CompanyRoster.vue'))
const CoursePresetEditor = defineAsyncComponent(() => import('~/components/templates/CoursePresetEditor.vue'))
const CustomerVisibility = defineAsyncComponent(() => import('~/components/templates/CustomerVisibility.vue'))
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)
const TakeoverExemption = defineAsyncComponent(() => import('~/components/templates/TakeoverExemption.vue'))

const props = defineProps<{
  detail?: CompanyContext
  selected: Company
  edit: boolean
  contact?: CompanyContact | null
  permissions: readonly string[]
  actor: string
  canViewMembers: boolean
  canDeleteCompanies?: boolean
  contactsState: {
    rows: CompanyContact[]
    loading: boolean
    more: boolean
    failure?: 'unavailable' | 'denied'
  }
  membersState: {
    rows: CompanyEmployee[]
    loading: boolean
    more: boolean
    failure?: 'unavailable' | 'denied'
  }
  memberMeta?: Record<string, AccountStatusMeta>
  memberMetaLoading?: boolean
  dispatchTick?: number
  states: Record<string, CompanySetup>
  busy: string
  blocking?: boolean
  blockError?: string
}>()

const emit = defineEmits<{
  cancel: []
  saved: [id?: string, note?: string]
  'start-edit': []
  'toggle-block': []
  'refresh-contacts': []
  'load-contacts': []
  'edit-contact': [contact: CompanyContact | null]
  'load-members': [reset?: boolean]
  'member-unlinked': [memberId: string]
  'refresh-member-meta': []
  setup: [member: CompanyEmployee]
  'bulk-setup': [members: CompanyEmployee[]]
}>()

const inspector = useCompanyInspector(props, {
  onSaved: (id, note) => (id === undefined && note === undefined ? emit('saved') : emit('saved', id, note)),
  onToggleBlock: () => emit('toggle-block'),
  onRefreshContacts: () => emit('refresh-contacts'),
  onLoadMembers: (reset) => (reset === undefined ? emit('load-members') : emit('load-members', reset)),
  onMemberUnlinked: (memberId) => emit('member-unlinked', memberId),
  onBulkSetup: (members) => emit('bulk-setup', members),
})
function setDispatchRef(el: unknown) {
  inspector.dispatchRef.value = (el ?? undefined) as typeof inspector.dispatchRef.value
}
</script>

<template>
  <CompanyEdit
    v-if="detail && (edit || contact !== undefined)"
    :ctx="detail"
    :company="selected"
    :person="contact"
    @cancel="$emit('cancel')"
    @saved="(id, note) => $emit('saved', id, note)"
  />
  <template v-else>
    <CompanyInspectorActions
      v-model:confirming-block="inspector.confirmingBlock.value"
      :selected="selected"
      :has-detail="Boolean(detail)"
      :can-delete-organisation="inspector.canDeleteOrganisation.value"
      :blocking="blocking"
      :block-error="blockError"
      @start-edit="$emit('start-edit')"
      @confirm-block="inspector.confirmBlock"
      @delete-organisation="
        inspector.removal.value = { kind: 'organisation', id: selected.id, label: selected.name }
      "
    />

    <UTabs
      :model-value="inspector.activeTab.value"
      :items="inspector.tabItems.value"
      aria-label="Unternehmensbereiche"
      :ui="{
        root: 'grid min-w-0 gap-3',
        list: 'inline-flex max-w-full flex-nowrap items-center gap-1 overflow-x-auto rounded-2xl border border-hairline bg-surface-muted/80 p-1.5',
        trigger:
          'min-h-11 shrink-0 cursor-pointer whitespace-nowrap rounded-xl px-4 py-1.5 text-sm font-semibold transition-colors duration-150 lg:min-h-10',
        content: 'grid min-w-0 gap-4 pt-2',
      }"
      @update:model-value="inspector.activeTab.value = String($event)"
    >
      <template #overview>
        <p v-if="selected.industry || selected.time_zone" class="text-sm text-muted wrap-anywhere">
          {{ [selected.industry, selected.time_zone].filter(Boolean).join(' · ') }}
        </p>
        <TakeoverExemption
          v-if="detail && permissions.includes('organisations.manage')"
          :key="'takeover-' + selected.id"
          :ctx="detail"
          kind="organisation"
          :id="selected.id"
          silent-denied
        />
        <PortalDisclosure
          v-if="
            !selected.archived_at &&
            (detail ||
              canViewMembers ||
              (permissions.includes('jobs.manage') && permissions.includes('organisations.manage')))
          "
          label="Weitere Unternehmensaktionen"
          trigger-class="text-xs text-muted"
          content-class="grid gap-3 pt-2"
        >
          <CompanyTransfer
            v-if="detail"
            :key="'transfer-' + selected.id"
            :ctx="detail"
            :company="selected"
            :contacts="contactsState.rows"
            @changed="$emit('refresh-contacts')"
          />
          <UButton
            v-if="canViewMembers"
            color="neutral"
            variant="outline"
            size="sm"
            :to="'/admin/accounts?company=' + selected.id"
          >
            Firmenkonto einladen
          </UButton>
          <CustomerVisibility
            v-if="
              detail && permissions.includes('jobs.manage') && permissions.includes('organisations.manage')
            "
            :key="'visibility-' + selected.id"
            :ctx="detail"
            :company="selected.id"
          />
        </PortalDisclosure>
        <CoursePresetEditor
          v-if="detail && !selected.archived_at && permissions.includes('courses.manage')"
          :key="'presets-' + selected.id"
          :company="selected.id"
          :contacts="contactsState.rows"
        />
        <CompanyDispatch
          v-if="detail && !selected.archived_at"
          :ref="setDispatchRef"
          :key="'dispatch-' + selected.id"
          :ctx="detail"
          :company="selected"
          auto-load
          @changed="$emit('refresh-contacts')"
          @default-contact="inspector.onDefaultContact"
        />
        <UAlert
          v-if="inspector.contactBulkNotice.value"
          color="success"
          variant="subtle"
          role="status"
          :description="inspector.contactBulkNotice.value"
        />
        <UAlert
          v-if="inspector.contactBulkError.value"
          color="error"
          variant="subtle"
          role="alert"
          :description="inspector.contactBulkError.value"
        />
        <UAlert
          v-if="inspector.activeContactDelete.value && inspector.contactDeleteTotal.value > 1"
          color="info"
          variant="subtle"
          role="status"
          :description="`Löschfortschritt: ${inspector.contactDeleteDone.value} / ${inspector.contactDeleteTotal.value} Kontakte abgeschlossen.`"
        />
        <CompanyContacts
          v-bind="contactsState"
          :can-delete="inspector.deletable.value.includes('organisation_contact')"
          :can-archive="
            Boolean(detail && !selected.archived_at && permissions.includes('organisations.manage'))
          "
          :default-contact-id="inspector.defaultContactId.value"
          :default-contact-source="inspector.defaultContactSource.value"
          :can-set-default="Boolean(detail && !selected.archived_at && inspector.defaultContactReady.value)"
          :default-busy="inspector.defaultContactBusy.value || inspector.contactBulkBusy.value"
          @load="$emit('load-contacts')"
          @edit="$emit('edit-contact', $event)"
          @set-default="inspector.setDefaultContact"
          @bulk-archive="inspector.bulkArchiveContacts"
          @bulk-delete="inspector.startBulkDeleteContacts"
          @remove="
            inspector.removal.value = {
              kind: 'organisation_contact',
              id: $event.id,
              label: $event.name || 'Ohne Namen',
            }
          "
        />
        <section
          v-if="detail && inspector.canDeleteOrganisation.value"
          class="grid gap-2 rounded-lg border border-danger/30 p-3"
          aria-label="Gefahrenbereich"
        >
          <h3 class="font-semibold text-danger">Gefahrenbereich</h3>
          <p class="text-sm text-muted">
            Das Unternehmen und abhängige Daten werden nach Prüfung endgültig entfernt.
          </p>
          <UButton
            color="error"
            variant="solid"
            size="sm"
            class="justify-self-start"
            @click="inspector.removal.value = { kind: 'organisation', id: selected.id, label: selected.name }"
          >
            Unternehmen endgültig löschen
          </UButton>
        </section>
      </template>

      <template #members>
        <CompanyInspectorMembersTab
          :can-view-members="canViewMembers"
          :members-state="inspector.visibleMembersState.value"
          :actor="actor"
          :selected="selected"
          :states="states"
          :member-meta="memberMeta"
          :member-meta-loading="memberMetaLoading"
          :busy="busy || inspector.unlinkBusy.value"
          :can-delete="inspector.deletable.value.includes('account')"
          :can-unlink="inspector.canUnlinkMembers.value"
          :unlink-notice="inspector.unlinkNotice.value"
          :unlink-error="inspector.unlinkError.value"
          @setup="$emit('setup', $event)"
          @bulk-setup="inspector.bulkSetupMembers"
          @unlink="inspector.unlinkMember"
          @bulk-unlink="inspector.bulkUnlinkMembers"
          @remove="
            inspector.removal.value = {
              kind: 'account',
              id: $event.id,
              label: $event.display_name || 'Firmenkonto',
            }
          "
          @load="$emit('load-members')"
          @refresh-meta="$emit('refresh-member-meta')"
        />
      </template>

      <template #roster>
        <CompanyRoster
          v-if="detail && !selected.archived_at"
          :key="'roster-' + selected.id"
          :ctx="detail"
          :company="selected"
        />
      </template>

      <template #venues>
        <CompanyVenuesPanel
          v-model:venue-form="inspector.venueForm.value"
          :venues="inspector.venues.value"
          :loading="inspector.venuesLoading.value"
          :error="inspector.venuesError.value"
          :editing-venue="inspector.editingVenue.value"
          :busy="inspector.venueBusy.value"
          :notice="inspector.venueNotice.value"
          :form-error="inspector.venueFormError.value"
          @start="inspector.startVenue"
          @cancel="inspector.cancelVenue"
          @save="inspector.saveVenue"
          @reload="inspector.loadVenues"
          @set-default="inspector.setDefaultVenue"
          @toggle-archive="inspector.toggleVenueArchive"
        />
      </template>
      <template #contracts>
        <CompanyContracts
          v-if="detail && permissions.includes('contracts.manage')"
          :key="'contract-' + selected.id"
          :ctx="detail"
          :company="selected"
          management
          auto-open
        />
      </template>
      <template #participants>
        <CompanyParticipants
          v-if="detail && !selected.archived_at && permissions.includes('courses.manage')"
          :key="selected.id"
          :ctx="detail"
          :company="selected"
          auto-load
          embedded
        />
      </template>
      <template #integrations>
        <CompanyIntegrations
          v-if="detail && !selected.archived_at && permissions.includes('organisations.manage')"
          :key="'integrations-' + selected.id"
          :ctx="detail"
          :company="selected"
        />
      </template>
    </UTabs>

    <PermanentDeletionDialog
      v-if="detail && inspector.removal.value"
      :open="!!inspector.removal.value"
      :ctx="detail"
      :kind="inspector.removal.value.kind"
      :target-id="inspector.removal.value.id"
      :target-label="inspector.removal.value.label"
      @update:open="(value) => !value && (inspector.removal.value = undefined)"
      @deleted="inspector.removed"
    />

    <PermanentDeletionDialog
      v-if="detail && inspector.activeContactDelete.value"
      :key="inspector.activeContactDelete.value.id"
      :open="true"
      :ctx="detail"
      kind="organisation_contact"
      :target-id="inspector.activeContactDelete.value.id"
      :target-label="
        inspector.contactDeleteTotal.value > 1
          ? `${inspector.contactDeleteDone.value + 1} / ${inspector.contactDeleteTotal.value}: ${inspector.activeContactDelete.value.name || 'Ohne Namen'}`
          : inspector.activeContactDelete.value.name || 'Ohne Namen'
      "
      :can-skip="inspector.contactDeleteQueue.value.length > 0"
      @update:open="inspector.onContactQueueOpen"
      @skip="inspector.skipContactDeleteQueue"
      @deleted="inspector.onContactQueueDeleted"
    />
  </template>
</template>
