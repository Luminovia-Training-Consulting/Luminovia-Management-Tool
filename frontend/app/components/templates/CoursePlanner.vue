<script setup lang="ts">
import { defineAsyncComponent } from 'vue'
import CourseClassSelector from '~/components/organisms/CourseClassSelector.vue'
import CoursePlanForm from '~/components/organisms/CoursePlanForm.vue'
const CourseSeriesReview = defineAsyncComponent(() => import('~/components/organisms/CourseSeriesReview.vue'))
import CoursePresetPicker from '~/components/templates/CoursePresetPicker.vue'
import { useCoursePlanner } from '~/composables/courses/useCoursePlanner'
import { courseTitle, type CourseDetail } from '~/lib/course-library'
import { unconfirmed } from '~/lib/course-planning'
import type { CourseTemplate } from '~/lib/template-library'

const props = defineProps<{ mode: 'single' | 'series'; run?: CourseDetail; template?: CourseTemplate }>()
const emit = defineEmits<{ close: []; saved: [ids: string[]] }>()
const sourceNames = { companies: 'Firmen', templates: 'Vorlagen' }

const {
  ctx,
  capabilities,
  draft,
  count,
  weeks,
  preset,
  classes,
  pickClasses,
  options,
  status,
  reload,
  adopt,
  templates,
  companies,
  moreTemplates,
  moreCompanies,
  loading,
  busy,
  uncertain,
  failure,
  loadErrors,
  review,
  load,
  submit,
  close,
  adjust,
} = useCoursePlanner({
  mode: props.mode,
  run: props.run,
  template: props.template,
  onClose: () => emit('close'),
  onSaved: (ids) => emit('saved', ids),
})
</script>

<template>
  <UModal
    open
    :title="mode === 'series' ? 'Kursserie planen' : run ? 'Durchführung bearbeiten' : 'Durchführung planen'"
    :description="run ? courseTitle(run) : 'Neue Durchführungen werden als Entwurf angelegt.'"
    :dismissible="!busy"
    :ui="{
      content: 'max-h-[90dvh] w-[min(64rem,calc(100%-2rem))] max-w-none',
      body: 'min-h-0 flex-1 overflow-y-auto p-5',
    }"
    @update:open="!$event && close()"
  >
    <template #body>
      <form v-if="ctx" class="grid min-w-0 gap-4 text-sm" @submit.prevent="submit">
        <CourseSeriesReview v-if="review" :review="review" :options="options" />
        <CoursePlanForm
          v-else
          v-model="draft"
          v-model:count="count"
          v-model:weeks="weeks"
          :disabled="busy || uncertain"
          :editing="!!run"
          :series="mode === 'series'"
          :templates="templates"
          :companies="companies"
          :more-templates="moreTemplates"
          :more-companies="moreCompanies"
          :loading="!!loading"
          @more-templates="load('templates')"
          @more-companies="load('companies')"
        >
          <template v-if="draft.company">
            <CoursePresetPicker
              :key="draft.company"
              :company="draft.company"
              series
              :applied="preset"
              @apply="adopt"
              @clear="preset = undefined"
            />
            <CourseClassSelector
              v-if="capabilities?.lms"
              :pick-classes="pickClasses"
              :count="Number(count)"
              :classes="classes"
              :options="options"
              :status="status"
              @open="pickClasses = true"
              @reload="reload"
              @update-class="(idx, value) => (classes[idx] = value)"
            />
          </template>
        </CoursePlanForm>
        <div v-for="source in loadErrors" :key="source" role="alert" class="space-y-2">
          <p class="text-danger">{{ sourceNames[source] }} konnten nicht geladen werden.</p>
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            :disabled="busy || !!loading"
            @click="load(source)"
            >{{ sourceNames[source] }} erneut laden</UButton
          >
        </div>
        <p v-if="failure" role="alert" class="text-danger">{{ failure }}</p>
        <div
          class="sticky -bottom-5 -mx-5 flex flex-wrap gap-2 border-t border-hairline bg-elevated/95 px-5 py-3 backdrop-blur"
        >
          <UButton
            type="submit"
            color="primary"
            variant="solid"
            class="rounded-full px-5"
            :disabled="busy || uncertain || !!loading || !!review?.result.conflicts.length"
            >{{
              busy
                ? 'Bitte warten …'
                : mode === 'single'
                  ? 'Speichern'
                  : review
                    ? 'Serie anlegen'
                    : 'Termine prüfen'
            }}</UButton
          >
          <UButton
            v-if="review"
            type="button"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy || failure === unconfirmed"
            @click="adjust"
            >Anpassen</UButton
          >
          <UButton
            type="button"
            color="neutral"
            variant="ghost"
            class="rounded-full"
            :disabled="busy"
            @click="close"
            >Abbrechen</UButton
          >
        </div>
      </form>
      <p v-else role="alert">Keine Berechtigung für die Kursplanung.</p>
    </template>
  </UModal>
</template>
