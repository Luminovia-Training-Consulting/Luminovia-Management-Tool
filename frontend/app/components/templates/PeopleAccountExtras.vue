<script setup lang="ts">
import { defineAsyncComponent, ref } from 'vue'
import type { PeopleContext } from '~/lib/people-details'
import type { Person } from '~/lib/people-directory'
import { canManageTakeover } from '~/lib/takeover'

const LecturerCompensation = defineAsyncComponent(
  () => import('~/components/templates/LecturerCompensation.vue'),
)
const PeopleApi = defineAsyncComponent(() => import('~/components/templates/PeopleApi.vue'))
const PeopleEvidence = defineAsyncComponent(() => import('~/components/templates/PeopleEvidence.vue'))
const PeopleManaged = defineAsyncComponent(() => import('~/components/templates/PeopleManaged.vue'))
const PeopleRoles = defineAsyncComponent(() => import('~/components/templates/PeopleRoles.vue'))
const TakeoverExemption = defineAsyncComponent(() => import('~/components/templates/TakeoverExemption.vue'))

defineProps<{
  ctx: PeopleContext
  person: Person
  editing: string
  selected: boolean
}>()

const emit = defineEmits<{
  busy: [active: boolean]
  saved: [message?: string, tone?: 'success' | 'warning']
  close: []
}>()

const dialogBusy = ref(false)
function onBusy(active: boolean) {
  dialogBusy.value = active
  emit('busy', active)
}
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
    @saved="emit('saved')"
  />
  <UModal
    :open="editing === 'profile-' + person.id"
    :dismissible="!dialogBusy"
    :close="!dialogBusy"
    title="Kontoprofil bearbeiten"
    :description="person.display_name || person.id"
    :ui="{ content: 'max-h-[92dvh] w-[min(48rem,calc(100%-2rem))] sm:max-w-none' }"
    @update:open="!$event && !dialogBusy && emit('close')"
  >
    <template #body>
      <PeopleManaged
        v-if="editing === 'profile-' + person.id"
        :ctx="ctx"
        :person="person"
        in-dialog
        @busy="onBusy"
        @saved="(msg) => emit('saved', msg, 'success')"
        @cancel="emit('close')"
      />
    </template>
  </UModal>
  <UModal
    :open="editing === 'api-' + person.id"
    :dismissible="!dialogBusy"
    :close="!dialogBusy"
    title="Planungs-API"
    :description="person.display_name || person.id"
    :ui="{ content: 'max-h-[92dvh] w-[min(46rem,calc(100%-2rem))] sm:max-w-none' }"
    @update:open="!$event && !dialogBusy && emit('close')"
  >
    <template #body>
      <PeopleApi v-if="editing === 'api-' + person.id" :ctx="ctx" :person="person" in-dialog @busy="onBusy" />
    </template>
  </UModal>
  <UModal
    :open="editing === person.id"
    :dismissible="!dialogBusy"
    :close="!dialogBusy"
    title="Rollen bearbeiten"
    :description="person.display_name || person.id"
    :ui="{ content: 'max-h-[92dvh] w-[min(46rem,calc(100%-2rem))] sm:max-w-none' }"
    @update:open="!$event && !dialogBusy && emit('close')"
  >
    <template #body>
      <PeopleRoles
        v-if="editing === person.id"
        :ctx="ctx"
        :person="person"
        in-dialog
        @busy="onBusy"
        @saved="(msg, tone) => emit('saved', msg, tone)"
        @close="emit('close')"
      />
    </template>
  </UModal>
  <LecturerCompensation v-if="selected" :ctx="ctx" :person="person" />
  <PeopleEvidence v-if="selected" :ctx="ctx" :person="person" />
</template>
