<script setup lang="ts">
import { navigateTo } from '#app'
import PeopleRow from '~/components/molecules/PeopleRow.vue'
import PeopleRowActions from '~/components/organisms/PeopleRowActions.vue'
import PeopleAccountExtras from '~/components/templates/PeopleAccountExtras.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import { apiAllowed, editProfileAllowed } from '~/lib/managed-account'
import { activationAllowed, evidenceAllowed, type PeopleContext } from '~/lib/people-details'
import { canResend, type Person, type SendResult } from '~/lib/people-directory'
import { canEditRoles } from '~/lib/people-management'
import { canManageTakeover } from '~/lib/takeover'

const props = defineProps<{
  rows: Person[]
  ctx?: PeopleContext
  inspect: boolean
  canResendAllowed: boolean
  canDeleteAccounts?: boolean
  actor: string
  permissions: readonly string[]
  selected: string
  selectedIds?: readonly string[]
  selectable?: boolean
  editing: string
  sending: string
  blocked: boolean
  activationErrors: Record<string, string>
  status: Record<string, SendResult>
}>()

defineEmits<{
  toggle: [id: string]
  'toggle-select': [id: string, checked: boolean]
  activate: [person: Person]
  resend: [person: Person]
  refresh: []
  'toggle-edit': [key: string]
  'edit-profile': [person: Person]
  'delete-account': [person: Person]
  busy: [active: boolean]
  saved: [message?: string, tone?: 'success' | 'warning']
}>()

function isHigherPrivilegeTarget(person: Person): boolean {
  if (!props.ctx || !person.account) return false
  if (props.ctx.roles.some((role) => role === 'admin' || role === 'owner')) return false
  return person.account.roles.some((role) => role === 'admin' || role === 'owner' || role === 'management')
}

function canQuickEdit(person: Person): boolean {
  if (!props.ctx || !props.actor || person.id === props.actor) return false
  if (person.account) return editProfileAllowed(props.ctx, person)
  return (
    props.permissions.includes('users.manage') &&
    props.permissions.includes('users.roles.manage') &&
    props.ctx.roles.some((role) => role === 'admin' || role === 'owner' || role === 'management')
  )
}

function canQuickDelete(person: Person): boolean {
  return Boolean(
    props.canDeleteAccounts && props.actor && person.id !== props.actor && !isHigherPrivilegeTarget(person),
  )
}

function openContracts(personId: string) {
  void navigateTo('/admin/contracts?user=' + personId)
}
</script>

<template>
  <ul class="divide-y">
    <li v-for="person in rows" :key="person.id">
      <div class="flex min-w-0 items-start">
        <div
          v-if="selectable"
          class="flex shrink-0 items-center pt-5 pl-4"
          :class="person.account && !person.account.active ? 'self-stretch bg-danger/5' : undefined"
        >
          <Checkbox
            :model-value="Boolean(selectedIds?.includes(person.id))"
            :disabled="blocked || (Boolean(person.account) && person.id === actor)"
            :aria-label="(person.display_name || person.luminovia_user_id || person.id) + ' auswählen'"
            @update:model-value="$emit('toggle-select', person.id, Boolean($event))"
          />
        </div>
        <PeopleRow
          class="min-w-0 flex-1"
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
          @refresh="$emit('refresh')"
        />
      </div>
      <PeopleRowActions
        v-if="ctx && (person.account || canQuickEdit(person) || canQuickDelete(person))"
        :class="person.account && !person.account.active ? 'bg-danger/5' : undefined"
        :person-id="person.id"
        :can-edit-profile="canQuickEdit(person)"
        :use-profile-dialog="!person.account"
        :can-edit-api="Boolean(person.account && apiAllowed(ctx, person))"
        :can-edit-roles="Boolean(person.account && canEditRoles(ctx, person))"
        :can-manage-contracts="
          Boolean(
            person.account &&
            permissions.includes('contracts.manage') &&
            person.account.roles.some((role) => ['lecturer', 'senior_lecturer'].includes(role)),
          )
        "
        :can-manage-takeover="
          Boolean(
            person.account &&
            canManageTakeover(ctx.roles, permissions, 'lecturer') &&
            person.account.active &&
            person.account.roles.some((role) => role === 'lecturer' || role === 'senior_lecturer'),
          )
        "
        :can-delete-account="canQuickDelete(person)"
        :editing="editing"
        :blocked="blocked"
        @toggle-edit="$emit('toggle-edit', $event)"
        @edit-profile="$emit('edit-profile', person)"
        @open-contracts="openContracts"
        @delete-account="$emit('delete-account', person)"
      />
      <PeopleAccountExtras
        v-if="ctx"
        :ctx="ctx"
        :person="person"
        :editing="editing"
        :selected="selected === person.id"
        @busy="$emit('busy', $event)"
        @saved="(msg, tone) => $emit('saved', msg, tone)"
        @close="$emit('toggle-edit', '')"
      />
    </li>
  </ul>
</template>
