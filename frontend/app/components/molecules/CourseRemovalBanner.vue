<script setup lang="ts">
import type { TemplateReceipt } from '~/lib/template-removal'

defineProps<{
  notice: string
  failure: string
  saving: boolean
  hasAttempt: boolean
  pending?: TemplateReceipt[]
}>()

defineEmits<{
  retryAccess: []
  retryAttempt: []
  resume: [op: TemplateReceipt]
}>()
</script>

<template>
  <p v-if="notice" role="status" class="text-sm text-success">{{ notice }}</p>
  <p v-if="failure" role="alert" class="text-sm text-danger">{{ failure }}</p>
  <UButton v-if="failure && !pending" color="neutral" variant="outline" @click="$emit('retryAccess')"
    >Löschzugriff erneut prüfen</UButton
  >
  <p v-if="saving" role="status">Löschvorgang wird geprüft …</p>
  <UButton v-else-if="hasAttempt" color="neutral" variant="outline" @click="$emit('retryAttempt')"
    >Unbestätigten Löschvorgang erneut prüfen</UButton
  >
  <div v-for="op in pending" :key="op.operation_id" class="grid gap-2 text-sm">
    <p class="wrap-anywhere">
      {{ op.status === 'failed' ? 'Löschung fehlgeschlagen' : 'Löschung ausstehend' }} · {{ op.id }}
    </p>
    <UButton color="neutral" variant="outline" :disabled="saving || hasAttempt" @click="$emit('resume', op)"
      >Löschvorgang fortsetzen</UButton
    >
  </div>
</template>
