<script setup lang="ts">
import { ref } from 'vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { readGrades, markText, changeGrade, exportGrades, type GradeChange } from '~/lib/course-gradebook'
import type { CourseWorkspace } from '~/lib/course-workspace'
import CourseGradeRow from '~/components/organisms/CourseGradeRow.vue'
import CourseGradePolicy from '~/components/organisms/CourseGradePolicy.vue'
import CourseGradeHistory from './CourseGradeHistory.vue'
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Button from '~/components/ui/Button.vue'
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
  <section class="grid min-w-0 gap-3 border-t pt-4 wrap-anywhere">
    <h3 class="font-semibold">Bewertungen zum Wissenscheck</h3>
    <Button variant="outline" :aria-expanded="open" :disabled="busy" @click="open = !open">{{
      open ? 'Bewertungen schließen' : 'Bewertungen öffnen'
    }}</Button>
    <template v-if="open">
      <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
      <AsyncState v-if="!value" :state="status" @retry="reload" />
      <fieldset v-else :disabled="busy || !!warning" class="grid min-w-0 gap-3">
        <template v-if="room.access.staff">
          <p v-if="value.policy">Bewertungsschlüssel · Version {{ value.policy.version }}</p>
          <CourseGradePolicy v-if="value.can_manage && room.writable" :book="value" @change="change" />
          <Button variant="outline" @click="transfer((ctx) => exportGrades(ctx, room))"
            >Veröffentlichte Noten als CSV</Button
          >
          <p v-if="transferError" role="alert" class="text-danger">{{ transferError }}</p>
          <p v-if="!value.learners.length">Keine Teilnehmenden auf dieser Seite.</p>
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
            <Button variant="outline" :disabled="!offset" @click="offset -= 20">Zurück</Button> Seite
            {{ offset / 20 + 1 }}
            <Button variant="outline" :disabled="offset + 20 >= value.total" @click="offset += 20"
              >Weiter</Button
            >
          </nav>
        </template>
        <template v-else-if="value.own_grade"
          ><p>Deine Note · {{ markText(value.own_grade) }}</p>
          <CourseGradeHistory :room="room" :user="null"
        /></template>
        <p v-else>Noch keine Bewertung veröffentlicht.</p>
      </fieldset>
    </template>
  </section>
</template>
