<script setup lang="ts">
import { shallowRef, ref, onScopeDispose, watch } from 'vue'
import PanelDrawer from '~/components/molecules/PanelDrawer.vue'
import AppointmentForm from '~/components/organisms/AppointmentForm.vue'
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
const confirming = ref(false)
const error = ref<string>()
const controller = new AbortController()
const attempts = new Map<string, string>()
onScopeDispose(() => controller.abort())
watch([draft, confirming], () => {
  error.value = undefined
})
async function submit(remove = false) {
  if (busy.value || !client || !initial || remove !== confirming.value) return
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
  <PanelDrawer
    open
    :title="item ? 'Termin bearbeiten' : 'Privater Termin'"
    :description="
      item?.personal?.series ? 'Nur dieser Termin der Serie wird geändert.' : 'Nur für dich sichtbar.'
    "
    @update:open="!$event && close()"
  >
    <AppointmentForm
      v-model="draft"
      :editing="!!item"
      :zone="zone"
      :busy="busy"
      :error="error"
      :confirming="confirming"
      @confirm="confirming = $event"
      @cancel="close"
      @save="submit()"
      @remove="submit(true)"
    />
  </PanelDrawer>
</template>
