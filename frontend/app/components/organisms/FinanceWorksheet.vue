<script setup lang="ts">
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import { computed, ref, toRaw, watch } from 'vue'
import {
  maximumSettlementUnits,
  settlementReasons,
  nonTeachingSettlementReasons,
  type SettlementUnit,
} from '../../../shared/finance/invoice-settlement'
import { frameworkPaymentDates } from '../../../shared/finance/framework-payment-dates'
import { pairs } from '../../../shared/finance/settlement-text'
import { emptyUnit, calculateSummary, type WorksheetSummary } from '~/lib/finance-worksheet'
import { type financeCurrencies, invoiceDate } from '~/lib/finance'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
const props = defineProps<{ currency: (typeof financeCurrencies)[number]; disabled: boolean }>()
const attachment = defineModel<WorksheetSummary>()
const rowKeys = new WeakMap<object, number>()
let nextRowKey = 1
function rowKey(item: object): number {
  const raw = toRaw(item)
  let key = rowKeys.get(raw)
  if (key === undefined) {
    key = nextRowKey++
    rowKeys.set(raw, key)
  }
  return key
}
const zone = ref(''),
  units = ref([emptyUnit()]),
  verified = ref(false)
const result = ref<ReturnType<typeof calculateSummary>>()
watch(
  [units, zone, () => props.currency],
  () => {
    result.value = attachment.value = undefined
    verified.value = false
  },
  { deep: true, flush: 'sync' },
)
watch(verified, (v) => {
  if (!v) attachment.value = undefined
})
const t = (key: keyof typeof pairs) => pairs[key][0]
const dates = ref({ firstDelivered: '', lastAgreed: '', customerReceipt: '', correctInvoice: '' })
const due = computed(() =>
  frameworkPaymentDates(
    dates.value.firstDelivered,
    dates.value.lastAgreed,
    dates.value.customerReceipt,
    dates.value.correctInvoice,
  ),
)
const deadlineKeys = ['interim', 'final', 'customer', 'shortNotice'] as const
const kinds = ['teaching', 'assessment', 'nonTeaching'] as const
const kindItems = computed(() => kinds.map((kind) => ({ label: t(kind), value: kind })))
function reasonItems(kind: SettlementUnit['kind']) {
  const list = kind === 'nonTeaching' ? nonTeachingSettlementReasons : settlementReasons
  return [selectItem(t('choose'), ''), ...list.map((reason) => selectItem(t(reason), reason))]
}
function onKindChange(unit: SettlementUnit, value: unknown) {
  const next = kinds.find((item) => item === String(value ?? ''))
  if (next) unit.kind = next
  unit.reason = ''
}
function onReasonChange(unit: SettlementUnit, value: unknown) {
  const next = fromSelectValue(value)
  const list = unit.kind === 'nonTeaching' ? nonTeachingSettlementReasons : settlementReasons
  unit.reason = list.find((item) => item === next) ?? ''
}
const unitLabel = (i: number) => t('unit').replace('{{count}}', String(i + 1))
</script>
<template>
  <PortalDisclosure class="text-sm" trigger-class="font-semibold" content-class="space-y-3">
    <template #summary>{{ t('title') }}</template>
    <fieldset class="space-y-3" :disabled="disabled">
      <p>{{ t('scope') }}</p>
      <label class="block">{{ t('zone') }}<UInput v-model="zone" placeholder="Europe/Berlin" /></label>
      <fieldset v-for="(unit, i) in units" :key="rowKey(unit)" class="space-y-2 border-t pt-2">
        <legend class="font-medium">{{ unitLabel(i) }}</legend>
        <label class="block"
          >{{ t('kind')
          }}<USelect
            :model-value="unit.kind"
            :items="kindItems"
            value-key="value"
            label-key="label"
            @update:model-value="onKindChange(unit, $event)"
        /></label>
        <label class="block">{{ t('day') }}<UInput v-model="unit.day" type="date" /></label>
        <label v-if="unit.kind === 'assessment'" class="block"
          >{{ t('assessmentReference') }}<UInput v-model="unit.assessmentReference"
        /></label>
        <label class="block"
          >{{ t('reason')
          }}<USelect
            :model-value="toSelectValue(unit.reason)"
            :items="reasonItems(unit.kind)"
            value-key="value"
            label-key="label"
            @update:model-value="onReasonChange(unit, $event)"
        /></label>
        <label class="block"
          >{{ t('agreedFee') }} ({{ currency }})<UInput v-model="unit.agreedFee" inputmode="decimal"
        /></label>
        <label class="block"
          >{{ t('credited') }} ({{ currency }})<UInput v-model="unit.credited" inputmode="decimal"
        /></label>
        <p class="text-muted">{{ t('creditHint') }}</p>
        <template v-if="unit.reason === 'customer' || unit.reason === 'customerNonTeaching'">
          <p>{{ unit.reason === 'customer' ? t('customerHint') : t('nonTeachingHint') }}</p>
          <label class="block"
            >{{ t('originalCustomerFee') }}<UInput v-model="unit.originalCustomerFee" inputmode="decimal"
          /></label>
          <label class="block"
            >{{
              unit.reason === 'customer'
                ? t('receivedCustomerCompensation')
                : t('receivedNonTeachingCompensation')
            }}<UInput v-model="unit.receivedCustomerCompensation" inputmode="decimal"
          /></label>
        </template>
        <template v-if="unit.reason === 'timely' || unit.reason === 'shortNotice'">
          <p>{{ t('offsetHint') }}</p>
          <label class="block"
            >{{ t('scheduled') }}<UInput v-model="unit.scheduled" placeholder="2026-03-20T10:00+01:00"
          /></label>
          <label class="block"
            >{{ t('receivedNotice')
            }}<UInput v-model="unit.receivedNotice" placeholder="2026-03-13T10:00+01:00"
          /></label>
        </template>
        <UButton v-if="units.length > 1" color="neutral" variant="outline" @click="units.splice(i, 1)">{{
          t('remove')
        }}</UButton>
      </fieldset>
      <div class="flex flex-wrap gap-2">
        <UButton
          color="neutral"
          variant="outline"
          :disabled="units.length >= maximumSettlementUnits"
          @click="units.push(emptyUnit())"
          >{{ t('add') }}</UButton
        >
        <UButton color="neutral" variant="soft" @click="result = calculateSummary(units, zone, currency)">{{
          t('check')
        }}</UButton>
      </div>
      <p v-if="result?.error" role="alert">{{ result.error }}</p>
      <template v-if="result?.summary">
        <p class="whitespace-pre-line">{{ result.summary.text }}</p>
        <UCheckbox v-model="verified" :disabled="disabled" :label="t('confirm')" />
        <UButton v-if="!attachment" :disabled="!verified" @click="attachment = result.summary">{{
          t('attach')
        }}</UButton>
        <UButton v-else color="neutral" variant="outline" @click="attachment = undefined">{{
          t('detach')
        }}</UButton>
      </template>
      <PortalDisclosure trigger-class="font-semibold" content-class="space-y-2">
        <template #summary>{{ t('paymentDates') }}</template>
        <p>{{ t('paymentDatesScope') }}</p>
        <label v-for="(_, key) in dates" :key="key" class="block"
          >{{ t(key) }}<UInput v-model="dates[key]" type="date"
        /></label>
        <p v-if="!due.validOrder" role="alert">{{ t('paymentDatesOrder') }}</p>
        <template v-for="key in deadlineKeys" :key="key"
          ><p v-if="due[key]">{{ t(`deadline_${key}`) }} {{ invoiceDate(due[key]!) }}</p></template
        >
      </PortalDisclosure>
    </fieldset>
  </PortalDisclosure>
</template>
