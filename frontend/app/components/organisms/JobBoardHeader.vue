<script setup lang="ts">
import { CheckSquare, Download, RefreshCw } from 'lucide-vue-next'
import { RouterLink } from 'vue-router'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import Button from '~/components/ui/Button.vue'

defineProps<{
  showActions: boolean
  busy: boolean
  hasDraft: boolean
  loading: boolean
}>()
const query = defineModel<string>('query', { required: true })
const bulkMode = defineModel<boolean>('bulkMode', { default: false })
const emit = defineEmits<{
  openRequests: []
  reload: []
  exportCsv: []
}>()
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
        <Button v-if="showActions" variant="outline" shape="pill" as-child>
          <RouterLink :to="{ query: { view: 'appeals' } }">Einsprüche</RouterLink>
        </Button>
        <Button
          v-if="showActions"
          :variant="bulkMode ? 'brand' : 'outline'"
          size="sm"
          shape="pill"
          :disabled="busy || hasDraft"
          :aria-pressed="bulkMode"
          @click="bulkMode = !bulkMode"
        >
          <CheckSquare aria-hidden="true" />
          Mehrfachauswahl
        </Button>
        <Button
          v-if="showActions"
          variant="outline"
          size="sm"
          shape="pill"
          :disabled="busy || loading"
          @click="emit('exportCsv')"
        >
          <Download aria-hidden="true" />
          CSV-Export
        </Button>
        <Button
          v-if="showActions"
          variant="accent"
          shape="pill"
          :disabled="busy || hasDraft"
          @click="emit('openRequests')"
        >
          Rückgaben prüfen
        </Button>
        <Button
          size="icon"
          variant="tinted"
          shape="pill"
          :disabled="busy || loading"
          aria-label="Board aktualisieren"
          @click="emit('reload')"
        >
          <RefreshCw aria-hidden="true" />
        </Button>
      </template>
    </PageHeader>
    <div class="rounded-2xl border border-hairline/80 bg-card p-3 shadow-2xs">
      <SearchField v-model="query" class="w-full" label="Auftrag suchen" placeholder="Auftrag suchen" />
    </div>
  </div>
</template>
