<script setup lang="ts">
import { computed, defineAsyncComponent, ref, watch } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { useCourseTextExam } from '~/composables/courses/useCourseTextExam'
import type { CourseWorkspace, WorkspaceContext } from '~/lib/course-workspace'
import { portalCardClass } from '~/lib/tones'
import { dateTime } from '../../../shared/courses/dates'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'

const CourseTextExamAuthor = defineAsyncComponent(
  () => import('~/components/organisms/CourseTextExamAuthor.vue'),
)
const CourseTextExamLearner = defineAsyncComponent(
  () => import('~/components/organisms/CourseTextExamLearner.vue'),
)
const CourseTextExamMarking = defineAsyncComponent(
  () => import('~/components/organisms/CourseTextExamMarking.vue'),
)

const props = defineProps<{
  ctx: WorkspaceContext
  room: CourseWorkspace
  zone: string
  disabled: boolean
}>()

const {
  state,
  serverNowMs,
  revision,
  learnerId,
  offset,
  loading,
  busy,
  exporting,
  error,
  notice,
  conflict,
  performAction,
  exportGradesCsv,
  selectVersion,
  selectLearner,
  setOffset,
  refresh,
} = useCourseTextExam({
  ctx: computed(() => props.ctx),
  room: computed(() => props.room),
  disabled: computed(() => props.disabled),
})

const reviewDirty = ref(false)
const pendingNav = ref<(() => void) | null>(null)
const discardOpen = ref(false)
const extraLearner = ref('')
const extraMinutes = ref('0')

const versionItems = computed(() => {
  const list = (state.value?.versions ?? []).map((item) =>
    selectItem(
      `${item.title} (Version ${item.revision})${item.published_at ? '' : ' · Entwurf'}`,
      String(item.revision),
    ),
  )
  return [selectItem('Aktuelle Prüfung', ''), ...list]
})
const allowanceItems = computed(() =>
  (state.value?.time_allowances?.rows ?? []).map((row) => ({
    label: row.name ?? 'Teilnehmende Person',
    value: row.learner_id,
  })),
)
const selectedAllowance = computed(() =>
  state.value?.time_allowances?.rows.find((row) => row.learner_id === extraLearner.value),
)
const effectiveDisabled = computed(() => props.disabled || !state.value?.can_write)

watch(selectedAllowance, (row) => {
  if (row) extraMinutes.value = String(row.extra_minutes)
})

function guardedNavigate(action: () => void) {
  if (reviewDirty.value) {
    pendingNav.value = action
    discardOpen.value = true
  } else {
    action()
  }
}

function confirmDiscard() {
  discardOpen.value = false
  reviewDirty.value = false
  const action = pendingNav.value
  pendingNav.value = null
  action?.()
}

function saveExtraTime() {
  const paper = state.value?.exam
  const row = selectedAllowance.value
  const minutes = Number(extraMinutes.value)
  if (!paper || !row || !Number.isInteger(minutes) || minutes < 0 || minutes > 480) return
  void performAction(
    {
      p_action: 'set_extra_time',
      p_revision: paper.revision,
      p_expected: row.revision,
      p_payload: { learner_id: row.learner_id, extra_minutes: minutes },
    },
    'Zusatzzeit gespeichert.',
  )
}
</script>

<template>
  <UCard :class="portalCardClass({ accent: 'lilac' })" :ui="{ body: 'grid min-w-0 gap-4 p-4 text-sm' }">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-display text-base font-semibold">Freitextprüfung</h3>
      <UButton
        color="neutral"
        variant="ghost"
        size="xs"
        icon="i-lucide-refresh-cw"
        :disabled="loading || busy"
        @click="guardedNavigate(refresh)"
      >
        Aktualisieren
      </UButton>
    </div>

    <UAlert v-if="notice" color="success" variant="subtle" role="status" :description="notice" />
    <UAlert v-if="error" color="error" variant="soft" role="alert" :description="error" />
    <UAlert
      v-if="conflict"
      color="warning"
      variant="subtle"
      description="Bitte neu laden, um Konflikte zu prüfen."
    />

    <AsyncState v-if="loading && !state" state="loading" variant="detail" :count="2" />
    <template v-else-if="state">
      <UAlert
        v-if="!state.can_write"
        color="info"
        variant="subtle"
        description="Diese Prüfung ist im Lesemodus."
      />

      <UFormField
        v-if="state.versions.length > 1 || (state.can_author && revision !== undefined)"
        label="Prüfungsversion"
      >
        <USelect
          :model-value="toSelectValue(revision !== undefined ? String(revision) : '')"
          :items="versionItems"
          value-key="value"
          label-key="label"
          class="w-full sm:max-w-md"
          :disabled="busy"
          @update:model-value="
            (val) => {
              const next = fromSelectValue(val)
              guardedNavigate(() => selectVersion(next ? Number(next) : undefined))
            }
          "
        />
      </UFormField>

      <div v-if="state.exam" class="grid gap-1 rounded-xl border border-hairline bg-surface-muted/35 p-3">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <h4 class="font-semibold">{{ state.exam.title }}</h4>
          <UBadge :color="state.exam.published_at ? 'success' : 'neutral'" variant="subtle">
            {{ state.exam.published_at ? 'Veröffentlicht' : 'Entwurf' }}
          </UBadge>
        </div>
        <p class="text-xs text-muted">
          Öffnet: {{ dateTime(state.exam.opens_at, 'de-DE', zone) }} · Abgabefrist:
          {{ dateTime(state.exam.deadline, 'de-DE', zone) }}
        </p>
      </div>
      <p v-else-if="!state.can_author" class="text-muted">
        Hier ist noch keine Freitextprüfung veröffentlicht.
      </p>

      <CourseTextExamAuthor
        v-if="state.can_author"
        :paper="state.exam"
        :expected="state.head_revision ?? 0"
        :zone="zone"
        :busy="busy"
        :disabled="effectiveDisabled"
        @save-draft="
          ({ expected, draft }) =>
            performAction(
              { p_action: 'save_exam', p_revision: null, p_expected: expected, p_payload: draft },
              'Prüfungsentwurf gespeichert.',
            )
        "
        @publish="
          (expected) =>
            performAction(
              { p_action: 'publish', p_revision: null, p_expected: expected, p_payload: {} },
              'Prüfung veröffentlicht.',
            )
        "
      />

      <PortalDisclosure
        v-if="state.staff && state.exam && state.time_allowances?.rows.length"
        label="Zusatzzeit verwalten"
        content-class="grid gap-3 pt-2"
      >
        <UFormField label="Teilnehmende Person">
          <USelect
            :model-value="extraLearner || undefined"
            :items="allowanceItems"
            value-key="value"
            label-key="label"
            placeholder="Person auswählen"
            class="w-full sm:max-w-sm"
            :disabled="effectiveDisabled || busy"
            @update:model-value="(val) => (extraLearner = typeof val === 'string' ? val : '')"
          />
        </UFormField>
        <form v-if="selectedAllowance" class="flex flex-wrap items-end gap-2" @submit.prevent="saveExtraTime">
          <UFormField label="Zusatzzeit (Min., 0–480)">
            <UInput
              v-model="extraMinutes"
              type="number"
              min="0"
              max="480"
              step="1"
              class="w-40"
              :disabled="effectiveDisabled || busy"
            />
          </UFormField>
          <UButton type="submit" color="primary" variant="soft" class="rounded-full" :loading="busy">
            Speichern
          </UButton>
        </form>
      </PortalDisclosure>

      <CourseTextExamLearner
        v-if="!state.staff && state.exam"
        :paper="state.exam"
        :attempt="state.attempt"
        :review="state.review"
        :zone="zone"
        :server-now-ms="serverNowMs"
        :busy="busy"
        :disabled="effectiveDisabled"
        @save-draft="
          ({ revision: rev, expected, answers }) =>
            performAction(
              { p_action: 'save_answers', p_revision: rev, p_expected: expected, p_payload: { answers } },
              'Antwortentwurf gespeichert.',
            )
        "
        @submit="
          ({ revision: rev, expected, answers }) =>
            performAction(
              { p_action: 'submit', p_revision: rev, p_expected: expected, p_payload: { answers } },
              'Prüfung abgegeben.',
            )
        "
      />

      <CourseTextExamMarking
        v-if="state.staff && state.exam"
        :run="room.id"
        :state="state"
        :paper="state.exam"
        :learner-id="learnerId"
        :offset="offset"
        :zone="zone"
        :server-now-ms="serverNowMs"
        :busy="busy"
        :exporting="exporting"
        :disabled="effectiveDisabled"
        @select-learner="(id) => guardedNavigate(() => selectLearner(id))"
        @page="(next) => guardedNavigate(() => setOffset(next))"
        @save-review="
          ({ revision: rev, expected, learnerId: lid, points, feedback }) =>
            performAction(
              {
                p_action: 'save_review',
                p_revision: rev,
                p_expected: expected,
                p_payload: { learner_id: lid, points, feedback },
              },
              'Bewertung gespeichert.',
            )
        "
        @release="
          ({ revision: rev, expected, learnerId: lid }) =>
            performAction(
              {
                p_action: 'release',
                p_revision: rev,
                p_expected: expected,
                p_payload: { learner_id: lid },
              },
              'Bewertung freigegeben.',
            )
        "
        @import-reviews="
          ({ revision: rev, rows }) =>
            performAction(
              { p_action: 'import_reviews', p_revision: rev, p_expected: 0, p_payload: { rows } },
              'Punkte importiert.',
            )
        "
        @export-grades="exportGradesCsv"
        @draft-dirty-change="reviewDirty = $event"
      />
    </template>

    <UModal
      v-model:open="discardOpen"
      title="Ungespeicherte Bewertung verwerfen?"
      description="Deine noch nicht gespeicherten Änderungen an der aktuellen Korrektur gehen verloren."
    >
      <template #footer>
        <div class="flex w-full justify-end gap-2">
          <UButton color="neutral" variant="outline" @click="discardOpen = false">Weiter bearbeiten</UButton>
          <UButton color="primary" variant="solid" @click="confirmDiscard">Verwerfen</UButton>
        </div>
      </template>
    </UModal>
  </UCard>
</template>
