<script setup lang="ts">
defineProps<{
  count: number
  busy: boolean
}>()

const emit = defineEmits<{
  cancel: []
  confirm: []
}>()
</script>

<template>
  <UModal
    :open="count > 0"
    :dismissible="!busy"
    :close="!busy"
    title="Aufgaben abbrechen"
    :description="`${count} Aufgabe(n) werden als abgebrochen markiert.`"
    @update:open="!$event && !busy && emit('cancel')"
  >
    <template #body>
      <p class="text-sm text-muted">Möchtest du {{ count }} Aufgabe(n) wirklich abbrechen?</p>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="emit('cancel')"
        >
          Zurück
        </UButton>
        <UButton
          type="button"
          color="error"
          variant="solid"
          class="rounded-full"
          :disabled="busy"
          @click="emit('confirm')"
        >
          Abbrechen bestätigen
        </UButton>
      </div>
    </template>
  </UModal>
</template>
