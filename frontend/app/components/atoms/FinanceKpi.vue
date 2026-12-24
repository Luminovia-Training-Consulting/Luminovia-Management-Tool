<script setup lang="ts">
import Badge from '~/components/ui/Badge.vue'
import Card from '~/components/ui/Card.vue'
import { toneClass, type Tone } from '~/lib/tones'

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
  <Card :accent="tone" surface="tile" class="space-y-1 rounded-2xl p-4">
    <p class="text-xs font-medium text-muted-foreground">{{ label }}</p>
    <div class="flex flex-wrap items-baseline justify-between gap-2">
      <strong class="block font-display text-xl font-semibold tracking-tight tabular-nums">{{
        value
      }}</strong>
      <Badge v-if="delta" variant="tone" :class="[deltaTone ? toneClass[deltaTone] : '', 'tabular-nums']">
        {{ delta }}
      </Badge>
    </div>
    <p v-if="hint" class="text-xs text-muted-foreground tabular-nums">{{ hint }}</p>
  </Card>
</template>
