<script setup lang="ts">
const props = defineProps<{
  open: boolean
  title: string
  archiving: boolean
  error: string
}>()

const emit = defineEmits<{
  close: []
  confirm: []
}>()

function onUpdateOpen(open: boolean) {
  if (!open && !props.archiving) emit('close')
}
</script>

<template>
  <UModal
    :open="open"
    :dismissible="!archiving"
    :close="!archiving"
    title="Auftrag archivieren"
    :description="title"
    @update:open="onUpdateOpen"
  >
    <template #body>
      <div class="grid gap-3 text-sm">
        <p>
          Dieser ungebuchte Auftrag wird archiviert und ist danach nicht mehr im aktiven Auftragsangebot
          sichtbar.
        </p>
        <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />
      </div>
    </template>
    <template #footer>
      <div class="flex flex-wrap justify-end gap-2">
        <UButton color="neutral" variant="outline" :disabled="archiving" @click="emit('close')"
          >Abbrechen</UButton
        >
        <UButton color="primary" variant="solid" :disabled="archiving" @click="emit('confirm')">
          {{ archiving ? 'Wird archiviert …' : 'Archivieren bestätigen' }}
        </UButton>
      </div>
    </template>
  </UModal>
</template>
