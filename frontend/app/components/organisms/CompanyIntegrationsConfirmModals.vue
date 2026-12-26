<script setup lang="ts">
import type { CompanyWebhook, IntegrationKey } from '~/lib/company-integrations'

defineProps<{
  busy: boolean
  confirmingBulkRevoke: boolean
  selectedKeyCount: number
  confirmingBulkRevokeHooks: boolean
  selectedHookCount: number
  confirmingRevokeKey?: IntegrationKey
  confirmingRevokeHook?: CompanyWebhook
}>()

const emit = defineEmits<{
  closeBulkRevokeKeys: []
  confirmBulkRevokeKeys: []
  closeBulkRevokeHooks: []
  confirmBulkRevokeHooks: []
  closeRevokeKey: []
  confirmRevokeKey: []
  closeRevokeHook: []
  confirmRevokeHook: []
}>()
</script>

<template>
  <UModal
    :open="confirmingBulkRevoke"
    title="Ausgewählte API-Schlüssel widerrufen"
    :description="`${selectedKeyCount} aktive API-Schlüssel.`"
    @update:open="
      (open) => {
        if (!open && !busy) emit('closeBulkRevokeKeys')
      }
    "
  >
    <template #body>
      <p class="text-sm text-muted">
        Alle Anfragen mit den ausgewählten Schlüsseln werden sofort abgelehnt. Diese Aktion kann nicht
        rückgängig gemacht werden.
      </p>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="emit('closeBulkRevokeKeys')"
        >
          Abbrechen
        </UButton>
        <UButton
          color="error"
          variant="solid"
          class="rounded-full"
          :disabled="busy"
          @click="emit('confirmBulkRevokeKeys')"
        >
          Widerrufen bestätigen
        </UButton>
      </div>
    </template>
  </UModal>

  <UModal
    :open="confirmingBulkRevokeHooks"
    title="Ausgewählte Webhooks widerrufen"
    :description="`${selectedHookCount} aktive Webhooks.`"
    @update:open="
      (open) => {
        if (!open && !busy) emit('closeBulkRevokeHooks')
      }
    "
  >
    <template #body>
      <p class="text-sm text-muted">
        Ausstehende Zustellungen an die ausgewählten Zielaliase werden abgebrochen.
      </p>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="emit('closeBulkRevokeHooks')"
        >
          Abbrechen
        </UButton>
        <UButton
          color="error"
          variant="solid"
          class="rounded-full"
          :disabled="busy"
          @click="emit('confirmBulkRevokeHooks')"
        >
          Widerrufen bestätigen
        </UButton>
      </div>
    </template>
  </UModal>

  <UModal
    :open="!!confirmingRevokeKey"
    :dismissible="!busy"
    :close="!busy"
    title="API-Schlüssel widerrufen"
    :description="confirmingRevokeKey?.label || 'Ausgewählter API-Schlüssel.'"
    @update:open="
      (open) => {
        if (!open && !busy) emit('closeRevokeKey')
      }
    "
  >
    <template #body>
      <p class="text-sm text-muted">
        Anfragen mit diesem Schlüssel werden sofort abgelehnt. Diese Aktion kann nicht rückgängig gemacht
        werden.
      </p>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="emit('closeRevokeKey')"
        >
          Abbrechen
        </UButton>
        <UButton
          color="error"
          variant="solid"
          class="rounded-full"
          :disabled="busy"
          @click="emit('confirmRevokeKey')"
        >
          Widerrufen bestätigen
        </UButton>
      </div>
    </template>
  </UModal>

  <UModal
    :open="!!confirmingRevokeHook"
    :dismissible="!busy"
    :close="!busy"
    title="Webhook widerrufen"
    :description="confirmingRevokeHook?.destination || 'Ausgewählter Webhook.'"
    @update:open="
      (open) => {
        if (!open && !busy) emit('closeRevokeHook')
      }
    "
  >
    <template #body>
      <p class="text-sm text-muted">Ausstehende Zustellungen an diesen Zielalias werden abgebrochen.</p>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="emit('closeRevokeHook')"
        >
          Abbrechen
        </UButton>
        <UButton
          color="error"
          variant="solid"
          class="rounded-full"
          :disabled="busy"
          @click="emit('confirmRevokeHook')"
        >
          Widerrufen bestätigen
        </UButton>
      </div>
    </template>
  </UModal>
</template>
