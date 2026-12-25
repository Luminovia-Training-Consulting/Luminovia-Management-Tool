<script setup lang="ts">
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const FinanceReviewDecisionForm = defineAsyncComponent(
  () => import('~/components/organisms/FinanceReviewDecisionForm.vue'),
)
const FinanceReviewQueue = defineAsyncComponent(() => import('~/components/organisms/FinanceReviewQueue.vue'))
import type { TabsItem } from '@nuxt/ui'
import { portalCardClass } from '~/lib/tones'
import { useScopedAction } from '~/composables/useScopedAction'
import type { FinanceMode } from '~/lib/finance'
import { financeGuard } from '~/lib/finance-actions'
import {
  approvalPayload,
  financeReviews,
  reviewTerms,
  saveReview,
  type Decision,
  type ReviewTab,
} from '~/lib/finance-review'
import type { WorksheetSummary } from '~/lib/finance-worksheet'
import { invalidateDomainQueries, portalDomainKey, swrPortalQuery } from '~/lib/query-client'

const props = withDefaults(defineProps<{ mode: FinanceMode; linked?: unknown; embedded?: boolean }>(), {
  embedded: false,
})
const emit = defineEmits<{ clear: []; editing: [value: boolean]; expanded: [value: boolean] }>()
const tabs = {
  personal: 'Meine Klärungen',
  staff: 'Offene Prüfungen',
  approved: 'Freigegebene Ausnahmen',
  company: 'Kundenreklamationen',
} as const
const actions = {
  request: 'Prüfung anfragen',
  resolve: 'Prüfung dokumentieren',
  approve: 'Ausnahme freigeben',
  revoke: 'Freigabe widerrufen',
  company: 'Reklamation abschließen',
}

const tab = ref<ReviewTab | undefined>(
  props.linked !== undefined
    ? 'staff'
    : props.embedded
      ? props.mode === 'staff'
        ? 'staff'
        : 'personal'
      : undefined,
)
const decision = ref<Decision>()
const title = ref('')
const saved = ref('')
const attachment = shallowRef<WorksheetSummary>()

const staffSubTabs = computed<TabsItem[]>(() => [
  { value: 'staff', label: tabs.staff },
  { value: 'approved', label: tabs.approved },
  { value: 'company', label: tabs.company },
])

watch(
  [() => props.mode, () => props.linked, () => props.embedded],
  ([nextMode, nextLinked, isEmbedded]) => {
    if (nextLinked !== undefined) tab.value = 'staff'
    else if (isEmbedded) tab.value = nextMode === 'staff' ? 'staff' : 'personal'
    else tab.value = undefined
  },
  { immediate: true, flush: 'sync' },
)
watch(tab, (current) => emit('expanded', !!current), { immediate: true })
const { data, state, retry, busy, error, run } = useScopedAction(
  () => (tab.value ? JSON.stringify([tab.value, props.linked]) : undefined),
  async (rpc, ctx) => {
    const activeTab = tab.value!
    const linked = props.linked
    const linkedKey = JSON.stringify(linked ?? null)
    const cacheKey = portalDomainKey(ctx.session.user.id, `finance:reviews:${activeTab}:${linkedKey}`)
    const queue = await swrPortalQuery(
      cacheKey,
      30_000,
      () => financeReviews(ctx, rpc, activeTab, linked),
      (fresh) => {
        if (data.value && tab.value === activeTab && data.value.linkedKey === linkedKey) {
          data.value = { ...data.value, queue: fresh, fromSwr: true }
        }
      },
      ctx.signal,
    )
    return { queue, ctx, linkedKey, fromSwr: false }
  },
)
watch([decision, busy], () => emit('editing', !!decision.value || busy.value))
const queue = computed(() => data.value?.queue)
watch(
  data,
  (current) => {
    if (current?.fromSwr) return
    decision.value = undefined
  },
  { flush: 'sync' },
)
const {
  data: terms,
  state: termsState,
  retry: retryTerms,
} = useScopedAction(
  () =>
    decision.value?.action === 'approve' || decision.value?.action === 'revoke'
      ? decision.value.id
      : undefined,
  (rpc) => reviewTerms(rpc, decision.value!.id),
)
watch(terms, (value) => {
  const d = decision.value
  if (!d || !value) return
  if (value.active) d.action = 'revoke'
  else if (value.contracts.length === 1) d.contract = value.contracts[0]!.id
})
watch(
  decision,
  () => {
    attachment.value = undefined
  },
  { flush: 'sync' },
)

function start(action: Decision['action'], id: string, name: string) {
  title.value = name
  error.value = saved.value = ''
  decision.value = { action, id, note: '', amount: '', contract: '', due: '' }
}
function toggle(next: ReviewTab) {
  saved.value = ''
  tab.value = props.embedded ? next : next === tab.value ? undefined : next
}
function onSubTabChange(value: string | number) {
  if (value === 'staff' || value === 'approved' || value === 'company') {
    saved.value = ''
    tab.value = value
  }
}
function refreshQueue() {
  invalidateDomainQueries('finance:reviews:')
  retry.value++
}

const worksheetCurrency = computed(() =>
  queue.value?.tab === 'staff' &&
  (decision.value?.action === 'resolve' || decision.value?.action === 'approve')
    ? queue.value.rows.find((r) => r.id === decision.value?.id)?.currency
    : undefined,
)
const note = computed(() =>
  [decision.value?.note.trim(), worksheetCurrency.value ? attachment.value?.text : undefined]
    .filter(Boolean)
    .join('\n\n'),
)
const allowed = computed(() => {
  const d = decision.value
  if (!d || busy.value) return false
  if (d.action === 'request') return true
  if (d.note.trim().length < 10 || note.value.length > 1000) return false
  if (d.action === 'revoke') return !!terms.value?.active
  if (d.action === 'approve') {
    if (!terms.value) return false
    try {
      approvalPayload(terms.value, d)
      return true
    } catch {
      return false
    }
  }
  return true
})
function submit() {
  if (!allowed.value || !decision.value) return
  const d = { ...decision.value, note: note.value }
  const options = terms.value
  void run(
    async (rpc, current, key) => {
      await financeGuard(current.ctx, props.mode, props.mode === 'personal')
      await saveReview(rpc, current.queue, d, key, options)
    },
    () => {
      saved.value = 'Vorgang gespeichert.'
      retry.value++
    },
    { invalidate: ['finance:reviews:', 'finance:'] },
  )
}
function close() {
  if (!busy.value) decision.value = undefined
}
</script>

<template>
  <section class="space-y-3" aria-label="Abrechnungsprüfung">
    <div v-if="linked !== undefined" class="flex flex-wrap gap-2">
      <UButton
        color="primary"
        variant="soft"
        class="rounded-full ring-1 ring-inset ring-primary/25"
        @click="emit('clear')"
      >
        Einzelprüfung schließen
      </UButton>
    </div>
    <UTabs
      v-else-if="embedded && mode === 'staff'"
      :model-value="tab"
      :items="staffSubTabs"
      :content="false"
      aria-label="Prüfbereiche"
      @update:model-value="onSubTabChange"
    />
    <div v-else-if="!embedded" class="flex flex-wrap gap-2">
      <UButton
        v-for="key in (mode === 'staff' ? ['staff', 'approved', 'company'] : ['personal']) as ReviewTab[]"
        :key="key"
        color="primary"
        :variant="tab === key ? 'solid' : 'soft'"
        :class="['rounded-full', tab !== key && 'ring-1 ring-inset ring-primary/25']"
        :aria-pressed="tab === key"
        :disabled="busy"
        @click="toggle(key)"
      >
        {{ tabs[key] }}
      </UButton>
    </div>
    <UAlert v-if="saved" color="success" variant="soft" role="status" :title="saved" />
    <UCard
      v-if="tab"
      :class="[portalCardClass({ accent: 'lilac' }), 'rounded-2xl']"
      :ui="{ body: 'space-y-3 p-4' }"
    >
      <header class="flex items-center justify-between gap-2">
        <h2 class="font-display text-lg font-semibold tracking-tight">{{ tabs[tab] }}</h2>
        <UButton
          size="sm"
          color="neutral"
          variant="ghost"
          class="rounded-full"
          :disabled="busy"
          @click="refreshQueue"
        >
          Aktualisieren
        </UButton>
      </header>
      <AsyncState v-if="!queue" :state="state" variant="rows" :count="3" @retry="refreshQueue" />
      <FinanceReviewQueue v-else :queue="queue" @start="start" />
    </UCard>
    <UModal
      :open="!!decision"
      :title="decision ? actions[decision.action] : 'Prüfung'"
      :description="title"
      :dismissible="!busy"
      :ui="{
        content: 'max-h-[min(92dvh,56rem)] w-[min(52rem,calc(100%-2rem))] max-w-none',
        body: 'min-h-0 flex-1 overflow-y-auto',
      }"
      @update:open="!$event && close()"
    >
      <template #body>
        <FinanceReviewDecisionForm
          v-if="decision"
          v-model:decision="decision"
          v-model:attachment="attachment"
          :action-label="actions[decision.action]"
          :terms="terms"
          :terms-state="termsState"
          :worksheet-currency="worksheetCurrency"
          :note-length="note.length"
          :busy="busy"
          :allowed="allowed"
          :error="error"
          @retry-terms="retryTerms++"
          @submit="submit"
        />
      </template>
    </UModal>
  </section>
</template>
