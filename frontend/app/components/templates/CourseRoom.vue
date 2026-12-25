<script setup lang="ts">
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import { portalCardClass } from '~/lib/tones'
import { useRoute, useRuntimeConfig } from '#app'
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import type { Installation } from '~/lib/installation'
import AsyncState from '~/components/molecules/AsyncState.vue'
const CourseAssignments = defineAsyncComponent(() => import('./CourseAssignments.vue'))
const CourseExamsSection = defineAsyncComponent(() => import('./CourseExamsSection.vue'))
const CourseEnrolments = defineAsyncComponent(() => import('./CourseEnrolments.vue'))
const CourseLtiTools = defineAsyncComponent(() => import('./CourseLtiTools.vue'))
const CourseSubmissions = defineAsyncComponent(() => import('./CourseSubmissions.vue'))
const CourseRoomTeaching = defineAsyncComponent(() => import('./CourseRoomTeaching.vue'))
const CourseRoomMaterials = defineAsyncComponent(() => import('./CourseRoomMaterials.vue'))
const CoursePeerFeedback = defineAsyncComponent(() => import('./CoursePeerFeedback.vue'))
import { z } from 'zod'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { courseFailure, type CourseFailure } from '~/lib/course-library'
import {
  readWorkspace,
  changeClassroom,
  downloadMaterial,
  type ClassroomChange,
  type CourseWorkspace,
  type WorkspaceContext,
} from '~/lib/course-workspace'

const props = defineProps<{
  run: string
  company: boolean
  teaching: boolean
  zone: string | null
  standalone?: boolean
  installation?: Installation
  section?: 'teaching' | 'materials' | 'assignments' | 'submissions' | 'exams' | 'enrolments' | 'lti'
}>()
const route = useRoute()
const hasAssignmentLink = computed(() => Boolean(route.query.assignment))
const locked = ref(false)
const client = usePortal()
const { session, permissions } = usePortalAuth()
const config = useRuntimeConfig().public
let ctx: WorkspaceContext | undefined
const workspace = shallowRef<CourseWorkspace | null>()
const state = ref<CourseFailure | 'loading'>('loading')
const busy = ref(false)
const retry = ref(0)
const notice = ref('')
const error = ref('')

watch(
  [() => props.run, () => session.value?.user.id, () => permissions.value.join(','), retry],
  (next, old, cleanup) => {
    const controller = new AbortController()
    cleanup(() => controller.abort())
    const scopeChanged = !old || old[0] !== next[0] || old[1] !== next[1] || old[2] !== next[2]
    const keepCurrent = !scopeChanged && workspace.value !== undefined
    ctx = undefined
    error.value = ''
    if (scopeChanged) {
      workspace.value = undefined
      notice.value = ''
      state.value = 'loading'
    }
    busy.value = false
    locked.value = false
    if (!client || !session.value) {
      workspace.value = undefined
      state.value = 'denied'
      return
    }
    const signal = controller.signal
    ctx = { client, session: session.value, run: props.run, config, signal, installation: props.installation }
    void readWorkspace(ctx)
      .then((data) => {
        if (!signal.aborted) workspace.value = data
      })
      .catch((err) => {
        if (signal.aborted) return
        const failure = err instanceof Error && err.message === 'denied' ? 'denied' : courseFailure(err)
        if (failure === 'denied' || !keepCurrent) {
          workspace.value = undefined
          state.value = failure
        } else {
          error.value = 'Aktualisierung fehlgeschlagen. Der bisherige Stand bleibt sichtbar.'
        }
      })
  },
  { immediate: true, flush: 'sync' },
)

function refresh() {
  notice.value = ''
  retry.value++
}

async function teach(action: ClassroomChange) {
  const scope = ctx
  const current = workspace.value
  if (!scope || !current || busy.value || locked.value || !props.teaching) return
  busy.value = true
  notice.value = error.value = ''
  try {
    await changeClassroom(scope, current, action)
    if (scope.signal.aborted) return
    notice.value = 'Änderung gespeichert.'
    retry.value++
  } catch (err) {
    if (scope.signal.aborted) return
    const code = typeof err === 'object' && err && 'code' in err ? err.code : undefined
    if (err instanceof Error && err.message === 'invalid_url')
      error.value = 'Bitte eine gültige HTTPS-Adresse ohne eingebettete Zugangsdaten eingeben.'
    else if (code === '22023' || code === 'PT400') error.value = 'Bitte Eingaben und Termin prüfen.'
    else {
      locked.value = true
      error.value =
        courseFailure(err) === 'denied'
          ? 'Keine Berechtigung für diese Änderung.'
          : code === 'PT409' || code === '40001'
            ? 'Der Kurs wurde geändert. Bitte neu laden.'
            : err instanceof z.ZodError
              ? 'Die Antwort konnte nicht bestätigt werden. Bitte neu laden.'
              : 'Änderung nicht bestätigt. Bitte den aktuellen Stand neu laden.'
    }
  } finally {
    if (!scope.signal.aborted) busy.value = false
  }
}

async function download(id: string) {
  const scope = ctx
  const current = workspace.value
  if (!scope || !current || busy.value) return
  busy.value = true
  error.value = notice.value = ''
  try {
    await downloadMaterial(scope, current, id)
  } catch (err) {
    if (scope.signal.aborted) return
    error.value =
      courseFailure(err) === 'denied'
        ? 'Keine Berechtigung für diese Aktion.'
        : 'Die Datei konnte nicht sicher heruntergeladen werden.'
  } finally {
    if (!scope.signal.aborted) busy.value = false
  }
}
</script>
<template>
  <div class="grid min-w-0 gap-4 text-sm">
    <UCard
      v-if="standalone && workspace?.title"
      :class="[portalCardClass({ accent: 'blue', surface: 'hero' }), 'min-w-0 rounded-3xl']"
      :ui="{ body: 'grid min-w-0 gap-3 p-5 sm:p-6' }"
    >
      <div class="flex flex-wrap items-start justify-between gap-2">
        <h2 class="font-display text-2xl leading-tight font-semibold tracking-tight wrap-anywhere">
          {{ workspace.title }}
        </h2>
        <div class="flex flex-wrap gap-2">
          <UBadge :color="workspace.lms ? 'success' : 'neutral'" :variant="workspace.lms ? 'subtle' : 'soft'">
            {{ workspace.lms ? 'LMS aktiv' : 'Basis' }}
          </UBadge>
          <UBadge v-if="!workspace.writable" color="warning" variant="subtle">Lesemodus</UBadge>
          <UBadge v-if="workspace.completion" color="success" variant="subtle">Abgeschlossen</UBadge>
          <UBadge v-if="zone ?? workspace.zone" color="neutral" variant="outline">{{
            zone ?? workspace.zone
          }}</UBadge>
        </div>
      </div>
      <PortalDisclosure
        v-if="workspace.description || workspace.syllabus"
        class="wrap-anywhere"
        trigger-class="font-semibold"
        label="Kursinhalte"
      >
        <p v-if="workspace.description" class="whitespace-pre-wrap">{{ workspace.description }}</p>
        <p v-if="workspace.syllabus" class="whitespace-pre-wrap">{{ workspace.syllabus }}</p>
      </PortalDisclosure>
    </UCard>
    <UAlert v-if="notice" color="success" variant="subtle" role="status" :description="notice" />
    <AsyncState v-if="workspace === undefined" :state="state" @retry="retry++" />
    <UAlert
      v-else-if="workspace === null"
      color="info"
      variant="subtle"
      description="Das LMS ist für diese Installation deaktiviert. Kursdaten, Termine und Aufträge bleiben verfügbar."
    />
    <template v-else-if="section === 'lti'">
      <UAlert
        v-if="!workspace.lms"
        color="info"
        variant="subtle"
        description="Das LMS ist für diesen Kurs deaktiviert. Externe Lernwerkzeuge sind nicht verfügbar."
      />
      <UCard v-else :class="[portalCardClass({ accent: 'lilac' }), 'min-w-0']">
        <CourseLtiTools :run="run" :read-only="!workspace.writable" />
      </UCard>
    </template>
    <template v-else-if="section === 'assignments'">
      <UAlert
        v-if="!workspace.lms"
        color="info"
        variant="subtle"
        description="Das LMS ist für diesen Kurs deaktiviert. Aufgaben sind nicht verfügbar."
      />
      <UAlert
        v-else-if="
          !(
            workspace.access.staff ||
            workspace.access.learner ||
            (!workspace.academy && workspace.access.client)
          )
        "
        color="warning"
        variant="subtle"
        description="Kein Zugriff auf die Kursaufgaben."
      />
      <template v-else-if="ctx">
        <CourseAssignments
          :ctx="ctx"
          :room="workspace"
          :zone="zone ?? workspace.zone ?? 'Europe/Berlin'"
          :disabled="busy || locked"
        />
        <CourseSubmissions
          v-if="hasAssignmentLink"
          :ctx="ctx"
          :room="workspace"
          :zone="zone ?? workspace.zone ?? null"
          :disabled="busy || locked"
          eager
        />
      </template>
    </template>
    <template v-else-if="section === 'submissions'">
      <UAlert
        v-if="!workspace.lms"
        color="info"
        variant="subtle"
        description="Das LMS ist für diesen Kurs deaktiviert. Abgaben sind nicht verfügbar."
      />
      <UAlert
        v-else-if="
          !(
            workspace.access.staff ||
            workspace.access.learner ||
            (!workspace.academy && workspace.access.client)
          )
        "
        color="warning"
        variant="subtle"
        description="Kein Zugriff auf die Kursabgaben."
      />
      <CourseSubmissions
        v-else-if="ctx"
        :ctx="ctx"
        :room="workspace"
        :zone="zone ?? workspace.zone ?? null"
        :disabled="busy || locked"
      />
    </template>
    <template v-else-if="section === 'exams'">
      <UAlert
        v-if="!workspace.lms"
        color="info"
        variant="subtle"
        description="Das LMS ist für diesen Kurs deaktiviert. Prüfungen sind nicht verfügbar."
      />
      <UAlert
        v-else-if="
          !(
            workspace.access.staff ||
            workspace.access.learner ||
            workspace.access.client ||
            workspace.exams?.can_edit
          )
        "
        color="warning"
        variant="subtle"
        description="Kein Zugriff auf die Kursprüfungen."
      />
      <CourseExamsSection
        v-else-if="ctx"
        :ctx="ctx"
        :room="workspace"
        :zone="zone ?? workspace.zone ?? 'Europe/Berlin'"
        :disabled="busy || locked"
        @reload="refresh"
      />
    </template>
    <template v-else-if="section === 'enrolments'">
      <UAlert
        v-if="!workspace.lms"
        color="info"
        variant="subtle"
        description="Das LMS ist für diesen Kurs deaktiviert. Teilnehmenden-Verwaltung ist nicht verfügbar."
      />
      <CourseEnrolments
        v-else-if="ctx && (workspace.access.manager || workspace.access.client)"
        :ctx="ctx"
        :room="workspace"
        :disabled="busy || locked"
        @reload="refresh"
      />
      <UAlert
        v-else
        color="warning"
        variant="subtle"
        description="Kein Zugriff auf die Verwaltung der Kursanmeldungen."
      />
    </template>
    <CourseRoomTeaching
      v-else-if="teaching"
      :ctx="ctx"
      :workspace="workspace"
      :run="run"
      :zone="zone"
      :permissions="permissions"
      :section="section"
      :busy="busy"
      :locked="locked"
      :error="error"
      :eager-coursework="hasAssignmentLink"
      @teach="teach"
      @download="download"
      @refresh="refresh"
    />
    <CourseRoomMaterials
      v-else
      v-model:busy="busy"
      v-model:error="error"
      v-model:notice="notice"
      :ctx="ctx"
      :workspace="workspace"
      :company="company"
      @download="download"
      @refresh="refresh"
      @reload="retry++"
    />
    <CoursePeerFeedback
      v-if="
        workspace &&
        workspace.lms &&
        ctx &&
        (workspace.access.staff || workspace.access.learner) &&
        (!section || section === 'teaching' || section === 'assignments' || section === 'submissions')
      "
      :key="`${run}:${session?.user.id ?? ''}`"
      :ctx="ctx"
      :course="run"
      :staff="workspace.access.staff"
    />
  </div>
</template>
