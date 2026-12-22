<script setup lang="ts">
import { ref } from 'vue'
import { UserPlus } from 'lucide-vue-next'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'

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
  <form class="grid gap-2 rounded-lg border border-hairline bg-surface-muted/30 p-3" @submit.prevent="submit">
    <label class="grid gap-1 text-sm">
      <span class="font-medium">Person per Luminovia-ID einladen</span>
      <Input
        v-model="code"
        maxlength="32"
        placeholder="z. B. LUM-123456"
        autocomplete="off"
        :disabled="busy"
      />
    </label>
    <p class="text-xs text-muted-foreground">
      Die Person erhält eine Einladung und muss die Verknüpfung im eigenen Konto bestätigen.
    </p>
    <Button type="submit" size="sm" class="justify-self-start" :disabled="busy || !code.trim()">
      <UserPlus class="size-4" aria-hidden="true" />
      Einladung senden
    </Button>
  </form>
</template>
