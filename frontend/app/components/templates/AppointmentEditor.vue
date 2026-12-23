<script setup lang="ts">
import { shallowRef, ref, onScopeDispose, watch } from 'vue'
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
const cancelling = ref(false)
const confirming = ref(false)
const error = ref<string>()
const controller = new AbortController()
const attempts = new Map<string, string>()
onScopeDispose(() => controller.abort())
watch([draft, confirming], () => {
  error.value = undefined
})
function back() {
  preview.value = error.value = undefined
  cancelling.value = false
}
async function series() {
  if (!client || !initial || busy.value) return
  busy.value = true
  const ctx = { client, session: initial, signal: controller.signal }
  try {
    if (cancelling.value && props.item) await cancelSeries(ctx, props.item)
    else if (preview.value && !props.item) {
      const payload = preview.value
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
      preview.value = seriesPreview(draft.value, rule.value, zone)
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
        <h3 class="wrap-anywhere font-semibold">
          {{ preview.p_title }} · {{ preview.p_occurrences.length }} Termine
        </h3>
        <ul class="divide-y">
          <li v-for="row in preview.p_occurrences" :key="row.starts_at" class="py-2">
            {{ courseTime(row.starts_at, zone) }} – {{ courseTime(row.ends_at, zone) }}
          </li>
        </ul>
      </template>
      <p v-if="error" role="alert" class="text-danger">{{ error }}</p>
      <Button :variant="cancelling ? 'destructive' : 'default'" :disabled="busy" @click="series">{{
        cancelling ? 'Zukünftige Termine löschen' : 'Serie speichern'
      }}</Button>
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
