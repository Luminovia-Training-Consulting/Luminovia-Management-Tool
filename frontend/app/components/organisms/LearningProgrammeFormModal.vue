<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { fromSelectValue, selectItem, type PortalSelectItem } from '~/lib/select-items'
import { safeRandomUuid } from '~/lib/random-uuid'

const props = defineProps<{
  open: boolean
  busy: boolean
  organisations: Array<{ id: string; name: string }>
  courses: Array<{ id: string; title: string; starts_at: string | null }>
  initial?: {
    id: string
    organisationId: string
    title: string
    description: string
    sequential: boolean
    courseIds: string[]
    archived: boolean
    expectedVersion: number
  }
}>()

const emit = defineEmits<{
  'update:open': [value: boolean]
  save: [
    payload: {
      programId: string
      organisationId: string
      title: string
      description: string
      sequential: boolean
      courseIds: string[]
      archived: boolean
      expectedVersion: number
    },
  ]
}>()

const title = ref('')
const description = ref('')
const organisationId = ref('')
const sequential = ref(true)
const archived = ref(false)
const courseIds = ref<string[]>([])
const formError = ref('')

watch(
  () => [props.open, props.initial] as const,
  ([isOpen, init]) => {
    if (!isOpen) return
    formError.value = ''
    title.value = init?.title ?? ''
    description.value = init?.description ?? ''
    organisationId.value = init?.organisationId ?? props.organisations[0]?.id ?? ''
    sequential.value = init?.sequential ?? true
    archived.value = init?.archived ?? false
    courseIds.value = init?.courseIds ? [...init.courseIds] : []
  },
  { immediate: true },
)

const orgItems = computed<PortalSelectItem[]>(() =>
  props.organisations.map((org) => selectItem(org.name, org.id)),
)
const courseItems = computed<PortalSelectItem[]>(() =>
  props.courses.map((course) => selectItem(course.title, course.id)),
)

function setCourses(values: unknown) {
  if (!Array.isArray(values)) return
  courseIds.value = Array.from(
    new Set(values.map((item) => (typeof item === 'string' ? item : fromSelectValue(item))).filter(Boolean)),
  ).slice(0, 30)
}

function submit() {
  formError.value = ''
  const cleanTitle = title.value.trim()
  if (!cleanTitle || cleanTitle.length > 140) {
    formError.value = 'Bitte einen gültigen Titel (1–140 Zeichen) eingeben.'
    return
  }
  if (!organisationId.value) {
    formError.value = 'Bitte ein Unternehmen auswählen.'
    return
  }
  if (courseIds.value.length < 2) {
    formError.value = 'Bitte mindestens 2 Kurse für das Lernprogramm auswählen.'
    return
  }
  emit('save', {
    programId: props.initial?.id ?? safeRandomUuid(),
    organisationId: organisationId.value,
    title: cleanTitle,
    description: description.value.trim(),
    sequential: sequential.value,
    courseIds: courseIds.value,
    archived: archived.value,
    expectedVersion: props.initial?.expectedVersion ?? 0,
  })
}
</script>
<template>
  <UModal
    :open="open"
    :title="initial ? 'Lernprogramm bearbeiten' : 'Neues Lernprogramm'"
    description="Definiere Titel, Unternehmen und mindestens zwei Kurse."
    :dismissible="!busy"
    @update:open="emit('update:open', $event)"
  >
    <template #body>
      <div class="grid gap-3">
        <UAlert v-if="formError" color="error" variant="subtle" role="alert" :description="formError" />
        <UFormField label="Unternehmen">
          <USelect
            :model-value="organisationId"
            :items="orgItems"
            value-key="value"
            label-key="label"
            class="w-full"
            :disabled="Boolean(initial) || busy"
            @update:model-value="organisationId = fromSelectValue($event)"
          />
        </UFormField>
        <UFormField label="Titel">
          <UInput v-model="title" maxlength="140" class="w-full" :disabled="busy" />
        </UFormField>
        <UFormField label="Beschreibung">
          <UTextarea v-model="description" :rows="3" maxlength="4000" class="w-full" :disabled="busy" />
        </UFormField>
        <UFormField label="Kurse (mind. 2, max. 30)">
          <USelectMenu
            :model-value="courseIds"
            :items="courseItems"
            value-key="value"
            label-key="label"
            multiple
            placeholder="Kurse auswählen …"
            class="w-full"
            :disabled="busy"
            @update:model-value="setCourses"
          />
        </UFormField>
        <USwitch v-model="sequential" label="Kurse nacheinander (sequenziell)" :disabled="busy" />
        <USwitch v-if="initial" v-model="archived" label="Programm archivieren" :disabled="busy" />
      </div>
    </template>
    <template #footer>
      <div class="flex w-full justify-end gap-2">
        <UButton color="neutral" variant="outline" :disabled="busy" @click="emit('update:open', false)">
          Abbrechen
        </UButton>
        <UButton color="primary" variant="solid" :loading="busy" @click="submit">Speichern</UButton>
      </div>
    </template>
  </UModal>
</template>
