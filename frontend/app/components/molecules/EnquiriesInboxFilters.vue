<script setup lang="ts">
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import { statuses } from '~/lib/enquiry-desk'
import type { PortalSelectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'

export type EnquirySortBy = 'newest' | 'oldest' | 'updated' | 'company'

defineProps<{
  sortBy: EnquirySortBy
  sortItems: PortalSelectItem[]
  selectedStatus: string
  hasRequest: boolean
  hasInbox: boolean
  unassignedCount: number
}>()

const term = defineModel<string>('term', { required: true })
const unassignedOnly = defineModel<boolean>('unassignedOnly', { required: true })

const emit = defineEmits<{
  submit: []
  selectStatus: [status: string]
  'update:sortBy': [value: unknown]
}>()
</script>

<template>
  <UCard :class="[portalCardClass({ accent: 'blue' }), 'rounded-2xl']" :ui="{ body: 'space-y-3' }">
    <form
      role="search"
      class="grid items-end gap-3 md:grid-cols-[minmax(0,1fr)_minmax(12rem,16rem)_auto]"
      @submit.prevent="emit('submit')"
    >
      <FieldLabel label="Unternehmen oder Thema">
        <SearchField v-model="term" label="Unternehmen oder Thema" maxlength="200" autocomplete="off" />
      </FieldLabel>
      <FieldLabel label="Sortierung">
        <USelect
          :model-value="sortBy"
          :items="sortItems"
          value-key="value"
          label-key="label"
          aria-label="Sortierung"
          class="w-full"
          @update:model-value="emit('update:sortBy', $event)"
        />
      </FieldLabel>
      <UButton
        type="submit"
        color="primary"
        variant="solid"
        icon="i-lucide-filter"
        class="rounded-full"
        :disabled="!hasRequest"
        >Filtern</UButton
      >
    </form>
    <div role="group" aria-label="Status schnell filtern" class="flex flex-wrap items-center gap-2">
      <UButton
        type="button"
        size="sm"
        :color="selectedStatus === '' ? 'primary' : 'neutral'"
        :variant="selectedStatus === '' ? 'soft' : 'outline'"
        class="rounded-full"
        :aria-pressed="selectedStatus === ''"
        :disabled="!hasRequest"
        @click="emit('selectStatus', '')"
        >Alle</UButton
      >
      <UButton
        v-for="(label, key) in statuses"
        :key="key"
        type="button"
        size="sm"
        :color="selectedStatus === key ? 'primary' : 'neutral'"
        :variant="selectedStatus === key ? 'soft' : 'outline'"
        class="rounded-full"
        :aria-pressed="selectedStatus === key"
        :disabled="!hasRequest"
        @click="emit('selectStatus', key)"
        >{{ label }}</UButton
      >
      <UButton
        type="button"
        size="sm"
        color="neutral"
        :variant="unassignedOnly ? 'soft' : 'outline'"
        class="rounded-full"
        :aria-pressed="unassignedOnly"
        @click="unassignedOnly = !unassignedOnly"
      >
        Nicht zugewiesen
        <span v-if="hasInbox" class="text-xs opacity-75 tabular-nums">{{ unassignedCount }}</span>
      </UButton>
    </div>
  </UCard>
</template>
