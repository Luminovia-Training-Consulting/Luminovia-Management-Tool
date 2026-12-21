<script setup lang="ts">
import Button from '~/components/ui/Button.vue'
defineProps<{ notice: string; warning: string }>()
defineEmits<{ reload: [] }>()
</script>
<template>
  <p v-if="notice" role="status" class="text-sm text-success">{{ notice }}</p>
  <div v-if="warning" role="alert" class="grid gap-2 text-sm text-danger">
    {{ warning }} <Button variant="outline" @click="$emit('reload')">Stand aktualisieren</Button>
  </div>
</template>
