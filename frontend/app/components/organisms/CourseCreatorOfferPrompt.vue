<script setup lang="ts">
const open = defineModel<boolean>('open', { required: true })
const emit = defineEmits<{ openCourse: []; createOffer: [] }>()
</script>

<template>
  <UModal
    v-model:open="open"
    title="Kursdurchlauf wurde angelegt"
    description="Möchtest du jetzt direkt den zugehörigen Auftrag erstellen oder den Kurs öffnen?"
  >
    <template #body>
      <div class="flex flex-wrap justify-end gap-2">
        <UButton color="neutral" variant="outline" class="rounded-full" @click="emit('openCourse')">
          Zum Kursdurchlauf
        </UButton>
        <UButton
          color="primary"
          variant="solid"
          icon="i-lucide-briefcase-business"
          class="rounded-full"
          @click="emit('createOffer')"
        >
          Auftrag erstellen
        </UButton>
      </div>
    </template>
  </UModal>
</template>
