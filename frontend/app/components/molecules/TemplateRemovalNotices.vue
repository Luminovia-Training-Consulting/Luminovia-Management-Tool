<script setup lang="ts">
import type { TemplateAttempt, TemplateReceipt } from '~/lib/template-removal'
import { portalCardClass } from '~/lib/tones'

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
  <UCard v-if="accessError" :class="portalCardClass({ accent: 'pink' })" :ui="{ body: 'space-y-3' }">
    <UAlert color="error" variant="subtle" role="alert" :description="accessError" />
    <UButton color="neutral" variant="outline" class="rounded-full" @click="$emit('retryAccess')">
      Zugriff erneut prüfen
    </UButton>
  </UCard>
  <UAlert v-if="success" color="success" variant="subtle" role="status" :description="success" />
  <UAlert v-if="operationError" color="error" variant="subtle" role="alert" :description="operationError" />
  <UAlert
    v-if="saving"
    color="info"
    variant="subtle"
    role="status"
    description="Löschvorgang wird geprüft …"
  />
  <UCard
    v-if="uncertain && !saving"
    :class="portalCardClass({ accent: 'yellow' })"
    :ui="{ body: 'space-y-3' }"
  >
    <UAlert
      color="warning"
      variant="subtle"
      role="status"
      description="Der Abschluss ist unklar. Prüfe denselben Vorgang erneut."
    />
    <UButton color="neutral" variant="outline" class="rounded-full" @click="$emit('retryAttempt')">
      Vorgang erneut prüfen
    </UButton>
  </UCard>
  <UCard
    v-for="op in pending"
    :key="op.operation_id"
    :class="portalCardClass({ accent: op.status === 'failed' ? 'pink' : 'yellow' })"
    :ui="{ body: 'space-y-3' }"
  >
    <UAlert
      :color="op.status === 'failed' ? 'error' : 'warning'"
      variant="subtle"
      :role="op.status === 'failed' ? 'alert' : 'status'"
      :description="op.status === 'failed' ? 'Löschung fehlgeschlagen' : 'Löschung ausstehend'"
    />
    <p class="font-mono text-xs text-muted-foreground wrap-anywhere">{{ op.operation_id }}</p>
    <UButton
      :disabled="saving"
      color="neutral"
      variant="outline"
      class="rounded-full"
      @click="$emit('resume', op)"
    >
      Löschvorgang fortsetzen
    </UButton>
  </UCard>
</template>
