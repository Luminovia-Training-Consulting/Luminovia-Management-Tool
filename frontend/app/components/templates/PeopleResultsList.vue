<script setup lang="ts">
import PeopleRow from '~/components/molecules/PeopleRow.vue'
import PeopleRowActions from '~/components/organisms/PeopleRowActions.vue'
import PeopleAccountExtras from '~/components/templates/PeopleAccountExtras.vue'
import { apiAllowed, editProfileAllowed } from '~/lib/managed-account'
import { activationAllowed, evidenceAllowed, type PeopleContext } from '~/lib/people-details'
import { canResend, type Person, type SendResult } from '~/lib/people-directory'
import { canEditRoles } from '~/lib/people-management'

defineProps<{
  rows: Person[]
  ctx?: PeopleContext
  inspect: boolean
  canResendAllowed: boolean
  actor: string
  permissions: readonly string[]
  selected: string
  editing: string
  sending: string
  blocked: boolean
  activationErrors: Record<string, string>
  status: Record<string, SendResult>
}>()

defineEmits<{
  toggle: [id: string]
  activate: [person: Person]
  resend: [person: Person]
  'toggle-edit': [key: string]
  busy: [active: boolean]
  saved: []
}>()
</script>

<template>
  <ul class="divide-y">
    <li v-for="person in rows" :key="person.id">
      <PeopleRow
        :person="person"
        :inspect="inspect"
        :allowed="canResendAllowed && canResend(person, actor, permissions)"
        :details="!!ctx && (!person.account || evidenceAllowed(ctx, person))"
        :expanded="selected === person.id"
        :busy="sending === person.id"
        :blocked="blocked"
        :activation="!!ctx && activationAllowed(ctx, person)"
        :activation-error="activationErrors[person.id]"
        :status="status[person.id]"
        @toggle="$emit('toggle', selected === person.id ? '' : person.id)"
        @activate="$emit('activate', person)"
        @resend="$emit('resend', person)"
      />
      <PeopleRowActions
        v-if="person.account && ctx"
        :person-id="person.id"
        :can-edit-profile="editProfileAllowed(ctx, person)"
        :can-edit-api="apiAllowed(ctx, person)"
        :can-edit-roles="canEditRoles(ctx, person)"
        :can-manage-contracts="
          permissions.includes('contracts.manage') &&
          person.account.roles.some((role) => ['lecturer', 'senior_lecturer'].includes(role))
        "
        :editing="editing"
        :blocked="blocked"
        @toggle-edit="$emit('toggle-edit', $event)"
      />
      <PeopleAccountExtras
        v-if="ctx"
        :ctx="ctx"
        :person="person"
        :editing="editing"
        :selected="selected === person.id"
        @busy="$emit('busy', $event)"
        @saved="$emit('saved')"
      />
    </li>
  </ul>
</template>
