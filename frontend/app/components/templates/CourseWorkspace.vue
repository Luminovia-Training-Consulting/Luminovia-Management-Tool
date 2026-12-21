<script setup lang="ts">
import { TabsRoot, TabsList, TabsTrigger, TabsContent } from 'reka-ui'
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
import type { CourseDetail, PriceView } from '~/lib/course-library'

defineProps<{ course: CourseDetail; manageOrders: boolean; showPrices: boolean; price?: PriceView }>()
defineEmits<{ priceRequest: [id: string]; reload: [] }>()
const route = useRoute()
const { permissions } = usePortalAuth()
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
</script>
<template>
  <TabsRoot v-model="section" activation-mode="manual" class="min-w-0 space-y-4 text-sm">
    <TabsList aria-label="Kursbereich" class="grid grid-cols-2 gap-1 rounded-lg bg-muted p-1 sm:grid-cols-4">
      <TabsTrigger
        v-for="(label, key) in {
          overview: 'Übersicht',
          dates: 'Termine (' + course.course_sessions.length + ')',
          jobs: 'Aufträge (' + course.jobs.length + ')',
          materials: 'Materialien',
          delivery: 'Ort & Zugang',
          teaching: 'Unterricht',
          assignments: 'Aufgaben',
          submissions: 'Abgaben',
          lti: 'Externe Tools',
        }"
        :key="key"
        :value="key"
        class="min-h-11 cursor-pointer rounded-md px-1 text-xs font-medium text-muted-foreground hover:text-foreground data-[state=active]:bg-card data-[state=active]:text-foreground data-[state=active]:shadow-sm"
        >{{ label }}</TabsTrigger
      >
    </TabsList>
    <TabsContent value="overview"
      ><CourseOverview :course="course" />
      <Button v-if="!course.archived_at" variant="outline" class="mt-3" as-child
        ><NuxtLink :to="'/readiness/' + course.id">Kursvorbereitung öffnen</NuxtLink></Button
      >
    </TabsContent>
    <TabsContent value="delivery">
      <CourseDelivery v-if="section === 'delivery'" :course="course" @reload="$emit('reload')" />
    </TabsContent>
    <TabsContent value="dates">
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
    </TabsContent>
    <TabsContent value="jobs">
      <ul v-if="course.jobs.length" class="space-y-2">
        <CourseOrderRow
          v-for="job in course.jobs"
          :key="job.id"
          :order="job"
          :show-prices="showPrices"
          :price="price?.job === job.id ? price : undefined"
          @price-request="$emit('priceRequest', $event)"
        >
          <JobPublishDraft
            v-if="manageOrders && !course.archived_at && (job.status === 'draft' || job.status === 'published')"
            :job-id="job.id"
            :published="job.status === 'published'"
            @changed="$emit('reload')"
          />
        </CourseOrderRow>
      </ul>
      <p v-else class="text-muted-foreground">Keine sichtbaren Aufträge für diese Durchführung.</p>
    </TabsContent>
    <TabsContent v-for="area in roomSections" :key="area" :value="area">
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
    </TabsContent>
    <TabsContent value="lti">
      <CourseLtiTools
        v-if="section === 'lti'"
        :run="course.id"
        :read-only="Boolean(course.archived_at)"
      />
    </TabsContent>
  </TabsRoot>
</template>
