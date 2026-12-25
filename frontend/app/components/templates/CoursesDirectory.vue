<script setup lang="ts">
import { useRoute, useRouter } from '#app'
import { computed, defineAsyncComponent, onScopeDispose, reactive, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
const CourseCatalogueExportDialog = defineAsyncComponent(
  () => import('~/components/templates/CourseCatalogueExportDialog.vue'),
)
const CourseCreator = defineAsyncComponent(() => import('~/components/templates/CourseCreator.vue'))
const CourseArchive = defineAsyncComponent(() => import('~/components/templates/CourseArchive.vue'))
const CoursePlanner = defineAsyncComponent(() => import('~/components/templates/CoursePlanner.vue'))
const CourseLinkedSchedule = defineAsyncComponent(
  () => import('~/components/templates/CourseLinkedSchedule.vue'),
)
import { useCourseRemoval } from '~/composables/useCourseRemoval'
import { usePortal } from '~/composables/usePortal'
import { useSessionRoles } from '~/composables/useSessionRoles'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseRemovalBanner from '~/components/molecules/CourseRemovalBanner.vue'
import CourseDirectoryPanel from '~/components/templates/CourseDirectoryPanel.vue'
const CourseDirectoryInspector = defineAsyncComponent(
  () => import('~/components/templates/CourseDirectoryInspector.vue'),
)
import { mayPlan } from '~/lib/course-planning'
import { hasAdminAccess } from '~/lib/navigation'
import { sessionRequest } from '~/lib/order-request'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useInstallation } from '~/composables/useInstallation'
import type { CourseDetail } from '~/lib/course-library'

const portal = usePortal()
const { session, permissions, authenticated } = usePortalAuth()
const route = useRoute()
const router = useRouter()
const { capabilities, state: installationState, refresh: refreshInstallation } = useInstallation()
const { roles, loaded: rolesLoaded } = useSessionRoles(() => !mayPlan(permissions.value))
const isCompany = computed(() => roles.value.includes('client'))
const isGuestOnly = computed(
  () =>
    rolesLoaded.value &&
    !hasAdminAccess(permissions.value) &&
    roles.value.includes('guest') &&
    !roles.value.some((role) =>
      ['admin', 'owner', 'management', 'client', 'lecturer', 'senior_lecturer', 'participant'].includes(role),
    ),
)
const isParticipantOnly = computed(
  () =>
    rolesLoaded.value &&
    !hasAdminAccess(permissions.value) &&
    roles.value.includes('participant') &&
    roles.value.every((role) => role === 'participant' || role === 'guest'),
)
const directory = computed<'pending' | 'learning' | 'courses' | 'denied'>(() => {
  if (!capabilities.value || !session.value) return 'pending'
  if (capabilities.value.academy) return 'learning'
  if (permissions.value.includes('courses.manage')) return 'courses'
  if (!rolesLoaded.value) return 'pending'
  if (isGuestOnly.value) return 'denied'
  if (isParticipantOnly.value) return capabilities.value.lms ? 'learning' : 'denied'
  return 'courses'
})
const actor = computed(() =>
  authenticated.value && directory.value === 'courses' ? session.value?.user.id : undefined,
)
const manageOrders = computed(() =>
  ['courses.manage', 'jobs.manage'].every((p) => permissions.value.includes(p)),
)
const selected = computed(() => (typeof route.query.run === 'string' ? route.query.run.toLowerCase() : ''))
const templateFilter = computed(() =>
  typeof route.query.template === 'string'
    ? (z.uuid().safeParse(route.query.template).data?.toLowerCase() ?? '')
    : '',
)
function clearTemplate() {
  const query = { ...route.query }
  delete query.template
  void router.replace({ query })
}
watch(
  [directory, selected],
  () => {
    if (directory.value === 'learning') {
      const rawSection = route.query.section
      const forwardedSection =
        rawSection === 'materials' ||
        rawSection === 'teaching' ||
        rawSection === 'assignments' ||
        rawSection === 'submissions' ||
        rawSection === 'lti'
          ? rawSection
          : undefined
      const forwardedAssignment =
        typeof route.query.assignment === 'string' && route.query.assignment
          ? route.query.assignment
          : undefined
      void router.replace({
        path: '/lms',
        query: {
          run: selected.value || undefined,
          creator: capabilities.value?.academy ? route.query.creator : undefined,
          startCreator: capabilities.value?.academy ? route.query.startCreator : undefined,
          section: forwardedSection,
          assignment: forwardedAssignment,
        },
      })
    }
  },
  { immediate: true },
)
const planning = shallowRef<{ mode: 'single' | 'series'; run?: CourseDetail }>()
const canPlan = computed(() => !!actor.value && mayPlan(permissions.value))
const canRemoveCourse = computed(() => Boolean(actor.value && (canPlan.value || isCompany.value)))
watch([actor, selected, canPlan], () => {
  planning.value = undefined
})
const dismissedId = ref('')
watch(selected, (id) => {
  if (id !== dismissedId.value) dismissedId.value = ''
})
const inspectorOpen = computed({
  get: () => !!selected.value && selected.value !== dismissedId.value && !planning.value,
  set(open) {
    if (!open) {
      dismissedId.value = selected.value
      const query = { ...route.query }
      delete query.run
      delete query.section
      if (query.view === 'course') delete query.view
      void router.replace({ query })
    }
  },
})
function select(id: string) {
  dismissedId.value = ''
  void router.replace({ query: { ...route.query, run: id, view: 'course', section: undefined } })
}

const moreOpen = ref(false)
// A creator deep link (?creator=… or ?startCreator=1) must find the creator mounted inside the collapsed actions.
watch(
  () => route.query.creator !== undefined || route.query.startCreator === '1',
  (active) => {
    if (active) moreOpen.value = true
  },
  { immediate: true },
)
const pendingQuickAction = shallowRef<{ id: string; kind: 'edit' | 'delete' }>()
const editRequestTick = ref(0)
const refreshTick = ref(0)
const course = shallowRef<CourseDetail>()
const duplicating = ref(false)
const duplicateNotice = ref('')
const duplicateError = ref('')
let duplicateAbort: AbortController | undefined
onScopeDispose(() => duplicateAbort?.abort())

const removal = reactive(
  useCourseRemoval(canRemoveCourse, course, (id) => {
    if (selected.value === id) inspectorOpen.value = false
    refreshTick.value++
  }),
)

watch(
  selected,
  (id) => {
    if (!id || course.value?.id !== id) course.value = undefined
    if (!id || pendingQuickAction.value?.id !== id) pendingQuickAction.value = undefined
  },
  { flush: 'sync' },
)
watch(inspectorOpen, (open) => {
  if (!open) pendingQuickAction.value = undefined
})
watch([course, () => removal.allowed, pendingQuickAction], ([loadedCourse, deleteAllowed, action]) => {
  if (!action || loadedCourse?.id !== action.id) return
  if (action.kind === 'edit') {
    pendingQuickAction.value = undefined
    if (canPlan.value) editRequestTick.value++
  } else if (action.kind === 'delete' && deleteAllowed) {
    pendingQuickAction.value = undefined
    void removal.review()
  }
})

function onQuickEdit(id: string) {
  if (!canPlan.value) return
  const normalizedId = id.toLowerCase()
  const alreadyOpen =
    inspectorOpen.value && selected.value === normalizedId && course.value?.id === normalizedId
  if (!alreadyOpen) {
    select(id)
    pendingQuickAction.value = { id: normalizedId, kind: 'edit' }
    return
  }
  editRequestTick.value++
}

function onQuickDelete(id: string) {
  const normalizedId = id.toLowerCase()
  const alreadyOpen =
    inspectorOpen.value && selected.value === normalizedId && course.value?.id === normalizedId
  if (!alreadyOpen) {
    select(id)
    pendingQuickAction.value = { id: normalizedId, kind: 'delete' }
    return
  }
  if (removal.allowed) {
    void removal.review()
  } else {
    pendingQuickAction.value = { id: normalizedId, kind: 'delete' }
  }
}

function refreshCourse() {
  refreshTick.value++
}
async function duplicateCourse(run: CourseDetail) {
  if (!portal || !session.value || !canPlan.value || duplicating.value) return
  duplicateAbort?.abort()
  const controller = new AbortController()
  duplicateAbort = controller
  duplicating.value = true
  duplicateNotice.value = ''
  duplicateError.value = ''
  try {
    const raw = await sessionRequest(
      portal,
      session.value,
      'duplicate_course_run',
      { p_id: run.id },
      controller.signal,
    )
    if (controller.signal.aborted) return
    const newId = z.uuid().parse(raw).toLowerCase()
    duplicateNotice.value = 'Durchführung als Entwurf dupliziert.'
    refreshTick.value++
    select(newId)
  } catch {
    if (!controller.signal.aborted) {
      duplicateError.value = 'Durchführung konnte nicht dupliziert werden.'
    }
  } finally {
    if (duplicateAbort === controller) {
      duplicateAbort = undefined
      duplicating.value = false
    }
  }
}
function saved(ids: string[]) {
  planning.value = undefined
  refreshTick.value++
  if (ids[0] && ids[0] !== selected.value) select(ids[0])
}
</script>

<template>
  <AsyncState
    v-if="directory !== 'courses'"
    :state="installationState !== 'ready' ? installationState : directory === 'denied' ? 'denied' : 'loading'"
    @retry="refreshInstallation"
  />
  <div v-else class="flex items-start gap-6">
    <CourseDirectoryPanel
      :actor="actor"
      :selected="selected"
      :can-plan="canPlan"
      :show-actions="canPlan || isCompany"
      :refresh-tick="refreshTick"
      :template-filter="templateFilter"
      @refresh="refreshCourse"
      @select="select"
      @quick-edit="onQuickEdit"
      @quick-delete="onQuickDelete"
      @clear-template="clearTemplate"
    >
      <template #removal>
        <div class="grid gap-2">
          <UAlert
            v-if="duplicateNotice"
            color="success"
            variant="soft"
            role="status"
            :description="duplicateNotice"
          />
          <UAlert
            v-if="duplicateError"
            color="error"
            variant="soft"
            role="alert"
            :description="duplicateError"
          />
          <CourseRemovalBanner
            :notice="removal.notice"
            :failure="removal.failure"
            :saving="removal.saving"
            :has-attempt="!!removal.attempt"
            :pending="removal.pending"
            @retry-access="removal.retry++"
            @retry-attempt="removal.execute()"
            @resume="removal.execute"
          />
        </div>
      </template>
      <template #actions>
        <UButton
          v-if="canPlan"
          color="primary"
          variant="solid"
          icon="i-lucide-plus"
          class="rounded-full btn-brand-gradient text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
          @click="planning = { mode: 'single' }"
        >
          Durchführung planen
        </UButton>
        <UButton
          v-if="canPlan"
          color="primary"
          variant="soft"
          size="sm"
          icon="i-lucide-layers"
          class="rounded-full"
          @click="planning = { mode: 'series' }"
        >
          Kursserie planen
        </UButton>
        <UButton
          v-if="canPlan || isCompany"
          to="/templates"
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
        >
          Kursvorlagen
        </UButton>
      </template>
      <template #export="{ rows }">
        <PortalDisclosure
          v-model:open="moreOpen"
          label="Weitere Aktionen"
          class="w-full"
          trigger-class="text-xs font-medium text-muted hover:text-default"
          content-class="flex flex-wrap gap-3 pt-2"
        >
          <template v-if="canPlan">
            <CourseCreator v-if="capabilities" :flags="capabilities" @created="refreshCourse" />
            <CourseArchive :rows="rows" @changed="refreshCourse" />
          </template>
          <CourseCatalogueExportDialog :actor="actor" />
          <UButton
            v-if="canPlan || isCompany"
            to="/courses/exchange"
            color="neutral"
            variant="outline"
            icon="i-lucide-file-json"
            class="rounded-full"
          >
            JSON-Import / Export
          </UButton>
        </PortalDisclosure>
      </template>
    </CourseDirectoryPanel>
    <CourseDirectoryInspector
      v-if="inspectorOpen || selected"
      v-model:open="inspectorOpen"
      v-model:acknowledged="removal.ack"
      v-model:confirmation="removal.confirmation"
      :actor="actor"
      :selected="selected"
      :manage-orders="manageOrders"
      :can-plan="canPlan"
      :can-remove="canRemoveCourse"
      :delete-loading="removal.loading"
      :edit-request-tick="editRequestTick"
      :refresh-tick="refreshTick"
      :reviewing="removal.reviewing"
      :allowed="removal.allowed"
      :saving="removal.saving"
      :duplicating="duplicating"
      :checking="removal.checking"
      :has-attempt="!!removal.attempt"
      :has-pending-selected="!!removal.pending?.some((op) => op.id === selected)"
      :plan="removal.plan"
      :failure="removal.failure"
      :preview-error="removal.previewError"
      @loaded="course = $event"
      @edit="planning = { mode: 'single', run: $event }"
      @duplicate="duplicateCourse"
      @refresh="refreshCourse"
      @cancel="removal.cancel"
      @confirm="removal.confirm"
      @review="removal.review"
    />
    <CourseLinkedSchedule
      v-if="canPlan && planning?.run?.jobs.length"
      :run="planning.run"
      @close="planning = undefined"
      @saved="saved"
    />
    <CoursePlanner
      v-else-if="canPlan && planning"
      v-bind="planning"
      @close="planning = undefined"
      @saved="saved"
    />
  </div>
</template>
