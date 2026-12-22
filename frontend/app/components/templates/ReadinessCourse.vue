<script setup lang="ts">
import { computed, ref } from 'vue'
import { useRuntimeConfig } from '#app'
import { downloadCourseDocument } from '~/lib/document-download'
import { uploadOutline, type CourseAttachment } from '~/lib/course-attachment'
import CourseAttachmentPicker from '~/components/molecules/CourseAttachmentPicker.vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  readReadiness,
  changeReadiness,
  progressLabels,
  checkLabels,
  type ReadinessChange,
} from '~/lib/course-readiness'
import { meetingHref } from '~/lib/agenda-command'
import { courseTime } from '~/lib/course-library'
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
import LecturerDirectLinks from '~/components/molecules/LecturerDirectLinks.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ReadinessSettings from '~/components/organisms/ReadinessSettings.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
const props = defineProps<{ id: string }>()
const config = useRuntimeConfig().public
const { session } = usePortalAuth()
const actor = computed(() => session.value?.user.id)
const confirm = ref(false)
const {
  value: row,
  status,
  reload,
  save,
  busy,
  notice,
  warning,
  transfer,
  transferError,
} = useCourseQuery(
  () => props.id,
  (ctx) => {
    confirm.value = false
    return readReadiness(ctx, props.id)
  },
)
const link = computed(() => meetingHref(row.value?.meeting_url ?? ''))
function change(action: ReadinessChange) {
  void save((ctx, data) => changeReadiness(ctx, data, action))
}
function outline(lecturer: string) {
  void transfer(async (ctx, course) => {
    const document = course.teaching_outlines?.find((plan) => plan.lecturer_id === lecturer)?.document
    if (!document) throw new Error('denied')
    await downloadCourseDocument({
      ...ctx,
      config,
      name: document.name,
      courseDocument: { kind: 'teaching_outline', id: course.id, version_id: document.version_id },
    })
  })
}
function upload(entry: CourseAttachment) {
  void transfer(async (ctx, course) => {
    await uploadOutline({ ...ctx, config }, course, entry)
    if (!ctx.signal.aborted) reload()
  })
}
const examLabels = {
  none: 'Keine Prüfung',
  undecided: 'Noch offen',
  required: 'Erforderlich',
  prepared: 'Vorbereitet',
}
const responsibilities = {
  management: 'Verwaltung',
  company: 'Firma',
  lecturer: 'Lehrkraft',
  assignee: 'Zuständige Person',
}
</script>
<template>
  <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
  <AsyncState v-if="!row" :state="status" @retry="reload" />
  <fieldset v-else :disabled="busy || !!warning" class="grid min-w-0 gap-4 wrap-anywhere text-sm">
    <Card class="grid min-w-0 gap-3">
      <header>
        <p class="text-muted-foreground">{{ row.organisation_name }}</p>
        <h2 class="text-xl font-semibold">{{ row.title }}</h2>
        <p v-if="row.starts_at">
          {{ courseTime(row.starts_at, row.time_zone) }} · {{ row.time_zone }} ·
          {{ row.delivery_type === 'online' ? 'Online' : row.venue }}
        </p>
      </header>
      <p class="font-medium">
        {{ progressLabels[row.status] }} · {{ row.percentage }} % · {{ row.completed_count }} von
        {{ row.applicable_count }} erledigt
      </p>
      <p v-if="row.effective_deadline">
        Vorbereiten bis {{ courseTime(row.effective_deadline, row.time_zone) }}
      </p>
      <nav class="flex flex-wrap gap-2" aria-label="Kursaktionen">
        <Button as-child variant="outline"
          ><NuxtLink :to="{ path: '/courses', query: { run: id, view: 'course', section: 'dates' } }"
            >Termine prüfen</NuxtLink
          ></Button
        >
        <Button as-child variant="outline"
          ><NuxtLink :to="{ path: '/courses', query: { run: id, view: 'course', section: 'materials' } }"
            >Materialien</NuxtLink
          ></Button
        >
        <Button v-if="link" as-child
          ><a :href="link" target="_blank" rel="noopener noreferrer">Online-Zugang öffnen</a></Button
        >
      </nav>
      <div
        v-for="check in row.checks.filter((item) => item.applicable)"
        :key="check.code"
        class="flex flex-wrap items-center justify-between gap-2 border-t pt-3"
      >
        <p>{{ checkLabels[check.code] }} · {{ responsibilities[check.responsible] }}</p>
        <span
          :class="check.complete ? 'text-success' : check.blocking ? 'text-danger' : 'text-muted-foreground'"
          >{{ check.complete ? 'Erledigt' : check.blocking ? 'Blockiert' : 'Offen' }}</span
        >
        <Button
          v-if="
            check.code === 'sessions' && !check.complete && row.can_manage && row.staffed && row.starts_at
          "
          variant="outline"
          @click="change({ kind: 'sessions' })"
          >Termine bestätigen</Button
        >
      </div>
      <ReadinessSettings v-if="row.can_manage" :course="row" @change="change" />
    </Card>
    <Card v-if="row.settings.instructions" class="grid gap-3"
      ><h3 class="font-semibold">Hinweise · Version {{ row.settings.instruction_version }}</h3>
      <p class="whitespace-pre-wrap">{{ row.settings.instructions }}</p>
      <Button
        v-if="row.can_acknowledge && row.lecturers.some((item) => item.id === actor && !item.acknowledged)"
        @click="change({ kind: 'instructions' })"
        >Hinweise gelesen</Button
      ></Card
    >
    <Card v-if="row.lecturers.length" class="grid gap-3">
      <h3 class="font-semibold">Zugewiesene Lehrkräfte</h3>
      <div
        v-for="lecturer in row.lecturers"
        :key="lecturer.id"
        class="flex flex-wrap items-center justify-between gap-2 border-t pt-3 first-of-type:border-t-0 first-of-type:pt-0"
      >
        <div class="flex flex-wrap items-center gap-2">
          <p class="font-medium">{{ lecturer.display_name }}</p>
          <Badge :variant="lecturer.acknowledged ? 'secondary' : 'outline'">
            {{ lecturer.acknowledged ? 'Hinweise bestätigt' : 'Ausstehend' }}
          </Badge>
        </div>
        <LecturerDirectLinks v-if="lecturer.id !== actor" :lecturer-id="lecturer.id" />
      </div>
    </Card>
    <Card
      v-if="
        row.access_checks?.length ||
        row.prepared_days?.length ||
        row.exam_decision ||
        row.teaching_outlines?.length
      "
      class="grid gap-3"
    >
      <h3 class="font-semibold">Unterricht vorbereiten</h3>
      <div
        v-for="access in row.access_checks"
        :key="access.id"
        class="flex flex-wrap items-center justify-between gap-2"
      >
        <p>{{ access.display_name }} · {{ access.prepared ? 'Zugang geprüft' : 'Zugang offen' }}</p>
        <Button
          v-if="actor === access.id && access.access_key"
          variant="outline"
          @click="change({ kind: 'access' })"
          >{{ access.prepared ? 'Bestätigung zurücknehmen' : 'Zugang bestätigen' }}</Button
        >
      </div>
      <div
        v-for="day in row.prepared_days"
        :key="day.lecturer_id + day.day"
        class="flex flex-wrap items-center justify-between gap-2"
      >
        <p>{{ day.display_name }} · {{ day.day }} · {{ day.prepared ? 'Vorbereitet' : 'Offen' }}</p>
        <Button
          v-if="actor === day.lecturer_id && !day.prepared"
          variant="outline"
          @click="change({ kind: 'day', day: day.day })"
          >Tag vorbereitet</Button
        >
      </div>
      <div
        v-for="plan in row.teaching_outlines"
        :key="plan.lecturer_id"
        class="grid min-w-0 gap-2 border-t pt-3"
      >
        <p>Unterrichtsplan · {{ plan.display_name }} · {{ plan.document?.name ?? 'Offen' }}</p>
        <Button v-if="plan.document" variant="outline" @click="outline(plan.lecturer_id)"
          >Unterrichtsplan herunterladen</Button
        >
        <CourseAttachmentPicker
          v-if="plan.lecturer_id === actor && plan.can_upload"
          :disabled="busy"
          label="Unterrichtsplan hochladen"
          @upload="upload"
        />
      </div>
      <p v-if="transferError" role="alert" class="text-danger">{{ transferError }}</p>
      <template v-if="row.exam_decision"
        ><p>Prüfung · {{ examLabels[row.exam_decision.state] }}</p>
        <template v-if="row.exam_decision.can_confirm_none"
          ><Button v-if="!confirm" variant="outline" @click="confirm = true">Keine Prüfung vorgesehen</Button>
          <div v-else class="flex flex-wrap gap-2">
            <Button @click="change({ kind: 'noExam' })">Ohne Prüfung bestätigen</Button
            ><Button variant="outline" @click="confirm = false">Abbrechen</Button>
          </div></template
        ></template
      >
    </Card>
    <Card v-if="row.tasks.length" class="grid gap-3"
      ><h3 class="font-semibold">Aufgaben</h3>
      <div
        v-for="task in row.tasks"
        :key="task.id"
        class="flex flex-wrap items-center justify-between gap-2 border-t pt-3"
      >
        <div>
          <p>{{ task.title }} · {{ task.completed_at ? 'Erledigt' : 'Offen' }}</p>
          <p class="text-muted-foreground">
            {{ task.responsible_name }} {{ task.due_at ? courseTime(task.due_at, row.time_zone) : '' }}
          </p>
        </div>
        <Button v-if="task.can_complete" variant="outline" @click="change({ kind: 'task', id: task.id })">{{
          task.completed_at ? 'Wieder öffnen' : 'Erledigen'
        }}</Button>
      </div></Card
    >
    <Button variant="outline" @click="reload">Stand aktualisieren</Button>
  </fieldset>
</template>
