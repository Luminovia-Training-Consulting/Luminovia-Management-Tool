<script setup lang="ts">
defineProps<{
  title?: string
  open: boolean
  busy: boolean
}>()

const emit = defineEmits<{
  close: []
  confirm: []
}>()
</script>

<template>
  <UModal
    :open="open"
    title="Auftrag archivieren"
    :description="title"
    :dismissible="!busy"
    @update:open="!$event && !busy && emit('close')"
  >
    <template #body>
      <p class="text-sm">
        Der Auftrag „{{ title }}“ wird archiviert und aus der aktiven Auftragsbörse entfernt.
      </p>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton color="neutral" variant="outline" :disabled="busy" @click="emit('close')">
          Abbrechen
        </UButton>
        <UButton
          color="primary"
          variant="solid"
          icon="i-lucide-archive"
          :disabled="busy"
          @click="emit('confirm')"
        >
          {{ busy ? 'Wird archiviert …' : 'Archivieren bestätigen' }}
        </UButton>
      </div>
    </template>
  </UModal>
</template>
