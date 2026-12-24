<script setup lang="ts">
import { navigateTo } from '#app'
import { Trash2, UserPen } from 'lucide-vue-next'
import PeopleRow from '~/components/molecules/PeopleRow.vue'
import PeopleRowActions from '~/components/organisms/PeopleRowActions.vue'
import PeopleAccountExtras from '~/components/templates/PeopleAccountExtras.vue'
import Button from '~/components/ui/Button.vue'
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

const emit = defineEmits<{
  toggle: [id: string]
  'toggle-select': [id: string, checked: boolean]
  activate: [person: Person]
  resend: [person: Person]
  'toggle-edit': [key: string]
  'edit-profile': [person: Person]
  'delete-account': [person: Person]
  busy: [active: boolean]
  saved: []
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

function onQuickEdit(person: Person) {
  if (person.account) {
    emit('toggle-edit', props.editing === 'profile-' + person.id ? '' : 'profile-' + person.id)
    return
  }
  emit('edit-profile', person)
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
        />
      </div>
      <div
        v-if="ctx && (canQuickEdit(person) || canQuickDelete(person))"
        class="flex flex-wrap items-center gap-2 px-5 pb-3"
        :class="person.account && !person.account.active ? 'bg-danger/5' : undefined"
      >
        <Button
          v-if="canQuickEdit(person)"
          variant="outline"
          size="sm"
          shape="pill"
          :disabled="blocked"
          @click="onQuickEdit(person)"
        >
          <UserPen class="size-3.5" aria-hidden="true" />
          {{ editing === 'profile-' + person.id ? 'Profil schließen' : 'Bearbeiten' }}
        </Button>
        <Button
          v-if="canQuickDelete(person)"
          variant="outline"
          size="sm"
          shape="pill"
          class="border-danger/40 text-danger hover:bg-danger/10 hover:text-danger"
          :disabled="blocked"
          @click="$emit('delete-account', person)"
        >
          <Trash2 class="size-3.5" aria-hidden="true" />
          Account löschen
        </Button>
      </div>
      <PeopleRowActions
        v-if="person.account && ctx"
        :class="!person.account.active ? 'bg-danger/5' : undefined"
        :person-id="person.id"
        :can-edit-profile="editProfileAllowed(ctx, person)"
        :can-edit-api="apiAllowed(ctx, person)"
        :can-edit-roles="canEditRoles(ctx, person)"
        :can-manage-contracts="
          permissions.includes('contracts.manage') &&
          person.account.roles.some((role) => ['lecturer', 'senior_lecturer'].includes(role))
        "
        :can-manage-takeover="
          canManageTakeover(ctx.roles, permissions, 'lecturer') &&
          person.account.active &&
          person.account.roles.some((role) => role === 'lecturer' || role === 'senior_lecturer')
        "
        :can-delete-account="canQuickDelete(person)"
        :editing="editing"
        :blocked="blocked"
        @toggle-edit="$emit('toggle-edit', $event)"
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
        @saved="$emit('saved')"
        @close="$emit('toggle-edit', '')"
      />
    </li>
  </ul>
</template>
