<script setup lang="ts">
import Disclosure from '~/components/ui/Disclosure.vue'
import { ref, shallowRef, watch } from 'vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import {
  readSeries,
  editPatterns,
  revisionRequest,
  reviseSeries,
  type Revision,
  type Conflict,
} from '~/lib/course-revision'
import Dialog from '~/components/ui/Dialog.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Input from '~/components/ui/Input.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Button from '~/components/ui/Button.vue'
import { getDateTimeFormatter } from '~/lib/format-cache'
const props = defineProps<{ run: string; disabled?: boolean }>()
const emit = defineEmits<{ changed: [] }>()
const open = ref(false)
const { value, status, reload, busy, transfer, transferError } = useCourseQuery(
  () => (open.value && !props.disabled ? props.run : ''),
  (ctx) => readSeries(ctx, props.run),
)
const edits = ref<ReturnType<typeof editPatterns>>([])
const review = shallowRef<Revision>()
const invalid = ref(false)
const conflicts = shallowRef<Conflict[]>([])
watch(value, (series) => {
  edits.value = series ? editPatterns(series) : []
  review.value = undefined
  invalid.value = false
  conflicts.value = []
})
function back() {
  review.value = undefined
  conflicts.value = []
}
function submit() {
  if (!value.value || props.disabled || busy.value || transferError.value) return
  const confirmation = review.value
  let request: Revision
  try {
    request = confirmation ?? revisionRequest(value.value, props.run, edits.value)
  } catch {
    invalid.value = true
    return
  }
  invalid.value = false
  void transfer(async (ctx) => {
    const result = await reviseSeries(ctx, request, !!confirmation)
    conflicts.value = result.conflicts
    review.value = request
    if (confirmation && result.run_ids.length) {
      open.value = false
      emit('changed')
    }
  }, 'Die Serie konnte nicht bestätigt werden. Bitte vor einem neuen Versuch den Stand aktualisieren.')
}
function format(slot: { starts_at: string; ends_at: string }) {
  return getDateTimeFormatter('de-DE', {
    timeZone: value.value?.time_zone,
    timeStyle: 'short',
    dateStyle: 'medium',
  }).formatRange(new Date(slot.starts_at), new Date(slot.ends_at))
}
</script>
<template>
  <Button class="mt-3" variant="outline" :disabled="disabled" @click="open = true">Kursserie prüfen</Button>
  <Dialog
    :open="open"
    class="max-h-[92dvh] w-[min(60rem,calc(100%-2rem))]"
    title="Kursserie"
    description="Nur Entwürfe ohne geschützte Termine lassen sich ändern."
    @update:open="open = $event"
  >
    <AsyncState v-if="value === undefined" :state="status" @retry="reload" />
    <p v-else-if="!value" role="status">Dieser Kurs gehört zu keiner sichtbaren Serie.</p>
    <form v-else class="grid gap-4 text-sm" @submit.prevent="submit">
      <p>Zeitzone · {{ value.time_zone }}</p>
      <fieldset
        v-for="(edit, i) in edits"
        :key="edit.id"
        class="grid min-w-0 gap-2 rounded-lg border p-3"
        :disabled="busy || !!review || !!transferError"
      >
        <legend class="px-1 font-medium">
          Durchlauf {{ i + 1 }} {{ edit.id === run ? '· geöffnet' : '' }}
        </legend>
        <Disclosure>
          <template #summary>Bisherige Termine ({{ value.runs[i]?.sessions.length }})</template>
          <p v-for="slot in value.runs[i]?.sessions" :key="slot.starts_at">{{ format(slot) }}</p>
        </Disclosure>
        <Checkbox
          v-if="value.runs[i]?.editable"
          v-model="edit.selected"
          :disabled="busy || !!review || !!transferError"
          >Durchlauf {{ i + 1 }} ändern</Checkbox
        >
        <p v-else class="text-muted-foreground">Schreibgeschützt</p>
        <template v-if="edit.selected && !review">
          <label>Ab Datum<Input v-model="edit.first_day" type="date" required /></label>
          <label>Unterrichtstage<Input v-model="edit.days" type="number" min="1" max="60" required /></label>
          <div class="grid grid-cols-2 gap-2">
            <label>Beginn<Input v-model="edit.start" type="time" required /></label
            ><label>Ende<Input v-model="edit.end" type="time" required /></label>
          </div>
          <div class="flex flex-wrap gap-3">
            <Checkbox
              v-for="(day, index) in ['Mo', 'Di', 'Mi', 'Do', 'Fr', 'Sa', 'So']"
              :key="day"
              :model-value="edit.weekdays.includes(index + 1)"
              @update:model-value="
                edit.weekdays = $event
                  ? [...edit.weekdays, index + 1].sort()
                  : edit.weekdays.filter((d) => d !== index + 1)
              "
              >{{ day }}</Checkbox
            >
          </div>
          <label
            >Ausnahmen (JJJJ-MM-TT, durch Komma getrennt)<Input
              v-model="edit.excluded_dates"
              maxlength="1000"
          /></label>
        </template>
        <template v-if="review && edit.selected"
          ><p class="font-medium">Neue Termine</p>
          <p
            v-for="slot in review.p_changes.find((change) => change.id === edit.id)?.sessions"
            :key="slot.starts_at"
          >
            {{ format(slot) }}
          </p></template
        >
      </fieldset>
      <p v-if="invalid" role="alert" class="text-danger">
        Bitte Datum, Uhrzeiten, Unterrichtstage und Ausnahmen prüfen. Alle Termine müssen eindeutig und
        zukünftig sein.
      </p>
      <p v-for="(c, index) in conflicts" :key="index" class="text-danger">
        Konflikt · Durchlauf {{ edits.findIndex((e) => e.id === review?.p_changes[c.run_no - 1]?.id) + 1 }},
        Termin {{ c.session_no }} · {{ { class: 'Klasse', session: 'Termin', room: 'Raum' }[c.reason] }}
      </p>
      <template v-if="transferError"
        ><p role="alert" class="text-danger">{{ transferError }}</p>
        <Button variant="outline" @click="reload">Serie neu laden</Button></template
      >
      <template v-else
        ><Button v-if="review" variant="outline" :disabled="busy" @click="back"
          >Zurück zur Bearbeitung</Button
        >
        <Button
          type="submit"
          :disabled="busy || !edits.some((edit) => edit.selected) || !!conflicts.length"
          >{{ review ? 'Serienänderungen speichern' : 'Terminänderungen prüfen' }}</Button
        ></template
      >
    </form>
  </Dialog>
</template>
