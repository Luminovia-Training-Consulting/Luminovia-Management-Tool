<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import { localDatetimeInput } from '~/lib/course-assignments'
import { textExamDraftSchema, type TextExamDraftInput, type TextExamPaper } from '~/lib/course-exams'
import { resolveScheduleWindow } from '../../../shared/courses/dates'

const props = defineProps<{
  paper: TextExamPaper | null
  expected: number
  zone: string
  busy: boolean
  disabled: boolean
}>()

const emit = defineEmits<{
  saveDraft: [payload: { expected: number; draft: TextExamDraftInput }]
  publish: [expected: number]
}>()

const title = ref('')
const opensAt = ref('')
const closesAt = ref('')
const passPercent = ref('70')
const secondReviewer = ref(false)
const questions = ref<Array<{ key: number; prompt: string; points: string }>>([
  { key: 1, prompt: '', points: '1' },
])
const nextKey = ref(2)
const dirty = ref(false)
const formError = ref('')
const confirmPublishOpen = ref(false)

watch(
  [() => props.paper, () => props.zone],
  ([current]) => {
    if (dirty.value) return
    title.value = current?.title ?? ''
    opensAt.value = current ? localDatetimeInput(current.opens_at, props.zone) : ''
    closesAt.value = current ? localDatetimeInput(current.closes_at, props.zone) : ''
    passPercent.value = String(current?.pass_percent ?? 70)
    secondReviewer.value = current?.second_reviewer_required ?? false
    const source = current?.questions ?? [{ prompt: '', max_points: 1 }]
    questions.value = source.map((q, idx) => ({
      key: idx + 1,
      prompt: q.prompt,
      points: String(q.max_points),
    }))
    nextKey.value = source.length + 1
  },
  { immediate: true },
)

const canPublish = computed(() =>
  Boolean(props.paper && !props.paper.published_at && !dirty.value && !props.disabled && !props.busy),
)

function addQuestion() {
  if (questions.value.length >= 20) return
  questions.value = [...questions.value, { key: nextKey.value++, prompt: '', points: '1' }]
  dirty.value = true
}

function removeQuestion(index: number) {
  if (questions.value.length <= 1) return
  questions.value = questions.value.filter((_, idx) => idx !== index)
  dirty.value = true
}

function updateQuestion(index: number, patch: Partial<{ prompt: string; points: string }>) {
  questions.value = questions.value.map((item, idx) => (idx === index ? { ...item, ...patch } : item))
  dirty.value = true
}

function submitDraft() {
  formError.value = ''
  if (props.disabled || props.busy) return
  const window = resolveScheduleWindow(
    { starts_at: opensAt.value, ends_at: closesAt.value, time_zone: props.zone },
    props.paper
      ? {
          starts_at: props.paper.opens_at,
          ends_at: props.paper.closes_at,
          time_zone: props.zone,
        }
      : undefined,
  )
  if (!window) {
    formError.value = 'Bitte gültige Start- und Endzeiten eingeben (Sommerzeit beachten).'
    return
  }
  const parsed = textExamDraftSchema.safeParse({
    title: title.value,
    opens_at: window.starts_at,
    closes_at: window.ends_at,
    pass_percent: Number(passPercent.value),
    second_reviewer_required: secondReviewer.value,
    questions: questions.value.map((q) => ({
      prompt: q.prompt,
      max_points: Number(q.points),
    })),
  })
  if (!parsed.success) {
    formError.value = 'Bitte Titel, Bestehensgrenze (1–100 %), Aufgaben und Punkte (1–999) prüfen.'
    return
  }
  dirty.value = false
  emit('saveDraft', { expected: props.expected, draft: parsed.data })
}

function confirmPublish() {
  confirmPublishOpen.value = false
  if (canPublish.value) emit('publish', props.expected)
}
</script>

<template>
  <PortalDisclosure
    :open="!paper?.published_at"
    label="Prüfungsentwurf bearbeiten"
    content-class="grid gap-4 pt-3"
  >
    <p v-if="paper?.published_at" class="text-xs text-muted">
      Für einen weiteren Termin kannst du einen neuen Entwurf anlegen.
    </p>
    <UAlert v-if="formError" color="error" variant="soft" role="alert" :description="formError" />
    <form class="grid gap-4" @submit.prevent="submitDraft">
      <UFormField label="Prüfungstitel">
        <UInput
          v-model="title"
          maxlength="160"
          required
          class="w-full"
          :disabled="disabled || busy"
          @update:model-value="dirty = true"
        />
      </UFormField>
      <p class="text-xs text-muted">Zeitzone des Kurses: {{ zone }}</p>
      <div class="grid gap-3 sm:grid-cols-3">
        <UFormField label="Öffnet">
          <UInput
            v-model="opensAt"
            type="datetime-local"
            required
            class="w-full"
            :disabled="disabled || busy"
            @update:model-value="dirty = true"
          />
        </UFormField>
        <UFormField label="Schließt">
          <UInput
            v-model="closesAt"
            type="datetime-local"
            required
            class="w-full"
            :disabled="disabled || busy"
            @update:model-value="dirty = true"
          />
        </UFormField>
        <UFormField label="Bestehensgrenze (%)">
          <UInput
            v-model="passPercent"
            type="number"
            min="1"
            max="100"
            step="1"
            required
            class="w-full"
            :disabled="disabled || busy"
            @update:model-value="dirty = true"
          />
        </UFormField>
      </div>
      <USwitch
        v-model="secondReviewer"
        label="Freigabe durch eine zweite Lehrkraft verlangen"
        :disabled="disabled || busy"
        @update:model-value="dirty = true"
      />
      <div class="grid gap-3">
        <div
          v-for="(question, index) in questions"
          :key="question.key"
          class="grid gap-2 rounded-xl border border-hairline bg-surface-muted/35 p-3"
        >
          <div class="flex flex-wrap items-center justify-between gap-2">
            <span class="font-medium">Aufgabe {{ index + 1 }}</span>
            <UButton
              v-if="questions.length > 1"
              type="button"
              color="neutral"
              variant="ghost"
              size="xs"
              icon="i-lucide-trash-2"
              :disabled="disabled || busy"
              @click="removeQuestion(index)"
            >
              Entfernen
            </UButton>
          </div>
          <UFormField label="Aufgabentext">
            <UTextarea
              :model-value="question.prompt"
              :rows="3"
              maxlength="2000"
              required
              class="w-full"
              :disabled="disabled || busy"
              @update:model-value="(val) => updateQuestion(index, { prompt: String(val ?? '') })"
            />
          </UFormField>
          <UFormField label="Maximale Punktzahl" class="w-40">
            <UInput
              :model-value="question.points"
              type="number"
              min="1"
              max="999"
              step="1"
              required
              :disabled="disabled || busy"
              @update:model-value="(val) => updateQuestion(index, { points: String(val ?? '') })"
            />
          </UFormField>
        </div>
      </div>
      <div class="flex flex-wrap gap-2">
        <UButton
          v-if="questions.length < 20"
          type="button"
          color="neutral"
          variant="outline"
          icon="i-lucide-plus"
          class="rounded-full"
          :disabled="disabled || busy"
          @click="addQuestion"
        >
          Aufgabe hinzufügen
        </UButton>
        <UButton
          type="submit"
          color="neutral"
          variant="soft"
          icon="i-lucide-save"
          class="rounded-full"
          :loading="busy"
          :disabled="disabled || busy"
        >
          Entwurf speichern
        </UButton>
        <UButton
          v-if="paper && !paper.published_at"
          type="button"
          color="primary"
          variant="solid"
          icon="i-lucide-send"
          class="rounded-full"
          :disabled="!canPublish"
          @click="confirmPublishOpen = true"
        >
          Prüfung veröffentlichen
        </UButton>
      </div>
    </form>

    <UModal
      v-model:open="confirmPublishOpen"
      title="Prüfung veröffentlichen"
      description="Nach der Veröffentlichung bleibt diese Version erhalten. Lernende sehen die Aufgaben ab dem Startzeitpunkt."
    >
      <template #footer>
        <div class="flex w-full justify-end gap-2">
          <UButton color="neutral" variant="outline" @click="confirmPublishOpen = false">Abbrechen</UButton>
          <UButton
            color="primary"
            variant="solid"
            :loading="busy"
            :disabled="!canPublish"
            @click="confirmPublish"
          >
            Veröffentlichen
          </UButton>
        </div>
      </template>
    </UModal>
  </PortalDisclosure>
</template>
