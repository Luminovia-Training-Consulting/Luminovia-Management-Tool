<script setup lang="ts">
import { RouterLink } from 'vue-router'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import { Check, CircleAlert, Handshake } from 'lucide-vue-next'
import { accentCardClass, featureAccent } from '~/lib/feature-accents'
import type { ClaimCheck } from '~/lib/job-claim'
import { cn } from '~/lib/utils'
defineProps<{ review: ClaimCheck; busy: boolean; version?: number; notice: string }>()
defineEmits<{ accept: []; retry: [] }>()
const agreed = defineModel<boolean>({ required: true })
const accent = featureAccent('blue')
</script>
<template>
  <Card :class="cn('grid gap-4 rounded-2xl text-sm', accentCardClass(accent))">
    <h3 class="flex items-center gap-2.5 font-display text-lg font-bold tracking-tight">
      <span :class="cn('grid size-8 shrink-0 place-items-center rounded-xl', accent.chip)"
        ><Handshake class="size-4" aria-hidden="true"
      /></span>
      Auftrag übernehmen
    </h3>
    <p v-if="notice" role="status" class="rounded-xl border-l-4 border-l-primary bg-primary/10 px-3 py-2">
      {{ notice }}
    </p>
    <RouterLink
      v-if="review.state === 'accepted'"
      :to="{ path: '/orders', query: { job: review.allocation.job_id } }"
      class="font-medium text-primary underline"
      >Bestätigten Auftrag öffnen</RouterLink
    >
    <p
      v-else-if="review.state === 'conflict' || review.state === 'restricted' || review.state === 'closed'"
      class="flex items-start gap-2 rounded-xl border border-danger/30 bg-danger/10 px-3 py-2.5 text-danger"
    >
      <CircleAlert class="mt-0.5 size-4 shrink-0" aria-hidden="true" />
      <span v-if="review.state === 'conflict'">Es gibt eine Überschneidung mit einem anderen Auftrag.</span>
      <span v-else-if="review.state === 'restricted'"
        >Dieser Auftrag kann nicht selbst angenommen werden.</span
      >
      <span v-else>Aktuell ist keine Annahme möglich.</span>
    </p>
    <template v-else>
      <Button
        role="checkbox"
        :aria-checked="agreed"
        :disabled="busy"
        variant="outline"
        class="h-auto w-full justify-start gap-3 rounded-xl py-3 text-left whitespace-normal"
        @click="agreed = !agreed"
      >
        <span
          :class="
            cn(
              'grid size-5 shrink-0 place-items-center rounded-md border border-hairline transition-colors',
              agreed && 'border-primary bg-primary text-primary-foreground',
            )
          "
          ><Check v-if="agreed" class="size-3.5" aria-hidden="true"
        /></span>
        Ich akzeptiere die Termine und Konditionen (Version {{ version }}).
      </Button>
      <Button class="h-11 w-full rounded-xl" :disabled="busy || !agreed" @click="$emit('accept')">{{
        busy ? 'Wird geprüft …' : 'Auftrag verbindlich annehmen'
      }}</Button>
    </template>
    <Button
      v-if="notice && review.state !== 'accepted'"
      variant="link"
      :disabled="busy"
      @click="$emit('retry')"
      >Angebot neu prüfen</Button
    >
  </Card>
</template>
