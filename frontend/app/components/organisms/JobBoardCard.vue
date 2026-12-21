<script setup lang="ts">
import AsyncState from '~/components/molecules/AsyncState.vue'
import JobRow from '~/components/molecules/JobRow.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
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
  <Card class="min-w-0 space-y-3">
    <header class="flex flex-wrap items-center justify-between gap-2">
      <h2 class="font-semibold">{{ history ? 'Aufträge mit Verlauf' : 'Offene Aufträge' }}</h2>
      <span v-if="items.length" class="text-xs text-muted-foreground" aria-live="polite"
        >{{ items.length }} geladen</span
      >
    </header>
    <ul v-if="items.length" class="divide-y divide-hairline">
      <JobRow
        v-for="item in items"
        :key="item.id"
        :job="item"
        :selected="selected === item.id"
        @select="emit('select', $event)"
      />
    </ul>
    <AsyncState v-if="loading" state="loading" />
    <AsyncState v-else-if="failure" :state="failure" @retry="emit('retry')" />
    <AsyncState v-else-if="!items.length" state="empty" message="Keine passenden Aufträge gefunden." />
    <Button v-else-if="cursor" variant="outline" class="w-full" @click="emit('loadMore')"
      >Weitere Aufträge laden</Button
    >
  </Card>
</template>
