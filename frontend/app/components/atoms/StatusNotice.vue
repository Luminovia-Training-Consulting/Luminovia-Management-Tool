<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import Alert from '~/components/ui/Alert.vue'

const props = withDefaults(
  defineProps<{
    tone?: 'info' | 'success' | 'warning' | 'destructive'
    role?: 'status' | 'alert'
    class?: HTMLAttributes['class']
  }>(),
  { tone: 'info' },
)
</script>

<template>
  <Alert :tone="props.tone" :role="props.role" :class="props.class">
    <slot />
  </Alert>
</template>
