<script setup lang="ts">
import { ref, watch, toRef } from 'vue'
import { useRuntimeConfig } from '#app'
import { useInstallation } from '~/composables/useInstallation'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { usePortal } from '~/composables/usePortal'
import { useScopedRead } from '~/composables/useScopedRead'
import { downloadCourseResource, downloadDocument } from '~/lib/document-download'
import {
  changePreparation,
  invalidateDashboardCache,
  readTeachingDay,
  type Lesson,
  type PreparationId,
} from '~/lib/dashboard'
import { accessDenied, type ScopedRpc } from '~/lib/scoped-rpc'
import { commandFailure } from '~/lib/review-command'
import TeachingSchedule from '~/components/organisms/TeachingSchedule.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ request: ScopedRpc }>()
const request = toRef(props, 'request')
const {
  value: day,
  state,
  reload,
} = useScopedRead(request, () => 'day', readTeachingDay, 60000, { cacheKey: 'dashboard:teaching-day' })
const { capabilities } = useInstallation()
const client = usePortal()
const { session } = usePortalAuth()
const config = useRuntimeConfig().public
const saving = ref(false)
const getting = ref(false)
const problem = ref('')
const transfer = ref('')
let controller: AbortController
watch(
  request,
  (_, __, cleanup) => {
    const active = new AbortController()
    controller = active
    transfer.value = problem.value = ''
    saving.value = getting.value = false
    cleanup(() => active.abort())
  },
  { immediate: true, flush: 'sync' },
)
function failClosed() {
  day.value = undefined
  state.value = 'denied'
  controller.abort()
}
async function update(lesson: Lesson, item: PreparationId, done: boolean) {
  const current = day.value,
    rpc = request.value
  if (!current || saving.value || problem.value) return
  saving.value = true
  try {
    const fresh = await changePreparation(rpc, current, lesson, item, done)
    if (session.value?.user.id) invalidateDashboardCache(session.value.user.id, 'teaching-day')
    if (rpc === request.value && day.value) {
      if (day.value === current) day.value = fresh
      else reload()
    }
  } catch (reason) {
    if (rpc !== request.value) return
    if (accessDenied(reason)) return failClosed()
    problem.value =
      commandFailure(reason).key === 'conflict'
        ? 'Die Vorbereitung wurde zwischenzeitlich geändert. Bitte neu laden.'
        : 'Die Änderung konnte nicht bestätigt werden. Lade den Stand vor dem nächsten Versuch neu.'
  } finally {
    if (rpc === request.value) saving.value = false
  }
}
function retry() {
  problem.value = ''
  reload()
}
async function download(lesson: Lesson, kind: 'document' | 'resource', id: string) {
  if (!client || !session.value || getting.value || !day.value?.sessions.includes(lesson)) return
  const { signal } = controller
  const context = { config, session: session.value, client, signal }
  getting.value = true
  transfer.value = ''
  try {
    if (kind === 'resource') {
      const resource = lesson.course_resources.find((r) => r.id === id)
      if (resource)
        await downloadCourseResource({
          ...context,
          resourceId: id,
          sha256: resource.sha256,
          name: resource.name,
        })
    } else if (lesson.documents.some((d) => d.id === id))
      await downloadDocument({ ...context, documentId: id })
  } catch (reason) {
    if (signal.aborted) return
    transfer.value = accessDenied(reason)
      ? 'Kein Zugriff auf diese Datei.'
      : 'Download abgebrochen. Prüfe die Freigabe und die aktuelle Dateiversion im Auftrag.'
  } finally {
    if (!signal.aborted) getting.value = false
  }
}
</script>
<template>
  <TeachingSchedule
    v-if="day"
    :day="day"
    :lms="Boolean(capabilities?.lms)"
    :disabled="saving || !!problem"
    :downloading="getting"
    @change="update"
    @download="download"
  >
    <div v-if="problem" role="alert" class="flex flex-wrap items-center gap-3 text-sm text-danger">
      {{ problem
      }}<UButton type="button" color="neutral" variant="outline" size="sm" @click="retry"
        >Vorbereitung neu laden</UButton
      >
    </div>
    <p v-if="transfer" role="alert" class="text-sm text-danger">{{ transfer }}</p>
  </TeachingSchedule>
  <AsyncState v-else :state="state" @retry="reload" />
</template>
