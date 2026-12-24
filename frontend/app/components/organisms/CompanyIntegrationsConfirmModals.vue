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
    v-if="confirmingBulkRevoke"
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
      <p class="text-sm text-muted-foreground">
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
    v-if="confirmingBulkRevokeHooks"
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
      <p class="text-sm text-muted-foreground">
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
    v-if="confirmingRevokeKey"
    :open="!!confirmingRevokeKey"
    title="API-Schlüssel widerrufen"
    :description="confirmingRevokeKey.label"
    @update:open="
      (open) => {
        if (!open) emit('closeRevokeKey')
      }
    "
  >
    <template #body>
      <p class="text-sm text-muted-foreground">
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
    v-if="confirmingRevokeHook"
    :open="!!confirmingRevokeHook"
    title="Webhook widerrufen"
    :description="confirmingRevokeHook.destination"
    @update:open="
      (open) => {
        if (!open) emit('closeRevokeHook')
      }
    "
  >
    <template #body>
      <p class="text-sm text-muted-foreground">
        Ausstehende Zustellungen an diesen Zielalias werden abgebrochen.
      </p>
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
