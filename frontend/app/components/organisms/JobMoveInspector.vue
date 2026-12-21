<script setup lang="ts">
import DetailInspector from '~/components/organisms/DetailInspector.vue'
import Button from '~/components/ui/Button.vue'
import type { Move } from '~/lib/job-board'
import { jobStatus } from '~/lib/jobs'

defineProps<{
  draft?: Move
  busy: boolean
  failed: string
}>()
const emit = defineEmits<{
  close: []
  reload: []
  confirm: []
}>()
</script>
<template>
  <DetailInspector
    :open="!!draft"
    title="Statusänderung prüfen"
    @update:open="!$event && !busy && emit('close')"
  >
    <template v-if="draft">
      <h3 class="font-medium wrap-anywhere">{{ draft.offer.title }}</h3>
      <p class="text-sm">
        Version {{ draft.offer.version }} · {{ jobStatus[draft.offer.status] }} →
        {{ jobStatus[draft.target] }}
      </p>
      <p v-if="draft.target === 'published'" class="text-sm">
        Nach der Veröffentlichung können berechtigte Lehrkräfte diesen Auftrag sehen und annehmen.
      </p>
      <p v-if="failed" role="alert">{{ failed }}</p>
      <Button v-if="failed" variant="outline" @click="emit('reload')">Board neu laden</Button>
      <Button :disabled="busy" @click="emit('confirm')">{{
        draft.target === 'published' ? 'Auftrag veröffentlichen' : 'Status ändern'
      }}</Button>
      <Button variant="ghost" :disabled="busy" @click="emit('close')">Abbrechen</Button>
    </template>
  </DetailInspector>
</template>
