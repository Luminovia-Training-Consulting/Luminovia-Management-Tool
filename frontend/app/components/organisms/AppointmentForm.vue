<script setup lang="ts">
import type { AppointmentDraft } from '~/lib/agenda-command'

defineProps<{
  busy: boolean
  error?: string
  editing: boolean
  zone: string
  confirming: boolean
  series?: boolean
}>()
const draft = defineModel<AppointmentDraft>({ required: true })
defineEmits<{ save: []; remove: []; confirm: [value: boolean]; cancel: [] }>()
function change(field: keyof AppointmentDraft, value: string | number | null | undefined) {
  draft.value = { ...draft.value, [field]: value == null ? '' : String(value) }
}
</script>
<template>
  <form class="grid min-w-0 gap-4 text-sm" @submit.prevent="!confirming && $emit('save')">
    <fieldset class="grid min-w-0 gap-3" :disabled="busy || confirming">
      <label class="grid gap-1.5"
        >Titel
        <UInput
          :model-value="draft.title"
          required
          maxlength="200"
          autocomplete="off"
          @update:model-value="change('title', $event)"
        />
      </label>
      <label class="grid min-w-0 gap-1.5"
        >Beginn
        <UInput
          type="datetime-local"
          :model-value="draft.start"
          required
          @update:model-value="change('start', $event)"
        />
      </label>
      <label class="grid min-w-0 gap-1.5"
        >Ende
        <UInput
          type="datetime-local"
          :model-value="draft.end"
          required
          @update:model-value="change('end', $event)"
        />
      </label>
      <p class="text-xs text-muted">Ortszeit · {{ zone }}</p>
      <slot name="repeat" />
      <label class="grid gap-1.5"
        >Besprechungslink
        <UInput
          type="url"
          :model-value="draft.meeting"
          placeholder="https://"
          maxlength="2000"
          @update:model-value="change('meeting', $event)"
        />
      </label>
      <label class="grid gap-1.5"
        >Beschreibung
        <UTextarea
          :model-value="draft.description"
          maxlength="10000"
          @update:model-value="change('description', $event)"
        />
      </label>
    </fieldset>
    <p v-if="error" role="alert" class="text-danger">{{ error }}</p>
    <p v-if="confirming" role="alert" class="font-medium">Diesen privaten Termin endgültig löschen?</p>
    <div class="flex flex-wrap gap-2">
      <template v-if="confirming">
        <UButton type="button" color="error" variant="solid" :disabled="busy" @click="$emit('remove')"
          >Löschen bestätigen</UButton
        >
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          :disabled="busy"
          @click="$emit('confirm', false)"
          >Zurück</UButton
        >
      </template>
      <template v-else>
        <UButton type="submit" color="primary" variant="solid" :disabled="busy">{{
          busy ? 'Speichert …' : series ? 'Serie prüfen' : 'Speichern'
        }}</UButton>
        <slot name="actions" />
        <UButton type="button" color="neutral" variant="outline" :disabled="busy" @click="$emit('cancel')"
          >Abbrechen</UButton
        >
        <UButton
          type="button"
          v-if="editing"
          color="error"
          variant="ghost"
          :disabled="busy"
          @click="$emit('confirm', true)"
          >Löschen</UButton
        >
      </template>
    </div>
  </form>
</template>
