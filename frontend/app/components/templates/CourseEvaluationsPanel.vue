<script setup lang="ts">
import { useToast } from '#imports'
import { computed, onScopeDispose, reactive, ref, shallowRef, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  evaluationKey,
  evaluationKindLabels,
  evaluationRoleLabels,
  loadCourseEvaluationComments,
  loadCourseEvaluations,
  saveCourseEvaluation,
  type CourseEvaluations,
  type EvaluationCommentsPage,
  type EvaluationSummary,
  type EvaluationTarget,
} from '~/lib/course-evaluations'
import { portalCardClass } from '~/lib/tones'

const props = defineProps<{
  run: string
}>()

const client = usePortal()
const { session } = usePortalAuth()
const toast = useToast()

const data = shallowRef<CourseEvaluations | null>(null)
const state = ref<'loading' | 'ready' | 'denied' | 'unavailable'>('loading')
const busyKey = ref('')
const error = ref('')
const drafts = reactive<Record<string, { score: number; comment: string; version: number }>>({})
const commentsByKey = reactive<Record<string, EvaluationCommentsPage>>({})
let controller: AbortController | undefined

function resetController() {
  controller?.abort()
  controller = new AbortController()
  return controller.signal
}
onScopeDispose(() => controller?.abort())

function makeCtx(signal: AbortSignal) {
  if (!client || !session.value) return undefined
  return { client, session: session.value, signal }
}

function hydrateDrafts(result: CourseEvaluations) {
  const existing = new Map(result.mine.map((item) => [evaluationKey(item), item]))
  for (const target of result.targets) {
    const key = evaluationKey(target)
    const saved = existing.get(key)
    drafts[key] = {
      score: saved?.score ?? 5,
      comment: saved?.comment ?? '',
      version: saved?.version ?? 0,
    }
  }
}

async function load() {
  const signal = resetController()
  const ctx = makeCtx(signal)
  if (!ctx) {
    state.value = 'denied'
    return
  }
  state.value = 'loading'
  error.value = ''
  try {
    const result = await loadCourseEvaluations(ctx, props.run)
    if (signal.aborted) return
    data.value = result
    hydrateDrafts(result)
    state.value = 'ready'
  } catch {
    if (!signal.aborted) {
      error.value = 'Evaluationen konnten nicht geladen werden.'
      state.value = 'unavailable'
    }
  }
}

watch([() => props.run, () => session.value?.user.id], () => void load(), { immediate: true })

const draftFor = (target: EvaluationTarget) => {
  const key = evaluationKey(target)
  if (!drafts[key]) drafts[key] = { score: 5, comment: '', version: 0 }
  return drafts[key]!
}

const hasContent = computed(() =>
  Boolean(data.value && (data.value.targets.length || data.value.summaries.length)),
)

async function onSave(target: EvaluationTarget) {
  const key = evaluationKey(target)
  const draft = draftFor(target)
  if (busyKey.value || !data.value?.writable) return
  const signal = resetController()
  const ctx = makeCtx(signal)
  if (!ctx) return
  busyKey.value = key
  error.value = ''
  try {
    const saved = await saveCourseEvaluation(ctx, {
      runId: props.run,
      raterRole: target.rater_role,
      subjectKind: target.subject_kind,
      subjectId: target.subject_id,
      score: draft.score,
      comment: draft.comment,
      expectedVersion: draft.version,
    })
    if (signal.aborted) return
    draft.version = saved.version
    draft.score = saved.score
    draft.comment = saved.comment
    toast.add({ title: 'Evaluation gespeichert.', color: 'success' })
    await load()
  } catch {
    if (!signal.aborted) {
      error.value = 'Bewertung konnte nicht gespeichert werden. Bitte später erneut versuchen.'
      toast.add({ title: 'Fehler beim Speichern', description: error.value, color: 'error' })
    }
  } finally {
    if (!signal.aborted) busyKey.value = ''
  }
}

async function onLoadComments(summary: EvaluationSummary, append = false) {
  const key = evaluationKey(summary)
  const signal = resetController()
  const ctx = makeCtx(signal)
  if (!ctx) return
  busyKey.value = `comments:${key}`
  error.value = ''
  try {
    const after = append ? (commentsByKey[key]?.next ?? null) : null
    const page = await loadCourseEvaluationComments(ctx, {
      runId: props.run,
      raterRole: summary.rater_role,
      subjectKind: summary.subject_kind,
      subjectId: summary.subject_id,
      after,
    })
    if (signal.aborted) return
    commentsByKey[key] = append
      ? { items: [...(commentsByKey[key]?.items ?? []), ...page.items], next: page.next }
      : page
  } catch {
    if (!signal.aborted) {
      error.value = 'Kommentare konnten nicht geladen werden.'
    }
  } finally {
    if (!signal.aborted) busyKey.value = ''
  }
}
</script>
<template>
  <UCard :class="[portalCardClass({ accent: 'peach' }), 'min-w-0']" :ui="{ body: 'grid gap-4 p-4' }">
    <h3 class="font-display flex items-center gap-2 font-semibold">
      <UIcon name="i-lucide-message-square-heart" class="size-4 text-tone" aria-hidden="true" />
      Kurs-Evaluationen
    </h3>
    <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />
    <AsyncState v-if="state === 'loading' && !data" state="loading" variant="rows" :count="3" />
    <AsyncState v-else-if="state === 'denied'" state="denied" />
    <AsyncState v-else-if="state === 'unavailable' && !data" state="unavailable" @retry="load()" />
    <template v-else-if="data">
      <UAlert
        v-if="!data.completed"
        color="info"
        variant="soft"
        role="status"
        description="Evaluationen werden nach Abschluss des letzten Kurstermins freigeschaltet."
      />
      <AsyncState v-else-if="!hasContent" state="empty" message="Noch keine Evaluationen vorhanden." />
      <template v-else>
        <div v-if="data.targets.length" class="grid gap-3">
          <h4 class="text-sm font-semibold">Eigene Bewertungen</h4>
          <div
            v-for="target in data.targets"
            :key="evaluationKey(target)"
            class="grid gap-2 rounded-xl border border-default bg-elevated p-3"
          >
            <div class="flex flex-wrap items-center justify-between gap-2">
              <span class="text-sm font-medium">{{
                target.label || evaluationKindLabels[target.subject_kind]
              }}</span>
              <div class="flex items-center gap-1.5">
                <UBadge color="neutral" variant="outline">
                  {{ evaluationKindLabels[target.subject_kind] }}
                </UBadge>
                <UBadge v-if="draftFor(target).version > 0" color="success" variant="subtle">
                  Gespeichert
                </UBadge>
              </div>
            </div>
            <div class="flex flex-wrap items-center gap-1" role="group" aria-label="Bewertung von 1 bis 5">
              <UButton
                v-for="score in [1, 2, 3, 4, 5]"
                :key="score"
                size="xs"
                :color="draftFor(target).score === score ? 'primary' : 'neutral'"
                :variant="draftFor(target).score === score ? 'solid' : 'outline'"
                icon="i-lucide-star"
                :disabled="!data.writable || busyKey === evaluationKey(target)"
                @click="draftFor(target).score = score"
              >
                {{ score }}
              </UButton>
            </div>
            <UTextarea
              v-model="draftFor(target).comment"
              :rows="2"
              maxlength="2000"
              placeholder="Optionaler Kommentar …"
              class="w-full"
              :disabled="!data.writable || busyKey === evaluationKey(target)"
            />
            <div class="flex justify-end">
              <UButton
                size="sm"
                color="primary"
                variant="soft"
                :loading="busyKey === evaluationKey(target)"
                :disabled="!data.writable"
                @click="onSave(target)"
              >
                Bewertung speichern
              </UButton>
            </div>
          </div>
        </div>

        <div v-if="data.summaries.length" class="grid gap-3">
          <h4 class="text-sm font-semibold">Zusammenfassungen</h4>
          <div
            v-for="summary in data.summaries"
            :key="evaluationKey(summary)"
            class="grid gap-2 rounded-xl border border-default bg-elevated p-3 text-sm"
          >
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="grid gap-0.5">
                <span class="font-medium">{{
                  summary.label || evaluationKindLabels[summary.subject_kind]
                }}</span>
                <span class="text-xs text-muted">
                  {{ evaluationRoleLabels[summary.rater_role] }} →
                  {{ evaluationKindLabels[summary.subject_kind] }}
                </span>
              </div>
              <UBadge color="primary" variant="subtle" class="tabular-nums">
                Ø {{ summary.average.toFixed(2) }} ({{ summary.count }})
              </UBadge>
            </div>
            <div v-if="summary.can_read_comments" class="grid gap-2">
              <UButton
                v-if="!commentsByKey[evaluationKey(summary)]"
                size="xs"
                color="neutral"
                variant="outline"
                class="justify-self-start"
                :loading="busyKey === `comments:${evaluationKey(summary)}`"
                @click="onLoadComments(summary)"
              >
                Kommentare anzeigen
              </UButton>
              <template v-else>
                <p v-if="!commentsByKey[evaluationKey(summary)]!.items.length" class="text-xs text-muted">
                  Keine Kommentare vorhanden.
                </p>
                <ul v-else class="grid gap-1.5 text-xs">
                  <li
                    v-for="item in commentsByKey[evaluationKey(summary)]!.items"
                    :key="item.id"
                    class="rounded-lg border border-default p-2"
                  >
                    <span class="font-medium tabular-nums">{{ item.score }}/5:</span>
                    {{ item.comment || 'Kein Kommentar' }}
                  </li>
                </ul>
                <UButton
                  v-if="commentsByKey[evaluationKey(summary)]!.next"
                  size="xs"
                  color="neutral"
                  variant="outline"
                  class="justify-self-start"
                  :loading="busyKey === `comments:${evaluationKey(summary)}`"
                  @click="onLoadComments(summary, true)"
                >
                  Weitere Kommentare laden
                </UButton>
              </template>
            </div>
          </div>
        </div>
      </template>
    </template>
  </UCard>
</template>
