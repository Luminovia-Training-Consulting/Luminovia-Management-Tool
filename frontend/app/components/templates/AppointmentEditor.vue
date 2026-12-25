<script setup lang="ts">
import { computed, shallowRef, ref, onScopeDispose, watch } from 'vue'
import { validZone } from '../../../shared/courses/dates'
import AppointmentForm from '~/components/organisms/AppointmentForm.vue'
import AppointmentRecurrence from '~/components/molecules/AppointmentRecurrence.vue'
import { useDirtyGuard } from '~/composables/useDirtyGuard'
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
import { readProfile } from '~/lib/profile'
import { safeRandomUuid } from '~/lib/random-uuid'

const props = defineProps<{ day: Date; item?: Appointment; zone?: string }>()
const emit = defineEmits<{ close: []; saved: [day: string] }>()
const client = usePortal()
const { session } = usePortalAuth()
const initial = session.value
function fallbackBrowserZone(): string {
  const resolved = Intl.DateTimeFormat().resolvedOptions().timeZone
  return validZone(resolved) ? resolved : 'UTC'
}
const zone = ref(props.zone && validZone(props.zone) ? props.zone : fallbackBrowserZone())
const draft = shallowRef(appointmentDraft(props.day, props.item, zone.value))
const busy = ref(false)
const rule = ref(seriesDefaults())
const saved = ref(false)
const snapshot = () => JSON.stringify({ draft: draft.value, rule: rule.value })
const initialSnapshot = ref(snapshot())
const isDirty = computed(() => !saved.value && snapshot() !== initialSnapshot.value)
useDirtyGuard(isDirty)
const preview = shallowRef<ReturnType<typeof seriesPreview>>()
const selectedOccurrenceStarts = shallowRef<ReadonlySet<string>>(new Set())
const cancelling = ref(false)
const confirming = ref(false)
const error = ref<string>()
const controller = new AbortController()
const attempts = new Map<string, string>()
onScopeDispose(() => controller.abort())
function applyZone(nextZone: string) {
  if (!validZone(nextZone) || nextZone === zone.value || isDirty.value) return
  zone.value = nextZone
  draft.value = appointmentDraft(props.day, props.item, nextZone)
  initialSnapshot.value = snapshot()
}
watch(
  () => props.zone,
  (next) => {
    if (next && validZone(next)) applyZone(next)
  },
)
if (!(props.zone && validZone(props.zone)) && client && initial) {
  void readProfile(client, initial, controller.signal)
    .then((profile) => {
      if (controller.signal.aborted) return
      if (profile.time_zone && validZone(profile.time_zone)) applyZone(profile.time_zone)
    })
    .catch(() => {
      // Fall back to device time zone if profile cannot be loaded.
    })
}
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
      const id = attempts.get(key) ?? safeRandomUuid()
      attempts.set(key, id)
      await saveSeries(ctx, payload, id)
    } else return
    if (!ctx.signal.aborted) {
      saved.value = true
      emit('saved', cancelling.value ? '' : draft.value.start.slice(0, 10))
    }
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
      const generated = seriesPreview(draft.value, rule.value, zone.value)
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
    const operation = appointmentOperation(initial.user.id, draft.value, props.item, remove, zone.value)
    const key = JSON.stringify(operation)
    const requestId = attempts.get(key) ?? safeRandomUuid()
    attempts.set(key, requestId)
    await saveAppointment(client, initial, operation, requestId, controller.signal)
    if (!controller.signal.aborted) {
      saved.value = true
      emit('saved', remove ? '' : draft.value.start.slice(0, 10))
    }
  } catch (cause) {
    if (!controller.signal.aborted) error.value = appointmentFailure(cause)
  } finally {
    busy.value = false
  }
}
function close() {
  if (busy.value) return
  if (
    isDirty.value &&
    typeof window !== 'undefined' &&
    typeof window.confirm === 'function' &&
    !window.confirm('Es gibt ungespeicherte Änderungen. Möchten Sie diesen Dialog wirklich schließen?')
  ) {
    return
  }
  emit('close')
}
</script>

<template>
  <UModal
    :open="true"
    :dismissible="!busy"
    :title="item ? 'Termin bearbeiten' : 'Privater Termin'"
    :description="
      item?.personal?.series ? 'Nur dieser Termin der Serie wird geändert.' : 'Nur für dich sichtbar.'
    "
    :ui="{
      content: 'max-h-[92dvh] w-[min(48rem,calc(100%-2rem))] max-w-none border-t-[3px] border-t-primary/70',
      header: 'surface-hero tone-blue',
      body: 'min-h-0 flex-1 overflow-y-auto overscroll-contain p-5',
    }"
    @update:open="!$event && close()"
  >
    <template #body>
      <div v-if="preview || cancelling" class="grid gap-3 text-sm">
        <p v-if="cancelling">Alle zukünftigen Termine dieser privaten Serie endgültig löschen?</p>
        <template v-else-if="preview">
          <h3 class="wrap-anywhere font-semibold tabular-nums">
            {{ preview.p_title }} · {{ activeOccurrences.length }} von
            {{ preview.p_occurrences.length }} Termine
          </h3>
          <ul class="max-h-60 divide-y overflow-y-auto rounded-xl border border-hairline/70 px-3">
            <li v-for="row in preview.p_occurrences" :key="row.starts_at" class="py-1.5">
              <UCheckbox
                :model-value="selectedOccurrenceStarts.has(row.starts_at)"
                :disabled="
                  busy || (selectedOccurrenceStarts.has(row.starts_at) && selectedOccurrenceStarts.size <= 2)
                "
                @update:model-value="toggleOccurrence(row.starts_at, $event === true)"
              >
                <template #label>
                  <span class="tabular-nums">
                    {{ courseTime(row.starts_at, zone) }} – {{ courseTime(row.ends_at, zone) }}
                  </span>
                </template>
              </UCheckbox>
            </li>
          </ul>
        </template>
        <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />
        <UButton
          :color="cancelling ? 'error' : 'primary'"
          variant="solid"
          :disabled="busy || (!cancelling && activeOccurrences.length < 2)"
          @click="series"
          >{{ cancelling ? 'Zukünftige Termine löschen' : 'Serie speichern' }}</UButton
        >
        <UButton color="neutral" variant="outline" :disabled="busy" @click="back">Zurück</UButton>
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
          ><UButton
            v-if="item?.personal?.series"
            color="neutral"
            variant="outline"
            :disabled="busy"
            @click="cancelling = true"
            >Serie beenden</UButton
          ></template
        >
      </AppointmentForm>
    </template>
  </UModal>
</template>
