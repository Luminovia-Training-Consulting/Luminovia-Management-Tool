<script setup lang="ts">
import type { DropdownMenuItem } from '@nuxt/ui'
import { computed } from 'vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'

const props = defineProps<{
  showActions: boolean
  canCreate?: boolean
  busy: boolean
  hasDraft: boolean
  loading: boolean
}>()
const query = defineModel<string>('query', { required: true })
const bulkMode = defineModel<boolean>('bulkMode', { default: false })
const emit = defineEmits<{
  create: []
  openRequests: []
  reload: []
  exportCsv: []
}>()

const menuItems = computed<DropdownMenuItem[][]>(() => [
  [
    {
      label: bulkMode.value ? 'Mehrfachauswahl beenden' : 'Mehrfachauswahl',
      icon: 'i-lucide-square-check',
      disabled: props.busy || props.hasDraft,
      onSelect: () => {
        bulkMode.value = !bulkMode.value
      },
    },
    {
      label: 'CSV-Export',
      icon: 'i-lucide-download',
      disabled: props.busy || props.loading,
      onSelect: () => {
        emit('exportCsv')
      },
    },
  ],
])
</script>
<template>
  <div class="space-y-4">
    <PageHeader
      :level="2"
      accent="peach"
      eyebrow="Auftragsverwaltung"
      title="Auftrags-Board"
      description="Offene Angebote steuern, Statusübergänge prüfen und Rückgaben bearbeiten."
    >
      <template #actions>
        <UButton
          v-if="showActions && canCreate"
          color="primary"
          variant="solid"
          size="sm"
          icon="i-lucide-plus"
          class="rounded-full btn-brand-gradient text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
          :disabled="busy || hasDraft"
          @click="emit('create')"
        >
          Neuer Auftrag
        </UButton>
        <UButton
          v-if="showActions"
          :to="{ query: { view: 'appeals' } }"
          color="neutral"
          variant="outline"
          class="rounded-full"
        >
          Einsprüche
        </UButton>
        <UButton
          v-if="showActions"
          color="neutral"
          variant="outline"
          class="rounded-full border-calendar-peach/55 bg-calendar-peach/10 text-calendar-peach hover:border-calendar-peach hover:bg-calendar-peach/20"
          :disabled="busy || hasDraft"
          @click="emit('openRequests')"
        >
          Rückgaben prüfen
        </UButton>
        <UButton
          v-if="showActions && bulkMode"
          color="primary"
          variant="solid"
          size="sm"
          icon="i-lucide-square-check"
          class="rounded-full btn-brand-gradient text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
          :disabled="busy || hasDraft"
          aria-pressed="true"
          @click="bulkMode = false"
        >
          Mehrfachauswahl aktiv
        </UButton>
        <UDropdownMenu v-if="showActions" :items="menuItems" :content="{ align: 'end' }">
          <UButton
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-ellipsis"
            class="rounded-full"
            aria-label="Weitere Aktionen"
            :disabled="busy"
          >
            Weitere Aktionen
          </UButton>
        </UDropdownMenu>
        <UButton
          size="sm"
          square
          color="primary"
          variant="soft"
          icon="i-lucide-refresh-cw"
          class="size-11 rounded-full ring-1 ring-inset ring-primary/25"
          :disabled="busy || loading"
          aria-label="Board aktualisieren"
          @click="emit('reload')"
        />
      </template>
    </PageHeader>
    <div class="rounded-2xl border border-hairline/80 bg-default p-3 shadow-2xs">
      <SearchField v-model="query" class="w-full" label="Auftrag suchen" placeholder="Auftrag suchen" />
    </div>
  </div>
</template>
