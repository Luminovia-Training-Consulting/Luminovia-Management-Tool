<script setup lang="ts">
import { portalCardClass, toneClass, type Tone } from '~/lib/tones'

withDefaults(
  defineProps<{
    label: string
    value: string
    hint?: string
    tone?: Tone
    delta?: string
    deltaTone?: Tone
  }>(),
  { tone: 'blue' },
)
</script>

<template>
  <UCard :class="portalCardClass({ accent: tone, surface: 'tile' })" :ui="{ body: 'space-y-1 p-4' }">
    <p class="text-xs font-medium text-muted-foreground">{{ label }}</p>
    <div class="flex flex-wrap items-baseline justify-between gap-2">
      <strong class="block font-display text-xl font-semibold tracking-tight tabular-nums">{{
        value
      }}</strong>
      <UBadge
        v-if="delta"
        color="neutral"
        variant="soft"
        :class="[
          'bg-tone/15 text-tone ring-1 ring-inset ring-tone/30 tabular-nums',
          deltaTone ? toneClass[deltaTone] : '',
        ]"
      >
        {{ delta }}
      </UBadge>
    </div>
    <p v-if="hint" class="text-xs text-muted-foreground tabular-nums">{{ hint }}</p>
  </UCard>
</template>
