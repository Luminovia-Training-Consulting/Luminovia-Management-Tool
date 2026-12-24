<script setup lang="ts">
import { onBeforeUnmount, ref, useId } from 'vue'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'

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
    <PortalFilePicker
      label="JSON-Datei auswählen"
      accept=".json,application/json"
      :disabled="disabled"
      @select="$emit('select', $event)"
    />
    <UTextarea
      :id="id"
      v-model="value"
      :aria-describedby="id + '-hint'"
      class="w-full"
      :ui="{ base: 'min-h-72 font-mono text-sm leading-relaxed' }"
      :spellcheck="false"
      autocapitalize="off"
      autocomplete="off"
      :disabled="disabled"
    />
    <UAlert v-if="formatError" color="error" variant="soft" role="alert" :title="formatError" />
    <div class="flex flex-wrap gap-2">
      <UButton
        color="primary"
        variant="solid"
        icon="i-lucide-file-check-2"
        class="rounded-full"
        :disabled="disabled || !value.trim()"
        @click="$emit('check')"
        >{{ busy ? 'Wird geprüft …' : 'Vorschau prüfen' }}</UButton
      >
      <UButton
        color="neutral"
        variant="outline"
        icon="i-lucide-wrap-text"
        class="rounded-full"
        :disabled="disabled || !value.trim()"
        @click="formatJson"
        >Formatieren</UButton
      >
      <UButton
        color="neutral"
        variant="outline"
        :icon="copied ? 'i-lucide-check' : 'i-lucide-copy'"
        class="rounded-full"
        :disabled="disabled || !value.trim()"
        @click="copyJson"
      >
        {{ copied ? 'Kopiert' : 'JSON kopieren' }}
      </UButton>
      <UButton
        color="neutral"
        variant="outline"
        icon="i-lucide-file-down"
        class="rounded-full"
        :disabled="disabled || !value.trim()"
        @click="$emit('save')"
        >Plan exportieren</UButton
      >
    </div>
  </div>
</template>
