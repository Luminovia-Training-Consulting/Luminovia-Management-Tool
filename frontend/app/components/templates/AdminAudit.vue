<script setup lang="ts">
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import AdminAuditClearModal from '~/components/organisms/AdminAuditClearModal.vue'
import AdminAuditFiltersCard from '~/components/organisms/AdminAuditFiltersCard.vue'
import AdminAuditListCard from '~/components/organisms/AdminAuditListCard.vue'
import { useAdminAudit } from '~/composables/admin/useAdminAudit'
import type { AdminContext } from '~/lib/admin'
import { formatAuditAction } from '~/lib/admin-audit'

const props = defineProps<{ ctx: AdminContext }>()

const {
  draft,
  applied,
  actorFilter,
  resourceKindFilter,
  fullRangeCapped,
  fullRangeBusy,
  rangePage,
  copiedResourceId,
  stack,
  data,
  canClear,
  error,
  warning,
  notice,
  busy,
  clearOpen,
  clearConfirmed,
  clearing,
  clearError,
  hasLocalFilter,
  usingFullRange,
  actorOptions,
  resourceKindOptions,
  filteredRangeItems,
  visibleItems,
  rangeHasNext,
  activeFilterCount,
  actionSelectItems,
  actorSelectItems,
  resourceKindSelectItems,
  isPresetActive,
  applyPreset,
  copyResourceId,
  formatTimestamp,
  onLocalFilterChange,
  resetFilters,
  load,
  openClearDialog,
  confirmClear,
  download,
} = useAdminAudit(props.ctx)
</script>
<template>
  <section class="grid min-w-0 gap-4">
    <PageHeader
      :level="2"
      accent="lilac"
      title="Aktivitätsprotokoll"
      description="Ereignisse nach Zeitraum, Aktion oder Suchbegriff filtern und exportieren."
    >
      <template v-if="canClear" #actions>
        <UButton
          color="neutral"
          variant="outline"
          icon="i-lucide-trash-2"
          class="rounded-full border-danger/35 text-danger hover:bg-danger/10"
          :disabled="busy || clearing"
          @click="openClearDialog"
        >
          Protokoll bereinigen
        </UButton>
      </template>
    </PageHeader>
    <AdminAuditFiltersCard
      :from="draft.from"
      :to="draft.to"
      :action="draft.action"
      :search="draft.search"
      :actor-filter="actorFilter"
      :resource-kind-filter="resourceKindFilter"
      :action-select-items="actionSelectItems"
      :actor-select-items="actorSelectItems"
      :resource-kind-select-items="resourceKindSelectItems"
      :has-actor-options="actorOptions.length > 0"
      :has-resource-kind-options="resourceKindOptions.length > 0"
      :full-range-capped="fullRangeCapped"
      :full-range-busy="fullRangeBusy"
      :busy="busy"
      :clearing="clearing"
      :active-filter-count="activeFilterCount"
      :export-disabled="
        busy ||
        clearing ||
        fullRangeBusy ||
        (!visibleItems.length && (usingFullRange || !data?.has_more || fullRangeCapped))
      "
      :is-preset-active="isPresetActive"
      @update:from="draft.from = $event"
      @update:to="draft.to = $event"
      @update:action="draft.action = $event"
      @update:search="draft.search = $event"
      @submit="load([], true)"
      @apply-preset="applyPreset"
      @local-filter-change="onLocalFilterChange"
      @reset="resetFilters"
      @download="download"
    />
    <p class="flex flex-wrap items-center gap-x-2 gap-y-1 text-sm text-muted tabular-nums wrap-anywhere">
      <span>
        {{ applied.from }} – {{ applied.to }} · {{ applied.zone }} ·
        {{ applied.action ? formatAuditAction(applied.action).label : 'Alle Aktionen' }}
        {{ applied.search ? `· „${applied.search}“` : '' }}
        <template v-if="usingFullRange">
          · {{ filteredRangeItems.length }} Treffer im Zeitraum · Seite {{ rangePage + 1 }}
        </template>
        <template v-else> · Seite {{ stack.length + 1 }}</template>
      </span>
      <span v-if="(busy || fullRangeBusy) && data" class="text-xs">Wird aktualisiert…</span>
    </p>
    <UAlert v-if="notice" color="success" variant="subtle" role="status" :description="notice" />
    <UAlert v-if="warning" color="error" variant="subtle" role="alert" :description="warning" />
    <UAlert
      v-if="fullRangeCapped && hasLocalFilter"
      color="warning"
      variant="subtle"
      role="status"
      description="Mehr als 1.000 Einträge im Zeitraum – Akteur- und Ressourcentyp-Filter gelten daher nur für die aktuelle Seite (max. 40 Einträge). Bitte Zeitraum einschränken."
    />
    <AsyncState v-if="error && !data" :state="error" @retry="load(stack)" />
    <AsyncState v-else-if="!data" state="loading" />
    <template v-else>
      <UAlert
        v-if="error"
        color="error"
        variant="subtle"
        role="alert"
        description="Aktualisierung fehlgeschlagen. Es wird der zuletzt geladene Stand angezeigt."
      />
      <AsyncState
        v-if="!visibleItems.length"
        state="empty"
        message="Keine sichtbaren Einträge für diesen Filter."
      />
      <AdminAuditListCard
        v-else
        :items="visibleItems"
        :busy="busy || fullRangeBusy"
        :copied-resource-id="copiedResourceId"
        :format-timestamp="formatTimestamp"
        @copy-resource-id="copyResourceId"
      />
    </template>
    <div v-if="data" class="flex flex-wrap gap-2">
      <UButton
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="
          usingFullRange
            ? rangePage === 0 || busy || clearing || fullRangeBusy
            : !stack.length || busy || clearing
        "
        @click="usingFullRange ? (rangePage = Math.max(0, rangePage - 1)) : load(stack.slice(0, -1))"
        >Zurück</UButton
      >
      <UButton
        color="primary"
        variant="soft"
        class="rounded-full"
        :disabled="busy || clearing || fullRangeBusy"
        @click="load(stack, false, false)"
        >Aktualisieren</UButton
      >
      <UButton
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="
          usingFullRange
            ? !rangeHasNext || busy || clearing || fullRangeBusy
            : busy || clearing || !data.next_cursor
        "
        @click="usingFullRange ? rangePage++ : data.next_cursor && load([...stack, data.next_cursor])"
        >Weiter</UButton
      >
    </div>
    <AdminAuditClearModal
      v-model:open="clearOpen"
      v-model:confirmed="clearConfirmed"
      :clearing="clearing"
      :error="clearError"
      @confirm="confirmClear"
    />
  </section>
</template>
