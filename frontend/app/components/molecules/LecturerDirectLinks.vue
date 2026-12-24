<script setup lang="ts">
defineProps<{ lecturerId: string }>()
</script>

<template>
  <div class="flex flex-wrap gap-2">
    <UButton
      :to="{ path: '/chat', query: { contact: lecturerId } }"
      size="sm"
      color="neutral"
      variant="soft"
      icon="i-lucide-message-square"
    >
      Dozent:in anschreiben
    </UButton>
    <UButton
      :to="'/people/' + encodeURIComponent(lecturerId)"
      size="sm"
      color="neutral"
      variant="ghost"
      icon="i-lucide-user-round"
    >
      Profil &amp; Lebenslauf
    </UButton>
  </div>
</template>
