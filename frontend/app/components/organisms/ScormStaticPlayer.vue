<script setup lang="ts">
import { computed } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import type { StaticScormArchive } from '~/composables/courses/useCourseScormMaterials'
import type { CourseScormPackage } from '~/lib/scorm-course'
import { fromSelectValue, selectItem, type PortalSelectItem } from '~/lib/select-items'

const props = defineProps<{
  summary: CourseScormPackage
  archive: StaticScormArchive | null
  lessonId: string
  loading: boolean
  error: boolean
  canComplete: boolean
  completeBusy: boolean
  completeError: string
}>()

const emit = defineEmits<{
  'update:lessonId': [value: string]
  complete: [itemId: string]
}>()

const lessonItems = computed<PortalSelectItem[]>(() =>
  props.summary.lessons.map((lesson) => selectItem(lesson.title, lesson.id)),
)

const activeLesson = computed(() => props.archive?.launches.find((launch) => launch.id === props.lessonId))

const activePage = computed(() =>
  activeLesson.value ? props.archive?.pages.get(activeLesson.value.path) : undefined,
)

const isCompleted = computed(() => props.summary.completed.includes(props.lessonId))
</script>

<template>
  <div class="grid min-w-0 gap-3">
    <UFormField label="Lektion wählen">
      <USelect
        :model-value="lessonId"
        :items="lessonItems"
        value-key="value"
        label-key="label"
        :disabled="completeBusy"
        class="w-full"
        @update:model-value="emit('update:lessonId', fromSelectValue($event))"
      />
    </UFormField>

    <AsyncState v-if="loading" state="loading" variant="detail" :count="2" />
    <UAlert
      v-if="error"
      color="error"
      variant="subtle"
      role="alert"
      description="Das statische SCORM-Paket konnte nicht geöffnet werden."
    />

    <template v-if="activeLesson && activePage">
      <div class="w-full overflow-hidden rounded-xl border border-default bg-default">
        <iframe
          :title="activeLesson.title"
          sandbox=""
          referrerpolicy="no-referrer"
          :srcdoc="activePage"
          class="h-[32rem] w-full border-0"
        />
      </div>
      <div v-if="canComplete" class="flex flex-wrap items-center gap-2">
        <UButton
          color="primary"
          :variant="isCompleted ? 'soft' : 'solid'"
          size="sm"
          :icon="isCompleted ? 'i-lucide-check-circle' : 'i-lucide-check'"
          class="rounded-full"
          :loading="completeBusy"
          :disabled="completeBusy || isCompleted"
          @click="emit('complete', lessonId)"
        >
          {{ isCompleted ? 'Lektion abgeschlossen' : 'Lektion als abgeschlossen markieren' }}
        </UButton>
      </div>
      <UAlert v-if="completeError" color="error" variant="subtle" role="alert" :description="completeError" />
    </template>
  </div>
</template>
