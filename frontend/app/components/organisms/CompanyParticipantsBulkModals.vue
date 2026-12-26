<script setup lang="ts">
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import type { AssignableCourse } from '~/lib/company-participants'

defineProps<{
  companyName: string
  selectedCount: number
  busy: boolean
  bulkCoursesOpen: boolean
  bulkCourses: AssignableCourse[]
  bulkCoursesMore: boolean
  bulkCoursesLoading: boolean
  bulkSelectedRuns: string[]
  confirmBulkRemove: boolean
}>()

const bulkCourseSearch = defineModel<string>('bulkCourseSearch', { required: true })

const emit = defineEmits<{
  'update:bulkCoursesOpen': [open: boolean]
  'update:confirmBulkRemove': [open: boolean]
  searchCourses: [query: string, append: boolean]
  toggleCourse: [runId: string, checked: boolean]
  applyCourses: []
  applyRemove: []
}>()
</script>

<template>
  <UModal
    :open="bulkCoursesOpen"
    :dismissible="!busy"
    :close="!busy"
    title="Kurse für Auswahl zuweisen"
    :description="`${selectedCount} ausgewählte Teilnehmende.`"
    :ui="{
      content: 'max-h-[92dvh] w-[min(36rem,calc(100%-2rem))] max-w-none',
      body: 'min-h-0 flex-1 overflow-y-auto overscroll-contain p-5',
    }"
    @update:open="!$event && !busy && emit('update:bulkCoursesOpen', false)"
  >
    <template #body>
      <div class="grid gap-3 text-sm">
        <form
          class="flex flex-wrap items-end gap-2"
          @submit.prevent="emit('searchCourses', bulkCourseSearch, false)"
        >
          <SearchField
            v-model="bulkCourseSearch"
            class="w-full sm:min-w-48 sm:flex-1"
            label="Kurse suchen"
            placeholder="Kurstitel"
            :disabled="busy || bulkCoursesLoading"
          />
          <UButton
            type="submit"
            size="sm"
            color="neutral"
            variant="outline"
            :disabled="busy || bulkCoursesLoading"
          >
            Suchen
          </UButton>
        </form>
        <AsyncState v-if="bulkCoursesLoading && !bulkCourses.length" state="loading" />
        <p v-else-if="!bulkCourses.length" class="text-xs text-muted">Keine verfügbaren Kurse gefunden.</p>
        <ul v-else class="divide-y rounded-lg border border-hairline px-3">
          <li v-for="course in bulkCourses" :key="course.run_id" class="py-2">
            <UCheckbox
              :model-value="bulkSelectedRuns.includes(course.run_id)"
              :disabled="busy"
              @update:model-value="emit('toggleCourse', course.run_id, $event === true)"
            >
              <template #label>
                <span class="font-medium wrap-anywhere">{{ course.title }}</span>
              </template>
            </UCheckbox>
          </li>
        </ul>
        <UButton
          v-if="bulkCoursesMore"
          size="sm"
          color="neutral"
          variant="outline"
          class="justify-self-start"
          :disabled="bulkCoursesLoading"
          @click="emit('searchCourses', bulkCourseSearch, true)"
        >
          Weitere Kurse laden
        </UButton>
      </div>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton
          color="neutral"
          variant="outline"
          class="rounded-full"
          @click="emit('update:bulkCoursesOpen', false)"
          >Abbrechen</UButton
        >
        <UButton
          class="rounded-full"
          :disabled="busy || !bulkSelectedRuns.length"
          @click="emit('applyCourses')"
        >
          Zuweisen ({{ bulkSelectedRuns.length }})
        </UButton>
      </div>
    </template>
  </UModal>
  <UModal
    :open="confirmBulkRemove"
    :dismissible="!busy"
    :close="!busy"
    title="Ausgewählte Teilnehmende entfernen"
    :description="`${selectedCount} ausgewählte Personen.`"
    @update:open="!$event && !busy && emit('update:confirmBulkRemove', false)"
  >
    <template #body>
      <p class="text-sm text-muted">Die Verknüpfung dieser Personen mit {{ companyName }} wird aufgehoben.</p>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="emit('update:confirmBulkRemove', false)"
        >
          Abbrechen
        </UButton>
        <UButton
          color="error"
          variant="solid"
          class="rounded-full"
          :disabled="busy"
          @click="emit('applyRemove')"
        >
          Entfernen bestätigen
        </UButton>
      </div>
    </template>
  </UModal>
</template>
