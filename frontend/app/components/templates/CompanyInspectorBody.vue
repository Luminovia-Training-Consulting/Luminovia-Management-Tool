<script setup lang="ts">
import CompanyContacts from '~/components/molecules/CompanyContacts.vue'
import CompanyMembers from '~/components/organisms/CompanyMembers.vue'
import CompanyContracts from '~/components/templates/CompanyContracts.vue'
import CompanyDispatch from '~/components/templates/CompanyDispatch.vue'
import CompanyEdit from '~/components/templates/CompanyEdit.vue'
import CompanyParticipants from '~/components/templates/CompanyParticipants.vue'
import CompanyRoster from '~/components/templates/CompanyRoster.vue'
import CompanyTransfer from '~/components/templates/CompanyTransfer.vue'
import CoursePresetEditor from '~/components/templates/CoursePresetEditor.vue'
import CustomerVisibility from '~/components/templates/CustomerVisibility.vue'
import Button from '~/components/ui/Button.vue'
import type {
  Company,
  CompanyContact,
  CompanyContext,
  CompanyEmployee,
  CompanySetup,
} from '~/lib/company-directory'

defineProps<{
  detail?: CompanyContext
  selected: Company
  edit: boolean
  contact?: CompanyContact | null
  permissions: readonly string[]
  actor: string
  canViewMembers: boolean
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
  states: Record<string, CompanySetup>
  busy: string
}>()

defineEmits<{
  cancel: []
  saved: []
  'start-edit': []
  'refresh-contacts': []
  'load-contacts': []
  'edit-contact': [contact: CompanyContact | null]
  'load-members': []
  setup: [member: CompanyEmployee]
}>()
</script>

<template>
  <CompanyEdit
    v-if="detail && (edit || contact !== undefined)"
    :ctx="detail"
    :company="selected"
    :person="contact"
    @cancel="$emit('cancel')"
    @saved="$emit('saved')"
  />
  <template v-else>
    <Button variant="outline" @click="$emit('start-edit')">Unternehmen bearbeiten</Button>
    <CompanyTransfer
      v-if="detail && !selected.archived_at"
      :key="'transfer-' + selected.id"
      :ctx="detail"
      :company="selected"
      :contacts="contactsState.rows"
      @changed="$emit('refresh-contacts')"
    />
    <Button v-if="canViewMembers && !selected.archived_at" variant="outline" as-child
      ><NuxtLink :to="'/admin/accounts?company=' + selected.id">Firmenkonto einladen</NuxtLink></Button
    >
    <CustomerVisibility
      v-if="
        detail &&
        permissions.includes('jobs.manage') &&
        permissions.includes('organisations.manage') &&
        !selected.archived_at
      "
      :key="'visibility-' + selected.id"
      :ctx="detail"
      :company="selected.id"
    />
    <CompanyContracts
      v-if="detail && permissions.includes('contracts.manage')"
      :key="'contract-' + selected.id"
      :ctx="detail"
      :company="selected"
      management
    />
    <p v-if="selected.industry || selected.time_zone" class="text-sm text-muted-foreground wrap-anywhere">
      {{ [selected.industry, selected.time_zone].filter(Boolean).join(' · ') }}
    </p>
    <CompanyMembers
      v-if="canViewMembers"
      v-bind="membersState"
      :actor="actor"
      :company="selected"
      :states="states"
      :busy="busy"
      @setup="$emit('setup', $event)"
      @load="$emit('load-members')"
    />
    <CoursePresetEditor
      v-if="detail && !selected.archived_at && permissions.includes('courses.manage')"
      :key="'presets-' + selected.id"
      :company="selected.id"
      :contacts="contactsState.rows"
    />
    <CompanyDispatch
      v-if="detail && !selected.archived_at"
      :key="'dispatch-' + selected.id"
      :ctx="detail"
      :company="selected"
      @changed="$emit('refresh-contacts')"
    />
    <CompanyRoster
      v-if="detail && !selected.archived_at"
      :key="'roster-' + selected.id"
      :ctx="detail"
      :company="selected"
    />
    <CompanyParticipants
      v-if="detail && !selected.archived_at && permissions.includes('courses.manage')"
      :key="selected.id"
      :ctx="detail"
      :company="selected"
    />
    <CompanyContacts
      v-bind="contactsState"
      @load="$emit('load-contacts')"
      @edit="$emit('edit-contact', $event)"
    />
  </template>
</template>
