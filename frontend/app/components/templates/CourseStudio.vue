<script setup lang="ts">
import { defineAsyncComponent, ref } from 'vue'
import { useRoute } from '#app'
import { z } from 'zod'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { courseRpc } from '~/lib/course-request'
import { readStudio, changeStudio, type StudioChange } from '~/lib/course-studio'
import type { CourseWorkspace } from '~/lib/course-workspace'
import CourseLessons from '~/components/organisms/CourseLessons.vue'
import type { QuizConfigPayload, StaffQuiz } from '~/components/organisms/CourseQuizEditor.vue'
const CourseStudioEditor = defineAsyncComponent(() => import('~/components/organisms/CourseStudioEditor.vue'))
const CourseQuizEditor = defineAsyncComponent(() => import('~/components/organisms/CourseQuizEditor.vue'))
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import { portalCardClass } from '~/lib/tones'

const staffQuizSchema = z.object({
  version: z.int().nonnegative(),
  published: z.boolean(),
  pass_percent: z.int().min(0).max(100),
  max_attempts: z.int().positive(),
  questions: z
    .array(
      z.object({
        prompt: z.string(),
        options: z.array(z.string()).min(2).max(6),
        correct: z.int().nonnegative().optional().default(0),
      }),
    )
    .max(20),
})
const workspaceQuizSchema = z.object({ quiz: staffQuizSchema.nullable().optional() })

const props = defineProps<{ room: CourseWorkspace; disabled: boolean }>()
defineEmits<{ download: [id: string] }>()
const route = useRoute()
const open = ref(Boolean(props.room.access.learner && (route.path === '/lms' || route.path === '/learning')))
const quizEditorOpen = ref(false)
const { value, status, reload, save, busy, notice, warning } = useCourseQuery(
  () => (open.value ? props.room.id : ''),
  (ctx) => readStudio(ctx, props.room),
  { cacheKey: 'course:studio' },
)
const {
  value: staffQuiz,
  status: quizStatus,
  reload: reloadQuiz,
  save: saveQuiz,
  busy: quizBusy,
  notice: quizNotice,
  warning: quizWarning,
} = useCourseQuery<StaffQuiz | null>(
  () =>
    open.value && quizEditorOpen.value && props.room.access.staff && props.room.lms ? props.room.id : '',
  async (ctx) => {
    const raw = await courseRpc(ctx, 'course_workspace', {
      p_run_id: props.room.id,
      p_projection: 'browser_compact',
    })
    return workspaceQuizSchema.parse(raw).quiz ?? null
  },
  { cacheKey: 'course:staff-quiz' },
)
function change(action: StudioChange) {
  void save((ctx, data) => changeStudio(ctx, props.room, data, action))
}
function submitQuiz(payload: QuizConfigPayload) {
  void saveQuiz(async (ctx, current) => {
    const args = {
      p_run_id: props.room.id,
      p_action: 'quiz_config',
      p_expected_version: current?.version ?? 0,
      p_payload: {
        published: payload.published,
        pass_percent: payload.pass_percent,
        max_attempts: payload.max_attempts,
        questions: payload.questions.map((q) => ({
          prompt: q.prompt,
          options: [...q.options],
          correct: q.correct,
        })),
      },
    }
    if (props.room.academy) {
      await courseRpc(ctx, 'academy_learning_action', args)
    } else {
      await courseRpc(ctx, 'course_workspace_action', args)
    }
  }, 'Wissenscheck gespeichert.')
}
</script>
<template>
  <UCard
    id="course-curriculum"
    :class="[portalCardClass({ accent: 'blue' }), 'min-w-0 rounded-2xl wrap-anywhere']"
    :ui="{ body: 'grid min-w-0 gap-3 p-4' }"
  >
    <UButton
      color="neutral"
      variant="outline"
      icon="i-lucide-book-open"
      class="justify-self-start rounded-full"
      :aria-expanded="open"
      :disabled="busy || disabled"
      @click="open = !open"
      >{{ open ? 'Lehrplan schließen' : 'Lehrplan öffnen' }}</UButton
    >
    <template v-if="open">
      <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
      <AsyncState v-if="!value" :state="status" variant="rows" :count="3" @retry="reload" />
      <fieldset v-else class="grid min-w-0 gap-3" :disabled="disabled || busy || !!warning">
        <h3 class="font-display font-semibold">Lehrplan · Version {{ value.published_version }}</h3>
        <CourseLessons
          :data="value.published_content"
          :files="room.resources"
          :busy="busy || disabled"
          :storage-key="room.id"
          @download="$emit('download', $event)"
        />
        <PortalDisclosure
          v-if="value.can_edit && room.writable && room.access.staff"
          trigger-class="font-semibold"
          label="Lehrplan bearbeiten"
        >
          <CourseStudioEditor
            :key="`${room.id}:${value.draft_version}:${value.published_version}`"
            :room="room"
            :data="value"
            @change="change"
          />
        </PortalDisclosure>
        <PortalDisclosure
          v-if="room.lms && room.writable && room.access.staff"
          v-model:open="quizEditorOpen"
          trigger-class="font-semibold"
          label="Wissenscheck (Quiz) bearbeiten"
        >
          <template #icon>
            <UIcon name="i-lucide-brain-circuit" class="size-4 text-primary" aria-hidden="true" />
          </template>
          <div class="mt-3 grid gap-3">
            <CourseFeedback :notice="quizNotice" :warning="quizWarning" @reload="reloadQuiz" />
            <AsyncState
              v-if="staffQuiz === undefined"
              :state="quizStatus"
              variant="detail"
              :count="2"
              @retry="reloadQuiz"
            />
            <CourseQuizEditor
              v-else
              :key="`${room.id}:${staffQuiz?.version ?? 0}`"
              :quiz="staffQuiz"
              :busy="quizBusy"
              :disabled="disabled || !room.writable"
              @save="submitQuiz"
            />
          </div>
        </PortalDisclosure>
      </fieldset>
    </template>
  </UCard>
</template>
