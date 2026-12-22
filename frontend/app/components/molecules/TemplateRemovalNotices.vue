<script setup lang="ts">
import type { TemplateAttempt, TemplateReceipt } from '~/lib/template-removal'
import Alert from '~/components/ui/Alert.vue'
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
  <Card v-if="accessError" accent="pink" class="space-y-3 rounded-2xl">
    <Alert tone="destructive">{{ accessError }}</Alert>
    <Button variant="outline" shape="pill" @click="$emit('retryAccess')">Zugriff erneut prüfen</Button>
  </Card>
  <Alert v-if="success" tone="success">{{ success }}</Alert>
  <Alert v-if="operationError" tone="destructive">{{ operationError }}</Alert>
  <Alert v-if="saving" tone="info">Löschvorgang wird geprüft …</Alert>
  <Card v-if="uncertain && !saving" accent="yellow" class="space-y-3 rounded-2xl">
    <Alert tone="warning">Der Abschluss ist unklar. Prüfe denselben Vorgang erneut.</Alert>
    <Button variant="outline" shape="pill" @click="$emit('retryAttempt')">Vorgang erneut prüfen</Button>
  </Card>
  <Card
    v-for="op in pending"
    :key="op.operation_id"
    :accent="op.status === 'failed' ? 'pink' : 'yellow'"
    class="space-y-3 rounded-2xl"
  >
    <Alert :tone="op.status === 'failed' ? 'destructive' : 'warning'">
      {{ op.status === 'failed' ? 'Löschung fehlgeschlagen' : 'Löschung ausstehend' }}
    </Alert>
    <p class="font-mono text-xs text-muted-foreground wrap-anywhere">{{ op.operation_id }}</p>
    <Button :disabled="saving" variant="outline" shape="pill" @click="$emit('resume', op)"
      >Löschvorgang fortsetzen</Button
    >
  </Card>
</template>
