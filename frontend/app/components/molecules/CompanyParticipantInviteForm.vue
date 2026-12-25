<script setup lang="ts">
import { ref } from 'vue'

defineProps<{ busy: boolean }>()
const emit = defineEmits<{ invite: [luminoviaUserId: string] }>()
const code = ref('')

function submit() {
  const trimmed = code.value.trim()
  if (!trimmed) return
  emit('invite', trimmed)
  code.value = ''
}
</script>

<template>
  <UForm
    :state="{ code }"
    :loading-auto="false"
    class="grid gap-2 rounded-lg border border-hairline bg-surface-muted/30 p-3"
    @submit="submit"
  >
    <UFormField
      label="Person per Luminovia-ID einladen"
      help="Die Person erhält eine Einladung und muss die Verknüpfung im eigenen Konto bestätigen."
    >
      <UInput
        v-model="code"
        maxlength="32"
        placeholder="z. B. LUM-123456"
        autocomplete="off"
        :disabled="busy"
        class="w-full"
      />
    </UFormField>
    <UButton
      type="submit"
      color="primary"
      variant="solid"
      size="sm"
      icon="i-lucide-user-plus"
      class="justify-self-start"
      :disabled="busy || !code.trim()"
    >
      Einladung senden
    </UButton>
  </UForm>
</template>
