<script setup lang="ts">
import { toSelectValue, type PortalSelectItem } from '~/lib/select-items'

defineProps<{
  open: boolean
  version: number
  sessionTitle: string | undefined
  editorZone: string
  sessionId: string
  startsLocal: string
  endsLocal: string
  breakMinutes: string
  note: string
  editableSessionItems: readonly PortalSelectItem[]
  error: string
  busy: boolean
}>()

const emit = defineEmits<{
  'update:open': [value: boolean]
  sessionChange: [value: unknown]
  'update:startsLocal': [value: string]
  'update:endsLocal': [value: string]
  'update:breakMinutes': [value: string]
  'update:note': [value: string]
  submit: []
}>()
</script>

<template>
  <UModal
    :open="open"
    :title="version > 0 ? 'Stundennachweis bearbeiten' : 'Stundennachweis erfassen'"
    :description="sessionTitle"
    :dismissible="!busy"
    :ui="{
      content: 'max-h-[min(92dvh,56rem)] w-[min(48rem,calc(100%-2rem))] max-w-none',
      body: 'min-h-0 flex-1 overflow-y-auto',
    }"
    @update:open="!busy && emit('update:open', $event)"
  >
    <template #body>
      <form class="space-y-3 text-sm" @submit.prevent="emit('submit')">
        <label v-if="version === 0" class="grid gap-1 font-medium">
          Termin
          <USelect
            :model-value="toSelectValue(sessionId)"
            :items="[...editableSessionItems]"
            value-key="value"
            label-key="label"
            :disabled="busy"
            @update:model-value="emit('sessionChange', $event)"
          />
        </label>
        <label class="grid gap-1 font-medium">
          Beginn ({{ editorZone }})
          <UInput
            :model-value="startsLocal"
            type="datetime-local"
            required
            :disabled="busy"
            @update:model-value="emit('update:startsLocal', String($event ?? ''))"
          />
        </label>
        <label class="grid gap-1 font-medium">
          Ende ({{ editorZone }})
          <UInput
            :model-value="endsLocal"
            type="datetime-local"
            required
            :disabled="busy"
            @update:model-value="emit('update:endsLocal', String($event ?? ''))"
          />
        </label>
        <label class="grid gap-1 font-medium">
          Pause (Minuten)
          <UInput
            :model-value="breakMinutes"
            type="number"
            min="0"
            required
            :disabled="busy"
            @update:model-value="emit('update:breakMinutes', String($event ?? ''))"
          />
        </label>
        <label class="grid gap-1 font-medium">
          Notiz
          <UTextarea
            :model-value="note"
            maxlength="2000"
            :disabled="busy"
            @update:model-value="emit('update:note', String($event ?? ''))"
          />
        </label>
        <UAlert v-if="error" color="error" variant="soft" role="alert" :title="error" />
        <div class="flex flex-wrap gap-2 pt-2">
          <UButton type="submit" color="primary" variant="solid" class="rounded-full" :disabled="busy">
            Speichern
          </UButton>
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy"
            @click="emit('update:open', false)"
          >
            Abbrechen
          </UButton>
        </div>
      </form>
    </template>
  </UModal>
</template>
