<script setup lang="ts">
import Dialog from '~/components/ui/Dialog.vue'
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
  <Dialog
    :open="!!draft"
    title="Statusänderung prüfen"
    class="max-h-[92dvh] w-[min(36rem,calc(100%-2rem))]"
    @update:open="!$event && !busy && emit('close')"
  >
    <div v-if="draft" class="grid gap-3">
      <h3 class="font-medium wrap-anywhere">{{ draft.offer.title }}</h3>
      <p class="text-sm">
        Version {{ draft.offer.version }} · {{ jobStatus[draft.offer.status] }} →
        {{ jobStatus[draft.target] }}
      </p>
      <p v-if="draft.target === 'published'" class="text-sm text-muted-foreground">
        Nach der Veröffentlichung können berechtigte Lehrkräfte diesen Auftrag sehen und annehmen.
      </p>
      <p v-if="failed" role="alert" class="text-sm text-danger">{{ failed }}</p>
    </div>
    <template v-if="draft" #footer>
      <div class="flex flex-wrap justify-end gap-2">
        <Button v-if="failed" variant="outline" shape="pill" @click="emit('reload')">Board neu laden</Button>
        <Button variant="ghost" shape="pill" :disabled="busy" @click="emit('close')">Abbrechen</Button>
        <Button shape="pill" :disabled="busy" @click="emit('confirm')">{{
          draft.target === 'published' ? 'Auftrag veröffentlichen' : 'Status ändern'
        }}</Button>
      </div>
    </template>
  </Dialog>
</template>
