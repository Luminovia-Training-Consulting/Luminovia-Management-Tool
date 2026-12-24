<script setup lang="ts">
import { defineAsyncComponent } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const AssignmentEditor = defineAsyncComponent(() => import('~/components/organisms/AssignmentEditor.vue'))
import { portalCardClass } from '~/lib/tones'
import type { ChangeCandidate, ChangeForm } from '~/lib/assignment-changes'
import type { commandFailure } from '~/lib/review-command'

const filter = defineModel<string>('filter', { required: true })
const form = defineModel<ChangeForm | undefined>('form')

defineProps<{
  options?: ChangeCandidate[]
  visible: ChangeCandidate[]
  pickerState: 'loading' | 'unavailable' | 'denied' | 'empty'
  selected?: ChangeCandidate
  manage: boolean
  busy: boolean
  failure?: ReturnType<typeof commandFailure>
}>()

const emit = defineEmits<{
  reload: []
  start: [opt: ChangeCandidate]
  close: []
  save: []
  refresh: []
}>()
</script>

<template>
  <h2 class="text-lg font-semibold">Auftrag auswählen</h2>
  <AsyncState v-if="!options" :state="pickerState" @retry="emit('reload')" />
  <template v-else>
    <SearchField
      v-if="options.length > 1"
      v-model="filter"
      label="Auftrag oder Lehrkraft suchen"
      placeholder="Auftrag oder Lehrkraft"
    />
    <AsyncState
      v-if="!visible.length"
      state="empty"
      message="Keine passenden Aufträge für Änderungen freigegeben."
    />
    <UCard
      v-for="opt in visible"
      :key="opt.claim_id"
      :class="portalCardClass({ accent: 'blue' })"
      :ui="{ body: 'flex flex-wrap items-center justify-between gap-3' }"
    >
      <div class="min-w-0 wrap-anywhere">
        <h3 class="font-semibold">{{ opt.title }}</h3>
        <p class="text-sm text-muted-foreground">{{ opt.lecturer_name }}</p>
      </div>
      <UButton
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="busy"
        @click="emit('start', opt)"
        >Auswählen</UButton
      >
    </UCard>
  </template>
  <AssignmentEditor
    v-if="selected && form"
    v-model="form"
    :item="selected"
    :stale="false"
    :manage="manage"
    :busy="busy"
    :failure="failure"
    @close="emit('close')"
    @save="emit('save')"
    @refresh="emit('refresh')"
  />
</template>
