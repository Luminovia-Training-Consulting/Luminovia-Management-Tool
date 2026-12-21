<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useScopedAction } from '~/composables/useScopedAction'
import { jobPricing, priceQuote, initialPrice, savePrice, type PriceDraft } from '~/lib/job-commission'
import type { JobDetail } from '~/lib/jobs'
import { money } from '~/lib/finance'
import JobSplitCorrection from '~/components/templates/JobSplitCorrection.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Button from '~/components/ui/Button.vue'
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
  <section class="space-y-3 border-t pt-3 text-sm">
    <Button variant="outline" :aria-expanded="open" :disabled="busy" @click="open = !open"
      >Preise und Honorare</Button
    >
    <template v-if="open">
      <p v-if="saved" role="status">Preisänderung gespeichert.</p>
      <AsyncState v-if="!data" :state="state" @retry="retry++" />
      <template v-else>
        <p v-if="job.capacity > 1">Preise je Platz · {{ job.capacity }} Plätze</p>
        <p v-if="data.info?.gross_budget != null">Gesamtbudget {{ format(data.info.gross_budget) }}</p>
        <article v-for="row in data.confirmed" :key="row.claim_id!" class="space-y-1">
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
        <template v-if="!data.confirmed.length">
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
        </template>
        <p v-if="!data.unlocked" class="text-muted-foreground">Der Kundenpreis ist gesperrt.</p>
        <Button v-else-if="!draft" variant="outline" @click="draft = initialPrice(data)"
          >Preis konfigurieren</Button
        >
        <fieldset v-else class="space-y-3" :disabled="busy">
          <label class="block"
            >{{ job.rate_unit === 'fixed_total' ? 'Kundenpreis gesamt' : 'Kundenpreis je Einheit' }} ({{
              job.currency
            }})<Input v-model="draft.gross" inputmode="decimal"
          /></label>
          <template v-if="internal">
            <label class="block"
              >Preismodell<Select v-model="draft.mode" @change="changeMode"
                ><option value="percent">Prozentanteil</option>
                <option value="daily">Fest je Unterrichtstag</option>
                <option value="fixed">Fester Gesamtanteil</option></Select
              ></label
            >
            <label class="block"
              >Plattformanteil ({{ draft.mode === 'percent' ? '%' : job.currency }})<Input
                v-model="draft.share"
                inputmode="decimal"
            /></label>
            <p
              v-if="
                draft.mode === 'percent' &&
                data.access.can_manage_gross &&
                data.policy?.platform_share_fixed_total == null &&
                data.policy?.platform_share_per_teaching_day == null
              "
              class="text-muted-foreground"
            >
              Leer lassen, um die hinterlegte Vergütungsregel zu verwenden.
            </p>
          </template>
          <template v-if="quote">
            <p class="font-medium">Kundenpreis gesamt {{ format(quote.args.p_gross_total_amount) }}</p>
            <p v-if="quote.regular">
              Honorar {{ format(quote.regular.lecturer) }} · Plattform {{ format(quote.regular.platform) }}
            </p>
            <p v-if="quote.senior">
              Senior-Honorar {{ format(quote.senior.lecturer) }} · Plattform
              {{ format(quote.senior.platform) }}
            </p>
            <p class="text-muted-foreground">
              Die Vorschau berücksichtigt keine individuellen Vereinbarungen.
            </p>
          </template>
          <p v-else>Preis, Einheit und Plattformanteil prüfen.</p>
          <p v-if="error" role="alert">{{ error }}</p>
          <div class="flex flex-wrap gap-2">
            <Button v-if="!confirm" :disabled="!quote" @click="confirm = true">Preis prüfen</Button>
            <Button v-else :disabled="!quote" @click="submit">Preisänderung bestätigen</Button>
            <Button variant="outline" @click="draft = undefined">Abbrechen</Button>
          </div>
        </fieldset>
      </template>
    </template>
  </section>
</template>
