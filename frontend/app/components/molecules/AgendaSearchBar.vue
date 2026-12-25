<script setup lang="ts">
import { computed } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'

export type AgendaCategoryFilter = 'all' | 'personal' | 'assignment' | 'course' | 'event'

const props = defineProps<{
  monthly: boolean
  shared: boolean
  loading: boolean
  hasRunFilter: boolean
  canPlanCourse: boolean
  createCourseHref: string
}>()

const search = defineModel<string>('search', { required: true })
const category = defineModel<AgendaCategoryFilter>('category', { default: 'all' })

const emit = defineEmits<{
  refresh: []
  clearRun: []
}>()

const categoryChips = computed<Array<{ value: AgendaCategoryFilter; label: string }>>(() =>
  props.shared
    ? [
        { value: 'all', label: 'Alle' },
        { value: 'course', label: 'Kurs' },
        { value: 'event', label: 'Veranstaltung' },
      ]
    : [
        { value: 'all', label: 'Alle' },
        { value: 'personal', label: 'Privat' },
        { value: 'assignment', label: 'Auftrag' },
      ],
)
</script>
<template>
  <div class="grid min-w-0 gap-2">
    <div class="flex flex-wrap items-center gap-2">
      <SearchField
        v-model="search"
        class="min-w-0 flex-1"
        :label="monthly ? 'Termine dieses Monats durchsuchen' : 'Termine dieser Woche durchsuchen'"
        :placeholder="shared ? 'Kurs, Thema, Firma oder Lehrkraft suchen' : 'Termin oder Auftrag suchen'"
      />
      <UButton
        type="button"
        size="sm"
        square
        color="neutral"
        variant="outline"
        icon="i-lucide-refresh-cw"
        class="rounded-full"
        aria-label="Kalender aktualisieren"
        :disabled="loading"
        @click="emit('refresh')"
      />
      <UButton
        v-if="hasRunFilter"
        type="button"
        color="neutral"
        variant="soft"
        icon="i-lucide-x"
        class="rounded-full"
        @click="emit('clearRun')"
        >Kursfilter entfernen</UButton
      >
      <UButton
        v-if="canPlanCourse"
        :to="createCourseHref"
        color="neutral"
        variant="soft"
        class="rounded-full border border-calendar-peach/55 bg-calendar-peach/10 text-calendar-peach hover:border-calendar-peach hover:bg-calendar-peach/20"
        >Kurs planen</UButton
      >
      <slot />
    </div>
    <div role="group" aria-label="Terminkategorie filtern" class="flex flex-wrap items-center gap-1.5">
      <UButton
        v-for="chip in categoryChips"
        :key="chip.value"
        type="button"
        size="sm"
        class="min-h-11 rounded-full px-3 text-xs lg:h-7 lg:min-h-0"
        :color="category === chip.value ? 'primary' : 'neutral'"
        :variant="category === chip.value ? 'soft' : 'outline'"
        :aria-pressed="category === chip.value"
        @click="category = chip.value"
      >
        {{ chip.label }}
      </UButton>
    </div>
  </div>
</template>
