<script setup lang="ts">
defineProps<{
  open: boolean
  action: 'reject' | 'request_correction'
  targetCount: number
  reason: string
  reasonValid: boolean
  error: string
  busy: boolean
}>()

const emit = defineEmits<{
  'update:open': [value: boolean]
  'update:reason': [value: string]
  confirm: []
}>()
</script>

<template>
  <UModal
    :open="open"
    :title="action === 'request_correction' ? 'Korrektur anfordern' : 'Stundennachweise ablehnen'"
    :description="`${targetCount} ausgewählte Einträge`"
    :dismissible="!busy"
    @update:open="!busy && emit('update:open', $event)"
  >
    <template #body>
      <div class="grid gap-3 text-sm">
        <label class="grid gap-1 font-medium">
          Begründung (mindestens 5 Zeichen)
          <UTextarea
            :model-value="reason"
            minlength="5"
            maxlength="1000"
            required
            :disabled="busy"
            @update:model-value="emit('update:reason', String($event ?? ''))"
          />
        </label>
        <UAlert v-if="error" color="error" variant="soft" role="alert" :title="error" />
      </div>
    </template>
    <template #footer>
      <div class="flex flex-wrap justify-end gap-2">
        <UButton
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="emit('update:open', false)"
        >
          Abbrechen
        </UButton>
        <UButton
          color="error"
          variant="solid"
          class="rounded-full"
          :disabled="busy || !reasonValid"
          @click="emit('confirm')"
        >
          {{ action === 'request_correction' ? 'Korrektur anfordern' : 'Ablehnen' }}
        </UButton>
      </div>
    </template>
  </UModal>
</template>
