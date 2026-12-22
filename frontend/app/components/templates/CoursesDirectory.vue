<script setup lang="ts">
import CourseCreator from '~/components/templates/CourseCreator.vue'
import CourseArchive from '~/components/templates/CourseArchive.vue'
import CourseCatalogueExportDialog from '~/components/templates/CourseCatalogueExportDialog.vue'
import { useRoute, useRouter } from '#app'
import { computed, reactive, ref, shallowRef, watch } from 'vue'
import { useCourseRemoval } from '~/composables/useCourseRemoval'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseRemovalBanner from '~/components/molecules/CourseRemovalBanner.vue'
import CourseDirectoryPanel from '~/components/templates/CourseDirectoryPanel.vue'
import CourseDirectoryInspector from '~/components/templates/CourseDirectoryInspector.vue'
import CoursePlanner from '~/components/templates/CoursePlanner.vue'
import CourseLinkedSchedule from '~/components/templates/CourseLinkedSchedule.vue'
import { mayPlan } from '~/lib/course-planning'
import Button from '~/components/ui/Button.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useInstallation } from '~/composables/useInstallation'
import { readProfileRoles } from '~/lib/profile'
import type { CourseDetail } from '~/lib/course-library'

const portal = usePortal()
const { session, permissions, authenticated } = usePortalAuth()
const route = useRoute()
const router = useRouter()
const { capabilities, state: installationState, refresh: refreshInstallation } = useInstallation()
const directory = ref<'pending' | 'learning' | 'courses' | 'denied'>('pending')
const isCompany = ref(false)
watch(
  [() => session.value?.access_token, () => capabilities.value?.academy, () => permissions.value.join(',')],
  (_, __, cleanup) => {
    const controller = new AbortController()
    cleanup(() => controller.abort())
    directory.value = 'pending'
    isCompany.value = false
    if (!capabilities.value || !portal || !session.value) return
    if (capabilities.value.academy) {
      directory.value = 'learning'
      return
    }
    if (permissions.value.includes('courses.manage') || !capabilities.value.lms) {
      directory.value = 'courses'
      return
    }
    void readProfileRoles(portal, session.value, controller.signal)
      .then((roles) => {
        if (controller.signal.aborted) return
        isCompany.value = roles.includes('client')
        directory.value =
          roles.includes('participant') && roles.every((role) => role === 'participant' || role === 'guest')
            ? 'learning'
            : 'courses'
      })
      .catch(() => {
        if (!controller.signal.aborted) directory.value = 'courses'
      })
  },
  { immediate: true, flush: 'sync' },
)
const actor = computed(() =>
  authenticated.value && directory.value === 'courses' ? session.value?.user.id : undefined,
)
const manageOrders = computed(() =>
  ['courses.manage', 'jobs.manage'].every((p) => permissions.value.includes(p)),
)
const selected = computed(() => (typeof route.query.run === 'string' ? route.query.run.toLowerCase() : ''))
watch(
  [directory, selected],
  () => {
    if (directory.value === 'learning')
      void router.replace({
        path: '/lms',
        query: {
          run: selected.value || undefined,
          creator: capabilities.value?.academy ? route.query.creator : undefined,
          startCreator: capabilities.value?.academy ? route.query.startCreator : undefined,
          section: route.query.section === 'materials' ? 'materials' : undefined,
        },
      })
  },
  { immediate: true },
)
const planning = shallowRef<{ mode: 'single' | 'series'; run?: CourseDetail }>()
const canPlan = computed(() => !!actor.value && mayPlan(permissions.value))
watch([actor, selected, canPlan], () => {
  planning.value = undefined
})
const inspectorOpen = computed({
  get: () => !!selected.value && !planning.value,
  set(open) {
    if (!open) {
      const query = { ...route.query }
      delete query.run
      delete query.section
      if (query.view === 'course') delete query.view
      void router.replace({ query })
    }
  },
})
function select(id: string) {
  void router.replace({ query: { ...route.query, run: id, view: 'course', section: undefined } })
}

const refreshTick = ref(0)
const course = shallowRef<CourseDetail>()
const removal = reactive(
  useCourseRemoval(canPlan, course, (id) => {
    if (selected.value === id) inspectorOpen.value = false
    refreshTick.value++
  }),
)

function refreshCourse() {
  refreshTick.value++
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
    :state="installationState === 'ready' ? 'loading' : installationState"
    @retry="refreshInstallation"
  />
  <div v-else class="flex items-start gap-5">
    <CourseDirectoryPanel
      :actor="actor"
      :selected="selected"
      :can-plan="canPlan"
      :refresh-tick="refreshTick"
      @refresh="refreshCourse"
      @select="select"
    >
      <template #removal>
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
      </template>
      <template #actions="{ rows }">
        <Button @click="planning = { mode: 'single' }">Durchführung planen</Button>
        <Button variant="outline" @click="planning = { mode: 'series' }">Kursserie planen</Button>
        <CourseCreator v-if="capabilities" :flags="capabilities" @created="refreshCourse" />
        <CourseArchive :rows="rows" @changed="refreshCourse" />
      </template>
      <template #export>
        <Button v-if="canPlan || isCompany" variant="outline" as-child
          ><NuxtLink to="/courses/exchange">JSON-Import / Export</NuxtLink></Button
        >
        <CourseCatalogueExportDialog :actor="actor" />
      </template>
    </CourseDirectoryPanel>
    <CourseDirectoryInspector
      v-model:open="inspectorOpen"
      v-model:acknowledged="removal.ack"
      v-model:confirmation="removal.confirmation"
      :actor="actor"
      :selected="selected"
      :manage-orders="manageOrders"
      :can-plan="canPlan"
      :refresh-tick="refreshTick"
      :reviewing="removal.reviewing"
      :allowed="removal.allowed"
      :saving="removal.saving"
      :checking="removal.checking"
      :has-attempt="!!removal.attempt"
      :has-pending-selected="!!removal.pending?.some((op) => op.id === selected)"
      :plan="removal.plan"
      :failure="removal.failure"
      :preview-error="removal.previewError"
      @loaded="course = $event"
      @edit="planning = { mode: 'single', run: $event }"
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
