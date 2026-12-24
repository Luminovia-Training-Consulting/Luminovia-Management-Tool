<script setup lang="ts">
import { Check, Copy, FileCheck2, FileDown, WrapText } from 'lucide-vue-next'
import { onBeforeUnmount, ref, useId } from 'vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import FilePicker from '~/components/ui/FilePicker.vue'
import Textarea from '~/components/ui/Textarea.vue'
const id = useId()
defineProps<{ label: string; hint: string; disabled?: boolean; busy?: boolean }>()
const value = defineModel<string>({ required: true })
defineEmits<{ select: [file: File]; check: []; save: [] }>()

const copied = ref(false)
const formatError = ref('')
let copyTimer: ReturnType<typeof setTimeout> | undefined
onBeforeUnmount(() => clearTimeout(copyTimer))

function formatJson() {
  formatError.value = ''
  if (!value.value.trim()) return
  try {
    const parsed: unknown = JSON.parse(value.value)
    value.value = JSON.stringify(parsed, null, 2)
  } catch {
    formatError.value = 'Ungültiges JSON – Formatierung nicht möglich.'
  }
}

async function copyJson() {
  if (!value.value.trim()) return
  try {
    await navigator.clipboard.writeText(value.value)
    copied.value = true
    clearTimeout(copyTimer)
    copyTimer = setTimeout(() => {
      copied.value = false
    }, 2000)
  } catch {
    copied.value = false
  }
}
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
    <Alert v-if="formatError" tone="destructive">{{ formatError }}</Alert>
    <div class="flex flex-wrap gap-2">
      <Button shape="pill" :disabled="disabled || !value.trim()" @click="$emit('check')"
        ><FileCheck2 aria-hidden="true" />{{ busy ? 'Wird geprüft …' : 'Vorschau prüfen' }}</Button
      >
      <Button variant="outline" shape="pill" :disabled="disabled || !value.trim()" @click="formatJson"
        ><WrapText aria-hidden="true" />Formatieren</Button
      >
      <Button variant="outline" shape="pill" :disabled="disabled || !value.trim()" @click="copyJson">
        <Check v-if="copied" aria-hidden="true" />
        <Copy v-else aria-hidden="true" />
        {{ copied ? 'Kopiert' : 'JSON kopieren' }}
      </Button>
      <Button variant="outline" shape="pill" :disabled="disabled || !value.trim()" @click="$emit('save')"
        ><FileDown aria-hidden="true" />Plan exportieren</Button
      >
    </div>
  </div>
</template>
