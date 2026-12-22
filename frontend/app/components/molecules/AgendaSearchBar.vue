<script setup lang="ts">
import { RefreshCw, X } from 'lucide-vue-next'
import SearchField from '~/components/atoms/SearchField.vue'
import Button from '~/components/ui/Button.vue'

defineProps<{
  monthly: boolean
  shared: boolean
  loading: boolean
  hasRunFilter: boolean
  canPlanCourse: boolean
  createCourseHref: string
}>()

const search = defineModel<string>('search', { required: true })

const emit = defineEmits<{
  refresh: []
  clearRun: []
}>()
</script>
<template>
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
</template>
