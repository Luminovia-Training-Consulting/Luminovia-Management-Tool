<script setup lang="ts">
import Button from '~/components/ui/Button.vue'
import type { commandFailure } from '~/lib/review-command'
defineProps<{ failure?: ReturnType<typeof commandFailure>; busy: boolean }>()
defineEmits<{ reload: [] }>()
</script>
<template>
  <div
    v-if="failure"
    role="alert"
    class="grid justify-items-start gap-2 rounded-lg border border-danger/30 bg-danger/5 p-3 text-sm text-danger"
  >
    <p>{{ failure.text }}</p>
    <Button v-if="failure.key !== 'invalid'" variant="outline" :disabled="busy" @click="$emit('reload')"
      >Aktuellen Stand laden</Button
    >
  </div>
</template>
