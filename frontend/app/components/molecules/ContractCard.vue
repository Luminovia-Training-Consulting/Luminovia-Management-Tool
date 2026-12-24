<script setup lang="ts">
import { computed } from 'vue'
import { Eye, Trash2 } from 'lucide-vue-next'
import Disclosure from '~/components/ui/Disclosure.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import { contractStatusLabel, type Contract } from '~/lib/contracts'
import { getDateTimeFormatter } from '~/lib/format-cache'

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

function statusVariant(status: string) {
  if (status === 'active') return 'success'
  if (status === 'expired' || status === 'archived' || status === 'inactive' || status === 'superseded')
    return 'neutral'
  if (status === 'cancelled' || status === 'terminated') return 'destructive'
  if (status === 'pending') return 'warning'
  return 'outline'
}
</script>
<template>
  <Card
    :accent="contract.status === 'active' ? 'mint' : 'slate'"
    class="list-row-virtual grid min-w-0 gap-2 rounded-2xl text-sm"
  >
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex min-w-0 items-center gap-2">
        <Checkbox
          v-if="selectable"
          class="shrink-0"
          :model-value="Boolean(selected)"
          :disabled="busy"
          :aria-label="contract.title + ' auswählen'"
          @update:model-value="emit('toggleSelect', contract.id, Boolean($event))"
        />
        <h3 class="font-display font-semibold wrap-anywhere">{{ contract.title }}</h3>
      </div>
      <div class="flex flex-wrap items-center gap-1.5">
        <Badge :variant="statusVariant(contract.status)">{{ contractStatusLabel(contract.status) }}</Badge>
        <Badge v-if="isExpiringSoon" variant="warning">Bald ablaufend</Badge>
        <Badge :variant="contract.acknowledged_at ? 'success' : 'warning'">
          {{ contract.acknowledged_at ? 'Bestätigt' : 'Bestätigung offen' }}
        </Badge>
      </div>
    </div>
    <p v-if="manager" class="font-medium wrap-anywhere">{{ contract.user_name }}</p>
    <p class="text-muted-foreground tabular-nums">
      {{ contract.kind === 'master' ? 'Hauptvertrag' : 'Nachtrag' }} · Version {{ contract.version }} ·
      {{ display(contract.effective_from) }}
      {{ contract.expires_at ? 'bis ' + display(contract.expires_at) : '· unbefristet' }}
    </p>
    <Disclosure v-if="contract.sha256" label="SHA-256">
      <code class="wrap-anywhere">{{ contract.sha256 }}</code>
    </Disclosure>
    <p v-if="contract.acknowledged_at" class="text-muted-foreground tabular-nums">
      Empfang bestätigt am {{ display(contract.acknowledged_at) }}
    </p>
    <div class="flex flex-wrap gap-2">
      <Button
        v-if="hasPdf"
        size="sm"
        shape="pill"
        variant="tinted"
        :disabled="busy"
        @click="emit('preview', contract)"
        ><Eye aria-hidden="true" />Vorschau</Button
      >
      <Button
        v-if="hasPdf"
        size="sm"
        shape="pill"
        variant="outline"
        :disabled="busy"
        @click="emit('download', contract)"
        >PDF herunterladen</Button
      >
      <Button
        v-if="manager && !mine"
        size="sm"
        shape="pill"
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
        }}</Button
      >
      <Button
        v-if="isOwn && !contract.acknowledged_at && contract.sha256 && contract.document_version_id"
        size="sm"
        shape="pill"
        :disabled="busy"
        @click="emit('update', contract, 'receipt')"
        >{{
          confirmKey === 'receipt' + contract.id
            ? 'Ich bestätige den Empfang dieser Version'
            : 'Empfang bestätigen'
        }}</Button
      >
      <Button
        v-if="deletable"
        size="sm"
        shape="pill"
        variant="outline"
        class="border-danger/35 text-danger hover:border-danger/60 hover:bg-danger/10 hover:text-danger"
        :disabled="busy"
        @click="emit('remove', contract)"
        ><Trash2 aria-hidden="true" />Vertrag löschen</Button
      >
      <Button
        v-if="confirmKey.endsWith(contract.id)"
        variant="ghost"
        size="sm"
        shape="pill"
        :disabled="busy"
        @click="emit('cancelConfirm')"
        >Abbrechen</Button
      >
    </div>
  </Card>
</template>
