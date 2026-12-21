<script setup lang="ts">
import { computed, ref } from 'vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { readinessOverview, progressLabels } from '~/lib/course-readiness'
import { courseTime } from '~/lib/course-library'
import SearchField from '~/components/atoms/SearchField.vue'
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
      <div class="wrap-anywhere">
        <h2 class="font-semibold">{{ row.title }}</h2>
        <p class="text-muted-foreground">
          {{ row.organisation_name }}
          <template v-if="row.starts_at">· {{ courseTime(row.starts_at, row.time_zone) }}</template>
        </p>
        <p v-if="row.preparation_deadline">
          Vorbereiten bis {{ courseTime(row.preparation_deadline, row.time_zone) }}
        </p>
      </div>
      <p :class="{ 'text-danger': row.status === 'blocked', 'text-success': row.status === 'ready' }">
        {{ progressLabels[row.status] }} · {{ row.percentage }} %
      </p>
    </NuxtLink></Card
  >
</template>
