<script setup lang="ts">
import Disclosure from '~/components/ui/Disclosure.vue'
import { computed, ref, watch } from 'vue'
import {
  maximumSettlementUnits,
  settlementReasons,
  nonTeachingSettlementReasons,
} from '../../../shared/finance/invoice-settlement'
import { frameworkPaymentDates } from '../../../shared/finance/framework-payment-dates'
import { pairs } from '../../../shared/finance/settlement-text'
import { emptyUnit, calculateSummary, type WorksheetSummary } from '~/lib/finance-worksheet'
import { type financeCurrencies, invoiceDate } from '~/lib/finance'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import Button from '~/components/ui/Button.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
const props = defineProps<{ currency: (typeof financeCurrencies)[number]; disabled: boolean }>()
const attachment = defineModel<WorksheetSummary>()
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
const unitLabel = (i: number) => t('unit').replace('{{count}}', String(i + 1))
</script>
<template>
  <Disclosure class="text-sm" trigger-class="font-semibold" content-class="space-y-3">
    <template #summary>{{ t('title') }}</template>
    <fieldset class="space-y-3" :disabled="disabled">
      <p>{{ t('scope') }}</p>
      <label class="block">{{ t('zone') }}<Input v-model="zone" placeholder="Europe/Berlin" /></label>
      <fieldset v-for="(unit, i) in units" :key="i" class="space-y-2 border-t pt-2">
        <legend class="font-medium">{{ unitLabel(i) }}</legend>
        <label class="block"
          >{{ t('kind')
          }}<Select v-model="unit.kind" @change="unit.reason = ''"
            ><option v-for="kind in kinds" :key="kind" :value="kind">{{ t(kind) }}</option></Select
          ></label
        >
        <label class="block">{{ t('day') }}<Input v-model="unit.day" type="date" /></label>
        <label v-if="unit.kind === 'assessment'" class="block"
          >{{ t('assessmentReference') }}<Input v-model="unit.assessmentReference"
        /></label>
        <label class="block"
          >{{ t('reason')
          }}<Select v-model="unit.reason"
            ><option value="">{{ t('choose') }}</option>
            <option
              v-for="reason in unit.kind === 'nonTeaching' ? nonTeachingSettlementReasons : settlementReasons"
              :value="reason"
              :key="reason"
            >
              {{ t(reason) }}
            </option></Select
          ></label
        >
        <label class="block"
          >{{ t('agreedFee') }} ({{ currency }})<Input v-model="unit.agreedFee" inputmode="decimal"
        /></label>
        <label class="block"
          >{{ t('credited') }} ({{ currency }})<Input v-model="unit.credited" inputmode="decimal"
        /></label>
        <p class="text-muted-foreground">{{ t('creditHint') }}</p>
        <template v-if="unit.reason === 'customer' || unit.reason === 'customerNonTeaching'">
          <p>{{ unit.reason === 'customer' ? t('customerHint') : t('nonTeachingHint') }}</p>
          <label class="block"
            >{{ t('originalCustomerFee') }}<Input v-model="unit.originalCustomerFee" inputmode="decimal"
          /></label>
          <label class="block"
            >{{
              unit.reason === 'customer'
                ? t('receivedCustomerCompensation')
                : t('receivedNonTeachingCompensation')
            }}<Input v-model="unit.receivedCustomerCompensation" inputmode="decimal"
          /></label>
        </template>
        <template v-if="unit.reason === 'timely' || unit.reason === 'shortNotice'">
          <p>{{ t('offsetHint') }}</p>
          <label class="block"
            >{{ t('scheduled') }}<Input v-model="unit.scheduled" placeholder="2026-03-20T10:00+01:00"
          /></label>
          <label class="block"
            >{{ t('receivedNotice')
            }}<Input v-model="unit.receivedNotice" placeholder="2026-03-13T10:00+01:00"
          /></label>
        </template>
        <Button v-if="units.length > 1" variant="outline" @click="units.splice(i, 1)">{{
          t('remove')
        }}</Button>
      </fieldset>
      <div class="flex flex-wrap gap-2">
        <Button
          variant="outline"
          :disabled="units.length >= maximumSettlementUnits"
          @click="units.push(emptyUnit())"
          >{{ t('add') }}</Button
        >
        <Button variant="secondary" @click="result = calculateSummary(units, zone, currency)">{{
          t('check')
        }}</Button>
      </div>
      <p v-if="result?.error" role="alert">{{ result.error }}</p>
      <template v-if="result?.summary">
        <p class="whitespace-pre-line">{{ result.summary.text }}</p>
        <Checkbox v-model="verified" :disabled="disabled">{{ t('confirm') }}</Checkbox>
        <Button v-if="!attachment" :disabled="!verified" @click="attachment = result.summary">{{
          t('attach')
        }}</Button>
        <Button v-else variant="outline" @click="attachment = undefined">{{ t('detach') }}</Button>
      </template>
      <Disclosure trigger-class="font-semibold" content-class="space-y-2">
        <template #summary>{{ t('paymentDates') }}</template>
        <p>{{ t('paymentDatesScope') }}</p>
        <label v-for="(_, key) in dates" :key="key" class="block"
          >{{ t(key) }}<Input v-model="dates[key]" type="date"
        /></label>
        <p v-if="!due.validOrder" role="alert">{{ t('paymentDatesOrder') }}</p>
        <template v-for="key in deadlineKeys" :key="key"
          ><p v-if="due[key]">{{ t(`deadline_${key}`) }} {{ invoiceDate(due[key]!) }}</p></template
        >
      </Disclosure>
    </fieldset>
  </Disclosure>
</template>
