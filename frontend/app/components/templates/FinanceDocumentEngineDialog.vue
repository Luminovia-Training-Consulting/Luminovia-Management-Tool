<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { onScopeDispose, watch } from 'vue'
import { usePortalAuth } from '~/composables/usePortalAuth'
import * as fe from '~/lib/finance-engine'

const props = withDefaults(
  defineProps<{
    open: boolean
    initialTab?: fe.FinanceEngineTab
    initialInvoice?: fe.FinanceEngineInvoiceSeed | null
    invoices?: readonly fe.FinanceEngineInvoiceSeed[]
  }>(),
  { initialTab: 'einvoice', initialInvoice: null, invoices: () => [] },
)
const emit = defineEmits<{ 'update:open': [value: boolean] }>()
const { session } = usePortalAuth()
const config = useRuntimeConfig().public
const controller = new AbortController()
onScopeDispose(() => controller.abort())

const m = fe.createFinanceEngineDialogModel({
  initialTab: props.initialTab,
  getInvoices: () => props.invoices,
  getAuth: () => {
    if (!session.value?.access_token) throw new Error('Keine aktive Sitzung gefunden.')
    return {
      baseUrl: config.supabaseUrl,
      accessToken: session.value.access_token,
      apikey: config.supabasePublishableKey || undefined,
      signal: controller.signal,
    }
  },
})

watch(m.chart, (next) => fe.writeStoredChartOfAccounts(next))
watch(
  () => [props.open, props.initialTab, props.initialInvoice] as const,
  ([isOpen, tab, seed]) => {
    if (!isOpen) return
    m.activeTab.value = tab
    m.errorText.value = m.statusText.value = ''
    m.chart.value = fe.readStoredChartOfAccounts()
    m.applySeed(seed ?? props.invoices[0])
  },
  { immediate: true },
)
</script>

<template>
  <UModal
    :open="open"
    title="Finanz-Dokumenten-Engine"
    description="E-Rechnung, SEPA pain.001, Mahnwesen (§ 288 BGB) sowie SKR03/04 & EZB-Kurse."
    :ui="{
      content: 'max-h-[min(92dvh,58rem)] w-[min(64rem,calc(100%-2rem))] max-w-none',
      body: 'min-h-0 flex-1 overflow-y-auto space-y-4',
    }"
    @update:open="emit('update:open', $event)"
  >
    <template #body>
      <UAlert
        v-for="a in m.statusAlerts.value"
        :key="a.role"
        :color="a.color"
        variant="soft"
        :role="a.role"
        :title="a.title"
      />
      <UFormField v-if="m.seedItems.value.length && m.activeTab.value !== 'accounting'" label="Vorlage">
        <USelect
          :model-value="m.selectedSeed.value"
          :items="m.seedItems.value"
          value-key="value"
          label-key="label"
          @update:model-value="m.applySeed(props.invoices.find((i) => i.number === String($event)))"
        />
      </UFormField>
      <UTabs
        v-model="m.activeTab.value"
        :items="fe.ENGINE_DIALOG_TABS"
        aria-label="Dokumenten-Engine"
        :ui="{ content: 'space-y-4 pt-3' }"
      >
        <template #einvoice>
          <div class="grid gap-3 sm:grid-cols-4">
            <UFormField v-for="f in fe.EINVOICE_META_FIELDS" :key="f.key" :label="f.label">
              <USelect
                v-if="f.items"
                :model-value="m.ei[f.key]"
                :items="f.items"
                value-key="value"
                label-key="label"
                @update:model-value="m.setEi(f.key, String($event))"
              />
              <UInput
                v-else
                :model-value="m.ei[f.key]"
                :type="f.type"
                :placeholder="f.placeholder"
                :maxlength="f.maxlength"
                @update:model-value="m.setEi(f.key, String($event))"
              />
            </UFormField>
          </div>
          <div class="grid gap-3 sm:grid-cols-2">
            <UCard v-for="card in m.partyCards.value" :key="card.title" :ui="{ body: 'space-y-2 p-3' }">
              <div class="flex items-center justify-between">
                <p class="text-xs font-semibold">{{ card.title }}</p>
                <UBadge
                  v-if="card.badge"
                  :color="card.badge.color"
                  variant="soft"
                  size="xs"
                  :label="card.badge.label"
                />
              </div>
              <div class="grid grid-cols-3 gap-2">
                <UInput
                  v-for="f in card.fields"
                  :key="f.key"
                  v-model="m.ei[f.key]"
                  :placeholder="f.placeholder"
                  :maxlength="f.maxlength"
                  :class="f.span"
                />
              </div>
            </UCard>
          </div>
          <div class="flex items-center justify-between">
            <p class="text-xs font-semibold">Positionen</p>
            <UButton size="xs" variant="soft" icon="i-lucide-plus" @click="m.addLine">Position</UButton>
          </div>
          <div
            v-for="(line, idx) in m.eiLines.value"
            :key="idx"
            class="grid gap-2 rounded-xl border border-hairline p-2.5 sm:grid-cols-12"
          >
            <template v-for="f in fe.EINVOICE_LINE_FIELDS" :key="f.key">
              <USelect
                v-if="f.items"
                :model-value="line[f.key]"
                :items="f.items"
                value-key="value"
                label-key="label"
                :class="f.span"
                @update:model-value="m.patchLine(idx, f.key, String($event))"
              />
              <UInput
                v-else
                :model-value="line[f.key]"
                :placeholder="f.placeholder"
                :class="f.span"
                @update:model-value="m.patchLine(idx, f.key, String($event))"
              />
            </template>
            <UButton
              v-if="m.eiLines.value.length > 1"
              icon="i-lucide-trash-2"
              color="error"
              variant="ghost"
              size="xs"
              aria-label="Entfernen"
              @click="m.removeLine(idx)"
            />
          </div>
          <UAlert
            v-for="n in m.eiTotals.value.notices"
            :key="n"
            color="info"
            variant="soft"
            icon="i-lucide-scale"
            :title="n"
          />
          <div
            class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-hairline bg-elevated p-3 text-sm tabular-nums"
          >
            <span class="font-medium">{{ m.eiTotalsText.value }}</span>
            <UButton
              color="primary"
              icon="i-lucide-download"
              label="E-Rechnung laden"
              :loading="m.busy.value"
              @click="m.sendEinvoice"
            />
          </div>
        </template>
        <template #sepa>
          <div class="grid gap-3 sm:grid-cols-3">
            <UFormField v-for="f in fe.SEPA_BATCH_FIELDS" :key="f.key" :label="f.label">
              <UInput v-model="m.sepa[f.key]" :type="f.type" />
            </UFormField>
            <UFormField v-for="cf in m.sepaCheckFields.value" :key="cf.label" :label="cf.label">
              <UInput :model-value="cf.val" @update:model-value="cf.set(String($event))" />
              <UBadge
                v-if="cf.check"
                :color="cf.check.valid ? 'success' : 'error'"
                variant="soft"
                size="xs"
                class="mt-1"
              >
                {{ cf.text }}
              </UBadge>
            </UFormField>
            <UFormField label="Sammelbuchung">
              <USwitch v-model="m.sepa.batchBooking" label="BtchBookg" />
            </UFormField>
          </div>
          <div class="flex items-center justify-between">
            <p class="text-xs font-semibold">Überweisungen</p>
            <UButton size="xs" variant="soft" icon="i-lucide-plus" @click="m.addTx">Zahlung</UButton>
          </div>
          <div
            v-for="(tx, idx) in m.sepaTxs.value"
            :key="idx"
            class="grid gap-2 rounded-xl border border-hairline p-2.5 sm:grid-cols-12"
          >
            <UInput
              v-for="f in fe.SEPA_TX_FIELDS"
              :key="f.key"
              :model-value="tx[f.key]"
              :placeholder="f.placeholder"
              :class="f.span"
              @update:model-value="m.patchTx(idx, f.key, String($event))"
            />
            <UBadge
              v-if="tx.creditorIban.trim()"
              :color="m.txIbanValid(tx.creditorIban) ? 'success' : 'error'"
              variant="soft"
              size="xs"
              class="sm:col-span-1"
            >
              {{ m.txIbanValid(tx.creditorIban) ? 'OK' : '!' }}
            </UBadge>
            <UButton
              v-if="m.sepaTxs.value.length > 1"
              icon="i-lucide-trash-2"
              color="error"
              variant="ghost"
              size="xs"
              aria-label="Entfernen"
              class="sm:col-span-1"
              @click="m.removeTx(idx)"
            />
          </div>
          <div
            class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-hairline bg-elevated p-3 text-sm tabular-nums"
          >
            <span class="font-medium">{{ m.sepaSumText.value }}</span>
            <UButton color="primary" icon="i-lucide-download" :loading="m.busy.value" @click="m.sendSepa">
              SEPA-XML laden
            </UButton>
          </div>
        </template>
        <template #dunning>
          <div class="grid gap-3 sm:grid-cols-3">
            <UFormField v-for="f in fe.DUNNING_FIELDS" :key="f.key" :label="f.label">
              <USelect
                v-if="f.items"
                :model-value="m.dun[f.key]"
                :items="f.items"
                value-key="value"
                label-key="label"
                @update:model-value="m.setDun(f.key, String($event))"
              />
              <UInput
                v-else
                :model-value="m.dun[f.key]"
                :type="f.type"
                :placeholder="f.placeholder"
                @update:model-value="m.setDun(f.key, String($event))"
              />
            </UFormField>
          </div>
          <USwitch
            v-if="m.dun.customerType === 'business'"
            v-model="m.dun.b2bFlatFee"
            label="40,00 € Pauschale (§ 288 Abs. 5 BGB)"
          />
          <UCard v-if="m.dunPreview.value.ok" :ui="{ body: 'space-y-2 p-3 text-sm' }">
            <div class="flex items-center justify-between">
              <b>{{ m.dunPreview.value.assessment.stageLabelDe }}</b
              ><UBadge color="warning" variant="soft"
                >{{ m.dunPreview.value.assessment.overdueDays }} Tage</UBadge
              >
            </div>
            <dl class="divide-y divide-hairline/70 tabular-nums">
              <div
                v-for="r in m.dunRows.value"
                :key="r.label"
                :class="['flex justify-between py-1', r.strong && 'font-semibold']"
              >
                <dt :class="!r.strong && 'text-muted'">{{ r.label }}</dt>
                <dd>{{ r.value }}</dd>
              </div>
            </dl>
          </UCard>
          <UAlert
            v-else
            color="warning"
            variant="soft"
            icon="i-lucide-calendar-clock"
            :title="m.dunPreview.value.error"
          />
          <UButton
            color="primary"
            icon="i-lucide-download"
            class="ml-auto flex"
            :loading="m.busy.value"
            :disabled="!m.dunPreview.value.ok"
            label="Mahnungs-PDF laden"
            @click="m.sendDunning"
          />
        </template>
        <template #accounting>
          <UCard :ui="{ body: 'space-y-3 p-3' }">
            <div class="grid gap-3 sm:grid-cols-3">
              <UFormField v-for="s in m.mapSelects.value" :key="s.label" :label="s.label">
                <USelect
                  :model-value="s.val"
                  :items="s.items"
                  value-key="value"
                  label-key="label"
                  @update:model-value="s.set(String($event))"
                />
              </UFormField>
            </div>
            <div
              class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline bg-elevated p-3 text-sm tabular-nums"
            >
              <UBadge
                v-for="b in m.mapBadges.value"
                :key="b.label"
                :color="b.color"
                variant="soft"
                :label="b.label"
              />
              <span class="text-muted">{{ m.currentMap.value.label }}</span>
            </div>
          </UCard>
          <UCard :ui="{ body: 'space-y-3 p-3' }">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex items-center gap-2">
                <b class="text-sm">EZB-Kurse</b>
                <UBadge
                  v-if="m.fxSnapshot.value"
                  :color="m.fxSnapshot.value.source === 'ecb_live' ? 'success' : 'warning'"
                  variant="soft"
                  size="xs"
                  :label="m.fxBadgeText.value"
                />
              </div>
              <UButton
                size="xs"
                variant="soft"
                icon="i-lucide-refresh-cw"
                label="Laden"
                :loading="m.fxLoading.value"
                @click="m.loadFx"
              />
            </div>
            <div v-if="m.fxSnapshot.value" class="flex flex-wrap gap-1.5">
              <UBadge
                v-for="r in m.fxRatesList.value"
                :key="r.currency"
                color="neutral"
                variant="outline"
                size="xs"
                class="tabular-nums"
                :label="r.label"
              />
            </div>
            <div class="grid gap-3 sm:grid-cols-4">
              <UFormField label="Betrag"><UInput v-model="m.fxAmount.value" /></UFormField>
              <UFormField v-for="s in m.fxSelects.value" :key="s.label" :label="s.label">
                <USelect
                  :model-value="s.val"
                  :items="m.fxItems.value"
                  value-key="value"
                  label-key="label"
                  @update:model-value="s.set(String($event))"
                />
              </UFormField>
              <UFormField label="Ergebnis">
                <span class="text-sm font-semibold tabular-nums">{{ m.fxResultText.value }}</span>
              </UFormField>
            </div>
          </UCard>
        </template>
      </UTabs>
    </template>
  </UModal>
</template>
