<script setup lang="ts">
import AgendaSearchBar, { type AgendaCategoryFilter } from '~/components/molecules/AgendaSearchBar.vue'
import DateToolbar from '~/components/molecules/DateToolbar.vue'

defineProps<{
  shared: boolean
  day: string
  label: string
  monthly: boolean
  loading: boolean
  hasRunFilter: boolean
  canPlanCourse: boolean
  createCourseHref: string
  zone: string
  exportDisabled: boolean
  saved: boolean
  actionError: string
}>()

const search = defineModel<string>('search', { required: true })
const category = defineModel<AgendaCategoryFilter>('category', { required: true })

const emit = defineEmits<{
  toggleView: []
  move: [offset: number]
  prefetch: [offset: number]
  navigate: [day: string]
  updateShared: [shared: boolean]
  create: []
  refresh: []
  clearRun: []
  exportIcs: []
  openAvailability: []
}>()
</script>

<template>
  <div
    class="grid min-w-0 gap-4 rounded-3xl border border-hairline bg-linear-to-br from-calendar/15 via-default to-calendar-lilac/10 p-4 shadow-xs sm:p-5"
  >
    <DateToolbar
      :shared="shared"
      :day="day"
      :label="label"
      :monthly="monthly"
      @toggle="emit('toggleView')"
      @move="emit('move', $event)"
      @prefetch="emit('prefetch', $event)"
      @jump="emit('navigate', $event)"
      @update:shared="emit('updateShared', $event)"
      @create="emit('create')"
    />
    <AgendaSearchBar
      v-model:search="search"
      v-model:category="category"
      :monthly="monthly"
      :shared="shared"
      :loading="loading"
      :has-run-filter="hasRunFilter"
      :can-plan-course="canPlanCourse"
      :create-course-href="createCourseHref"
      @refresh="emit('refresh')"
      @clear-run="emit('clearRun')"
    >
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        icon="i-lucide-download"
        class="shrink-0 rounded-full"
        :disabled="exportDisabled"
        @click="emit('exportIcs')"
      >
        .ics exportieren
      </UButton>
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        icon="i-lucide-calendar-clock"
        class="shrink-0 rounded-full"
        @click="emit('openAvailability')"
      >
        Verfügbarkeit &amp; Team
      </UButton>
      <slot name="tools" />
    </AgendaSearchBar>
    <p class="text-xs text-muted">Zeitzone · {{ zone }} · Kürzel: ←/→ Zeitraum, T Heute</p>
    <UAlert
      v-if="saved"
      color="success"
      variant="subtle"
      role="status"
      description="Kalender aktualisiert."
    />
    <UAlert v-if="actionError" color="error" variant="subtle" role="alert" :description="actionError" />
  </div>
</template>
