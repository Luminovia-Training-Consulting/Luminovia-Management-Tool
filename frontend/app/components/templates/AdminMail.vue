<script setup lang="ts">
import { useRoute, useRouter } from '#app'
import { computed, defineAsyncComponent, watch } from 'vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ConfirmDialog from '~/components/molecules/ConfirmDialog.vue'
import AdminMailFailuresSection from '~/components/organisms/AdminMailFailuresSection.vue'
import AdminMailProtocolsGrid from '~/components/organisms/AdminMailProtocolsGrid.vue'
import { useAdminMail } from '~/composables/admin/useAdminMail'
import type { AdminContext } from '~/lib/admin'
import { mayRetry } from '~/lib/admin-mail'
import { portalCardClass } from '~/lib/tones'

const AdminMailEdit = defineAsyncComponent(() => import('~/components/templates/AdminMailEdit.vue'))

const props = defineProps<{ ctx: AdminContext }>()
const route = useRoute()
const router = useRouter()

const isInvitationQueryActive = computed(() => route.query.kind === 'invitation')

const {
  protocols,
  readOnly,
  config,
  runtime,
  failed,
  error,
  editing,
  editSaving,
  busy,
  bulkBusy,
  queueBusy,
  queueFeedback,
  message,
  messageTone,
  retry,
  retryEmail,
  retryEmailError,
  protocol,
  sendToSelf,
  failureSearch,
  kindFilter,
  selectedKeys,
  visibleFailures,
  retryableVisible,
  selectedVisible,
  selectedRetryable,
  allSelected,
  clearKindFilter,
  toggleSelect,
  selectAllVisible,
  selectAllRetryable,
  clearSelection,
  exportFailuresCsv,
  exportFailuresJson,
  load,
  onSaved,
  queueConnectionTest,
  openRetry,
  confirm,
  runBulkRetry,
  cancel,
} = useAdminMail({
  ctx: props.ctx,
  initialKind:
    route.query.kind === 'invitation' ? 'invitation' : route.query.kind === 'course' ? 'course' : 'all',
  onClearRouteKind: () => {
    if (route.query.kind) {
      void router.replace({ path: route.path, query: { ...route.query, kind: undefined } })
    }
  },
})

watch(
  () => route.query.kind,
  (next) => {
    if (next === 'invitation') kindFilter.value = 'invitation'
    else if (next === 'course') kindFilter.value = 'course'
    else kindFilter.value = 'all'
  },
)

const hasPendingDialog = computed(() => Boolean(protocol.value || retry.value))
</script>
<template>
  <section class="grid min-w-0 gap-4">
    <PageHeader
      :level="2"
      accent="peach"
      compact
      title="E-Mail und Zustellung"
      description="Versandserver prüfen, Einstellungen anpassen und Zustellprobleme einsehen."
    >
      <template v-if="config && !error" #actions>
        <UButton
          type="button"
          color="primary"
          variant="soft"
          class="rounded-full"
          :disabled="busy || editSaving || bulkBusy || !!queueBusy"
          @click="load({ force: true })"
          >Aktualisieren</UButton
        >
        <UButton
          v-if="!readOnly"
          type="button"
          color="primary"
          variant="solid"
          class="rounded-full"
          :disabled="busy || editSaving || bulkBusy || !!queueBusy || hasPendingDialog"
          @click="((editing = true), (queueFeedback = undefined))"
          >Einstellungen bearbeiten</UButton
        >
      </template>
    </PageHeader>
    <UAlert
      v-if="message"
      :color="messageTone === 'destructive' ? 'error' : messageTone"
      variant="subtle"
      :role="messageTone === 'destructive' ? 'alert' : 'status'"
      :description="message"
    />
    <UAlert
      v-if="queueFeedback"
      :color="queueFeedback.tone === 'destructive' ? 'error' : queueFeedback.tone"
      variant="subtle"
      :role="queueFeedback.tone === 'destructive' ? 'alert' : 'status'"
      :description="queueFeedback.text"
    />
    <AsyncState v-if="error" :state="error" @retry="load({ force: true })" />
    <AsyncState v-else-if="!config" state="loading" variant="cards" :count="2" />
    <template v-else>
      <UCard
        v-if="runtime"
        :class="portalCardClass({ accent: 'blue', surface: 'tinted' })"
        :ui="{ body: 'p-4 text-sm' }"
      >
        Relay {{ runtime.relay_configured ? 'konfiguriert' : 'nicht konfiguriert' }} · Einladungen
        {{ runtime.invitations_enabled ? 'aktiv' : 'inaktiv' }}
      </UCard>
      <UAlert
        v-else
        color="warning"
        variant="subtle"
        role="status"
        description="Versandstatus nicht verfügbar."
      />
      <AdminMailProtocolsGrid
        :protocols="protocols"
        :config="config"
        :read-only="readOnly"
        :busy="busy"
        :bulk-busy="bulkBusy"
        :queue-busy="queueBusy"
        :has-pending-dialog="hasPendingDialog"
        @queue-test="queueConnectionTest"
        @prompt-test="(name, self) => ((protocol = name), (sendToSelf = self))"
      />
      <AdminMailFailuresSection
        v-model:search="failureSearch"
        v-model:kind-filter="kindFilter"
        :is-invitation-query-active="isInvitationQueryActive"
        :failed="failed"
        :visible-failures="visibleFailures"
        :retryable-visible="retryableVisible"
        :selected-visible="selectedVisible"
        :selected-retryable="selectedRetryable"
        :selected-keys="selectedKeys"
        :all-selected="allSelected"
        :busy="busy"
        :bulk-busy="bulkBusy"
        :has-pending-dialog="hasPendingDialog"
        :can-retry="(item) => mayRetry(ctx, item)"
        @clear-kind-filter="clearKindFilter"
        @export-csv="exportFailuresCsv"
        @export-json="exportFailuresJson"
        @select-all-visible="selectAllVisible"
        @select-all-retryable="selectAllRetryable"
        @clear-selection="clearSelection"
        @bulk-retry="runBulkRetry"
        @toggle-select="toggleSelect"
        @open-retry="openRetry"
        @reload="load({ force: true })"
      />
    </template>
    <ConfirmDialog
      :open="hasPendingDialog"
      :title="
        protocol
          ? sendToSelf
            ? 'Test-E-Mail senden?'
            : protocol.toUpperCase() + '-Verbindung prüfen?'
          : 'Zustellung erneut anfordern?'
      "
      :description="
        protocol
          ? sendToSelf
            ? 'Test-E-Mail an dein Konto senden?'
            : 'Sofortigen Verbindungstest für ' + protocol.toUpperCase() + ' ausführen?'
          : 'Zustellung erneut anfordern für ' + (retry?.recipient || 'Kursbenachrichtigung') + '?'
      "
      :busy="busy || bulkBusy"
      @update:open="!$event && cancel()"
      @confirm="confirm"
    >
      <div v-if="retry?.kind === 'invitation'" class="grid gap-1.5">
        <UFormField label="Empfängeradresse" name="retry-email" :error="retryEmailError || undefined">
          <UInput
            v-model="retryEmail"
            type="email"
            maxlength="254"
            autocomplete="off"
            :disabled="busy || bulkBusy"
            placeholder="korrigierte@adresse.de"
            class="w-full"
            @update:model-value="retryEmailError = ''"
          />
        </UFormField>
        <p class="text-xs text-muted">
          Bei Bedarf kannst du die E-Mail-Adresse korrigieren, bevor die Einladung erneut versendet wird.
        </p>
      </div>
    </ConfirmDialog>
    <UModal
      :open="editing && Boolean(config)"
      :dismissible="!busy && !editSaving"
      :close="!busy && !editSaving"
      title="E-Mail-Einstellungen bearbeiten"
      description="SMTP- und IMAP-Zugangsdaten sowie Verschlüsselung konfigurieren."
      :ui="{
        content: 'max-h-[92dvh] w-[min(56rem,calc(100%-2rem))] max-w-none',
        body: 'min-h-0 flex-1 overflow-y-auto overscroll-contain',
      }"
      @update:open="!$event && !busy && !editSaving && (editing = false)"
    >
      <template #body>
        <AdminMailEdit
          v-if="editing && config"
          :config="config"
          :ctx="ctx"
          @busy="editSaving = $event"
          @close="!editSaving && (editing = false)"
          @saved="onSaved"
        />
      </template>
    </UModal>
  </section>
</template>
