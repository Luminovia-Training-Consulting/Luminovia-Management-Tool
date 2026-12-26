<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { localDatetimeInput } from '~/lib/course-assignments'
import { examExtraMinutes, examScore, type TimedExam } from '~/lib/course-exams'
import { portalCardClass } from '~/lib/tones'
import { zonedInstantForScheduleEdit } from '../../../shared/courses/dates'

const props = defineProps<{
  exam: TimedExam | null
  zone: string
  busy: boolean
  disabled: boolean
  conflict: boolean
}>()

const emit = defineEmits<{
  saveSchedule: [
    payload: {
      title: string
      visible_from: string
      starts_at: string
      ends_at: string
      pass_percent: number
      version: number
    },
  ]
  saveExtraTime: [payload: { participantId: string; extraMinutes: number; expectedRevision: number }]
  reload: []
}>()

const title = ref('')
const visibleFrom = ref('')
const startsAt = ref('')
const endsAt = ref('')
const passPercent = ref('50')
const formError = ref('')
const draftVersion = ref(0)
const dirty = ref(false)

const selectedLearner = ref('')
const extraMinutesInput = ref('0')
const extraRevision = ref(0)
const extraDirty = ref(false)

function syncFromExam(current: TimedExam | null) {
  if (dirty.value) return
  draftVersion.value = current?.version ?? 0
  title.value = current?.title ?? ''
  visibleFrom.value = current ? localDatetimeInput(current.visible_from, props.zone) : ''
  startsAt.value = current ? localDatetimeInput(current.starts_at, props.zone) : ''
  endsAt.value = current ? localDatetimeInput(current.ends_at, props.zone) : ''
  passPercent.value = String(current?.pass_percent ?? 50)
}

watch(
  [() => props.exam, () => props.zone],
  ([next]) => {
    syncFromExam(next)
  },
  { immediate: true },
)

const stopped = computed(() => props.exam?.published === true)
const scheduleConflict = computed(
  () => props.conflict || (dirty.value && draftVersion.value !== (props.exam?.version ?? 0)),
)
const extraCandidates = computed(() => (props.exam?.rows ?? []).filter((row) => Boolean(row.time_allowance)))
const extraSelectItems = computed(() =>
  extraCandidates.value.map((row) => ({ label: row.name, value: row.participant_id })),
)
const selectedCandidate = computed(() =>
  extraCandidates.value.find((row) => row.participant_id === selectedLearner.value),
)
const extraConflict = computed(
  () =>
    extraDirty.value &&
    Boolean(selectedCandidate.value?.time_allowance) &&
    extraRevision.value !== selectedCandidate.value?.time_allowance?.revision,
)
const canSaveSchedule = computed(
  () => !props.disabled && !props.busy && !stopped.value && !scheduleConflict.value,
)
const validExtraMinutes = computed(
  () => extraMinutesInput.value !== '' && examExtraMinutes.safeParse(Number(extraMinutesInput.value)).success,
)

function onLearnerChange(value: unknown) {
  const id = typeof value === 'string' ? value : ''
  selectedLearner.value = id
  const candidate = extraCandidates.value.find((row) => row.participant_id === id)
  extraMinutesInput.value = String(candidate?.time_allowance?.extra_minutes ?? 0)
  extraRevision.value = candidate?.time_allowance?.revision ?? 0
  extraDirty.value = false
}

function submitSchedule() {
  formError.value = ''
  if (!canSaveSchedule.value) return
  const resolvedVisible = zonedInstantForScheduleEdit(
    visibleFrom.value,
    props.zone,
    props.exam?.visible_from,
    props.zone,
  )
  const resolvedStart = zonedInstantForScheduleEdit(
    startsAt.value,
    props.zone,
    props.exam?.starts_at,
    props.zone,
  )
  const resolvedEnd = zonedInstantForScheduleEdit(endsAt.value, props.zone, props.exam?.ends_at, props.zone)
  const parsedPass = examScore.safeParse(Number(passPercent.value))
  if (!title.value.trim() || !resolvedVisible || !resolvedStart || !resolvedEnd || !parsedPass.success) {
    formError.value =
      'Gib gültige Titel, Uhrzeiten (Sommerzeit beachten) und eine Bestehensgrenze (0–100 %) ein.'
    return
  }
  dirty.value = false
  emit('saveSchedule', {
    title: title.value.trim(),
    visible_from: resolvedVisible,
    starts_at: resolvedStart,
    ends_at: resolvedEnd,
    pass_percent: parsedPass.data,
    version: draftVersion.value,
  })
}

function submitExtraTime() {
  const candidate = selectedCandidate.value
  if (!candidate?.time_allowance || !validExtraMinutes.value || extraConflict.value) return
  extraDirty.value = false
  emit('saveExtraTime', {
    participantId: candidate.participant_id,
    extraMinutes: Number(extraMinutesInput.value),
    expectedRevision: extraRevision.value,
  })
}

function reloadAll() {
  dirty.value = false
  extraDirty.value = false
  formError.value = ''
  emit('reload')
}
</script>

<template>
  <div class="grid min-w-0 gap-4">
    <UCard :class="portalCardClass({ accent: 'peach' })" :ui="{ body: 'grid min-w-0 gap-4 p-4 text-sm' }">
      <div class="grid gap-1">
        <h3 class="font-display text-base font-semibold">
          {{ stopped ? 'Klausurzeitplan' : 'Klausur planen' }}
        </h3>
        <p class="text-xs text-muted">
          Das PDF und die Abgabe sind erst zwischen Start und Abgabeschluss verfügbar ({{ zone }}).
        </p>
      </div>
      <UAlert v-if="stopped" color="info" variant="subtle" description="Bewertungen veröffentlicht." />
      <UAlert v-if="scheduleConflict" color="error" variant="soft" role="alert">
        <template #description>
          <div class="flex flex-wrap items-center justify-between gap-2">
            <span>Der Zeitplan wurde inzwischen geändert. Bitte aktuellen Stand laden.</span>
            <UButton color="neutral" variant="outline" size="xs" @click="reloadAll">
              Aktuellen Zeitplan laden
            </UButton>
          </div>
        </template>
      </UAlert>
      <UAlert v-if="formError" color="error" variant="soft" role="alert" :description="formError" />
      <form class="grid gap-3" @submit.prevent="submitSchedule">
        <UFormField label="Klausurname">
          <UInput
            v-model="title"
            maxlength="160"
            required
            class="w-full"
            :readonly="stopped || busy || disabled"
            @update:model-value="dirty = true"
          />
        </UFormField>
        <div class="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
          <UFormField label="Ankündigung sichtbar ab">
            <UInput
              v-model="visibleFrom"
              type="datetime-local"
              required
              class="w-full"
              :readonly="stopped || busy || disabled"
              @update:model-value="dirty = true"
            />
          </UFormField>
          <UFormField label="Bearbeitung beginnt">
            <UInput
              v-model="startsAt"
              type="datetime-local"
              required
              class="w-full"
              :readonly="stopped || busy || disabled"
              @update:model-value="dirty = true"
            />
          </UFormField>
          <UFormField label="Abgabeschluss">
            <UInput
              v-model="endsAt"
              type="datetime-local"
              required
              class="w-full"
              :readonly="stopped || busy || disabled"
              @update:model-value="dirty = true"
            />
          </UFormField>
          <UFormField label="Bestanden ab (%)">
            <UInput
              v-model="passPercent"
              type="number"
              min="0"
              max="100"
              step="1"
              required
              class="w-full"
              :readonly="stopped || busy || disabled"
              @update:model-value="dirty = true"
            />
          </UFormField>
        </div>
        <div v-if="!stopped" class="flex justify-start">
          <UButton
            type="submit"
            color="primary"
            variant="solid"
            icon="i-lucide-calendar-clock"
            class="rounded-full"
            :loading="busy"
            :disabled="!canSaveSchedule"
          >
            Zeitfenster speichern
          </UButton>
        </div>
      </form>
    </UCard>

    <UCard
      v-if="exam?.can_set_extra_time && extraCandidates.length"
      :class="portalCardClass({ accent: 'blue' })"
      :ui="{ body: 'grid min-w-0 gap-3 p-4 text-sm' }"
    >
      <div class="grid gap-1">
        <h3 class="font-display text-base font-semibold">Individuelle Bearbeitungszeit</h3>
        <p class="text-xs text-muted">
          Zusätzliche Minuten vor Prüfungsbeginn festlegen. 0 stellt die reguläre Frist wieder her.
        </p>
      </div>
      <UFormField label="Teilnehmende Person">
        <USelect
          :model-value="selectedLearner || undefined"
          :items="extraSelectItems"
          value-key="value"
          label-key="label"
          placeholder="Person auswählen"
          class="w-full sm:max-w-sm"
          :disabled="busy || disabled"
          @update:model-value="onLearnerChange"
        />
      </UFormField>
      <form
        v-if="selectedCandidate?.time_allowance"
        class="flex flex-wrap items-end gap-3"
        @submit.prevent="submitExtraTime"
      >
        <UFormField label="Zusätzliche Minuten (0–480)">
          <UInput
            v-model="extraMinutesInput"
            type="number"
            min="0"
            max="480"
            step="1"
            required
            class="w-40"
            :disabled="busy || disabled"
            @update:model-value="extraDirty = true"
          />
        </UFormField>
        <UButton
          type="submit"
          color="primary"
          variant="soft"
          class="rounded-full"
          :loading="busy"
          :disabled="!extraDirty || !validExtraMinutes || extraConflict || busy || disabled"
        >
          Bearbeitungszeit speichern
        </UButton>
        <UButton
          v-if="extraConflict"
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          @click="reloadAll"
        >
          Zeitregel neu laden
        </UButton>
      </form>
      <UAlert
        v-if="extraConflict"
        color="error"
        variant="soft"
        role="alert"
        description="Das Zeitfenster läuft bereits oder die Zeitregel wurde geändert."
      />
    </UCard>
  </div>
</template>
