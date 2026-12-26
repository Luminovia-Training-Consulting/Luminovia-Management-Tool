<script setup lang="ts">
import { onMounted } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CompanyIntegrationsCodeExamples from '~/components/organisms/CompanyIntegrationsCodeExamples.vue'
import CompanyIntegrationsConfirmModals from '~/components/organisms/CompanyIntegrationsConfirmModals.vue'
import CompanyIntegrationsKeysSection from '~/components/organisms/CompanyIntegrationsKeysSection.vue'
import CompanyIntegrationsSecretCard from '~/components/organisms/CompanyIntegrationsSecretCard.vue'
import CompanyIntegrationsWebhooksSection from '~/components/organisms/CompanyIntegrationsWebhooksSection.vue'
import { useCompanyIntegrations } from '~/composables/company/useCompanyIntegrations'
import type { ActiveCompany, CompanyContext } from '~/lib/company-directory'

const props = defineProps<{
  ctx: CompanyContext
  company: ActiveCompany
}>()

const {
  keys,
  webhooks,
  loading,
  failure,
  webhooksDenied,
  busy,
  error,
  notice,
  keySearch,
  keyFilter,
  selectedKeyIds,
  confirmingBulkRevoke,
  hookSearch,
  hookFilter,
  selectedHookIds,
  confirmingBulkRevokeHooks,
  deliveryStatusFilter,
  revealedSecret,
  copied,
  copiedSnippet,
  keyLabel,
  keyScope,
  keyExpiryDate,
  rotatingKey,
  hookType,
  hookKeyId,
  hookDestination,
  confirmingRevokeKey,
  confirmingRevokeHook,
  filteredKeys,
  keyFilterChoices,
  activeFilteredKeys,
  selectedActiveKeys,
  allActiveSelected,
  filteredHooks,
  hookFilterChoices,
  activeFilteredHooks,
  selectedActiveHooks,
  allActiveHooksSelected,
  eligibleWebhookKeys,
  today,
  maxExpiryDate,
  curlSnippet,
  hmacSnippet,
  onDeliveryFilterChange,
  onKeyFilterChange,
  onHookFilterChange,
  onKeyScopeChange,
  onHookTypeChange,
  setKeySelected,
  selectAllActiveKeys,
  clearKeySelection,
  setHookSelected,
  selectAllActiveHooks,
  clearHookSelection,
  exportKeysCsv,
  exportWebhooksCsv,
  exportIntegrationsJson,
  copySnippet,
  copySecret,
  load,
  startRotate,
  cancelRotate,
  runBulkRevoke,
  runBulkRevokeHooks,
  submitKey,
  confirmRevokeKey,
  submitWebhook,
  confirmRevokeHook,
  replayDlq,
} = useCompanyIntegrations({
  ctx: () => props.ctx,
  companyId: () => props.company.id,
})

onMounted(() => void load())
</script>

<template>
  <section class="grid min-w-0 gap-5 text-sm" aria-label="Integrationen und Webhooks">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-display font-semibold">Integrationen &amp; Webhooks</h3>
      <div class="flex flex-wrap items-center gap-2">
        <UButton
          v-if="filteredKeys.length"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-download"
          class="rounded-full"
          :disabled="loading || busy"
          @click="exportKeysCsv"
        >
          Schlüssel CSV{{ selectedActiveKeys.length ? ` (${selectedActiveKeys.length})` : '' }}
        </UButton>
        <UButton
          v-if="filteredHooks.length"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-download"
          class="rounded-full"
          :disabled="loading || busy"
          @click="exportWebhooksCsv"
        >
          Webhooks CSV{{ selectedActiveHooks.length ? ` (${selectedActiveHooks.length})` : '' }}
        </UButton>
        <UButton
          v-if="keys.length || webhooks.length"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-download"
          class="rounded-full"
          :disabled="loading || busy"
          @click="exportIntegrationsJson"
        >
          JSON{{
            selectedActiveKeys.length || selectedActiveHooks.length
              ? ` (${selectedActiveKeys.length + selectedActiveHooks.length})`
              : ''
          }}
        </UButton>
        <UButton
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-refresh-cw"
          class="rounded-full"
          :disabled="loading || busy"
          @click="load"
        >
          Aktualisieren
        </UButton>
      </div>
    </div>

    <UAlert v-if="notice" color="success" variant="subtle" role="status" :description="notice" />
    <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />

    <CompanyIntegrationsSecretCard
      v-if="revealedSecret"
      :secret="revealedSecret"
      :copied="copied"
      @copy="copySecret"
      @dismiss="revealedSecret = undefined"
    />

    <AsyncState v-if="loading && !keys.length && !failure" state="loading" />
    <AsyncState v-else-if="failure" :state="failure" @retry="load" />
    <template v-else>
      <CompanyIntegrationsKeysSection
        :total-keys="keys.length"
        :filtered-keys="filteredKeys"
        :key-filter="keyFilter"
        :key-filter-choices="keyFilterChoices"
        :key-search="keySearch"
        :selected-key-ids="selectedKeyIds"
        :selected-key-count="selectedActiveKeys.length"
        :active-filtered-count="activeFilteredKeys.length"
        :all-active-selected="allActiveSelected"
        :busy="busy"
        :copied-snippet="copiedSnippet"
        :rotating-key="rotatingKey"
        :key-label="keyLabel"
        :key-scope="keyScope"
        :key-expiry-date="keyExpiryDate"
        :min-expiry-date="today"
        :max-expiry-date="maxExpiryDate"
        @update:key-filter="onKeyFilterChange"
        @update:key-search="keySearch = $event"
        @select-all-active="selectAllActiveKeys"
        @clear-selection="clearKeySelection"
        @open-bulk-revoke="confirmingBulkRevoke = true"
        @toggle-select="setKeySelected"
        @copy="copySnippet"
        @start-rotate="startRotate"
        @request-revoke="confirmingRevokeKey = $event"
        @update:key-label="keyLabel = $event"
        @update:key-scope="onKeyScopeChange"
        @update:key-expiry-date="keyExpiryDate = $event"
        @submit="submitKey"
        @cancel-rotate="cancelRotate"
      >
        <CompanyIntegrationsCodeExamples
          :curl-snippet="curlSnippet"
          :hmac-snippet="hmacSnippet"
          :copied-snippet="copiedSnippet"
          @copy="copySnippet"
        />
      </CompanyIntegrationsKeysSection>

      <CompanyIntegrationsWebhooksSection
        :total-hooks="webhooks.length"
        :filtered-hooks="filteredHooks"
        :webhooks-denied="webhooksDenied"
        :hook-filter="hookFilter"
        :hook-filter-choices="hookFilterChoices"
        :hook-search="hookSearch"
        :selected-hook-ids="selectedHookIds"
        :selected-hook-count="selectedActiveHooks.length"
        :active-filtered-count="activeFilteredHooks.length"
        :all-active-selected="allActiveHooksSelected"
        :delivery-status-filter="deliveryStatusFilter"
        :eligible-webhook-keys="eligibleWebhookKeys"
        :hook-type="hookType"
        :hook-key-id="hookKeyId"
        :hook-destination="hookDestination"
        :busy="busy"
        :copied-snippet="copiedSnippet"
        @update:hook-filter="onHookFilterChange"
        @update:hook-search="hookSearch = $event"
        @select-all-active="selectAllActiveHooks"
        @clear-selection="clearHookSelection"
        @open-bulk-revoke="confirmingBulkRevokeHooks = true"
        @toggle-select="setHookSelected"
        @copy="copySnippet"
        @request-revoke="confirmingRevokeHook = $event"
        @replay-dlq="replayDlq"
        @update:delivery-status-filter="onDeliveryFilterChange"
        @update:hook-type="onHookTypeChange"
        @update:hook-key-id="hookKeyId = $event"
        @update:hook-destination="hookDestination = $event"
        @submit="submitWebhook"
      />
    </template>

    <CompanyIntegrationsConfirmModals
      :busy="busy"
      :confirming-bulk-revoke="confirmingBulkRevoke"
      :selected-key-count="selectedActiveKeys.length"
      :confirming-bulk-revoke-hooks="confirmingBulkRevokeHooks"
      :selected-hook-count="selectedActiveHooks.length"
      :confirming-revoke-key="confirmingRevokeKey"
      :confirming-revoke-hook="confirmingRevokeHook"
      @close-bulk-revoke-keys="confirmingBulkRevoke = false"
      @confirm-bulk-revoke-keys="runBulkRevoke"
      @close-bulk-revoke-hooks="confirmingBulkRevokeHooks = false"
      @confirm-bulk-revoke-hooks="runBulkRevokeHooks"
      @close-revoke-key="confirmingRevokeKey = undefined"
      @confirm-revoke-key="confirmRevokeKey"
      @close-revoke-hook="confirmingRevokeHook = undefined"
      @confirm-revoke-hook="confirmRevokeHook"
    />
  </section>
</template>
