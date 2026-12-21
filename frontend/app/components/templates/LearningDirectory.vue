<script setup lang="ts">
import CourseCreator from './CourseCreator.vue'
import CourseArchive from './CourseArchive.vue'
import { draftOptions } from '~/lib/academy-courses'
import { ref, shallowRef } from 'vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import AsyncState from '~/components/molecules/AsyncState.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import { readLearning, type LearningCursor } from '~/lib/course-learning'
import { courseTime } from '~/lib/course-library'
import type { Installation } from '~/lib/installation'
const props = defineProps<{ installation: Installation }>()
const { value: academyOptions } = useCourseQuery(
  () => (props.installation.academy && props.installation.writable ? 'create' : ''),
  (ctx) => draftOptions(ctx, props.installation, '', ''),
)
const search = ref('')
const filter = shallowRef({ text: '', pages: [null] as LearningCursor[] })
const { value, status, reload } = useCourseQuery(
  () => JSON.stringify(filter.value),
  (ctx) => readLearning(ctx, filter.value.text, filter.value.pages.at(-1), props.installation),
)
function page(next?: LearningCursor) {
  const { text, pages } = filter.value
  filter.value = { text, pages: next ? [...pages, next] : pages.slice(0, -1) }
}
</script>
<template>
  <div v-if="academyOptions" class="flex flex-wrap gap-2">
    <CourseCreator :flags="installation" :initial-options="academyOptions" @created="reload" />
    <CourseArchive @changed="reload" />
  </div>
  <form class="flex gap-2" @submit.prevent="filter = { text: search.trim(), pages: [null] }">
    <SearchField
      v-model="search"
      class="flex-1"
      label="Kurse suchen"
      placeholder="Kurs suchen"
      maxlength="120"
    /><Button type="submit">Suchen</Button>
  </form>
  <AsyncState v-if="value === undefined" :state="status" @retry="reload" />
  <AsyncState v-else-if="!value" state="empty" message="Das LMS ist für diese Installation deaktiviert." />
  <template v-else>
    <AsyncState v-if="!value.items.length" state="empty" message="Keine passenden Kurse gefunden." />
    <div class="grid gap-4 md:grid-cols-2 xl:grid-cols-3">
      <Card
        v-for="row in value.items"
        :key="row.id"
        class="flex min-w-0 flex-col gap-3 wrap-anywhere text-sm"
      >
        <div>
          <p class="text-muted-foreground">{{ row.organisation_name }}</p>
          <h2 class="text-lg font-semibold">{{ row.title }}</h2>
          <p>{{ row.instructor_names.join(', ') }}</p>
        </div>
        <p v-if="row.starts_at">{{ courseTime(row.starts_at, row.time_zone) }} · {{ row.time_zone }}</p>
        <p v-if="row.lms_enabled" class="text-muted-foreground">
          {{ row.elapsed_session_count }} von {{ row.session_count }} Terminen vergangen
        </p>
        <div class="mt-auto flex flex-wrap gap-2">
          <Button v-if="row.lms_enabled || installation.academy" as-child
            ><NuxtLink :to="{ path: '/lms', query: { run: row.id } }">Unterricht</NuxtLink></Button
          >
          <Button as-child variant="outline"
            ><NuxtLink :to="{ path: '/lms', query: { run: row.id, section: 'materials' } }"
              >Materialien</NuxtLink
            ></Button
          >
        </div>
      </Card>
    </div>
    <nav
      v-if="filter.pages.length > 1 || value.next_cursor"
      class="flex items-center justify-between gap-2"
      aria-label="Kursseiten"
    >
      <Button variant="outline" :disabled="filter.pages.length === 1" @click="page()">Zurück</Button> Seite
      {{ filter.pages.length }}
      <Button variant="outline" :disabled="!value.next_cursor" @click="page(value.next_cursor)"
        >Weiter</Button
      >
    </nav>
  </template>
</template>
