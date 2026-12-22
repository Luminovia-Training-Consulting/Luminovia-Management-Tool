<script setup lang="ts">
import { computed, ref } from 'vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { readinessOverview, progressLabels } from '~/lib/course-readiness'
import { courseTime } from '~/lib/course-library'
import SearchField from '~/components/atoms/SearchField.vue'
import Badge from '~/components/ui/Badge.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Card from '~/components/ui/Card.vue'
const past = ref(false)
const own = ref(false)
const search = ref('')
const { value, status, reload } = useCourseQuery(
  () => String(past.value),
  (ctx) => readinessOverview(ctx, past.value),
)
const rows = computed(() =>
  value.value?.filter(
    (item) =>
      (!own.value || item.is_mine) &&
      [item.title, item.organisation_name]
        .join(' ')
        .toLowerCase()
        .includes(search.value.trim().toLowerCase()),
  ),
)
function statusVariant(state: string) {
  if (state === 'ready') return 'success'
  if (state === 'blocked') return 'destructive'
  return 'warning'
}
</script>
<template>
  <div class="flex flex-wrap gap-3">
    <SearchField
      v-model="search"
      class="min-w-40 flex-1"
      label="Kurs oder Firma"
      placeholder="Kurs oder Firma suchen"
    /><Checkbox v-model="own">Meine Kurse</Checkbox
    ><Checkbox v-model="past">Vergangene einschließen</Checkbox>
  </div>
  <AsyncState v-if="!rows" :state="status" @retry="reload" />
  <AsyncState v-else-if="!rows.length" state="empty" />
  <Card v-else class="divide-y py-0">
    <NuxtLink
      v-for="row in rows"
      :key="row.id"
      :to="'/readiness/' + row.id"
      class="flex flex-wrap items-center justify-between gap-3 py-4 text-sm hover:text-primary"
    >
      <div class="min-w-0 flex-1 wrap-anywhere">
        <h2 class="font-semibold">{{ row.title }}</h2>
        <p class="text-muted-foreground">
          {{ row.organisation_name }}
          <template v-if="row.starts_at">· {{ courseTime(row.starts_at, row.time_zone) }}</template>
        </p>
        <p v-if="row.preparation_deadline">
          Vorbereiten bis {{ courseTime(row.preparation_deadline, row.time_zone) }}
        </p>
      </div>
      <div class="grid min-w-36 justify-items-end gap-1.5">
        <Badge :variant="statusVariant(row.status)">
          {{ progressLabels[row.status] }} · {{ row.percentage }} %
        </Badge>
        <progress
          :value="row.percentage"
          :max="100"
          :aria-label="row.title + ' Fortschritt'"
          class="h-2 w-36 appearance-none overflow-hidden rounded-full bg-secondary accent-primary [&::-moz-progress-bar]:rounded-full [&::-moz-progress-bar]:bg-primary [&::-webkit-progress-bar]:rounded-full [&::-webkit-progress-bar]:bg-secondary [&::-webkit-progress-value]:rounded-full [&::-webkit-progress-value]:bg-primary"
        />
      </div> </NuxtLink
  ></Card>
</template>
