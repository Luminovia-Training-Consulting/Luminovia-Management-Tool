<script setup lang="ts">
import { computed, defineAsyncComponent } from 'vue'
import { Download, FileJson } from 'lucide-vue-next'
import AsyncState from '~/components/molecules/AsyncState.vue'
const CourseCatalogueExportFilters = defineAsyncComponent(
  () => import('~/components/organisms/CourseCatalogueExportFilters.vue'),
)
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Dialog from '~/components/ui/Dialog.vue'
import { useCourseCatalogueExport } from '~/composables/courses/useCourseCatalogueExport'

const props = withDefaults(
  defineProps<{
    actor?: string
    label?: string
    variant?: 'default' | 'outline' | 'secondary' | 'ghost' | 'tinted' | 'accent' | 'brand'
  }>(),
  { actor: undefined, label: 'Kurse als JSON exportieren', variant: 'outline' },
)

const {
  open,
  scope,
  state,
  filters,
  exporting,
  progress,
  result,
  failure,
  matchCount,
  matched,
  load,
  toggleRun,
  toggleTemplate,
  selectAll,
  clearSelection,
  exportNow,
} = useCourseCatalogueExport(() => props.actor)

const scopeNotice = computed(() => {
  switch (scope.value?.role) {
    case 'management':
      return 'Verwaltungsumfang: Du kannst alle Kurse, Entwürfe, archivierten Durchführungen und Vorlagen konfigurierbar exportieren.'
    case 'company':
      return 'Nur Kurse deines Unternehmens ohne interne Preisdaten.'
    case 'lecturer':
      return 'Nur deine eigenen bestätigten Kurse ohne Honorar- oder Fremddaten.'
    case 'mixed':
      return 'Eigene Unternehmenskurse ohne interne Preise sowie deine eigenen bestätigten Lehraufträge.'
    default:
      return ''
  }
})
</script>

<template>
  <Button :variant="variant" shape="pill" :disabled="!actor" @click="open = true">
    <FileJson aria-hidden="true" />{{ label }}
  </Button>
  <Dialog
    v-model:open="open"
    title="Kurse als JSON exportieren"
    description="Wähle Filter oder einzelne Einträge für den rollengeschützten JSON-Export."
    class="w-[min(42rem,calc(100%-2rem))]"
  >
    <div class="grid min-w-0 gap-4">
      <AsyncState v-if="state === 'loading' || state === 'idle'" state="loading" variant="detail" />
      <AsyncState v-else-if="state === 'denied' || state === 'unavailable'" :state="state" @retry="load" />
      <template v-else-if="scope">
        <Alert tone="info">{{ scopeNotice }}</Alert>
        <CourseCatalogueExportFilters
          v-model="filters"
          :scope="scope"
          :disabled="exporting"
          @toggle-run="toggleRun"
          @toggle-template="toggleTemplate"
          @select-all="selectAll"
          @clear-selection="clearSelection"
        />
        <div class="flex flex-wrap items-center gap-2 text-xs text-muted-foreground" aria-live="polite">
          <Badge variant="secondary" class="tabular-nums">{{ matched.runs.length }} Kurse</Badge>
          <Badge v-if="scope.role !== 'lecturer'" variant="outline" class="tabular-nums">
            {{ matched.templates.length }} Vorlagen
          </Badge>
          <span v-if="progress" class="tabular-nums"
            >Exportiert {{ progress.current }} / {{ progress.total }} …</span
          >
        </div>
        <Alert v-if="failure" tone="destructive">{{ failure }}</Alert>
        <Alert v-if="result" tone="success" class="tabular-nums">
          Exportiert: {{ result.courseCount }} Kurse, {{ result.templateCount }} Vorlagen
          <span v-if="result.skippedCount">({{ result.skippedCount }} übersprungen)</span>
          · {{ result.filename }}
        </Alert>
      </template>
    </div>
    <template #footer>
      <div class="flex flex-wrap justify-end gap-2">
        <Button variant="ghost" shape="pill" :disabled="exporting" @click="open = false">Schließen</Button>
        <Button
          shape="pill"
          class="tabular-nums"
          :disabled="state !== 'ready' || exporting || !matchCount"
          @click="exportNow"
        >
          <Download aria-hidden="true" />
          {{ exporting ? 'Export läuft …' : 'JSON herunterladen (' + matchCount + ')' }}
        </Button>
      </div>
    </template>
  </Dialog>
</template>
