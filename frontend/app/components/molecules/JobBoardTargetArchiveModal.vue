<script setup lang="ts">
defineProps<{
  open: boolean
  title: string
  archiving: boolean
  archiveError: string
}>()

const emit = defineEmits<{
  close: []
  confirm: []
}>()
</script>
<template>
  <UModal
    :open="open"
    :dismissible="!archiving"
    :close="!archiving"
    title="Auftrag archivieren"
    :description="title"
    @update:open="!$event && !archiving && emit('close')"
  >
    <template #body>
      <div class="grid gap-3 text-sm">
        <p>
          Dieser ungebuchte Auftrag wird archiviert und ist danach nicht mehr im aktiven Auftragsangebot
          sichtbar.
        </p>
        <UAlert v-if="archiveError" color="error" variant="subtle" role="alert" :title="archiveError" />
      </div>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton color="neutral" variant="outline" :disabled="archiving" @click="emit('close')"
          >Abbrechen</UButton
        >
        <UButton :disabled="archiving" @click="emit('confirm')">
          {{ archiving ? 'Wird archiviert …' : 'Archivieren bestätigen' }}
        </UButton>
      </div>
    </template>
  </UModal>
</template>
