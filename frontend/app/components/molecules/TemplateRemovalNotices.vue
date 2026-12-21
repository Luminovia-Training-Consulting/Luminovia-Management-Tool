<script setup lang="ts">
import type { TemplateAttempt, TemplateReceipt } from '~/lib/template-removal'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'

defineProps<{
  accessError: string
  success: string
  operationError: string
  saving: boolean
  uncertain?: TemplateAttempt
  pending: TemplateReceipt[]
}>()

defineEmits<{
  retryAccess: []
  retryAttempt: []
  resume: [operation: TemplateReceipt]
}>()
</script>

<template>
  <Card v-if="accessError" class="space-y-2">
    <p role="alert">{{ accessError }}</p>
    <Button variant="outline" @click="$emit('retryAccess')">Zugriff erneut prüfen</Button>
  </Card>
  <p v-if="success" role="status" class="text-success">{{ success }}</p>
  <p v-if="operationError" role="alert" class="text-danger">{{ operationError }}</p>
  <p v-if="saving" role="status">Löschvorgang wird geprüft …</p>
  <Card v-if="uncertain && !saving" class="space-y-3">
    <p>Der Abschluss ist unklar. Prüfe denselben Vorgang erneut.</p>
    <Button variant="outline" @click="$emit('retryAttempt')">Vorgang erneut prüfen</Button>
  </Card>
  <Card v-for="op in pending" :key="op.operation_id" class="space-y-3">
    <p>{{ op.status === 'failed' ? 'Löschung fehlgeschlagen' : 'Löschung ausstehend' }}</p>
    <p class="font-mono text-xs text-muted-foreground wrap-anywhere">{{ op.operation_id }}</p>
    <Button :disabled="saving" variant="outline" @click="$emit('resume', op)"
      >Löschvorgang fortsetzen</Button
    >
  </Card>
</template>
