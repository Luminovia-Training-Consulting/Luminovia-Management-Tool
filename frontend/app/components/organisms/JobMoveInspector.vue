<script setup lang="ts">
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
  <UModal
    :open="!!draft"
    title="Statusänderung prüfen"
    description="Geplante Statusänderung dieses Auftrags vor der Übernahme prüfen."
    :dismissible="!busy"
    :ui="{ content: 'max-h-[92dvh] w-[min(36rem,calc(100%-2rem))] sm:max-w-none' }"
    @update:open="
      (value) => {
        if (!value && !busy) emit('close')
      }
    "
  >
    <template #body>
      <div v-if="draft" class="grid gap-3">
        <h3 class="font-medium wrap-anywhere">{{ draft.offer.title }}</h3>
        <p class="text-sm">
          Version {{ draft.offer.version }} · {{ jobStatus[draft.offer.status] }} →
          {{ jobStatus[draft.target] }}
        </p>
        <p v-if="draft.target === 'published'" class="text-sm text-muted">
          Nach der Veröffentlichung können berechtigte Lehrkräfte diesen Auftrag sehen und annehmen.
        </p>
        <p v-if="failed" role="alert" class="text-sm text-danger">{{ failed }}</p>
      </div>
    </template>
    <template v-if="draft" #footer>
      <div class="flex flex-wrap justify-end gap-2">
        <UButton v-if="failed" color="neutral" variant="outline" class="rounded-full" @click="emit('reload')"
          >Board neu laden</UButton
        >
        <UButton color="neutral" variant="ghost" class="rounded-full" :disabled="busy" @click="emit('close')"
          >Abbrechen</UButton
        >
        <UButton class="rounded-full" :disabled="busy" @click="emit('confirm')">{{
          draft.target === 'published' ? 'Auftrag veröffentlichen' : 'Status ändern'
        }}</UButton>
      </div>
    </template>
  </UModal>
</template>
