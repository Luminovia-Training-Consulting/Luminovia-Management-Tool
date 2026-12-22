<script setup lang="ts">
import { BriefcaseBusiness } from 'lucide-vue-next'
import AsyncState from '~/components/molecules/AsyncState.vue'
import JobRow from '~/components/molecules/JobRow.vue'
import Button from '~/components/ui/Button.vue'
import type { JobCard, JobCursor, JobError } from '~/lib/jobs'

defineProps<{
  history: boolean
  items: JobCard[]
  selected?: string
  loading: boolean
  failure?: JobError
  cursor: JobCursor | null
}>()
const emit = defineEmits<{
  select: [id: string]
  retry: []
  loadMore: []
}>()
</script>
<template>
  <section class="min-w-0 space-y-4" :aria-label="history ? 'Aufträge mit Verlauf' : 'Offene Aufträge'">
    <header class="flex flex-wrap items-center justify-between gap-2">
      <h2 class="inline-flex items-center gap-2 font-display text-lg font-bold tracking-tight">
        <span class="grid size-8 place-items-center rounded-xl bg-calendar-mint/15 text-calendar-mint">
          <BriefcaseBusiness class="size-4" aria-hidden="true" />
        </span>
        {{ history ? 'Aufträge mit Verlauf' : 'Offene Aufträge' }}
      </h2>
      <span
        v-if="items.length"
        class="rounded-full border border-hairline px-3 py-1 text-xs font-medium text-muted-foreground"
        aria-live="polite"
        >{{ items.length }} geladen</span
      >
    </header>
    <ul v-if="items.length" class="grid gap-4 md:grid-cols-2 2xl:grid-cols-3">
      <JobRow
        v-for="(item, index) in items"
        :key="item.id"
        :job="item"
        :index="index"
        :selected="selected === item.id"
        @select="emit('select', $event)"
      />
    </ul>
    <AsyncState v-if="loading" state="loading" />
    <AsyncState v-else-if="failure" :state="failure" @retry="emit('retry')" />
    <AsyncState v-else-if="!items.length" state="empty" message="Keine passenden Aufträge gefunden." />
    <Button v-else-if="cursor" variant="outline" class="w-full rounded-full" @click="emit('loadMore')"
      >Weitere Aufträge laden</Button
    >
  </section>
</template>
