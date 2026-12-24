<script setup lang="ts">
import AsyncState from '~/components/molecules/AsyncState.vue'
import type { Contract } from '~/lib/contracts'

defineProps<{
  open: boolean
  contract?: Contract
  url: string
  busy: boolean
  previewBusy: boolean
  previewError: string
}>()

const emit = defineEmits<{
  'update:open': [open: boolean]
  download: [contract: Contract]
}>()
</script>
<template>
  <UModal
    :open="open"
    :title="contract?.title || 'Vertragsvorschau'"
    description="Signierte PDF-Vorschau des Vertrags."
    :ui="{
      content: 'max-h-[92dvh] w-[min(60rem,calc(100%-2rem))] max-w-none',
      body: 'min-h-0 flex-1 overflow-y-auto overscroll-contain p-5',
    }"
    @update:open="emit('update:open', $event)"
  >
    <template #body>
      <div class="grid gap-3">
        <AsyncState v-if="previewBusy" state="loading" />
        <UAlert
          v-else-if="previewError"
          color="error"
          variant="subtle"
          role="alert"
          :description="previewError"
        />
        <iframe
          v-else-if="url"
          :src="url"
          :title="contract?.title || 'Vertragsvorschau'"
          class="h-[min(70dvh,44rem)] w-full rounded-xl border border-hairline bg-card"
        />
      </div>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton color="neutral" variant="outline" class="rounded-full" @click="emit('update:open', false)"
          >Schließen</UButton
        >
        <UButton
          v-if="contract"
          color="primary"
          variant="solid"
          icon="i-lucide-download"
          class="rounded-full bg-linear-110 from-brand to-brand-deep text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
          :disabled="busy"
          @click="emit('download', contract)"
        >
          PDF herunterladen
        </UButton>
      </div>
    </template>
  </UModal>
</template>
