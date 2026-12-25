<script setup lang="ts">
import { shallowRef } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import {
  formatSubstitutionAmount,
  formatSubstitutionTime,
  substitutionStatusLabel,
  substitutionStatusVariant,
  type JobSubstitution,
} from '~/lib/job-substitutions'
import { portalCardClass } from '~/lib/tones'

defineProps<{
  items: readonly JobSubstitution[]
  state?: 'loading' | 'denied' | 'unavailable'
  loaded: boolean
  busy: boolean
  actingId?: string
  notice?: string
  error?: string
  canPropose?: boolean
}>()

const emit = defineEmits<{
  refresh: []
  retry: []
  propose: []
  accept: [item: JobSubstitution]
  decline: [item: JobSubstitution]
  withdraw: [item: JobSubstitution]
}>()

const pendingAction = shallowRef<{ item: JobSubstitution; kind: 'decline' | 'withdraw' }>()

function substitutionBadgeColor(status: string): 'warning' | 'success' | 'error' | 'neutral' | 'info' {
  const variant = substitutionStatusVariant(status)
  if (variant === 'destructive') return 'error'
  if (variant === 'secondary') return 'neutral'
  return variant
}

function confirmPending() {
  const current = pendingAction.value
  pendingAction.value = undefined
  if (!current) return
  if (current.kind === 'decline') emit('decline', current.item)
  else emit('withdraw', current.item)
}

function substitutionLink(item: JobSubstitution) {
  if (item.status === 'accepted' || item.can_withdraw) {
    return { path: '/orders', query: { job: item.job_id } }
  }
  return { path: '/jobs', query: { job: item.job_id } }
}
</script>

<template>
  <div class="grid gap-4">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="grid gap-0.5">
        <p class="text-sm text-muted">
          Direkte Vertretungsanfragen für deine Einsätze und bestätigten Aufträge.
        </p>
        <p v-if="!canPropose" class="text-xs text-muted">
          Öffne einen bestätigten Auftrag, um eine direkte Vertretung vorzuschlagen.
        </p>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <UButton
          v-if="canPropose"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-user-plus"
          class="rounded-full border-calendar-peach/55 bg-calendar-peach/10 text-calendar-peach hover:border-calendar-peach hover:bg-calendar-peach/20"
          :disabled="busy"
          @click="emit('propose')"
        >
          Vertretung vorschlagen
        </UButton>
        <UButton
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-refresh-cw"
          :ui="{ leadingIcon: busy ? 'animate-spin' : '' }"
          class="rounded-full"
          :disabled="busy"
          aria-label="Vertretungen aktualisieren"
          @click="emit('refresh')"
        >
          Aktualisieren
        </UButton>
      </div>
    </div>

    <UAlert v-if="notice" color="success" variant="subtle" role="status" :description="notice" />
    <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />

    <AsyncState v-if="state" :state="state" @retry="emit('retry')" />
    <AsyncState
      v-else-if="loaded && !items.length"
      state="empty"
      message="Aktuell liegen keine Vertretungsanfragen vor."
    />
    <ul v-else class="grid gap-3">
      <li v-for="item in items" :key="item.id" class="list-row-virtual">
        <UCard :class="[portalCardClass({ accent: 'blue' }), 'rounded-xl']" :ui="{ body: 'grid gap-3 p-4' }">
          <div class="flex flex-wrap items-start justify-between gap-2">
            <div class="min-w-0">
              <h3 class="font-display text-sm font-semibold wrap-anywhere">
                {{ item.quote.title || 'Vertretungsanfrage' }}
              </h3>
              <p v-if="item.quote.customer_name" class="text-xs text-muted wrap-anywhere">
                {{ item.quote.customer_name }}
                <span v-if="item.quote.location"> · {{ item.quote.location }}</span>
              </p>
            </div>
            <div class="flex flex-wrap items-center gap-1.5">
              <UBadge :color="substitutionBadgeColor(item.status)" variant="subtle">
                {{ substitutionStatusLabel(item.status) }}
              </UBadge>
              <UBadge v-if="item.can_accept" color="warning" variant="subtle">Antwort offen</UBadge>
              <UBadge v-else-if="item.can_withdraw" color="neutral" variant="subtle">Zurückziehbar</UBadge>
            </div>
          </div>

          <dl class="grid gap-1.5 text-xs sm:grid-cols-2">
            <div>
              <dt class="text-muted">Angefragt von</dt>
              <dd class="font-medium wrap-anywhere">{{ item.proposer_name || '—' }}</dd>
            </div>
            <div>
              <dt class="text-muted">Gültig bis</dt>
              <dd class="font-medium tabular-nums">
                {{ formatSubstitutionTime(item.quote.time_zone, item.expires_at) }}
              </dd>
            </div>
            <div
              v-if="formatSubstitutionAmount(item.quote.amount, item.quote.currency, item.quote.rate_unit)"
            >
              <dt class="text-muted">Honorarsatz</dt>
              <dd class="font-medium tabular-nums">
                {{ formatSubstitutionAmount(item.quote.amount, item.quote.currency, item.quote.rate_unit) }}
              </dd>
            </div>
            <div v-if="formatSubstitutionAmount(item.quote.total_amount, item.quote.currency, null)">
              <dt class="text-muted">Gesamtbetrag</dt>
              <dd class="font-medium tabular-nums">
                {{ formatSubstitutionAmount(item.quote.total_amount, item.quote.currency, null) }}
              </dd>
            </div>
          </dl>

          <p v-if="item.reason" class="text-xs text-muted wrap-anywhere">
            <span class="font-medium text-default">Begründung:</span> {{ item.reason }}
          </p>

          <ul v-if="item.quote.sessions.length" class="grid gap-1 text-xs text-muted">
            <li v-for="(slot, idx) in item.quote.sessions.slice(0, 3)" :key="idx" class="tabular-nums">
              {{ formatSubstitutionTime(item.quote.time_zone, slot.starts_at, slot.ends_at) }}
            </li>
            <li v-if="item.quote.sessions.length > 3">
              +{{ item.quote.sessions.length - 3 }} weitere Termine
            </li>
          </ul>

          <div class="flex flex-wrap justify-end gap-2">
            <template v-if="item.status === 'pending' && item.can_accept">
              <UButton
                size="sm"
                color="primary"
                variant="solid"
                class="rounded-full"
                :disabled="busy || actingId === item.id || !item.quote_hash"
                @click="emit('accept', item)"
              >
                Annehmen
              </UButton>
              <UButton
                color="neutral"
                variant="outline"
                size="sm"
                class="rounded-full text-danger hover:border-danger/60 hover:bg-danger/10"
                :disabled="busy || actingId === item.id"
                @click="pendingAction = { item, kind: 'decline' }"
              >
                Ablehnen
              </UButton>
            </template>
            <UButton
              v-if="item.status === 'pending' && item.can_withdraw"
              color="neutral"
              variant="ghost"
              size="sm"
              class="rounded-full text-danger hover:bg-danger/10"
              :disabled="busy || actingId === item.id"
              @click="pendingAction = { item, kind: 'withdraw' }"
            >
              Zurückziehen
            </UButton>
            <UButton
              color="neutral"
              variant="outline"
              size="sm"
              trailing-icon="i-lucide-arrow-up-right"
              class="rounded-full"
              :to="substitutionLink(item)"
            >
              {{ item.status === 'accepted' || item.can_withdraw ? 'Auftrag öffnen' : 'Angebot ansehen' }}
            </UButton>
          </div>
        </UCard>
      </li>
    </ul>

    <UModal
      :open="!!pendingAction"
      :title="
        pendingAction?.kind === 'decline' ? 'Vertretungsanfrage ablehnen' : 'Vertretungsanfrage zurückziehen'
      "
      :description="pendingAction?.item.quote.title || 'Vertretungsanfrage'"
      @update:open="!$event && (pendingAction = undefined)"
    >
      <template #body>
        <p v-if="pendingAction" class="text-sm text-muted">
          {{
            pendingAction.kind === 'decline'
              ? 'Möchtest du diese Vertretungsanfrage wirklich ablehnen?'
              : 'Möchtest du diese Vertretungsanfrage wirklich zurückziehen?'
          }}
        </p>
      </template>
      <template #footer>
        <div v-if="pendingAction" class="flex flex-wrap justify-end gap-2">
          <UButton
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy"
            @click="pendingAction = undefined"
          >
            Abbrechen
          </UButton>
          <UButton
            color="error"
            variant="solid"
            class="rounded-full"
            :disabled="busy"
            @click="confirmPending"
          >
            {{ pendingAction.kind === 'decline' ? 'Ablehnen bestätigen' : 'Zurückziehen bestätigen' }}
          </UButton>
        </div>
      </template>
    </UModal>
  </div>
</template>
