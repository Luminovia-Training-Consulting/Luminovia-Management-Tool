<script setup lang="ts">
import { ArrowUpRight, RefreshCw, UserPlus } from 'lucide-vue-next'
import { shallowRef } from 'vue'
import { RouterLink } from 'vue-router'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Dialog from '~/components/ui/Dialog.vue'
import {
  formatSubstitutionAmount,
  formatSubstitutionTime,
  substitutionStatusLabel,
  substitutionStatusVariant,
  type JobSubstitution,
} from '~/lib/job-substitutions'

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

function confirmPending() {
  const current = pendingAction.value
  pendingAction.value = undefined
  if (!current) return
  if (current.kind === 'decline') emit('decline', current.item)
  else emit('withdraw', current.item)
}
</script>

<template>
  <div class="grid gap-4">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <p class="text-sm text-muted-foreground">
        Direkte Vertretungsanfragen für deine Einsätze und bestätigten Aufträge.
      </p>
      <div class="flex flex-wrap items-center gap-2">
        <Button
          v-if="canPropose"
          variant="accent"
          size="sm"
          shape="pill"
          :disabled="busy"
          @click="emit('propose')"
        >
          <UserPlus aria-hidden="true" />
          Vertretung vorschlagen
        </Button>
        <Button
          variant="outline"
          size="sm"
          shape="pill"
          :disabled="busy"
          aria-label="Vertretungen aktualisieren"
          @click="emit('refresh')"
        >
          <RefreshCw aria-hidden="true" :class="{ 'animate-spin': busy }" />
          Aktualisieren
        </Button>
      </div>
    </div>

    <Alert v-if="notice" tone="success" role="status">{{ notice }}</Alert>
    <Alert v-if="error" tone="destructive" role="alert">{{ error }}</Alert>

    <AsyncState v-if="state" :state="state" @retry="emit('retry')" />
    <AsyncState
      v-else-if="loaded && !items.length"
      state="empty"
      message="Aktuell liegen keine Vertretungsanfragen vor."
    />
    <ul v-else class="grid gap-3">
      <li v-for="item in items" :key="item.id" class="list-row-virtual">
        <Card accent="blue" class="grid gap-3 rounded-xl p-4">
          <div class="flex flex-wrap items-start justify-between gap-2">
            <div class="min-w-0">
              <h3 class="font-display text-sm font-semibold wrap-anywhere">
                {{ item.quote.title || 'Vertretungsanfrage' }}
              </h3>
              <p v-if="item.quote.customer_name" class="text-xs text-muted-foreground wrap-anywhere">
                {{ item.quote.customer_name }}
                <span v-if="item.quote.location"> · {{ item.quote.location }}</span>
              </p>
            </div>
            <div class="flex flex-wrap items-center gap-1.5">
              <Badge :variant="substitutionStatusVariant(item.status)">
                {{ substitutionStatusLabel(item.status) }}
              </Badge>
              <Badge v-if="item.can_accept" variant="warning">Antwort offen</Badge>
              <Badge v-else-if="item.can_withdraw" variant="secondary">Zurückziehbar</Badge>
            </div>
          </div>

          <dl class="grid gap-1.5 text-xs sm:grid-cols-2">
            <div>
              <dt class="text-muted-foreground">Angefragt von</dt>
              <dd class="font-medium wrap-anywhere">{{ item.proposer_name || '—' }}</dd>
            </div>
            <div>
              <dt class="text-muted-foreground">Gültig bis</dt>
              <dd class="font-medium tabular-nums">
                {{ formatSubstitutionTime(item.quote.time_zone, item.expires_at) }}
              </dd>
            </div>
            <div
              v-if="formatSubstitutionAmount(item.quote.amount, item.quote.currency, item.quote.rate_unit)"
            >
              <dt class="text-muted-foreground">Honorarsatz</dt>
              <dd class="font-medium tabular-nums">
                {{ formatSubstitutionAmount(item.quote.amount, item.quote.currency, item.quote.rate_unit) }}
              </dd>
            </div>
            <div v-if="formatSubstitutionAmount(item.quote.total_amount, item.quote.currency, null)">
              <dt class="text-muted-foreground">Gesamtbetrag</dt>
              <dd class="font-medium tabular-nums">
                {{ formatSubstitutionAmount(item.quote.total_amount, item.quote.currency, null) }}
              </dd>
            </div>
          </dl>

          <p v-if="item.reason" class="text-xs text-muted-foreground wrap-anywhere">
            <span class="font-medium text-foreground">Begründung:</span> {{ item.reason }}
          </p>

          <ul v-if="item.quote.sessions.length" class="grid gap-1 text-xs text-muted-foreground">
            <li v-for="(slot, idx) in item.quote.sessions.slice(0, 3)" :key="idx" class="tabular-nums">
              {{ formatSubstitutionTime(item.quote.time_zone, slot.starts_at, slot.ends_at) }}
            </li>
            <li v-if="item.quote.sessions.length > 3">
              +{{ item.quote.sessions.length - 3 }} weitere Termine
            </li>
          </ul>

          <div class="flex flex-wrap justify-end gap-2">
            <template v-if="item.status === 'pending' && item.can_accept">
              <Button
                size="sm"
                shape="pill"
                :disabled="busy || actingId === item.id || !item.quote_hash"
                @click="emit('accept', item)"
              >
                Annehmen
              </Button>
              <Button
                variant="outline"
                size="sm"
                shape="pill"
                class="text-danger hover:border-danger/60 hover:bg-danger/10"
                :disabled="busy || actingId === item.id"
                @click="pendingAction = { item, kind: 'decline' }"
              >
                Ablehnen
              </Button>
            </template>
            <Button
              v-if="item.status === 'pending' && item.can_withdraw"
              variant="ghost"
              size="sm"
              shape="pill"
              class="text-danger hover:bg-danger/10"
              :disabled="busy || actingId === item.id"
              @click="pendingAction = { item, kind: 'withdraw' }"
            >
              Zurückziehen
            </Button>
            <Button variant="outline" size="sm" shape="pill" as-child>
              <RouterLink :to="{ path: '/orders', query: { job: item.job_id } }">
                Auftrag öffnen
                <ArrowUpRight aria-hidden="true" />
              </RouterLink>
            </Button>
          </div>
        </Card>
      </li>
    </ul>

    <Dialog
      v-if="pendingAction"
      :open="!!pendingAction"
      :title="
        pendingAction.kind === 'decline' ? 'Vertretungsanfrage ablehnen' : 'Vertretungsanfrage zurückziehen'
      "
      :description="pendingAction.item.quote.title || 'Vertretungsanfrage'"
      @update:open="!$event && (pendingAction = undefined)"
    >
      <p class="text-sm text-muted-foreground">
        {{
          pendingAction.kind === 'decline'
            ? 'Möchtest du diese Vertretungsanfrage wirklich ablehnen?'
            : 'Möchtest du diese Vertretungsanfrage wirklich zurückziehen?'
        }}
      </p>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <Button variant="outline" shape="pill" :disabled="busy" @click="pendingAction = undefined">
            Abbrechen
          </Button>
          <Button variant="destructive" shape="pill" :disabled="busy" @click="confirmPending">
            {{ pendingAction.kind === 'decline' ? 'Ablehnen bestätigen' : 'Zurückziehen bestätigen' }}
          </Button>
        </div>
      </template>
    </Dialog>
  </div>
</template>
