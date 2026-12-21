<script setup lang="ts">
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import Textarea from '~/components/ui/Textarea.vue'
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
function change(field: keyof AppointmentDraft, value: string | undefined) {
  draft.value = { ...draft.value, [field]: value ?? '' }
}
</script>
<template>
  <form class="grid min-w-0 gap-4 text-sm" @submit.prevent="!confirming && $emit('save')">
    <fieldset class="grid min-w-0 gap-3" :disabled="busy || confirming">
      <label class="grid gap-1.5"
        >Titel
        <Input
          :model-value="draft.title"
          required
          maxlength="200"
          autocomplete="off"
          @update:model-value="change('title', $event)"
        />
      </label>
      <label class="grid min-w-0 gap-1.5"
        >Beginn
        <Input
          type="datetime-local"
          :model-value="draft.start"
          required
          @update:model-value="change('start', $event)"
        />
      </label>
      <label class="grid min-w-0 gap-1.5"
        >Ende
        <Input
          type="datetime-local"
          :model-value="draft.end"
          required
          @update:model-value="change('end', $event)"
        />
      </label>
      <p class="text-xs text-muted-foreground">Ortszeit · {{ zone }}</p>
      <slot name="repeat" />
      <label class="grid gap-1.5"
        >Besprechungslink
        <Input
          type="url"
          :model-value="draft.meeting"
          placeholder="https://"
          maxlength="2000"
          @update:model-value="change('meeting', $event)"
        />
      </label>
      <label class="grid gap-1.5"
        >Beschreibung
        <Textarea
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
        <Button variant="destructive" :disabled="busy" @click="$emit('remove')">Löschen bestätigen</Button>
        <Button variant="outline" :disabled="busy" @click="$emit('confirm', false)">Zurück</Button>
      </template>
      <template v-else>
        <Button type="submit" :disabled="busy">{{
          busy ? 'Speichert …' : series ? 'Serie prüfen' : 'Speichern'
        }}</Button>
        <slot name="actions" />
        <Button variant="outline" :disabled="busy" @click="$emit('cancel')">Abbrechen</Button>
        <Button
          v-if="editing"
          variant="ghost"
          class="text-danger"
          :disabled="busy"
          @click="$emit('confirm', true)"
          >Löschen</Button
        >
      </template>
    </div>
  </form>
</template>
