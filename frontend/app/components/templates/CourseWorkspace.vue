<script setup lang="ts">
import { computed } from 'vue'
import { useRoute, useRouter } from '#app'
import CourseDelivery from '~/components/templates/CourseDelivery.vue'
import JobPublishDraft from '~/components/templates/JobPublishDraft.vue'
import CourseOrderRow from '~/components/molecules/CourseOrderRow.vue'
import CourseSchedule from '~/components/molecules/CourseSchedule.vue'
import CourseOverview from '~/components/organisms/CourseOverview.vue'
import CourseRoom from '~/components/templates/CourseRoom.vue'
import CourseLtiTools from '~/components/templates/CourseLtiTools.vue'
import CourseSeriesRevision from './CourseSeriesRevision.vue'
import { usePortalAuth } from '~/composables/usePortalAuth'
import Button from '~/components/ui/Button.vue'
import Tabs, { type TabItem } from '~/components/ui/Tabs.vue'
import type { CourseDetail, PriceView } from '~/lib/course-library'

const props = defineProps<{
  course: CourseDetail
  manageOrders: boolean
  showPrices: boolean
  price?: PriceView
}>()
defineEmits<{ priceRequest: [id: string]; reload: [] }>()
const route = useRoute()
const { permissions, session } = usePortalAuth()
const router = useRouter()
const allowedSections = [
  'dates',
  'jobs',
  'delivery',
  'materials',
  'teaching',
  'assignments',
  'submissions',
  'lti',
] as const
const roomSections = ['materials', 'teaching', 'assignments', 'submissions'] as const

const section = computed({
  get: () => {
    if (
      typeof route.query.section === 'string' &&
      (allowedSections as readonly string[]).includes(route.query.section)
    )
      return route.query.section
    if (typeof route.query.assignment === 'string' && route.query.assignment) return 'assignments'
    return 'overview'
  },
  set(value: string) {
    void router.replace({ query: { ...route.query, section: value === 'overview' ? undefined : value } })
  },
})

const tabs = computed<TabItem[]>(() => [
  { value: 'overview', label: 'Übersicht' },
  { value: 'dates', label: 'Termine (' + props.course.course_sessions.length + ')' },
  { value: 'jobs', label: 'Aufträge (' + props.course.jobs.length + ')' },
  { value: 'materials', label: 'Materialien' },
  { value: 'delivery', label: 'Ort & Zugang' },
  { value: 'teaching', label: 'Unterricht' },
  { value: 'assignments', label: 'Aufgaben' },
  { value: 'submissions', label: 'Abgaben' },
  { value: 'lti', label: 'Externe Tools' },
])
</script>
<template>
  <Tabs
    v-model="section"
    :items="tabs"
    label="Kursbereich"
    activation-mode="manual"
    class="min-w-0 gap-4 text-sm"
    list-class="grid grid-cols-2 gap-1 rounded-lg border-0 bg-muted p-1 sm:grid-cols-4"
    trigger-class="min-h-11 px-1 text-xs data-[state=active]:bg-card data-[state=active]:shadow-sm"
  >
    <template #overview>
      <CourseOverview :course="course" />
      <Button v-if="!course.archived_at" variant="outline" class="mt-3" as-child
        ><NuxtLink :to="'/readiness/' + course.id">Kursvorbereitung öffnen</NuxtLink></Button
      >
    </template>
    <template #delivery>
      <CourseDelivery v-if="section === 'delivery'" :course="course" @reload="$emit('reload')" />
    </template>
    <template #dates>
      <CourseSchedule
        :run="course.id"
        :sessions="course.course_sessions"
        :zone="course.time_zone"
        :visible="course.published && !course.archived_at"
      />
      <CourseSeriesRevision
        v-if="!course.archived_at && permissions.includes('courses.manage')"
        :run="course.id"
        @changed="$emit('reload')"
      />
    </template>
    <template #jobs>
      <ul v-if="course.jobs.length" class="space-y-2">
        <CourseOrderRow
          v-for="job in course.jobs"
          :key="job.id"
          :order="job"
          :actor="session?.user.id"
          :show-prices="showPrices"
          :price="price?.job === job.id ? price : undefined"
          @price-request="$emit('priceRequest', $event)"
        >
          <JobPublishDraft
            v-if="
              manageOrders && !course.archived_at && (job.status === 'draft' || job.status === 'published')
            "
            :job-id="job.id"
            :published="job.status === 'published'"
            @changed="$emit('reload')"
          />
        </CourseOrderRow>
      </ul>
      <p v-else class="text-muted-foreground">Keine sichtbaren Aufträge für diese Durchführung.</p>
    </template>
    <template v-for="area in roomSections" :key="area" #[area]>
      <p v-if="course.archived_at" class="text-muted-foreground">
        Für archivierte Kurse ist dieser Bereich geschlossen.
      </p>
      <CourseRoom
        v-else-if="section === area"
        :teaching="area === 'teaching'"
        :section="area"
        :zone="course.time_zone"
        :run="course.id"
        :company="!!course.organisation_id"
      />
    </template>
    <template #lti>
      <CourseLtiTools v-if="section === 'lti'" :run="course.id" :read-only="Boolean(course.archived_at)" />
    </template>
  </Tabs>
</template>
