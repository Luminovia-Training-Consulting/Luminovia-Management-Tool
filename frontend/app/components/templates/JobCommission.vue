<script setup lang="ts">
import { computed, defineAsyncComponent, ref, watch } from 'vue'
import { useScopedAction } from '~/composables/useScopedAction'
import { jobPricing, priceQuote, initialPrice, savePrice, type PriceDraft } from '~/lib/job-commission'
import type { JobDetail } from '~/lib/jobs'
import { money } from '~/lib/finance'
import { invalidateDomainQueries } from '~/lib/query-client'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
const JobSplitCorrection = defineAsyncComponent(() => import('~/components/templates/JobSplitCorrection.vue'))
import AsyncState from '~/components/molecules/AsyncState.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Select from '~/components/ui/Select.vue'
import Input from '~/components/ui/Input.vue'
const props = defineProps<{ job: JobDetail; internal: boolean }>()
const emit = defineEmits<{ saved: [] }>()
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
function changeMode() {
  if (draft.value) draft.value.share = ''
}
</script>
<template>
  <Card accent="peach" class="grid gap-3 rounded-2xl text-sm wrap-anywhere">
    <Button
      variant="tinted"
      shape="pill"
      class="justify-self-start"
      :aria-expanded="open"
      :disabled="busy"
      @click="open = !open"
      >Preise und Honorare</Button
    >
    <template v-if="open">
      <Alert v-if="saved" tone="success">Preisänderung gespeichert.</Alert>
      <AsyncState v-if="!data" :state="state" @retry="retry++" />
      <template v-else>
        <p v-if="job.capacity > 1" class="text-xs text-muted-foreground tabular-nums">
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
        <p v-if="!data.unlocked" class="text-muted-foreground">Der Kundenpreis ist gesperrt.</p>
        <Button
          v-else-if="!draft"
          variant="accent"
          shape="pill"
          class="justify-self-start"
          @click="draft = initialPrice(data)"
          >Preis konfigurieren</Button
        >
        <fieldset v-else class="grid gap-3" :disabled="busy">
          <FieldLabel
            :label="`${job.rate_unit === 'fixed_total' ? 'Kundenpreis gesamt' : 'Kundenpreis je Einheit'} (${job.currency})`"
          >
            <Input v-model="draft.gross" inputmode="decimal" />
          </FieldLabel>
          <template v-if="internal">
            <FieldLabel label="Preismodell">
              <Select v-model="draft.mode" @change="changeMode">
                <option value="percent">Prozentanteil</option>
                <option value="daily">Fest je Unterrichtstag</option>
                <option value="fixed">Fester Gesamtanteil</option>
              </Select>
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
              <Input v-model="draft.share" inputmode="decimal" />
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
            <p class="text-xs text-muted-foreground">
              Die Vorschau berücksichtigt keine individuellen Vereinbarungen.
            </p>
          </div>
          <p v-else class="text-muted-foreground">Preis, Einheit und Plattformanteil prüfen.</p>
          <Alert v-if="error" tone="destructive">{{ error }}</Alert>
          <div class="flex flex-wrap gap-2">
            <Button v-if="!confirm" shape="pill" :disabled="!quote" @click="confirm = true"
              >Preis prüfen</Button
            >
            <Button v-else variant="brand" shape="pill" :disabled="!quote" @click="submit"
              >Preisänderung bestätigen</Button
            >
            <Button variant="outline" shape="pill" @click="draft = undefined">Abbrechen</Button>
          </div>
        </fieldset>
      </template>
    </template>
  </Card>
</template>
