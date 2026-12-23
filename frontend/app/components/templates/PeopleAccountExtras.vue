<script setup lang="ts">
import LecturerCompensation from '~/components/templates/LecturerCompensation.vue'
import PeopleApi from '~/components/templates/PeopleApi.vue'
import PeopleEvidence from '~/components/templates/PeopleEvidence.vue'
import PeopleManaged from '~/components/templates/PeopleManaged.vue'
import PeopleRoles from '~/components/templates/PeopleRoles.vue'
import TakeoverExemption from '~/components/templates/TakeoverExemption.vue'
import type { PeopleContext } from '~/lib/people-details'
import type { Person } from '~/lib/people-directory'
import { canManageTakeover } from '~/lib/takeover'

defineProps<{
  ctx: PeopleContext
  person: Person
  editing: string
  selected: boolean
}>()

defineEmits<{
  busy: [active: boolean]
  saved: []
  close: []
}>()
</script>

<template>
  <TakeoverExemption
    v-if="
      canManageTakeover(ctx.roles, ctx.permissions, 'lecturer') &&
      ((person.account?.active &&
        person.account.roles.some((role) => role === 'lecturer' || role === 'senior_lecturer') &&
        (editing === 'takeover-' + person.id || selected)) ||
        (!person.account && selected))
    "
    class="mx-5 mb-4"
    :ctx="ctx"
    kind="lecturer"
    :id="person.id"
    :silent-denied="!person.account"
    @saved="$emit('saved')"
  />
  <PeopleManaged
    v-if="editing === 'profile-' + person.id"
    :ctx="ctx"
    :person="person"
    @busy="$emit('busy', $event)"
    @saved="$emit('saved')"
  />
  <PeopleApi
    v-if="editing === 'api-' + person.id"
    :ctx="ctx"
    :person="person"
    @busy="$emit('busy', $event)"
  />
  <PeopleRoles
    v-if="editing === person.id"
    :ctx="ctx"
    :person="person"
    @busy="$emit('busy', $event)"
    @saved="$emit('saved')"
    @close="$emit('close')"
  />
  <LecturerCompensation v-if="selected" :ctx="ctx" :person="person" />
  <PeopleEvidence v-if="selected" :ctx="ctx" :person="person" />
</template>
