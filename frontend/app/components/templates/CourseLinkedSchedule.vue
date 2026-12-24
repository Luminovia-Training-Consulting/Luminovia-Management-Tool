<script setup lang="ts">
import { onScopeDispose, ref, shallowRef, watch } from 'vue'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import CourseSessionFields from '~/components/molecules/CourseSessionFields.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { courseTime, courseTitle, type CourseDetail } from '~/lib/course-library'
import {
  inspectLinkedSchedule,
  isConflictError,
  planningFailure,
  runDraft,
  saveLinkedSchedule,
  scheduleChange,
  unconfirmed,
  type LinkedSchedule,
  type ScheduleChange,
  type SlotDraft,
} from '~/lib/course-planning'
import { invalidateDomainQueries } from '~/lib/query-client'

const props = defineProps<{ run: CourseDetail }>()
const emit = defineEmits<{ close: []; saved: [ids: string[]] }>()
const client = usePortal()
const { session, permissions } = usePortalAuth()
const controller = new AbortController()
const { signal } = controller
onScopeDispose(() => controller.abort())
watch([() => session.value?.user.id, () => permissions.value.join(',')], () => {
  controller.abort()
  emit('close')
})

function currentCtx() {
  if (!client || !session.value) return undefined
  return { client, session: session.value, permissions: permissions.value, signal }
}

const state = shallowRef<LinkedSchedule>()
const slots = ref<SlotDraft[]>([])
const reason = ref('')
const review = shallowRef<ScheduleChange>()
const failure = ref('')
const notice = ref('')
const busy = ref(false)
const loading = ref(false)
const uncertain = ref(false)
let reloadedOnConflict = false

async function loadState(preserveEdits = false) {
  const ctx = currentCtx()
  if (!ctx) {
    failure.value = 'Keine Berechtigung für diese Änderung.'
    return
  }
  loading.value = true
  if (!preserveEdits) failure.value = ''
  try {
    const value = await inspectLinkedSchedule(ctx, props.run)
    if (signal.aborted) return
    state.value = value
    if (!preserveEdits) {
      slots.value = runDraft(value.run).slots
      reason.value = ''
    }
    review.value = undefined
  } catch (error) {
    if (!signal.aborted) failure.value = planningFailure(error)
  } finally {
    if (!signal.aborted) loading.value = false
  }
}

void loadState(false)

function adjust() {
  review.value = undefined
  failure.value = ''
  notice.value = ''
}

async function submit() {
  const ctx = currentCtx()
  if (!state.value || !ctx || busy.value || loading.value) return
  failure.value = ''
  notice.value = ''
  try {
    if (!review.value) {
      review.value = scheduleChange(state.value, slots.value, reason.value)
      return
    }
    busy.value = true
    await saveLinkedSchedule(ctx, state.value, review.value)
    invalidateDomainQueries(
      `course-detail:${state.value.run.id}`,
      'course-list:',
      'course-facets',
      'course-readiness-batch:',
      `course-job-detail:${state.value.job}`,
      'agenda',
      'orders:',
      'dashboard',
    )
    if (!signal.aborted) emit('saved', [state.value.run.id])
  } catch (error) {
    if (signal.aborted) return
    if (review.value && isConflictError(error) && !reloadedOnConflict) {
      reloadedOnConflict = true
      await loadState(true)
      if (!signal.aborted && !failure.value) {
        notice.value =
          'Der Auftrag wurde zwischenzeitlich geändert. Der aktuelle Stand wurde automatisch geladen – bitte deine Termine erneut prüfen und speichern.'
      }
      return
    }
    failure.value = planningFailure(error)
    uncertain.value = !!review.value && failure.value === unconfirmed
  } finally {
    if (!signal.aborted) busy.value = false
  }
}
</script>
<template>
  <UModal
    open
    title="Kurstermine ändern"
    :description="courseTitle(run)"
    :dismissible="!busy"
    :ui="{
      content: 'max-h-[92dvh] w-[min(56rem,calc(100%-2rem))] max-w-none',
      body: 'min-h-0 flex-1 overflow-y-auto p-5',
    }"
    @update:open="!$event && !busy && emit('close')"
  >
    <template #body>
      <div class="grid gap-4 text-sm">
        <p v-if="loading && !state" role="status">Auftrag und Termine werden geprüft …</p>
        <UAlert v-if="notice" color="warning" variant="subtle" role="status" :description="notice" />
        <UAlert
          v-if="failure"
          color="error"
          variant="subtle"
          role="alert"
          orientation="horizontal"
          :description="failure"
        >
          <template v-if="!state" #actions>
            <UButton
              color="neutral"
              variant="outline"
              size="sm"
              :disabled="loading"
              @click="loadState(false)"
            >
              Neu laden
            </UButton>
          </template>
        </UAlert>
        <form v-if="state" class="grid gap-4" @submit.prevent="submit">
          <p class="wrap-anywhere">
            Änderungen gelten auch für den Auftrag „{{ state.run.jobs[0]?.title }}“.
          </p>
          <UAlert
            v-if="state.mode === 'direct_edit'"
            color="info"
            variant="subtle"
            description="Dieser Auftrag nutzt die Direktbearbeitung (z. B. besetzter Auftrag oder vorherige Historie). Bitte eine Begründung für die Terminänderung angeben."
          />
          <div v-if="review" class="space-y-3">
            <h3 class="font-semibold">Neue Termine · {{ state.run.time_zone || 'UTC' }}</h3>
            <ol class="divide-y">
              <li v-for="row in review.p_payload.sessions" :key="row.starts_at" class="py-2 tabular-nums">
                {{ courseTime(row.starts_at, state.run.time_zone) }} –
                {{ courseTime(row.ends_at, state.run.time_zone) }}
              </li>
            </ol>
            <p
              v-if="state.reasonRequired && review.p_reason"
              class="text-xs text-muted-foreground wrap-anywhere"
            >
              Begründung: {{ review.p_reason }}
            </p>
            <UButton
              type="button"
              color="neutral"
              variant="outline"
              :disabled="busy || uncertain"
              @click="adjust"
            >
              Anpassen
            </UButton>
          </div>
          <template v-else>
            <CourseSessionFields v-model="slots" />
            <FieldLabel v-if="state.reasonRequired" label="Begründung (mind. 5 Zeichen)">
              <UTextarea
                :model-value="reason"
                :rows="3"
                minlength="5"
                maxlength="2000"
                required
                placeholder="Grund für die Terminänderung angeben …"
                :disabled="busy || loading"
                class="w-full"
                @update:model-value="reason = String($event ?? '')"
              />
            </FieldLabel>
          </template>
          <UButton type="submit" color="primary" variant="solid" :disabled="busy || loading">
            {{
              busy
                ? 'Wird gespeichert …'
                : uncertain
                  ? 'Gleichen Vorgang erneut prüfen'
                  : review
                    ? 'Termine verbindlich übernehmen'
                    : 'Termine prüfen'
            }}
          </UButton>
        </form>
        <UButton color="neutral" variant="ghost" :disabled="busy" @click="emit('close')">Abbrechen</UButton>
      </div>
    </template>
  </UModal>
</template>
