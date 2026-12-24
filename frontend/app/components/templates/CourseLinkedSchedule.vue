<script setup lang="ts">
import { onScopeDispose, ref, shallowRef, watch } from 'vue'
import Dialog from '~/components/ui/Dialog.vue'
import CourseSessionFields from '~/components/molecules/CourseSessionFields.vue'
import Button from '~/components/ui/Button.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { courseTime, courseTitle, type CourseDetail } from '~/lib/course-library'
import {
  inspectLinkedSchedule,
  planningFailure,
  runDraft,
  saveLinkedSchedule,
  scheduleChange,
  unconfirmed,
  type LinkedSchedule,
  type ScheduleChange,
  type SlotDraft,
} from '~/lib/course-planning'
import { invalidateQueryCache } from '~/lib/query-cache'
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
const ctx =
  client && session.value
    ? { client, session: session.value, permissions: permissions.value, signal }
    : undefined
const state = shallowRef<LinkedSchedule>()
const slots = ref<SlotDraft[]>([])
const review = shallowRef<ScheduleChange>()
const failure = ref('')
const busy = ref(false)
const uncertain = ref(false)
if (ctx)
  void inspectLinkedSchedule(ctx, props.run)
    .then((value) => {
      if (signal.aborted) return
      state.value = value
      slots.value = runDraft(value.run).slots
    })
    .catch((error) => {
      if (!signal.aborted) failure.value = planningFailure(error)
    })
else failure.value = 'Keine Berechtigung für diese Änderung.'
function adjust() {
  review.value = undefined
  failure.value = ''
}
async function submit() {
  if (!state.value || !ctx || busy.value) return
  failure.value = ''
  try {
    if (!review.value) {
      review.value = scheduleChange(state.value, slots.value)
      return
    }
    busy.value = true
    await saveLinkedSchedule(ctx, state.value, review.value)
    invalidateQueryCache('course-')
    invalidateQueryCache('agenda')
    if (!signal.aborted) emit('saved', [state.value.run.id])
  } catch (error) {
    if (signal.aborted) return
    failure.value = planningFailure(error)
    uncertain.value = !!review.value && failure.value === unconfirmed
  } finally {
    busy.value = false
  }
}
</script>
<template>
  <Dialog
    open
    class="max-h-[92dvh] w-[min(56rem,calc(100%-2rem))]"
    title="Kurstermine ändern"
    :description="courseTitle(run)"
    @update:open="!$event && !busy && emit('close')"
  >
    <div class="grid gap-4 text-sm">
      <p v-if="!state && !failure" role="status">Auftrag und Termine werden geprüft …</p>
      <p v-if="failure" class="text-danger" role="alert">{{ failure }}</p>
      <form v-if="state" class="grid gap-4" @submit.prevent="submit">
        <p class="wrap-anywhere">Änderungen gelten auch für den Auftrag „{{ state.run.jobs[0]?.title }}“.</p>
        <div v-if="review" class="space-y-3">
          <h3 class="font-semibold">Neue Termine · {{ state.run.time_zone || 'UTC' }}</h3>
          <ol class="divide-y">
            <li v-for="row in review.p_payload.sessions" :key="row.starts_at" class="py-2 tabular-nums">
              {{ courseTime(row.starts_at, state.run.time_zone) }} –
              {{ courseTime(row.ends_at, state.run.time_zone) }}
            </li>
          </ol>
          <Button variant="outline" :disabled="busy || uncertain" @click="adjust">Anpassen</Button>
        </div>
        <CourseSessionFields v-else v-model="slots" />
        <Button type="submit" :disabled="busy">{{
          busy
            ? 'Wird gespeichert …'
            : uncertain
              ? 'Gleichen Vorgang erneut prüfen'
              : review
                ? 'Termine verbindlich übernehmen'
                : 'Termine prüfen'
        }}</Button>
      </form>
      <Button variant="ghost" :disabled="busy" @click="emit('close')">Abbrechen</Button>
    </div>
  </Dialog>
</template>
