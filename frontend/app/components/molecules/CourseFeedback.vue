<script setup lang="ts">
defineProps<{ notice: string; warning: string }>()
defineEmits<{ reload: [] }>()
</script>
<template>
  <p v-if="notice" role="status" class="text-sm text-success">{{ notice }}</p>
  <div v-if="warning" role="alert" class="grid gap-2 text-sm text-danger">
    {{ warning }}
    <UButton color="neutral" variant="outline" @click="$emit('reload')">Stand aktualisieren</UButton>
  </div>
</template>
