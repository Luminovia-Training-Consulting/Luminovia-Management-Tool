<script setup lang="ts">
import type { TemplateReceipt } from '~/lib/template-removal'
import Button from '~/components/ui/Button.vue'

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
  <Button v-if="failure && !pending" variant="outline" @click="$emit('retryAccess')"
    >Löschzugriff erneut prüfen</Button
  >
  <p v-if="saving" role="status">Löschvorgang wird geprüft …</p>
  <Button v-else-if="hasAttempt" variant="outline" @click="$emit('retryAttempt')"
    >Unbestätigten Löschvorgang erneut prüfen</Button
  >
  <div v-for="op in pending" :key="op.operation_id" class="grid gap-2 text-sm">
    <p class="wrap-anywhere">
      {{ op.status === 'failed' ? 'Löschung fehlgeschlagen' : 'Löschung ausstehend' }} · {{ op.id }}
    </p>
    <Button variant="outline" :disabled="saving || hasAttempt" @click="$emit('resume', op)"
      >Löschvorgang fortsetzen</Button
    >
  </div>
</template>
