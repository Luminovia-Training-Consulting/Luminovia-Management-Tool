<script setup lang="ts">
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import OperationsQueue from '~/components/molecules/OperationsQueue.vue'
import type { ControlMappedGroup, ControlQueueItem } from '~/composables/admin/useControlCenter'

const open = defineModel<boolean>('open', { required: true })
const search = defineModel<string>('search', { required: true })

defineProps<{
  openQueueCount: number
  activeSections: number
  onlyActiveSections: boolean
  showRequestsSection: boolean
  requests: ControlQueueItem[]
  filteredGroups: ControlMappedGroup[]
  hiddenEmptyQueues: string[]
  isQueueOpen: (title: string) => boolean
}>()

const emit = defineEmits<{
  toggleOnlyActive: []
  showAllSectionsFromPill: []
  setQueueOpen: [title: string, value: boolean]
}>()
</script>

<template>
  <PortalDisclosure
    v-model:open="open"
    class="rounded-2xl"
    trigger-class="rounded-2xl px-5 py-4"
    content-class="grid gap-4 p-5"
  >
    <template #summary>
      <div class="flex flex-wrap items-center gap-2">
        <h2 class="font-display text-lg font-semibold tracking-tight">Tagesgeschäft</h2>
        <UBadge color="info" variant="subtle" class="tabular-nums">{{
          openQueueCount + requests.length
        }}</UBadge>
        <UBadge color="neutral" variant="outline" class="tabular-nums">{{ activeSections }} aktiv</UBadge>
      </div>
    </template>
    <div class="flex flex-wrap items-center gap-3">
      <SearchField
        v-model="search"
        class="w-full sm:min-w-60 sm:flex-1"
        label="Tagesgeschäft durchsuchen"
        placeholder="Rubrik, Unternehmen, Titel oder Detail"
      />
      <UButton
        type="button"
        size="sm"
        class="rounded-full"
        :color="onlyActiveSections ? 'primary' : 'neutral'"
        :variant="onlyActiveSections ? 'soft' : 'outline'"
        :aria-pressed="onlyActiveSections"
        @click="emit('toggleOnlyActive')"
      >
        Nur aktive Rubriken
      </UButton>
    </div>
    <p v-if="!showRequestsSection && !filteredGroups.length" class="text-sm text-muted">
      Keine aktiven Rubriken für diesen Filter gefunden.
    </p>
    <div v-else class="grid gap-3 md:grid-cols-2 2xl:grid-cols-3">
      <OperationsQueue
        v-if="showRequestsSection"
        title="Unternehmensanfragen"
        accent="peach"
        :items="requests"
        :collapsible="true"
        :open="isQueueOpen('Unternehmensanfragen')"
        @update:open="emit('setQueueOpen', 'Unternehmensanfragen', $event)"
      />
      <OperationsQueue
        v-for="{ group, accent } in filteredGroups"
        :key="group.title"
        v-bind="group"
        :accent="accent"
        :collapsible="true"
        :open="isQueueOpen(group.title)"
        @update:open="emit('setQueueOpen', group.title, $event)"
      />
    </div>
    <div
      v-if="hiddenEmptyQueues.length"
      class="flex flex-wrap items-center gap-1.5 border-t border-hairline/70 pt-3 text-xs text-muted"
    >
      <span>Ohne Einträge ({{ hiddenEmptyQueues.length }}):</span>
      <UButton
        v-for="label in hiddenEmptyQueues"
        :key="label"
        type="button"
        color="neutral"
        variant="ghost"
        size="sm"
        class="min-h-6 rounded-full px-2 text-xs text-muted"
        @click="emit('showAllSectionsFromPill')"
      >
        {{ label }} (0)
      </UButton>
    </div>
  </PortalDisclosure>
</template>
