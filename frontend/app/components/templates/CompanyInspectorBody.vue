<script setup lang="ts">
import { Ban, CheckCircle2 } from 'lucide-vue-next'
import { defineAsyncComponent, ref, watch } from 'vue'
import CompanyContacts from '~/components/molecules/CompanyContacts.vue'
import CompanyMembers from '~/components/organisms/CompanyMembers.vue'
import CompanyContracts from '~/components/templates/CompanyContracts.vue'
import CompanyDispatch from '~/components/templates/CompanyDispatch.vue'
import CompanyEdit from '~/components/templates/CompanyEdit.vue'
import CompanyParticipants from '~/components/templates/CompanyParticipants.vue'
import CompanyRoster from '~/components/templates/CompanyRoster.vue'
import CompanyTransfer from '~/components/templates/CompanyTransfer.vue'
const CoursePresetEditor = defineAsyncComponent(() => import('~/components/templates/CoursePresetEditor.vue'))
import CustomerVisibility from '~/components/templates/CustomerVisibility.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import type {
  Company,
  CompanyContact,
  CompanyContext,
  CompanyEmployee,
  CompanySetup,
} from '~/lib/company-directory'

const props = defineProps<{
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
  blocking?: boolean
  blockError?: string
}>()

const emit = defineEmits<{
  cancel: []
  saved: []
  'start-edit': []
  'toggle-block': []
  'refresh-contacts': []
  'load-contacts': []
  'edit-contact': [contact: CompanyContact | null]
  'load-members': []
  setup: [member: CompanyEmployee]
}>()

const confirmingBlock = ref(false)

watch([() => props.selected.id, () => props.selected.archived_at], () => {
  confirmingBlock.value = false
})

function confirmBlock() {
  confirmingBlock.value = false
  emit('toggle-block')
}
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
    <div class="grid gap-2">
      <div class="flex flex-wrap items-center gap-2">
        <Button variant="outline" :disabled="blocking" @click="$emit('start-edit')"
          >Unternehmen bearbeiten</Button
        >
        <template v-if="!confirmingBlock">
          <Button
            v-if="selected.archived_at"
            variant="outline"
            :disabled="blocking"
            @click="confirmingBlock = true"
          >
            <CheckCircle2 class="size-4" aria-hidden="true" />
            Unternehmen entsperren
          </Button>
          <Button
            v-else
            variant="outline"
            class="border-danger/40 text-danger hover:bg-danger/10 hover:text-danger"
            :disabled="blocking"
            @click="confirmingBlock = true"
          >
            <Ban class="size-4" aria-hidden="true" />
            Unternehmen sperren
          </Button>
        </template>
      </div>
      <div
        v-if="confirmingBlock"
        class="flex flex-wrap items-center gap-2 rounded-lg border border-hairline bg-canvas p-3 text-sm"
      >
        <p class="w-full wrap-anywhere">
          {{
            selected.archived_at
              ? `${selected.name} wieder freigeben?`
              : `${selected.name} sperren? Gesperrte Unternehmen bleiben im Verzeichnis sichtbar.`
          }}
        </p>
        <Button
          size="sm"
          :variant="selected.archived_at ? 'default' : 'destructive'"
          :disabled="blocking"
          @click="confirmBlock"
        >
          {{ selected.archived_at ? 'Entsperrung bestätigen' : 'Sperrung bestätigen' }}
        </Button>
        <Button size="sm" variant="outline" :disabled="blocking" @click="confirmingBlock = false">
          Abbrechen
        </Button>
      </div>
      <Alert v-if="blockError" tone="destructive">{{ blockError }}</Alert>
    </div>
    <Disclosure
      v-if="
        !selected.archived_at &&
        (detail ||
          canViewMembers ||
          (permissions.includes('jobs.manage') && permissions.includes('organisations.manage')))
      "
      label="Weitere Unternehmensaktionen"
      trigger-class="text-xs text-muted-foreground"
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
      <Button v-if="canViewMembers" variant="outline" size="sm" as-child
        ><NuxtLink :to="'/admin/accounts?company=' + selected.id">Firmenkonto einladen</NuxtLink></Button
      >
      <CustomerVisibility
        v-if="detail && permissions.includes('jobs.manage') && permissions.includes('organisations.manage')"
        :key="'visibility-' + selected.id"
        :ctx="detail"
        :company="selected.id"
      />
    </Disclosure>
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
