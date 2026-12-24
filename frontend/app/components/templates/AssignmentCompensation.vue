<script setup lang="ts">
import { ref, watch } from 'vue'
import { money } from '~/lib/finance'
import { getNumberFormatter } from '~/lib/format-cache'
import { kinds, readAcceptedBreakdown } from '~/lib/compensation'
import { useScopedRead } from '~/composables/useScopedRead'
import { useScopedRpc } from '~/composables/useScopedRpc'
import AsyncState from '~/components/molecules/AsyncState.vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
const props = defineProps<{ claim: string }>()
const open = ref(false)
watch(
  () => props.claim,
  () => {
    open.value = false
  },
  { flush: 'sync' },
)
const { request, online } = useScopedRpc(() => open.value)
const { value, state, reload } = useScopedRead(request, () => props.claim, readAcceptedBreakdown, 60000, {
  cacheKey: 'assignment-compensation',
})
const units = getNumberFormatter('de-DE', { maximumFractionDigits: 4 })
</script>
<template>
  <PortalDisclosure v-model:open="open" label="Vereinbarte Honorarbestandteile">
    <AsyncState v-if="value === undefined" :state="online ? state : 'unavailable'" @retry="reload" />
    <p v-else-if="!value" class="text-sm text-muted-foreground">
      Für diesen Auftrag ist keine separate Aufteilung hinterlegt.
    </p>
    <dl v-else class="grid gap-3 text-sm">
      <div class="flex flex-wrap justify-between gap-2">
        <dt>Grundhonorar</dt>
        <dd class="font-mono">{{ money(value.base_amount, value.currency) }}</dd>
      </div>
      <div v-for="(row, index) in value.components" :key="index" class="flex flex-wrap justify-between gap-2">
        <dt class="wrap-anywhere">{{ row.label || kinds[row.kind] }} · {{ units.format(row.units) }}</dt>
        <dd class="font-mono">{{ money(row.amount, value.currency) }}</dd>
      </div>
      <div class="flex flex-wrap justify-between gap-2 border-t pt-2 font-semibold">
        <dt>Gesamt</dt>
        <dd class="font-mono">{{ money(value.total_amount, value.currency) }}</dd>
      </div>
    </dl>
  </PortalDisclosure>
</template>
