<script setup lang="ts">
import { computed, defineAsyncComponent, ref, watch } from 'vue'
import { useScopedAction } from '~/composables/useScopedAction'
import { jobPricing, priceQuote, initialPrice, savePrice, type PriceDraft } from '~/lib/job-commission'
import type { JobDetail } from '~/lib/jobs'
import { money } from '~/lib/finance'
import { invalidateDomainQueries } from '~/lib/query-client'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
const JobSplitCorrection = defineAsyncComponent(() => import('~/components/templates/JobSplitCorrection.vue'))
const TrainingCommercialPanel = defineAsyncComponent(
  () => import('~/components/templates/TrainingCommercialPanel.vue'),
)
import AsyncState from '~/components/molecules/AsyncState.vue'
import { selectItem, type PortalSelectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
const props = defineProps<{ job: JobDetail; internal: boolean }>()
const emit = defineEmits<{ saved: [] }>()
const priceModeItems: PortalSelectItem[] = [
  selectItem('Prozentanteil', 'percent'),
  selectItem('Fest je Unterrichtstag', 'daily'),
  selectItem('Fester Gesamtanteil', 'fixed'),
]
const open = ref(false),
  draft = ref<PriceDraft>(),
  confirm = ref(false),
  saved = ref(false)
const { run, state, error, busy, data, retry } = useScopedAction(
  () => (open.value ? props.job.id + props.internal : undefined),
  (rpc, ctx) => jobPricing(rpc, props.job, ctx.session.user.id, props.internal),
)
const quote = computed(() => draft.value && data.value && priceQuote(data.value, draft.value))
watch(data, () => (draft.value = undefined))
watch(draft, () => (confirm.value = false), { deep: true })
const format = (value: number) => money(value, props.job.currency)
function done() {
  invalidateDomainQueries('orders:', 'cq:', 'dashboard', 'agenda', 'course-')
  saved.value = true
  retry.value++
  emit('saved')
}
function submit() {
  const d = draft.value
  if (!quote.value || !d || !confirm.value) return
  void run((rpc, p) => savePrice(rpc, p, d), done)
}
function onModeChange(value: unknown) {
  if (!draft.value || (value !== 'percent' && value !== 'daily' && value !== 'fixed')) return
  if (draft.value.mode !== value) {
    draft.value.mode = value
    draft.value.share = ''
  }
}
</script>
<template>
  <UCard
    :class="[portalCardClass({ accent: 'peach' }), 'text-sm wrap-anywhere']"
    :ui="{ body: 'grid gap-3' }"
  >
    <UButton
      color="primary"
      variant="soft"
      class="justify-self-start rounded-full"
      :aria-expanded="open"
      :disabled="busy"
      @click="open = !open"
      >Preise und Honorare</UButton
    >
    <template v-if="open">
      <UAlert
        v-if="saved"
        color="success"
        variant="subtle"
        role="status"
        title="Preisänderung gespeichert."
      />
      <AsyncState v-if="!data" :state="state" @retry="retry++" />
      <template v-else>
        <p v-if="job.capacity > 1" class="text-xs text-muted tabular-nums">
          Preise je Platz · {{ job.capacity }} Plätze
        </p>
        <div
          v-if="data.info?.gross_budget != null"
          class="rounded-xl border border-hairline/80 bg-surface-muted/40 p-3 font-medium tabular-nums"
        >
          Gesamtbudget {{ format(data.info.gross_budget) }}
        </div>
        <article
          v-for="row in data.confirmed"
          :key="row.claim_id!"
          class="space-y-1 rounded-xl border border-hairline/80 bg-surface-muted/40 p-3 tabular-nums"
        >
          <h4 class="font-medium">{{ row.lecturer_name }}</h4>
          <p v-if="row.gross_total_amount != null">Kundenpreis {{ format(row.gross_total_amount) }}</p>
          <p v-if="row.lecturer_net_total_amount != null">
            Honorar {{ format(row.lecturer_net_total_amount) }}
          </p>
          <p v-if="row.platform_total_amount != null">
            Plattformanteil {{ format(row.platform_total_amount) }}
          </p>
        </article>
        <JobSplitCorrection
          v-if="data.correction"
          :job-id="job.id"
          :claim-id="data.correction"
          @saved="done"
        />
        <div
          v-if="
            !data.confirmed.length &&
            (data.offer?.gross_total_amount != null ||
              data.policy?.gross_total_amount != null ||
              data.offer?.pricing_model === 'legacy_net' ||
              data.policy?.platform_share_per_teaching_day != null ||
              data.policy?.platform_share_fixed_total != null ||
              data.policy?.platform_percent_override != null ||
              data.policy?.platform_total_amount != null)
          "
          class="space-y-1 rounded-xl border border-hairline/80 bg-surface-muted/40 p-3 tabular-nums"
        >
          <p v-if="data.offer?.gross_total_amount != null || data.policy?.gross_total_amount != null">
            Kundenpreis {{ format((data.offer?.gross_total_amount ?? data.policy?.gross_total_amount)!) }}
          </p>
          <p v-if="data.offer?.pricing_model === 'legacy_net'">Bestehende Nettovereinbarung</p>
          <p v-if="data.policy?.platform_share_per_teaching_day != null">
            Plattformanteil je Unterrichtstag {{ format(data.policy.platform_share_per_teaching_day) }}
          </p>
          <p v-if="data.policy?.platform_share_fixed_total != null">
            Fester Plattformanteil {{ format(data.policy.platform_share_fixed_total) }}
          </p>
          <p v-if="data.policy?.platform_percent_override != null">
            Plattformanteil {{ data.policy.platform_percent_override }} %
          </p>
          <p v-if="data.policy?.platform_total_amount != null">
            Plattformanteil gesamt {{ format(data.policy.platform_total_amount) }}
          </p>
        </div>
        <p v-if="!data.unlocked" class="text-muted">Der Kundenpreis ist gesperrt.</p>
        <UButton
          v-else-if="!draft"
          color="neutral"
          variant="outline"
          class="justify-self-start rounded-full border-calendar-peach/55 bg-calendar-peach/10 text-calendar-peach hover:border-calendar-peach hover:bg-calendar-peach/20"
          @click="draft = initialPrice(data)"
          >Preis konfigurieren</UButton
        >
        <fieldset v-else class="grid gap-3" :disabled="busy">
          <FieldLabel
            :label="`${job.rate_unit === 'fixed_total' ? 'Kundenpreis gesamt' : 'Kundenpreis je Einheit'} (${job.currency})`"
          >
            <UInput v-model="draft.gross" class="w-full" inputmode="decimal" />
          </FieldLabel>
          <template v-if="internal">
            <FieldLabel label="Preismodell">
              <USelect
                :model-value="draft.mode"
                :items="priceModeItems"
                value-key="value"
                label-key="label"
                class="w-full"
                @update:model-value="onModeChange"
              />
            </FieldLabel>
            <FieldLabel
              :label="`Plattformanteil (${draft.mode === 'percent' ? '%' : job.currency})`"
              :hint="
                draft.mode === 'percent' &&
                data.access.can_manage_gross &&
                data.policy?.platform_share_fixed_total == null &&
                data.policy?.platform_share_per_teaching_day == null
                  ? 'Leer lassen, um die hinterlegte Vergütungsregel zu verwenden.'
                  : undefined
              "
            >
              <UInput v-model="draft.share" class="w-full" inputmode="decimal" />
            </FieldLabel>
          </template>
          <div
            v-if="quote"
            class="space-y-1 rounded-xl border border-hairline/80 bg-surface-muted/40 p-3 tabular-nums"
          >
            <p class="font-medium">Kundenpreis gesamt {{ format(quote.args.p_gross_total_amount) }}</p>
            <p v-if="quote.regular">
              Honorar {{ format(quote.regular.lecturer) }} · Plattform {{ format(quote.regular.platform) }}
            </p>
            <p v-if="quote.senior">
              Senior-Honorar {{ format(quote.senior.lecturer) }} · Plattform
              {{ format(quote.senior.platform) }}
            </p>
            <p class="text-xs text-muted">Die Vorschau berücksichtigt keine individuellen Vereinbarungen.</p>
          </div>
          <p v-else class="text-muted">Preis, Einheit und Plattformanteil prüfen.</p>
          <UAlert v-if="error" color="error" variant="subtle" role="alert" :title="error" />
          <div class="flex flex-wrap gap-2">
            <UButton v-if="!confirm" class="rounded-full" :disabled="!quote" @click="confirm = true"
              >Preis prüfen</UButton
            >
            <UButton
              v-else
              color="primary"
              variant="solid"
              class="rounded-full btn-brand-gradient text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
              :disabled="!quote"
              @click="submit"
              >Preisänderung bestätigen</UButton
            >
            <UButton color="neutral" variant="outline" class="rounded-full" @click="draft = undefined"
              >Abbrechen</UButton
            >
          </div>
        </fieldset>
        <TrainingCommercialPanel
          v-if="internal && data.access.can_manage_gross"
          :job-id="job.id"
          :zone="job.time_zone"
          @saved="done"
        />
      </template>
    </template>
  </UCard>
</template>
