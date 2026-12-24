<script setup lang="ts">
import { computed, shallowRef, ref, onScopeDispose, watch } from 'vue'
import Alert from '~/components/ui/Alert.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Dialog from '~/components/ui/Dialog.vue'
import AppointmentForm from '~/components/organisms/AppointmentForm.vue'
import AppointmentRecurrence from '~/components/molecules/AppointmentRecurrence.vue'
import Button from '~/components/ui/Button.vue'
import { seriesPreview, seriesDefaults, saveSeries, cancelSeries } from '~/lib/agenda-series'
import { courseTime } from '~/lib/course-library'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import type { Appointment } from '~/lib/agenda'
import {
  appointmentDraft,
  appointmentOperation,
  appointmentFailure,
  saveAppointment,
} from '~/lib/agenda-command'

const props = defineProps<{ day: Date; item?: Appointment }>()
const emit = defineEmits<{ close: []; saved: [day: string] }>()
const client = usePortal()
const { session } = usePortalAuth()
const initial = session.value
const zone = Intl.DateTimeFormat().resolvedOptions().timeZone
const draft = shallowRef(appointmentDraft(props.day, props.item))
const busy = ref(false)
const rule = ref(seriesDefaults())
const preview = shallowRef<ReturnType<typeof seriesPreview>>()
const selectedOccurrenceStarts = shallowRef<ReadonlySet<string>>(new Set())
const cancelling = ref(false)
const confirming = ref(false)
const error = ref<string>()
const controller = new AbortController()
const attempts = new Map<string, string>()
onScopeDispose(() => controller.abort())
watch([draft, confirming], () => {
  error.value = undefined
})
const activeOccurrences = computed(() =>
  preview.value
    ? preview.value.p_occurrences.filter((row) => selectedOccurrenceStarts.value.has(row.starts_at))
    : [],
)
function toggleOccurrence(startsAt: string, checked: boolean) {
  const next = new Set(selectedOccurrenceStarts.value)
  if (checked) {
    next.add(startsAt)
  } else if (next.size > 2) {
    next.delete(startsAt)
  }
  selectedOccurrenceStarts.value = next
}
function back() {
  preview.value = error.value = undefined
  selectedOccurrenceStarts.value = new Set()
  cancelling.value = false
}
async function series() {
  if (!client || !initial || busy.value) return
  if (!cancelling.value && preview.value && activeOccurrences.value.length < 2) {
    error.value = 'Mindestens 2 Termine müssen für eine Serie ausgewählt bleiben.'
    return
  }
  busy.value = true
  const ctx = { client, session: initial, signal: controller.signal }
  try {
    if (cancelling.value && props.item) await cancelSeries(ctx, props.item)
    else if (preview.value && !props.item) {
      const payload = { ...preview.value, p_occurrences: activeOccurrences.value }
      const key = JSON.stringify(payload)
      const id = attempts.get(key) ?? crypto.randomUUID()
      attempts.set(key, id)
      await saveSeries(ctx, payload, id)
    } else return
    if (!ctx.signal.aborted) emit('saved', cancelling.value ? '' : draft.value.start.slice(0, 10))
  } catch (reason) {
    if (!ctx.signal.aborted) error.value = appointmentFailure(reason)
  } finally {
    busy.value = false
  }
}
async function submit(remove = false) {
  if (busy.value || !client || !initial || remove !== confirming.value) return
  if (rule.value.frequency && !props.item && !remove) {
    error.value = undefined
    try {
      const generated = seriesPreview(draft.value, rule.value, zone)
      preview.value = generated
      selectedOccurrenceStarts.value = new Set(generated.p_occurrences.map((row) => row.starts_at))
    } catch (reason) {
      error.value =
        reason instanceof Error && reason.message === 'invalid_fields'
          ? appointmentFailure(reason)
          : 'Bitte Zeitangaben und Wiederholung prüfen. Mindestens 2 und höchstens 52 überschneidungsfreie Termine sind möglich.'
    }
    return
  }
  busy.value = true
  error.value = undefined
  try {
    const operation = appointmentOperation(initial.user.id, draft.value, props.item, remove)
    const key = JSON.stringify(operation)
    const requestId = attempts.get(key) ?? crypto.randomUUID()
    attempts.set(key, requestId)
    await saveAppointment(client, initial, operation, requestId, controller.signal)
    if (!controller.signal.aborted) emit('saved', remove ? '' : draft.value.start.slice(0, 10))
  } catch (cause) {
    if (!controller.signal.aborted) error.value = appointmentFailure(cause)
  } finally {
    busy.value = false
  }
}
function close() {
  if (!busy.value) emit('close')
}
</script>

<template>
  <Dialog
    open
    class="max-h-[92dvh] w-[min(48rem,calc(100%-2rem))]"
    :title="item ? 'Termin bearbeiten' : 'Privater Termin'"
    :description="
      item?.personal?.series ? 'Nur dieser Termin der Serie wird geändert.' : 'Nur für dich sichtbar.'
    "
    @update:open="!$event && close()"
  >
    <div v-if="preview || cancelling" class="grid gap-3 text-sm">
      <p v-if="cancelling">Alle zukünftigen Termine dieser privaten Serie endgültig löschen?</p>
      <template v-else-if="preview">
        <h3 class="wrap-anywhere font-semibold tabular-nums">
          {{ preview.p_title }} · {{ activeOccurrences.length }} von
          {{ preview.p_occurrences.length }} Termine
        </h3>
        <ul class="max-h-60 divide-y overflow-y-auto rounded-xl border border-hairline/70 px-3">
          <li v-for="row in preview.p_occurrences" :key="row.starts_at" class="py-1.5">
            <Checkbox
              :model-value="selectedOccurrenceStarts.has(row.starts_at)"
              :disabled="
                busy || (selectedOccurrenceStarts.has(row.starts_at) && selectedOccurrenceStarts.size <= 2)
              "
              @update:model-value="toggleOccurrence(row.starts_at, Boolean($event))"
            >
              <span class="tabular-nums">
                {{ courseTime(row.starts_at, zone) }} – {{ courseTime(row.ends_at, zone) }}
              </span>
            </Checkbox>
          </li>
        </ul>
      </template>
      <Alert v-if="error" tone="destructive">{{ error }}</Alert>
      <Button
        :variant="cancelling ? 'destructive' : 'default'"
        :disabled="busy || (!cancelling && activeOccurrences.length < 2)"
        @click="series"
        >{{ cancelling ? 'Zukünftige Termine löschen' : 'Serie speichern' }}</Button
      >
      <Button variant="outline" :disabled="busy" @click="back">Zurück</Button>
    </div>
    <AppointmentForm
      v-else
      v-model="draft"
      :series="!!rule.frequency"
      :editing="!!item"
      :zone="zone"
      :busy="busy"
      :error="error"
      :confirming="confirming"
      @confirm="confirming = $event"
      @cancel="close"
      @save="submit()"
      @remove="submit(true)"
    >
      <template #repeat><AppointmentRecurrence v-if="!item" v-model="rule" /></template>
      <template #actions
        ><Button v-if="item?.personal?.series" variant="outline" :disabled="busy" @click="cancelling = true"
          >Serie beenden</Button
        ></template
      >
    </AppointmentForm>
  </Dialog>
</template>
