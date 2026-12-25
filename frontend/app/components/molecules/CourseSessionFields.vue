<script setup lang="ts">
import { localDay } from '~/lib/agenda'
import { localSlot, type SlotDraft } from '~/lib/course-planning'
const slots = defineModel<SlotDraft[]>({ required: true })
defineProps<{ timeZone?: string; lockedIds?: readonly string[]; disabled?: boolean }>()
function edit(index: number, field: 'start' | 'end', value?: string) {
  slots.value = slots.value.map((s, i) => (i === index ? { ...s, [field]: value ?? '' } : s))
}
function add() {
  const previous = new Date(slots.value.at(-1)?.start ?? '')
  slots.value = [
    ...slots.value,
    localSlot(localDay(Number.isNaN(previous.getTime()) ? new Date() : previous, 1)),
  ]
}
const zone = Intl.DateTimeFormat().resolvedOptions().timeZone
</script>
<template>
  <div class="grid min-w-0 gap-3">
    <p class="text-xs text-muted">Ortszeit · {{ timeZone ?? zone }}</p>
    <fieldset
      v-for="(slot, index) in slots"
      :key="slot.original?.id ?? index"
      :disabled="disabled || (!!slot.original && lockedIds?.includes(slot.original.id))"
      class="grid min-w-0 gap-2 rounded-lg border border-hairline p-3"
    >
      <legend class="px-1 font-medium">Termin {{ index + 1 }}</legend>
      <UFormField label="Beginn" class="min-w-0" required>
        <UInput
          type="datetime-local"
          required
          :model-value="slot.start"
          class="w-full"
          @update:model-value="edit(index, 'start', String($event ?? ''))"
        />
      </UFormField>
      <UFormField label="Ende" class="min-w-0" required>
        <UInput
          type="datetime-local"
          required
          :model-value="slot.end"
          class="w-full"
          @update:model-value="edit(index, 'end', String($event ?? ''))"
        />
      </UFormField>
      <UButton
        v-if="slots.length > 1"
        type="button"
        color="neutral"
        variant="ghost"
        size="sm"
        icon="i-lucide-trash-2"
        class="justify-self-start text-danger"
        :aria-label="'Termin ' + (index + 1) + ' entfernen'"
        @click="slots = slots.filter((_, i) => i !== index)"
        >Termin entfernen</UButton
      >
    </fieldset>
    <UButton
      v-if="slots.length < 60"
      type="button"
      color="neutral"
      variant="outline"
      icon="i-lucide-plus"
      :disabled="disabled"
      @click="add"
      >Termin hinzufügen</UButton
    >
  </div>
</template>
