<script setup lang="ts">
import { computed } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import { contractStatusLabel, type Contract } from '~/lib/contracts'
import { getDateTimeFormatter } from '~/lib/format-cache'
import { portalCardClass } from '~/lib/tones'

const EXPIRING_SOON_MS = 30 * 86_400_000

const props = defineProps<{
  contract: Contract
  manager: boolean
  mine: boolean
  isOwn: boolean
  busy: boolean
  confirmKey: string
  deletable?: boolean
  selectable?: boolean
  selected?: boolean
  timeZone?: string
}>()
const emit = defineEmits<{
  preview: [contract: Contract]
  download: [contract: Contract]
  update: [contract: Contract, action: 'status' | 'receipt']
  cancelConfirm: []
  remove: [contract: Contract]
  toggleSelect: [id: string, checked: boolean]
}>()

const resolvedTimeZone = computed(
  () => props.timeZone || Intl.DateTimeFormat().resolvedOptions().timeZone || 'Europe/Berlin',
)
const date = computed(() => {
  try {
    return getDateTimeFormatter('de-DE', {
      dateStyle: 'medium',
      timeStyle: 'short',
      timeZone: resolvedTimeZone.value,
    })
  } catch {
    return getDateTimeFormatter('de-DE', {
      dateStyle: 'medium',
      timeStyle: 'short',
      timeZone: 'Europe/Berlin',
    })
  }
})
const display = (instant: string) => date.value.format(new Date(instant))

const isPastExpiry = computed(() =>
  Boolean(props.contract.expires_at && Date.parse(props.contract.expires_at) <= Date.now()),
)
const isExpiringSoon = computed(() => {
  if (props.contract.status !== 'active' || !props.contract.expires_at) return false
  const expiresMs = Date.parse(props.contract.expires_at)
  const now = Date.now()
  return Number.isFinite(expiresMs) && expiresMs > now && expiresMs - now <= EXPIRING_SOON_MS
})
const hasPdf = computed(() =>
  Boolean(props.contract.sha256 && props.contract.document_id && props.contract.document_version_id),
)
const statusActionDisabled = computed(
  () => props.busy || (props.contract.status !== 'active' && isPastExpiry.value),
)

function statusBadgeProps(status: string): {
  color: 'success' | 'neutral' | 'error' | 'warning'
  variant: 'subtle' | 'outline'
} {
  if (status === 'active') return { color: 'success', variant: 'subtle' }
  if (status === 'expired' || status === 'archived' || status === 'inactive' || status === 'superseded')
    return { color: 'neutral', variant: 'outline' }
  if (status === 'cancelled' || status === 'terminated') return { color: 'error', variant: 'subtle' }
  if (status === 'pending') return { color: 'warning', variant: 'subtle' }
  return { color: 'neutral', variant: 'outline' }
}
</script>
<template>
  <UCard
    :class="[
      portalCardClass({ accent: contract.status === 'active' ? 'mint' : 'slate' }),
      'list-row-virtual rounded-2xl text-sm',
    ]"
    :ui="{ body: 'grid min-w-0 gap-2 p-5' }"
  >
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex min-w-0 items-center gap-2">
        <UCheckbox
          v-if="selectable"
          class="shrink-0"
          :model-value="Boolean(selected)"
          :disabled="busy"
          :aria-label="contract.title + ' auswählen'"
          @update:model-value="emit('toggleSelect', contract.id, $event === true)"
        />
        <h3 class="font-display font-semibold wrap-anywhere">{{ contract.title }}</h3>
      </div>
      <div class="flex flex-wrap items-center gap-1.5">
        <UBadge v-bind="statusBadgeProps(contract.status)">{{ contractStatusLabel(contract.status) }}</UBadge>
        <UBadge v-if="isExpiringSoon" color="warning" variant="subtle">Bald ablaufend</UBadge>
        <UBadge :color="contract.acknowledged_at ? 'success' : 'warning'" variant="subtle">
          {{ contract.acknowledged_at ? 'Bestätigt' : 'Bestätigung offen' }}
        </UBadge>
      </div>
    </div>
    <p v-if="manager" class="font-medium wrap-anywhere">{{ contract.user_name }}</p>
    <p class="text-muted-foreground tabular-nums">
      {{ contract.kind === 'master' ? 'Hauptvertrag' : 'Nachtrag' }} · Version {{ contract.version }} ·
      {{ display(contract.effective_from) }}
      {{ contract.expires_at ? 'bis ' + display(contract.expires_at) : '· unbefristet' }}
    </p>
    <PortalDisclosure v-if="contract.sha256" label="SHA-256">
      <code class="wrap-anywhere">{{ contract.sha256 }}</code>
    </PortalDisclosure>
    <p v-if="contract.acknowledged_at" class="text-muted-foreground tabular-nums">
      Empfang bestätigt am {{ display(contract.acknowledged_at) }}
    </p>
    <div class="flex flex-wrap gap-2">
      <UButton
        v-if="hasPdf"
        size="sm"
        class="rounded-full"
        color="primary"
        variant="soft"
        icon="i-lucide-eye"
        :disabled="busy"
        @click="emit('preview', contract)"
        >Vorschau</UButton
      >
      <UButton
        v-if="hasPdf"
        size="sm"
        class="rounded-full"
        color="neutral"
        variant="outline"
        :disabled="busy"
        @click="emit('download', contract)"
        >PDF herunterladen</UButton
      >
      <UButton
        v-if="manager && !mine"
        size="sm"
        class="rounded-full"
        color="neutral"
        variant="outline"
        :disabled="statusActionDisabled"
        :title="
          contract.status !== 'active' && isPastExpiry
            ? 'Abgelaufene Verträge können nicht aktiviert werden.'
            : undefined
        "
        @click="emit('update', contract, 'status')"
        >{{
          confirmKey === 'status' + contract.id
            ? 'Statusänderung bestätigen'
            : contract.status === 'active'
              ? 'Vertrag beenden'
              : 'Vertrag aktivieren'
        }}</UButton
      >
      <UButton
        v-if="isOwn && !contract.acknowledged_at && contract.sha256 && contract.document_version_id"
        size="sm"
        class="rounded-full"
        color="primary"
        variant="solid"
        :disabled="busy"
        @click="emit('update', contract, 'receipt')"
        >{{
          confirmKey === 'receipt' + contract.id
            ? 'Ich bestätige den Empfang dieser Version'
            : 'Empfang bestätigen'
        }}</UButton
      >
      <UButton
        v-if="deletable"
        size="sm"
        color="error"
        variant="outline"
        icon="i-lucide-trash-2"
        class="rounded-full border-danger/35 text-danger hover:border-danger/60 hover:bg-danger/10 hover:text-danger"
        :disabled="busy"
        @click="emit('remove', contract)"
        >Vertrag löschen</UButton
      >
      <UButton
        v-if="confirmKey.endsWith(contract.id)"
        color="neutral"
        variant="ghost"
        size="sm"
        class="rounded-full"
        :disabled="busy"
        @click="emit('cancelConfirm')"
        >Abbrechen</UButton
      >
    </div>
  </UCard>
</template>
