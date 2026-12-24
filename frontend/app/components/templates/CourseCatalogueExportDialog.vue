<script setup lang="ts">
import { computed, defineAsyncComponent } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const CourseCatalogueExportFilters = defineAsyncComponent(
  () => import('~/components/organisms/CourseCatalogueExportFilters.vue'),
)
import { useCourseCatalogueExport } from '~/composables/courses/useCourseCatalogueExport'

const props = withDefaults(
  defineProps<{
    actor?: string
    label?: string
    variant?: 'default' | 'outline' | 'secondary' | 'ghost' | 'tinted' | 'accent' | 'brand'
  }>(),
  { actor: undefined, label: 'Kurse als JSON exportieren', variant: 'outline' },
)

const triggerStyle = computed<{
  color: 'primary' | 'neutral' | 'warning'
  variant: 'solid' | 'outline' | 'soft' | 'ghost'
  class?: string
}>(() => {
  switch (props.variant) {
    case 'default':
      return { color: 'primary', variant: 'solid' }
    case 'secondary':
      return { color: 'neutral', variant: 'soft' }
    case 'ghost':
      return { color: 'neutral', variant: 'ghost' }
    case 'tinted':
      return { color: 'primary', variant: 'soft' }
    case 'accent':
      return {
        color: 'warning',
        variant: 'outline',
        class:
          'border-calendar-peach/55 bg-calendar-peach/10 text-calendar-peach hover:border-calendar-peach hover:bg-calendar-peach/20',
      }
    case 'brand':
      return {
        color: 'primary',
        variant: 'solid',
        class:
          'bg-linear-110 from-brand to-brand-deep text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110',
      }
    default:
      return { color: 'neutral', variant: 'outline' }
  }
})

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
  <UButton
    :color="triggerStyle.color"
    :variant="triggerStyle.variant"
    icon="i-lucide-file-json"
    class="rounded-full"
    :class="triggerStyle.class"
    :disabled="!actor"
    @click="open = true"
  >
    {{ label }}
  </UButton>
  <UModal
    v-model:open="open"
    title="Kurse als JSON exportieren"
    description="Wähle Filter oder einzelne Einträge für den rollengeschützten JSON-Export."
    :ui="{
      content: 'max-h-[92dvh] w-[min(42rem,calc(100%-2rem))] max-w-none',
      body: 'min-h-0 flex-1 overflow-y-auto overscroll-contain p-5',
    }"
  >
    <template #body>
      <div class="grid min-w-0 gap-4">
        <AsyncState v-if="state === 'loading' || state === 'idle'" state="loading" variant="detail" />
        <AsyncState v-else-if="state === 'denied' || state === 'unavailable'" :state="state" @retry="load" />
        <template v-else-if="scope">
          <UAlert color="info" variant="subtle" role="status" :description="scopeNotice" />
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
            <UBadge color="neutral" variant="soft" class="tabular-nums">
              {{ matched.runs.length }} Kurse
            </UBadge>
            <UBadge v-if="scope.role !== 'lecturer'" color="neutral" variant="outline" class="tabular-nums">
              {{ matched.templates.length }} Vorlagen
            </UBadge>
            <span v-if="progress" class="tabular-nums"
              >Exportiert {{ progress.current }} / {{ progress.total }} …</span
            >
          </div>
          <UAlert v-if="failure" color="error" variant="subtle" role="alert" :description="failure" />
          <UAlert v-if="result" color="success" variant="subtle" role="status" class="tabular-nums">
            <template #description>
              Exportiert: {{ result.courseCount }} Kurse, {{ result.templateCount }} Vorlagen
              <span v-if="result.skippedCount">({{ result.skippedCount }} übersprungen)</span>
              · {{ result.filename }}
            </template>
          </UAlert>
        </template>
      </div>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton
          color="neutral"
          variant="ghost"
          class="rounded-full"
          :disabled="exporting"
          @click="open = false"
          >Schließen</UButton
        >
        <UButton
          icon="i-lucide-download"
          class="rounded-full tabular-nums"
          :disabled="state !== 'ready' || exporting || !matchCount"
          @click="exportNow"
        >
          {{ exporting ? 'Export läuft …' : 'JSON herunterladen (' + matchCount + ')' }}
        </UButton>
      </div>
    </template>
  </UModal>
</template>
