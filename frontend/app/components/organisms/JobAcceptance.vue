<script setup lang="ts">
import { RouterLink } from 'vue-router'
import Button from '~/components/ui/Button.vue'
import { Check } from 'lucide-vue-next'
import type { ClaimCheck } from '~/lib/job-claim'
defineProps<{ review: ClaimCheck; busy: boolean; version?: number; notice: string }>()
defineEmits<{ accept: []; retry: [] }>()
const agreed = defineModel<boolean>({ required: true })
</script>
<template>
  <section class="space-y-3 border-t pt-4 text-sm">
    <p v-if="notice" role="status">{{ notice }}</p>
    <RouterLink
      v-if="review.state === 'accepted'"
      :to="{ path: '/orders', query: { job: review.allocation.job_id } }"
      class="font-medium text-primary underline"
      >Bestätigten Auftrag öffnen</RouterLink
    >
    <p v-else-if="review.state === 'conflict'">Es gibt eine Überschneidung mit einem anderen Auftrag.</p>
    <p v-else-if="review.state === 'restricted'">Dieser Auftrag kann nicht selbst angenommen werden.</p>
    <p v-else-if="review.state === 'closed'">Aktuell ist keine Annahme möglich.</p>
    <template v-else>
      <Button
        role="checkbox"
        :aria-checked="agreed"
        :disabled="busy"
        variant="outline"
        class="h-auto w-full justify-start whitespace-normal text-left"
        @click="agreed = !agreed"
      >
        <span class="size-4 shrink-0 rounded border"><Check v-if="agreed" aria-hidden="true" /></span>
        Ich akzeptiere die Termine und Konditionen (Version {{ version }}).
      </Button>
      <Button class="w-full" :disabled="busy || !agreed" @click="$emit('accept')">{{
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
  </section>
</template>
