<script setup lang="ts">
import { Trash2 } from 'lucide-vue-next'
import Disclosure from '~/components/ui/Disclosure.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import type { Contract } from '~/lib/contracts'

defineProps<{
  contract: Contract
  manager: boolean
  mine: boolean
  isOwn: boolean
  busy: boolean
  confirmKey: string
  deletable?: boolean
}>()
const emit = defineEmits<{
  download: [contract: Contract]
  update: [contract: Contract, action: 'status' | 'receipt']
  cancelConfirm: []
  remove: [contract: Contract]
}>()

const date = new Intl.DateTimeFormat('de', {
  dateStyle: 'medium',
  timeStyle: 'short',
  timeZone: 'Europe/Berlin',
})
const display = (instant: string) => date.format(new Date(instant))
</script>
<template>
  <Card class="grid min-w-0 gap-2 text-sm">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-semibold wrap-anywhere">{{ contract.title }}</h3>
      <Badge variant="outline">{{
        contract.status === 'active'
          ? 'Aktiv'
          : contract.status === 'expired'
            ? 'Abgelaufen'
            : contract.status
      }}</Badge>
    </div>
    <p v-if="manager" class="wrap-anywhere">{{ contract.user_name }}</p>
    <p>
      {{ contract.kind === 'master' ? 'Hauptvertrag' : 'Nachtrag' }} · Version {{ contract.version }} ·
      {{ display(contract.effective_from) }}
      {{ contract.expires_at ? 'bis ' + display(contract.expires_at) : '· unbefristet' }}
    </p>
    <Disclosure v-if="contract.sha256" label="SHA-256">
      <code class="wrap-anywhere">{{ contract.sha256 }}</code>
    </Disclosure>
    <p v-if="contract.acknowledged_at">Empfang bestätigt am {{ display(contract.acknowledged_at) }}</p>
    <div class="flex flex-wrap gap-2">
      <Button
        v-if="contract.sha256 && contract.document_id && contract.document_version_id"
        size="sm"
        variant="outline"
        :disabled="busy"
        @click="emit('download', contract)"
        >PDF herunterladen</Button
      >
      <Button
        v-if="manager && !mine"
        size="sm"
        variant="outline"
        :disabled="busy"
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
        :disabled="busy"
        @click="emit('cancelConfirm')"
        >Abbrechen</Button
      >
    </div>
  </Card>
</template>
