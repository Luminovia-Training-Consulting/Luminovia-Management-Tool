<script setup lang="ts">
import { RefreshCw, X } from 'lucide-vue-next'
import { computed } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import Button from '~/components/ui/Button.vue'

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
      <Button
        size="icon"
        shape="pill"
        variant="outline"
        aria-label="Kalender aktualisieren"
        :disabled="loading"
        @click="emit('refresh')"
        ><RefreshCw aria-hidden="true"
      /></Button>
      <Button v-if="hasRunFilter" variant="secondary" shape="pill" @click="emit('clearRun')"
        ><X aria-hidden="true" />Kursfilter entfernen</Button
      >
      <Button v-if="canPlanCourse" variant="accent" shape="pill" as-child
        ><NuxtLink :to="createCourseHref">Kurs planen</NuxtLink></Button
      >
      <slot />
    </div>
    <div role="group" aria-label="Terminkategorie filtern" class="flex flex-wrap items-center gap-1.5">
      <Button
        v-for="chip in categoryChips"
        :key="chip.value"
        size="sm"
        shape="pill"
        class="h-7 px-3 text-xs"
        :variant="category === chip.value ? 'tinted' : 'outline'"
        :aria-pressed="category === chip.value"
        @click="category = chip.value"
      >
        {{ chip.label }}
      </Button>
    </div>
  </div>
</template>
