<script setup lang="ts">
import Card from '~/components/ui/Card.vue'
import type { Tone } from '~/lib/tones'

withDefaults(defineProps<{ label: string; value: string; hint?: string; tone?: Tone }>(), { tone: 'blue' })
</script>

<template>
  <Card :accent="tone" surface="tile" class="space-y-1 rounded-2xl p-4">
    <p class="text-xs font-medium text-muted-foreground">{{ label }}</p>
    <strong class="block font-display text-xl font-semibold tracking-tight tabular-nums">{{ value }}</strong>
    <p v-if="hint" class="text-xs text-muted-foreground tabular-nums">{{ hint }}</p>
  </Card>
</template>
