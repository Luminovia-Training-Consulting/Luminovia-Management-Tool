<script setup lang="ts">
import { ref } from 'vue'
import { stepStateLabels, type ProgramDetail } from '~/lib/learning-programmes'

defineProps<{
  detail: ProgramDetail
  writable: boolean
  busy: boolean
}>()

const emit = defineEmits<{
  startCourse: [courseId: string]
  openCourse: [courseId: string]
  applyException: [
    payload: { participantId: string; position: number; active: boolean; rev: number; reason: string },
  ]
}>()

const exceptionTarget = ref<{ participantId: string; position: number; active: boolean; rev: number }>()
const exceptionReason = ref('')

function submitException() {
  if (!exceptionTarget.value || exceptionReason.value.trim().length < 3) return
  emit('applyException', { ...exceptionTarget.value, reason: exceptionReason.value })
  exceptionTarget.value = undefined
  exceptionReason.value = ''
}
</script>
<template>
  <div class="grid min-w-0 gap-4">
    <div v-if="detail.progress" class="grid gap-2">
      <p class="text-sm font-medium tabular-nums">
        Fortschritt: {{ detail.progress.completed }} / {{ detail.progress.total }}
      </p>
      <div
        v-for="(step, idx) in detail.progress.steps"
        :key="`${idx}:${step.course_id ?? step.title}`"
        class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-default bg-elevated p-3 text-sm"
      >
        <div class="grid gap-0.5">
          <span class="font-medium">{{ idx + 1 }}. {{ step.title }}</span>
          <span class="text-xs text-muted">{{ stepStateLabels[step.state] }}</span>
        </div>
        <div class="flex items-center gap-2">
          <UButton
            v-if="step.state === 'ready' && step.course_id && writable"
            size="xs"
            color="primary"
            variant="solid"
            :disabled="busy"
            @click="emit('startCourse', step.course_id)"
          >
            Kurs starten
          </UButton>
          <UButton
            v-else-if="step.can_open && step.course_id"
            size="xs"
            color="neutral"
            variant="outline"
            @click="emit('openCourse', step.course_id)"
          >
            Kurs öffnen
          </UButton>
        </div>
      </div>
    </div>

    <div v-if="detail.manage && detail.roster?.length" class="grid gap-2">
      <h4 class="text-sm font-semibold">Teilnehmendenliste ({{ detail.roster.length }})</h4>
      <div
        v-for="member in detail.roster"
        :key="member.id"
        class="grid gap-1.5 rounded-xl border border-default bg-elevated p-3 text-xs"
      >
        <div class="flex flex-wrap items-center justify-between gap-2">
          <span class="font-medium">{{ member.name }}</span>
          <span class="tabular-nums">{{ member.progress.completed }} / {{ member.progress.total }}</span>
        </div>
        <div v-if="detail.can_manage_path_exceptions" class="flex flex-wrap gap-1">
          <template v-for="(step, idx) in member.progress.steps" :key="`${member.id}:${idx}`">
            <UButton
              v-if="idx > 0 && (step.state === 'locked' || step.prerequisite_exception?.active)"
              size="xs"
              color="neutral"
              variant="outline"
              @click="
                exceptionTarget = {
                  participantId: member.id,
                  position: idx + 1,
                  active: !step.prerequisite_exception?.active,
                  rev: step.prerequisite_exception?.revision ?? 0,
                }
              "
            >
              {{ step.prerequisite_exception?.active ? 'Ausnahme widerrufen' : 'Ausnahme erteilen' }} ({{
                idx + 1
              }})
            </UButton>
          </template>
        </div>
      </div>
      <div v-if="exceptionTarget" class="flex flex-wrap items-end gap-2 rounded-xl border border-default p-3">
        <UFormField label="Begründung (mind. 3 Zeichen)" class="min-w-56 flex-1">
          <UInput v-model="exceptionReason" maxlength="500" class="w-full" />
        </UFormField>
        <UButton
          size="sm"
          color="primary"
          variant="solid"
          :disabled="busy || exceptionReason.trim().length < 3"
          @click="submitException"
        >
          Speichern
        </UButton>
        <UButton size="sm" color="neutral" variant="outline" @click="exceptionTarget = undefined">
          Abbrechen
        </UButton>
      </div>
    </div>
  </div>
</template>
