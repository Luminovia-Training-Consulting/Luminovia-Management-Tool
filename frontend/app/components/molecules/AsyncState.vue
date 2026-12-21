<script setup lang="ts">
import { LoaderCircle, ShieldAlert, Inbox, CloudOff } from 'lucide-vue-next'
import Button from '~/components/ui/Button.vue'
import EmptyState from '~/components/ui/EmptyState.vue'
const states = {
  loading: ['Wird geladen', LoaderCircle],
  empty: ['Keine Einträge', Inbox],
  denied: ['Kein Zugriff', ShieldAlert],
  unavailable: ['Der Dienst ist nicht erreichbar', CloudOff],
} as const
defineProps<{ state: keyof typeof states; message?: string }>()
defineEmits<{ retry: [] }>()
</script>
<template>
  <EmptyState
    v-if="state === 'empty'"
    :icon="states.empty[1]"
    :message="message || states.empty[0]"
    class="border-0 bg-transparent"
  />
  <div v-else role="status" class="flex flex-col items-center gap-3 p-6 text-center text-muted-foreground">
    <component
      :is="states[state][1]"
      :class="{ 'motion-safe:animate-spin': state === 'loading' }"
      aria-hidden="true"
    />{{ message || states[state][0]
    }}<Button v-if="state === 'unavailable'" variant="outline" @click="$emit('retry')"
      >Erneut versuchen</Button
    >
  </div>
</template>
