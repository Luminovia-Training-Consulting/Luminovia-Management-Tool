<script setup lang="ts">
import {
  Banknote,
  Building2,
  CalendarArrowDown,
  CalendarRange,
  Check,
  ClipboardCheck,
  Copy,
  ExternalLink,
  Globe,
  ListChecks,
  MapPin,
  MessageSquare,
  Monitor,
  UserRound,
} from 'lucide-vue-next'
import { computed, defineAsyncComponent, ref } from 'vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import { compareScheduleInstants, dateTimeRange } from '../../../shared/courses/dates'
import {
  courseLecturers,
  courseOfferBadge,
  courseStatus,
  courseTitle,
  showCourseStatusBadge,
  type CourseDetail,
} from '~/lib/course-library'
import { saveBlob } from '~/lib/document-download'
import { featureAccent } from '~/lib/feature-accents'
import { cn } from '~/lib/utils'
import { useInstallation } from '~/composables/useInstallation'

const CourseLecturerFeedbackCard = defineAsyncComponent(
  () => import('~/components/organisms/CourseLecturerFeedbackCard.vue'),
)

const props = defineProps<{ course: CourseDetail; canOpenJob: boolean; feeSummary?: string | null }>()
defineEmits<{ openJobs: [] }>()
const { capabilities } = useInstallation()
const copiedSummary = ref(false)
const lmsAvailable = computed(
  () => !capabilities.value || capabilities.value.academy || capabilities.value.lms,
)
const offer = computed(() => courseOfferBadge(props.course))
const statusLabel = computed(() => courseStatus(props.course))
const showStatus = computed(() => showCourseStatusBadge(props.course, offer.value))
const lecturers = computed(() => courseLecturers(props.course))
const hasConfirmedLecturers = computed(() =>
  props.course.jobs.some((job) => (job.job_claims ?? []).some((claim) => Boolean(claim.lecturer_id))),
)
const orderStatuses: Record<string, string> = {
  draft: 'Entwurf',
  published: 'Veröffentlicht',
  filled: 'Besetzt',
  archived: 'Archiviert',
}
const sessionSpan = computed(() => {
  const [head, ...tail] = props.course.course_sessions
  if (!head) return null
  let first = head.starts_at
  let last = head.ends_at
  for (const slot of tail) {
    const startCmp = compareScheduleInstants(slot.starts_at, first)
    if (startCmp !== null && startCmp < 0) first = slot.starts_at
    const endCmp = compareScheduleInstants(slot.ends_at, last)
    if (endCmp !== null && endCmp > 0) last = slot.ends_at
  }
  return dateTimeRange(first, last, 'de-DE', props.course.time_zone || 'UTC')
})
const deliveryLabel = computed(() =>
  props.course.delivery_type === 'online'
    ? 'Online'
    : props.course.delivery_type === 'onsite'
      ? 'Vor Ort'
      : 'Nicht festgelegt',
)

function escapeIcsText(value: string): string {
  return value
    .replace(/\r\n?/g, '\n')
    .replace(/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f]/g, '')
    .replace(/\\/g, '\\\\')
    .replace(/\n/g, '\\n')
    .replace(/;/g, '\\;')
    .replace(/,/g, '\\,')
}

function foldIcsLine(line: string): string {
  let result = ''
  let bytes = 0
  for (const char of line) {
    const point = char.codePointAt(0)!
    const size = point < 0x80 ? 1 : point < 0x800 ? 2 : point < 0x10000 ? 3 : 4
    if (bytes + size > 75) {
      result += '\r\n '
      bytes = 1
    }
    result += char
    bytes += size
  }
  return result
}

function formatIcsUtc(iso: string): string | null {
  const ms = Date.parse(iso)
  if (!Number.isFinite(ms)) return null
  return new Date(ms)
    .toISOString()
    .replace(/[-:]/g, '')
    .replace(/\.\d{3}Z$/, 'Z')
}

function exportCourseIcs() {
  const sessions = props.course.course_sessions
  if (!sessions.length) return
  const title = courseTitle(props.course)
  const stamp = formatIcsUtc(new Date().toISOString()) ?? ''
  const lines = [
    'BEGIN:VCALENDAR',
    'VERSION:2.0',
    'PRODID:-//Luminovia//Portal Course//DE',
    'CALSCALE:GREGORIAN',
    `X-WR-CALNAME:${escapeIcsText(title)}`,
  ]
  for (const slot of sessions) {
    const start = formatIcsUtc(slot.starts_at)
    const end = formatIcsUtc(slot.ends_at)
    if (!start || !end || Date.parse(slot.ends_at) <= Date.parse(slot.starts_at)) continue
    lines.push(
      'BEGIN:VEVENT',
      `UID:course.${props.course.id}.${slot.id}@luminovia.org`,
      `DTSTAMP:${stamp}`,
      `DTSTART:${start}`,
      `DTEND:${end}`,
      `SUMMARY:${escapeIcsText(title)}`,
      ...(props.course.venue ? [`LOCATION:${escapeIcsText(props.course.venue)}`] : []),
      ...(props.course.time_zone ? [`X-LUMINOVIA-TIME-ZONE:${escapeIcsText(props.course.time_zone)}`] : []),
      'END:VEVENT',
    )
  }
  lines.push('END:VCALENDAR', '')
  const ics = lines.map(foldIcsLine).join('\r\n')
  saveBlob(
    new Blob([ics], { type: 'text/calendar;charset=utf-8' }),
    `luminovia-kurs-${props.course.id.slice(0, 8)}.ics`,
  )
}

async function copyCourseSummary() {
  const origin = typeof window !== 'undefined' ? window.location.origin : ''
  const link = origin ? `${origin}/courses?run=${props.course.id}` : `/courses?run=${props.course.id}`
  const summary = [
    courseTitle(props.course),
    props.course.organisations?.name ? `Unternehmen: ${props.course.organisations.name}` : '',
    sessionSpan.value ? `Zeitraum: ${sessionSpan.value}` : '',
    `Durchführung: ${deliveryLabel.value}`,
    props.course.venue ? `Ort: ${props.course.venue}` : '',
    `Link: ${link}`,
  ]
    .filter(Boolean)
    .join('\n')
  try {
    await navigator.clipboard.writeText(summary)
    copiedSummary.value = true
    setTimeout(() => {
      copiedSummary.value = false
    }, 2000)
  } catch {
    copiedSummary.value = false
  }
}
</script>

<template>
  <div class="space-y-5 text-sm wrap-anywhere">
    <div class="flex flex-wrap gap-2 [&>*]:rounded-full [&>*]:px-2.5">
      <Badge
        v-if="showStatus"
        :variant="course.archived_at ? 'outline' : course.published ? 'success' : 'secondary'"
      >
        {{ statusLabel }}
      </Badge>
      <Badge :variant="offer.variant">{{ offer.label }}</Badge>
      <Badge v-if="course.delivery_type" variant="outline">{{ deliveryLabel }}</Badge>
      <Badge v-if="course.teaching_language" variant="outline">{{
        course.teaching_language.toUpperCase()
      }}</Badge>
      <Badge v-if="course.course_templates?.exam_required" variant="secondary">Mit Prüfung</Badge>
      <Badge v-if="course.own_lecturers_only" variant="secondary">Nur eigene Lehrkräfte</Badge>
      <Badge v-if="course.creation_origin === 'company'" variant="outline">Von der Firma angelegt</Badge>
      <Badge
        v-for="topic in course.topics ?? []"
        :key="topic.id"
        variant="outline"
        :class="cn(featureAccent(topic.id).chip, 'border-transparent')"
      >
        {{ topic.name }}
      </Badge>
    </div>
    <dl class="grid gap-3 sm:grid-cols-2">
      <div v-if="course.organisations" class="flex items-start gap-2">
        <Building2 class="mt-0.5 size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
        <div>
          <dt class="text-xs text-muted-foreground">Unternehmen</dt>
          <dd class="font-medium">{{ course.organisations.name }}</dd>
        </div>
      </div>
      <div class="flex items-start gap-2">
        <UserRound class="mt-0.5 size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
        <div>
          <dt class="text-xs text-muted-foreground">Dozent(en)</dt>
          <dd class="font-medium">{{ lecturers.length ? lecturers.join(', ') : 'Noch nicht besetzt' }}</dd>
        </div>
      </div>
      <div class="flex items-start gap-2">
        <Monitor class="mt-0.5 size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
        <div>
          <dt class="text-xs text-muted-foreground">Durchführung</dt>
          <dd class="font-medium">{{ deliveryLabel }}</dd>
        </div>
      </div>
      <div class="flex items-start gap-2">
        <Globe class="mt-0.5 size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
        <div>
          <dt class="text-xs text-muted-foreground">Sprache</dt>
          <dd class="font-medium">
            {{ course.teaching_language ? course.teaching_language.toUpperCase() : 'Nicht festgelegt' }}
          </dd>
        </div>
      </div>
      <div v-if="course.venue" class="flex items-start gap-2">
        <MapPin class="mt-0.5 size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
        <div>
          <dt class="text-xs text-muted-foreground">Ort</dt>
          <dd class="font-medium">{{ course.venue }}</dd>
        </div>
      </div>
      <div class="flex items-start gap-2">
        <CalendarRange class="mt-0.5 size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
        <div>
          <dt class="text-xs text-muted-foreground">Zeitraum</dt>
          <dd class="font-medium tabular-nums">
            {{ sessionSpan ?? 'Noch keine Termine geplant' }}
            <span
              v-if="sessionSpan && course.time_zone"
              class="block text-xs font-normal text-muted-foreground"
            >
              {{ course.time_zone }}
            </span>
          </dd>
        </div>
      </div>
      <div v-if="feeSummary" class="flex items-start gap-2">
        <Banknote class="mt-0.5 size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
        <div>
          <dt class="text-xs text-muted-foreground">Honorar / Vergütung</dt>
          <dd class="font-semibold tabular-nums">{{ feeSummary }}</dd>
        </div>
      </div>
    </dl>
    <div class="flex flex-wrap gap-3">
      <Button v-if="!course.archived_at" variant="accent" shape="pill" as-child>
        <NuxtLink :to="'/readiness/' + course.id">
          <ClipboardCheck class="size-4" aria-hidden="true" />
          Kursvorbereitung öffnen
        </NuxtLink>
      </Button>
      <Button
        v-if="course.jobs.length && canOpenJob && course.jobs.length === 1 && course.jobs[0]"
        variant="brand"
        shape="pill"
        as-child
      >
        <NuxtLink :to="{ path: '/jobs', query: { job: course.jobs[0].id } }">
          <ExternalLink class="size-4" aria-hidden="true" />
          Auftrag öffnen
        </NuxtLink>
      </Button>
      <Button v-else-if="course.jobs.length > 1" variant="brand" shape="pill" @click="$emit('openJobs')">
        <ListChecks class="size-4" aria-hidden="true" />
        Aufträge ansehen ({{ course.jobs.length }})
      </Button>
      <Button v-if="lmsAvailable" variant="outline" shape="pill" as-child>
        <NuxtLink to="/my-reviews">
          <MessageSquare class="size-4" aria-hidden="true" />
          Bewertungen &amp; Rückmeldungen
        </NuxtLink>
      </Button>
      <Button
        v-if="course.course_sessions.length"
        type="button"
        variant="outline"
        shape="pill"
        @click="exportCourseIcs"
      >
        <CalendarArrowDown class="size-4" aria-hidden="true" />
        Termine als ICS
      </Button>
      <Button type="button" variant="outline" shape="pill" @click="copyCourseSummary">
        <Check v-if="copiedSummary" class="size-4" aria-hidden="true" />
        <Copy v-else class="size-4" aria-hidden="true" />
        {{ copiedSummary ? 'Kopiert' : 'Zusammenfassung kopieren' }}
      </Button>
    </div>
    <section v-if="course.jobs.length" class="space-y-2 rounded-xl border border-hairline/80 p-4">
      <h3 class="font-display font-bold tracking-tight">Verknüpfte Aufträge</h3>
      <ul class="divide-y divide-hairline/70">
        <li
          v-for="job in course.jobs"
          :key="job.id"
          class="flex flex-wrap items-center justify-between gap-2 py-2 first:pt-0 last:pb-0"
        >
          <div class="min-w-0 space-y-1">
            <p class="font-medium wrap-anywhere">{{ job.title }}</p>
            <div class="flex flex-wrap gap-1.5">
              <Badge variant="secondary">{{ orderStatuses[job.status] ?? job.status }}</Badge>
              <Badge v-if="job.company_internal" variant="outline">Firmenintern</Badge>
            </div>
          </div>
          <Button
            v-if="canOpenJob && course.jobs.length > 1"
            size="sm"
            variant="outline"
            shape="pill"
            as-child
          >
            <NuxtLink :to="{ path: '/jobs', query: { job: job.id } }">
              <ExternalLink class="size-4" aria-hidden="true" />
              Öffnen
            </NuxtLink>
          </Button>
        </li>
      </ul>
    </section>
    <section v-if="course.course_templates?.description" class="space-y-1">
      <h3 class="font-display font-bold tracking-tight">Beschreibung</h3>
      <p class="leading-relaxed whitespace-pre-line">{{ course.course_templates.description }}</p>
    </section>
    <section
      v-if="course.course_templates?.syllabus"
      class="rounded-xl border-l-4 border-l-calendar-mint bg-calendar-mint/10 px-4 py-3"
    >
      <h3 class="mb-1 font-display font-bold tracking-tight">Kursinhalte</h3>
      <p class="whitespace-pre-line">{{ course.course_templates.syllabus }}</p>
    </section>
    <section
      v-if="course.course_templates?.prerequisites"
      class="rounded-xl border-l-4 border-l-calendar-peach bg-calendar-peach/10 px-4 py-3"
    >
      <h3 class="mb-1 font-display font-bold tracking-tight">Voraussetzungen</h3>
      <p class="whitespace-pre-line">{{ course.course_templates.prerequisites }}</p>
    </section>
    <CourseLecturerFeedbackCard v-if="hasConfirmedLecturers" :course="course" />
  </div>
</template>
