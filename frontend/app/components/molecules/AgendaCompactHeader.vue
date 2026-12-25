<script setup lang="ts">
withDefaults(
  defineProps<{
    label: string
    shared?: boolean
    canSwitchScope?: boolean
  }>(),
  { shared: true, canSwitchScope: false },
)
const emit = defineEmits<{
  'update:shared': [shared: boolean]
}>()
</script>
<template>
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div>
      <h2 class="font-display text-xl font-bold tracking-tight">Die nächsten sieben Tage</h2>
      <p class="mt-1 text-sm text-muted">{{ label }}</p>
    </div>
    <div class="flex flex-wrap items-center gap-2">
      <div
        v-if="canSwitchScope"
        role="group"
        aria-label="Kalenderansicht"
        class="inline-flex rounded-full border border-hairline bg-default/70 p-0.5"
      >
        <UButton
          size="xs"
          :color="shared ? 'neutral' : 'primary'"
          :variant="shared ? 'ghost' : 'solid'"
          class="rounded-full px-3"
          :aria-pressed="!shared"
          @click="emit('update:shared', false)"
        >
          Meine Termine
        </UButton>
        <UButton
          size="xs"
          :color="shared ? 'primary' : 'neutral'"
          :variant="shared ? 'solid' : 'ghost'"
          class="rounded-full px-3"
          :aria-pressed="shared"
          @click="emit('update:shared', true)"
        >
          Kurse
        </UButton>
      </div>
      <UButton
        :to="{ path: '/calendar', query: { scope: shared ? 'courses' : 'personal' } }"
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
      >
        Zum Kalender
      </UButton>
    </div>
  </div>
</template>
