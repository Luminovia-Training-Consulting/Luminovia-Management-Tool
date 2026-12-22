<script setup lang="ts">
import { GraduationCap } from 'lucide-vue-next'
import { ref } from 'vue'
import ExportButton from '~/components/atoms/ExportButton.vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { readGrades, markText, changeGrade, exportGrades, type GradeChange } from '~/lib/course-gradebook'
import type { CourseWorkspace } from '~/lib/course-workspace'
import CourseGradeRow from '~/components/organisms/CourseGradeRow.vue'
import CourseGradePolicy from '~/components/organisms/CourseGradePolicy.vue'
import CourseGradeHistory from './CourseGradeHistory.vue'
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
const props = defineProps<{ room: CourseWorkspace }>()
const offset = ref(0)
const open = ref(false)
const { value, status, reload, busy, notice, warning, save, transfer, transferError } = useCourseQuery(
  () => (open.value ? String(offset.value) : ''),
  (ctx) => readGrades(ctx, props.room, offset.value),
)
function change(action: GradeChange) {
  void save((ctx, data) => changeGrade(ctx, props.room, data, action))
}
</script>
<template>
  <Card accent="yellow" class="grid min-w-0 gap-3 rounded-2xl p-4 wrap-anywhere">
    <h3 class="font-display flex items-center gap-2 font-semibold">
      <GraduationCap class="size-4 text-tone" aria-hidden="true" />
      Bewertungen zum Wissenscheck
    </h3>
    <Button
      variant="outline"
      shape="pill"
      class="justify-self-start"
      :aria-expanded="open"
      :disabled="busy"
      @click="open = !open"
      >{{ open ? 'Bewertungen schließen' : 'Bewertungen öffnen' }}</Button
    >
    <template v-if="open">
      <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
      <AsyncState v-if="!value" :state="status" @retry="reload" />
      <fieldset v-else :disabled="busy || !!warning" class="grid min-w-0 gap-3">
        <template v-if="room.access.staff">
          <p v-if="value.policy">Bewertungsschlüssel · Version {{ value.policy.version }}</p>
          <CourseGradePolicy v-if="value.can_manage && room.writable" :book="value" @change="change" />
          <ExportButton
            format="csv"
            class="justify-self-start"
            @click="transfer((ctx) => exportGrades(ctx, room))"
            >Veröffentlichte Noten als CSV</ExportButton
          >
          <Alert v-if="transferError" tone="destructive">{{ transferError }}</Alert>
          <AsyncState
            v-if="!value.learners.length"
            state="empty"
            message="Keine Teilnehmenden auf dieser Seite."
          />
          <CourseGradeRow
            v-for="person in value.learners"
            :key="person.user_id"
            :row="person"
            :policy="value.policy"
            :editable="value.can_manage && room.writable"
            @change="change"
          >
            <CourseGradeHistory v-if="person.grade" :room="room" :user="person.user_id" />
          </CourseGradeRow>
          <nav
            v-if="offset || value.total > 20"
            aria-label="Notenseiten"
            class="flex flex-wrap items-center justify-between gap-2"
          >
            <Button variant="outline" shape="pill" :disabled="!offset" @click="offset -= 20">Zurück</Button>
            Seite {{ offset / 20 + 1 }}
            <Button
              variant="outline"
              shape="pill"
              :disabled="offset + 20 >= value.total"
              @click="offset += 20"
              >Weiter</Button
            >
          </nav>
        </template>
        <template v-else-if="value.own_grade"
          ><p>Deine Note · {{ markText(value.own_grade) }}</p>
          <CourseGradeHistory :room="room" :user="null"
        /></template>
        <AsyncState v-else state="empty" message="Noch keine Bewertung veröffentlicht." />
      </fieldset>
    </template>
  </Card>
</template>
