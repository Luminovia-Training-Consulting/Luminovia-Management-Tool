<script setup lang="ts">
import ExportButton from '~/components/atoms/ExportButton.vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import { money } from '~/lib/finance'
import type { AccountingClaim } from '~/lib/finance-ledger-schema'

const search = defineModel<string>('search', { required: true })

const props = defineProps<{
  claims: AccountingClaim[]
  chosen: AccountingClaim[]
  sum: string
  more: boolean
  busy: boolean
}>()

const emit = defineEmits<{
  loadMetadata: [file: File]
  metadataTemplate: []
  search: []
  loadMore: []
  toggle: [item: AccountingClaim]
  adoptSum: []
}>()

function includes(item: AccountingClaim) {
  return props.chosen.some((x) => x.claim_id === item.claim_id)
}

function selectable(item: AccountingClaim) {
  const first = props.chosen[0]
  return (
    !first ||
    (props.chosen.length < 50 &&
      first.currency === item.currency &&
      first.organisation_id === item.organisation_id)
  )
}
</script>

<template>
  <PortalDisclosure content-class="space-y-2" label="Rechnungsdaten aus JSON übernehmen">
    <p>Die Auswahl ersetzt die Eingabefelder. Aufträge und PDF bitte separat prüfen.</p>
    <PortalFilePicker
      label="Rechnungsdaten aus JSON"
      accept=".json,application/json"
      :disabled="busy"
      @select="emit('loadMetadata', $event)"
    />
    <ExportButton format="json" variant="link" @click="emit('metadataTemplate')"
      >JSON-Vorlage herunterladen</ExportButton
    >
  </PortalDisclosure>
  <form class="flex flex-wrap gap-2" @submit.prevent="emit('search')">
    <SearchField
      v-model="search"
      class="min-w-0 flex-1 basis-44"
      maxlength="100"
      placeholder="Aufträge suchen"
      label="Aufträge suchen"
      :disabled="busy"
    />
    <UButton type="submit" color="neutral" variant="outline" :disabled="busy">Suchen</UButton>
  </form>
  <p v-if="!busy && !claims.length">Keine offenen Aufträge gefunden.</p>
  <div class="grid max-h-60 gap-2 overflow-auto">
    <UButton
      v-for="item in claims"
      :key="item.claim_id"
      class="h-auto whitespace-normal break-words py-2"
      :disabled="busy || (!includes(item) && !selectable(item))"
      :color="includes(item) ? 'primary' : 'neutral'"
      :variant="includes(item) ? 'soft' : 'outline'"
      :aria-pressed="includes(item)"
      @click="emit('toggle', item)"
      >{{ includes(item) ? '✓ ' : '' }}{{ item.organisation_name }} · {{ item.title }} ·
      {{ money(item.accepted_charge, item.currency) }}</UButton
    >
    <InfiniteSentinel v-if="more && !busy" margin="120px" @visible="emit('loadMore')" />
  </div>
  <p>{{ chosen.length }} von maximal 50 Aufträgen · Eine Firma und Währung</p>
  <div v-if="chosen[0]" class="space-y-1">
    <p>{{ chosen[0].organisation_name }} · Vereinbart {{ money(sum, chosen[0].currency) }}</p>
    <UButton
      v-for="item in chosen"
      :key="item.claim_id"
      color="neutral"
      variant="ghost"
      class="whitespace-normal"
      :disabled="busy"
      @click="emit('toggle', item)"
      >{{ item.title }} entfernen</UButton
    >
    <UButton color="neutral" variant="outline" :disabled="busy" @click="emit('adoptSum')"
      >Summe übernehmen</UButton
    >
  </div>
</template>
