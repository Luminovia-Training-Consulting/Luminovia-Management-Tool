<script setup lang="ts">
import { Search } from 'lucide-vue-next'
import SearchField from '~/components/atoms/SearchField.vue'
import JobFilters from '~/components/organisms/JobFilters.vue'
import Button from '~/components/ui/Button.vue'
import type { JobFilters as JobFilterState } from '~/lib/jobs'

defineProps<{
  history: boolean
  invalid: boolean
}>()
const search = defineModel<string>('search', { required: true })
const filters = defineModel<JobFilterState>('filters', { required: true })
const emit = defineEmits<{
  submit: []
  toggleHistory: []
  reset: []
}>()
</script>
<template>
  <form class="flex flex-wrap gap-2" role="search" @submit.prevent="emit('submit')">
    <SearchField
      v-model="search"
      maxlength="160"
      class="min-w-40 flex-1"
      placeholder="Aufträge durchsuchen"
      label="Aufträge durchsuchen"
    />
    <Button type="submit" :disabled="invalid"><Search aria-hidden="true" />Suchen</Button>
    <Button
      variant="outline"
      type="button"
      :aria-pressed="history"
      class="aria-pressed:bg-secondary"
      :disabled="invalid"
      @click="emit('toggleHistory')"
    >
      Verlauf einbeziehen
    </Button>
    <JobFilters v-model="filters" :invalid="invalid" @reset="emit('reset')" />
  </form>
</template>
