<script setup lang="ts">
import { computed, defineAsyncComponent, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { useRoute } from '#app'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { courseRpc } from '~/lib/course-request'
import type { H5pAttribution } from '~/lib/h5p-import-schema'
import { readStudio, changeStudio, type StudioChange } from '~/lib/course-studio'
import type { CourseWorkspace } from '~/lib/course-workspace'
import {
  buildQuizSavePlan,
  configureCourseQuizWithBank,
  workspaceQuizSchema,
  type BankQuestion,
  type QuizConfigPayload,
  type StaffQuiz,
} from '~/lib/question-bank'
import CourseLessons from '~/components/organisms/CourseLessons.vue'
import H5pAttributionCard from '~/components/organisms/H5pAttributionCard.vue'
import type { AppendBankQuestionRequest } from '~/components/organisms/CourseQuizEditor.vue'
const CourseStudioEditor = defineAsyncComponent(() => import('~/components/organisms/CourseStudioEditor.vue'))
const CourseQuizEditor = defineAsyncComponent(() => import('~/components/organisms/CourseQuizEditor.vue'))
const CourseQuestionBank = defineAsyncComponent(() => import('./CourseQuestionBank.vue'))
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import { portalCardClass } from '~/lib/tones'

const props = defineProps<{ room: CourseWorkspace; disabled: boolean }>()
defineEmits<{ download: [id: string] }>()
const route = useRoute()
const client = usePortal()
const { session } = usePortalAuth()
const open = ref(Boolean(props.room.access.learner && (route.path === '/lms' || route.path === '/learning')))
const quizEditorOpen = ref(false)
const stagedBankQuestions = shallowRef<BankQuestion[]>([])
const editorLinkedIds = shallowRef<string[]>([])
const editorQuestionCount = ref(0)
const pendingBankAppend = shallowRef<AppendBankQuestionRequest | null>(null)
const poolWarning = ref('')
let bankAppendSeq = 0
const bankAbort = new AbortController()
onScopeDispose(() => bankAbort.abort())

const bankCtx = computed(() =>
  client && session.value ? { client, session: session.value, signal: bankAbort.signal } : undefined,
)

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

watch(
  () => [props.room.id, staffQuiz.value?.version ?? 0],
  () => {
    stagedBankQuestions.value = []
    pendingBankAppend.value = null
    poolWarning.value = ''
    editorLinkedIds.value = (staffQuiz.value?.questions ?? [])
      .map((q) => q.source?.question_id)
      .filter((id): id is string => Boolean(id))
    editorQuestionCount.value = staffQuiz.value?.questions.length ?? 0
  },
)

const selectedBankIds = computed(() => new Set(editorLinkedIds.value))
const attributedBankQuestions = computed(() => {
  const byId = new Map<string, H5pAttribution>()
  const active = selectedBankIds.value
  for (const question of staffQuiz.value?.questions ?? []) {
    const sourceId = question.source?.question_id
    if (sourceId && active.has(sourceId) && question.h5p_attribution) {
      byId.set(sourceId, question.h5p_attribution)
    }
  }
  for (const item of stagedBankQuestions.value) {
    if (active.has(item.id) && item.h5p_attribution) {
      byId.set(item.id, item.h5p_attribution)
    }
  }
  return Array.from(byId.entries()).map(([id, credits]) => ({ id, credits }))
})
const canSelectBankQuestion = computed(
  () => !props.disabled && !quizBusy.value && props.room.writable && editorQuestionCount.value < 20,
)

function selectBankQuestion(question: BankQuestion) {
  if (!canSelectBankQuestion.value || selectedBankIds.value.has(question.id)) return
  poolWarning.value = ''
  stagedBankQuestions.value = [
    ...stagedBankQuestions.value.filter((item) => item.id !== question.id),
    question,
  ]
  pendingBankAppend.value = {
    seq: ++bankAppendSeq,
    question: {
      prompt: question.content.prompt,
      options: [...question.content.options],
      correct: question.content.correct,
      source: { question_id: question.id, revision: question.revision },
      ...(question.h5p_attribution !== undefined ? { h5p_attribution: question.h5p_attribution } : {}),
    },
  }
}

function change(action: StudioChange) {
  void save((ctx, data) => changeStudio(ctx, props.room, data, action))
}

function submitQuiz(payload: QuizConfigPayload) {
  const staged = stagedBankQuestions.value
  poolWarning.value = ''
  const plan = buildQuizSavePlan(staffQuiz.value, payload, staged)
  if (plan.kind === 'invalid_pool') {
    poolWarning.value = plan.message
    return
  }
  void saveQuiz(async (ctx, current) => {
    const livePlan = buildQuizSavePlan(current, payload, staged)
    if (livePlan.kind === 'invalid_pool') {
      poolWarning.value = livePlan.message
      throw new Error(livePlan.message)
    }
    if (livePlan.kind === 'bank') {
      await configureCourseQuizWithBank(
        ctx.client,
        ctx.session,
        {
          runId: props.room.id,
          expectedVersion: current?.version ?? 0,
          payload: livePlan.payload,
        },
        ctx.signal,
      )
      return
    }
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
            :key="`${room.id}:${value.draft_version}:${value.published_version}:${value.review?.state ?? ''}:${value.review?.publish_at ?? ''}`"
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
            <CourseFeedback :notice="quizNotice" :warning="poolWarning || quizWarning" @reload="reloadQuiz" />
            <AsyncState
              v-if="staffQuiz === undefined"
              :state="quizStatus"
              variant="detail"
              :count="2"
              @retry="reloadQuiz"
            />
            <template v-else>
              <CourseQuizEditor
                :key="`${room.id}:${staffQuiz?.version ?? 0}`"
                :quiz="staffQuiz"
                :append-question="pendingBankAppend"
                :busy="quizBusy"
                :disabled="disabled || !room.writable"
                @save="submitQuiz"
                @update:linked-ids="editorLinkedIds = $event"
                @update:question-count="editorQuestionCount = $event"
              />
              <div v-if="attributedBankQuestions.length" class="grid gap-2">
                <p class="text-xs font-medium text-muted">
                  Quellenangaben übernommener H5P-Fragen (werden beim Speichern verknüpft):
                </p>
                <H5pAttributionCard
                  v-for="item in attributedBankQuestions"
                  :key="item.id"
                  :credits="item.credits"
                  question-source
                />
              </div>
              <CourseQuestionBank
                :ctx="bankCtx"
                :course-id="room.id"
                :selected="selectedBankIds"
                :can-select="canSelectBankQuestion"
                :allow-package-import="room.lms && room.writable && room.access.staff"
                @select="selectBankQuestion"
              />
            </template>
          </div>
        </PortalDisclosure>
      </fieldset>
    </template>
  </UCard>
</template>
