<script setup lang="ts">
import { FileDown, FileCheck2 } from 'lucide-vue-next'
import Button from '~/components/ui/Button.vue'
import FilePicker from '~/components/ui/FilePicker.vue'
import Textarea from '~/components/ui/Textarea.vue'
import { useId } from 'vue'
const id = useId()
defineProps<{ label: string; hint: string; disabled?: boolean; busy?: boolean }>()
const value = defineModel<string>({ required: true })
defineEmits<{ select: [file: File]; check: []; save: [] }>()
</script>
<template>
  <div class="grid min-w-0 gap-3">
    <div class="grid gap-1">
      <label class="text-sm font-semibold" :for="id">{{ label }}</label>
      <p :id="id + '-hint'" class="text-sm text-muted-foreground">{{ hint }}</p>
    </div>
    <FilePicker
      label="JSON-Datei auswählen"
      accept=".json,application/json"
      :disabled="disabled"
      @select="$emit('select', $event)"
    />
    <Textarea
      :id="id"
      v-model="value"
      :aria-describedby="id + '-hint'"
      class="min-h-72 font-mono text-sm leading-relaxed"
      :spellcheck="false"
      autocapitalize="off"
      autocomplete="off"
      :disabled="disabled"
    />
    <div class="flex flex-wrap gap-2">
      <Button :disabled="disabled || !value.trim()" @click="$emit('check')"
        ><FileCheck2 aria-hidden="true" />{{ busy ? 'Wird geprüft …' : 'Vorschau prüfen' }}</Button
      >
      <Button variant="outline" :disabled="disabled || !value.trim()" @click="$emit('save')"
        ><FileDown aria-hidden="true" />Plan exportieren</Button
      >
    </div>
  </div>
</template>
