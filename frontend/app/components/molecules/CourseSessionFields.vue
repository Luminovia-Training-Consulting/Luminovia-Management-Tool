<script setup lang="ts">
import { Plus, Trash2 } from 'lucide-vue-next'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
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
    <p class="text-xs text-muted-foreground">Ortszeit · {{ timeZone ?? zone }}</p>
    <fieldset
      v-for="(slot, index) in slots"
      :key="slot.original?.id ?? index"
      :disabled="disabled || (!!slot.original && lockedIds?.includes(slot.original.id))"
      class="grid min-w-0 gap-2 rounded-lg border border-hairline p-3"
    >
      <legend class="px-1 font-medium">Termin {{ index + 1 }}</legend>
      <label class="grid min-w-0 gap-1"
        >Beginn
        <Input
          type="datetime-local"
          required
          :model-value="slot.start"
          @update:model-value="edit(index, 'start', $event)"
        />
      </label>
      <label class="grid min-w-0 gap-1"
        >Ende
        <Input
          type="datetime-local"
          required
          :model-value="slot.end"
          @update:model-value="edit(index, 'end', $event)"
        />
      </label>
      <Button
        v-if="slots.length > 1"
        variant="ghost"
        size="sm"
        class="justify-self-start text-danger"
        :aria-label="'Termin ' + (index + 1) + ' entfernen'"
        @click="slots = slots.filter((_, i) => i !== index)"
        ><Trash2 aria-hidden="true" />Termin entfernen</Button
      >
    </fieldset>
    <Button v-if="slots.length < 60" variant="outline" :disabled="disabled" @click="add"
      ><Plus aria-hidden="true" />Termin hinzufügen</Button
    >
  </div>
</template>
