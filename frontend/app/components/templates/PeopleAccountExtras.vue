<script setup lang="ts">
import { defineAsyncComponent, ref } from 'vue'
import Dialog from '~/components/ui/Dialog.vue'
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
  <Dialog
    v-if="editing === 'profile-' + person.id"
    :open="true"
    title="Kontoprofil bearbeiten"
    :description="person.display_name || person.id"
    class="max-h-[92dvh] w-[min(48rem,calc(100%-2rem))]"
    @update:open="!$event && !dialogBusy && emit('close')"
  >
    <PeopleManaged
      :ctx="ctx"
      :person="person"
      in-dialog
      @busy="onBusy"
      @saved="(msg) => emit('saved', msg, 'success')"
      @cancel="emit('close')"
    />
  </Dialog>
  <Dialog
    v-if="editing === 'api-' + person.id"
    :open="true"
    title="Planungs-API"
    :description="person.display_name || person.id"
    class="max-h-[92dvh] w-[min(46rem,calc(100%-2rem))]"
    @update:open="!$event && !dialogBusy && emit('close')"
  >
    <PeopleApi :ctx="ctx" :person="person" in-dialog @busy="onBusy" />
  </Dialog>
  <Dialog
    v-if="editing === person.id"
    :open="true"
    title="Rollen bearbeiten"
    :description="person.display_name || person.id"
    class="max-h-[92dvh] w-[min(46rem,calc(100%-2rem))]"
    @update:open="!$event && !dialogBusy && emit('close')"
  >
    <PeopleRoles
      :ctx="ctx"
      :person="person"
      in-dialog
      @busy="onBusy"
      @saved="(msg, tone) => emit('saved', msg, tone)"
      @close="emit('close')"
    />
  </Dialog>
  <LecturerCompensation v-if="selected" :ctx="ctx" :person="person" />
  <PeopleEvidence v-if="selected" :ctx="ctx" :person="person" />
</template>
