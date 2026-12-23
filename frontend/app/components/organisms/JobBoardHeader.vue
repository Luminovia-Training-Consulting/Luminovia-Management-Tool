<script setup lang="ts">
import { CheckSquare, Download, MoreHorizontal, RefreshCw } from 'lucide-vue-next'
import { computed } from 'vue'
import { RouterLink } from 'vue-router'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import Button from '~/components/ui/Button.vue'
import DropdownMenu, { type MenuActionItem } from '~/components/ui/DropdownMenu.vue'

const props = defineProps<{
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

const menuItems = computed<MenuActionItem[]>(() => [
  {
    key: 'bulk',
    label: bulkMode.value ? 'Mehrfachauswahl beenden' : 'Mehrfachauswahl',
    icon: CheckSquare,
    disabled: props.busy || props.hasDraft,
  },
  {
    key: 'csv',
    label: 'CSV-Export',
    icon: Download,
    disabled: props.busy || props.loading,
  },
])

function onMenuSelect(key: string) {
  if (key === 'bulk') bulkMode.value = !bulkMode.value
  else if (key === 'csv') emit('exportCsv')
}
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
          variant="accent"
          shape="pill"
          :disabled="busy || hasDraft"
          @click="emit('openRequests')"
        >
          Rückgaben prüfen
        </Button>
        <Button
          v-if="showActions && bulkMode"
          variant="brand"
          size="sm"
          shape="pill"
          :disabled="busy || hasDraft"
          aria-pressed="true"
          @click="bulkMode = false"
        >
          <CheckSquare aria-hidden="true" />
          Mehrfachauswahl aktiv
        </Button>
        <DropdownMenu v-if="showActions" :items="menuItems" @select="onMenuSelect">
          <template #trigger>
            <Button variant="outline" size="sm" shape="pill" aria-label="Weitere Aktionen" :disabled="busy">
              <MoreHorizontal class="size-4" aria-hidden="true" />
              Weitere Aktionen
            </Button>
          </template>
        </DropdownMenu>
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
