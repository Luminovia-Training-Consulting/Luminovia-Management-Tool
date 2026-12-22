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
  <form
    class="grid gap-4 rounded-3xl border border-hairline/90 bg-linear-to-br from-calendar-slate/20 via-card to-card p-5 shadow-xs sm:p-6"
    role="search"
    @submit.prevent="emit('submit')"
  >
    <div class="grid gap-1">
      <h2 class="font-display text-2xl font-bold tracking-tight">Aufträge finden</h2>
      <p class="text-sm text-muted-foreground">
        Die Suche wird auf dem Server gegen deine aktuellen Rechte geprüft.
      </p>
    </div>
    <div class="flex flex-wrap gap-2">
      <SearchField
        v-model="search"
        maxlength="160"
        class="min-w-40 flex-1"
        placeholder="Aufträge durchsuchen"
        label="Aufträge durchsuchen"
      />
      <Button type="submit" class="rounded-full px-5" :disabled="invalid"
        ><Search aria-hidden="true" />Suchen</Button
      >
    </div>
    <div class="flex flex-wrap items-center gap-2">
      <Button
        variant="outline"
        type="button"
        :aria-pressed="history"
        class="rounded-full aria-pressed:border-primary/40 aria-pressed:bg-primary/10 aria-pressed:text-primary"
        :disabled="invalid"
        @click="emit('toggleHistory')"
      >
        Verlauf einbeziehen
      </Button>
      <JobFilters v-model="filters" :invalid="invalid" @reset="emit('reset')" />
    </div>
  </form>
</template>
