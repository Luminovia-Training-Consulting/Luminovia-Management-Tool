<script setup lang="ts">
import { BookOpen, Building2, CalendarDays, ClipboardList, FolderOpen, UserRound } from 'lucide-vue-next'
import { defineAsyncComponent, ref, shallowRef } from 'vue'
const CourseCreator = defineAsyncComponent(() => import('./CourseCreator.vue'))
const CourseArchive = defineAsyncComponent(() => import('./CourseArchive.vue'))
import { draftOptions } from '~/lib/academy-courses'
import { useCourseQuery } from '~/composables/useCourseQuery'
import AsyncState from '~/components/molecules/AsyncState.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import { readLearning, type LearningCursor } from '~/lib/course-learning'
import { courseTime } from '~/lib/course-library'
import { featureAccent } from '~/lib/feature-accents'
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
  <Card accent="blue" class="rounded-2xl p-4">
    <form
      class="flex flex-wrap items-end gap-3"
      @submit.prevent="filter = { text: search.trim(), pages: [null] }"
    >
      <SearchField
        v-model="search"
        class="min-w-48 flex-1"
        label="Kurse suchen"
        placeholder="Kurs suchen"
        maxlength="120"
      />
      <Button type="submit" shape="pill">Suchen</Button>
    </form>
  </Card>
  <AsyncState v-if="value === undefined" :state="status" @retry="reload" />
  <AsyncState v-else-if="!value" state="empty" message="Das LMS ist für diese Installation deaktiviert." />
  <template v-else>
    <div v-if="value.items.length" class="flex flex-wrap items-center justify-between gap-2 text-sm">
      <p class="text-muted-foreground tabular-nums" aria-live="polite">
        {{ value.items.length }} {{ value.items.length === 1 ? 'Kurs' : 'Kurse' }} auf dieser Seite
      </p>
      <Badge :variant="installation.lms || installation.academy ? 'success' : 'secondary'">
        {{ installation.academy ? 'Akademie' : installation.lms ? 'LMS aktiv' : 'Basis' }}
      </Badge>
    </div>
    <AsyncState v-if="!value.items.length" state="empty" message="Keine passenden Kurse gefunden." />
    <div class="grid gap-4 md:grid-cols-2 xl:grid-cols-3">
      <Card
        v-for="row in value.items"
        :key="row.id"
        :accent="featureAccent(row.id).tone"
        interactive
        class="list-row-virtual flex min-w-0 flex-col gap-3.5 rounded-2xl wrap-anywhere text-sm"
      >
        <div class="flex flex-wrap items-center gap-2">
          <Badge v-if="row.organisation_name" variant="secondary">
            <Building2 class="size-3.5" aria-hidden="true" />
            {{ row.organisation_name }}
          </Badge>
          <Badge :variant="row.lms_enabled ? 'success' : 'outline'">
            {{ row.lms_enabled ? 'LMS aktiv' : 'Basis' }}
          </Badge>
        </div>
        <div class="space-y-1">
          <h3 class="font-display text-lg leading-snug font-semibold tracking-tight">{{ row.title }}</h3>
          <p v-if="row.instructor_names.length" class="flex items-center gap-1.5 text-muted-foreground">
            <UserRound class="size-3.5 shrink-0 text-tone" aria-hidden="true" />
            <span>{{ row.instructor_names.join(', ') }}</span>
          </p>
        </div>
        <p v-if="row.starts_at" class="flex items-center gap-1.5 text-xs text-muted-foreground tabular-nums">
          <CalendarDays class="size-3.5 shrink-0 text-tone" aria-hidden="true" />
          <span>{{ courseTime(row.starts_at, row.time_zone) }} · {{ row.time_zone }}</span>
        </p>
        <div v-if="row.lms_enabled" class="grid gap-1.5">
          <div class="flex items-center justify-between gap-2 text-xs text-muted-foreground">
            <span>Fortschritt</span>
            <span class="tabular-nums"
              >{{ row.elapsed_session_count }} von {{ row.session_count }} Terminen vergangen</span
            >
          </div>
          <progress
            :value="row.elapsed_session_count"
            :max="Math.max(row.session_count, 1)"
            :aria-label="'Fortschritt ' + row.title"
            class="h-2 w-full overflow-hidden rounded-full bg-surface-muted [&::-moz-progress-bar]:rounded-full [&::-moz-progress-bar]:bg-tone [&::-webkit-progress-bar]:rounded-full [&::-webkit-progress-bar]:bg-surface-muted [&::-webkit-progress-value]:rounded-full [&::-webkit-progress-value]:bg-tone"
          />
        </div>
        <div class="mt-auto flex flex-wrap gap-2 pt-1">
          <Button v-if="row.lms_enabled || installation.academy" as-child size="sm" shape="pill"
            ><NuxtLink :to="{ path: '/lms', query: { run: row.id } }"
              ><BookOpen class="size-4" aria-hidden="true" />Unterricht</NuxtLink
            ></Button
          >
          <Button v-if="row.lms_enabled" as-child size="sm" variant="tinted" shape="pill"
            ><NuxtLink :to="{ path: '/lms', query: { run: row.id, section: 'assignments' } }"
              ><ClipboardList class="size-4" aria-hidden="true" />Aufgaben</NuxtLink
            ></Button
          >
          <Button as-child size="sm" variant="outline" shape="pill"
            ><NuxtLink :to="{ path: '/lms', query: { run: row.id, section: 'materials' } }"
              ><FolderOpen class="size-4" aria-hidden="true" />Materialien</NuxtLink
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
      <Button variant="outline" shape="pill" :disabled="filter.pages.length === 1" @click="page()"
        >Zurück</Button
      >
      <span class="text-sm font-medium text-muted-foreground tabular-nums"
        >Seite {{ filter.pages.length }}</span
      >
      <Button variant="outline" shape="pill" :disabled="!value.next_cursor" @click="page(value.next_cursor)"
        >Weiter</Button
      >
    </nav>
  </template>
</template>
