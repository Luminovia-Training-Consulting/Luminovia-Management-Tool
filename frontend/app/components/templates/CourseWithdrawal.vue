<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import { useRouter } from '#app'
import {
  cancelOwnCourseEnrolment,
  readWithdrawalWindow,
  type CourseWithdrawalWindow,
} from '~/lib/course-enrolments'
import { invalidateDomainQueries } from '~/lib/query-client'
import { portalCardClass } from '~/lib/tones'
import type { CourseWorkspace, WorkspaceContext } from '~/lib/course-workspace'
import { dateTime } from '../../../shared/courses/dates'

const props = defineProps<{
  ctx: WorkspaceContext
  room: CourseWorkspace
  zone: string
}>()

const router = useRouter()
const availability = shallowRef<CourseWithdrawalWindow | null>(null)
const loading = ref(false)
const loadError = ref(false)
const busy = ref(false)
const withdrawError = ref('')
const confirmOpen = ref(false)

const allowed = computed(() => props.room.access.learner && !props.room.ended)
const canWithdraw = computed(() =>
  Boolean(allowed.value && props.room.writable && availability.value?.can_withdraw),
)
const deadlineLabel = computed(() =>
  availability.value?.deadline_at ? dateTime(availability.value.deadline_at, 'de-DE', props.zone) : null,
)

async function loadWindow() {
  const scope = props.ctx
  if (!allowed.value || scope.signal.aborted) return
  loading.value = true
  loadError.value = false
  try {
    const window = await readWithdrawalWindow(scope, props.room.id)
    if (!scope.signal.aborted) availability.value = window
  } catch {
    if (!scope.signal.aborted) loadError.value = true
  } finally {
    if (!scope.signal.aborted) loading.value = false
  }
}

async function confirmWithdraw() {
  if (!canWithdraw.value || busy.value || props.ctx.signal.aborted) return
  busy.value = true
  withdrawError.value = ''
  try {
    await cancelOwnCourseEnrolment(props.ctx, props.room.id)
    if (props.ctx.signal.aborted) return
    confirmOpen.value = false
    invalidateDomainQueries(`course-detail:${props.room.id}`, 'course-list:', 'agenda', 'notifications')
    await router.replace('/lms')
  } catch {
    if (!props.ctx.signal.aborted) {
      withdrawError.value =
        'Die Abmeldung wurde nicht bestätigt. Prüfe, ob die Frist und deine Anmeldung noch gültig sind.'
      void loadWindow()
    }
  } finally {
    if (!props.ctx.signal.aborted) busy.value = false
  }
}

watch(
  [() => props.room.id, () => props.ctx.session.user.id, allowed],
  () => {
    void loadWindow()
  },
  { immediate: true },
)
</script>

<template>
  <UCard
    v-if="allowed && (loadError || deadlineLabel || canWithdraw)"
    :class="portalCardClass({ accent: 'slate' })"
    :ui="{ body: 'flex flex-wrap items-center justify-between gap-3 p-4 text-sm' }"
  >
    <div class="grid gap-1">
      <h3 class="font-display text-sm font-semibold">Kursabmeldung</h3>
      <p v-if="loadError" class="text-xs text-error">Die Abmeldefrist konnte nicht geladen werden.</p>
      <p v-else-if="deadlineLabel" class="text-xs text-muted">
        Abmeldung möglich bis {{ deadlineLabel }} ({{ zone }})
      </p>
      <p v-if="!loading && !loadError && !canWithdraw" class="text-xs text-muted">
        Eine Abmeldung ist zurzeit nicht möglich.
      </p>
    </div>
    <UButton
      v-if="canWithdraw"
      color="error"
      variant="outline"
      size="sm"
      icon="i-lucide-log-out"
      class="rounded-full"
      :disabled="busy"
      @click="
        () => {
          withdrawError = ''
          confirmOpen = true
        }
      "
    >
      Vom Kurs abmelden
    </UButton>

    <UModal
      v-model:open="confirmOpen"
      title="Vom Kurs abmelden"
      :description="`Möchtest du dich von „${room.title ?? 'diesem Kurs'}“ abmelden? Dein Zugang zu diesem Kurs endet, dein Konto bleibt bestehen.`"
      :dismissible="!busy"
    >
      <template #body>
        <UAlert v-if="withdrawError" color="error" variant="soft" role="alert" :description="withdrawError" />
      </template>
      <template #footer>
        <div class="flex w-full justify-end gap-2">
          <UButton color="neutral" variant="outline" :disabled="busy" @click="confirmOpen = false">
            Zurück
          </UButton>
          <UButton
            color="error"
            variant="solid"
            :loading="busy"
            :disabled="!canWithdraw || busy"
            @click="confirmWithdraw"
          >
            Bestätigen
          </UButton>
        </div>
      </template>
    </UModal>
  </UCard>
</template>
