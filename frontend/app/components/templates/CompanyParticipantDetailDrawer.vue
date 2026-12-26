<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { computed } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import {
  buildParticipantDrawerView,
  COMPANY_REFERENCE_LIMIT,
  DRAWER_UI,
  useCompanyParticipantDetail,
} from '~/composables/company/useCompanyParticipantDetail'
import type { ActiveCompany, CompanyContext } from '~/lib/company-directory'
import type { ManagedParticipant, ParticipantClassOption } from '~/lib/company-participants'
import { formatDateDe, formatDateTimeDe } from '~/lib/format-cache'
import { fromSelectValue, toSelectValue } from '~/lib/select-items'

const open = defineModel<boolean>('open', { required: true })
const props = defineProps<{
  ctx: CompanyContext
  company: ActiveCompany
  participant?: ManagedParticipant
  classes: readonly ParticipantClassOption[]
  lmsEnabled: boolean
}>()
const emit = defineEmits<{ updated: [] }>()
const config = useRuntimeConfig().public
const d = useCompanyParticipantDetail({
  getCtx: () => props.ctx,
  getCompany: () => props.company,
  getParticipant: () => props.participant,
  isOpen: () => open.value,
  isLmsEnabled: () => props.lmsEnabled,
  getConfig: () => ({
    supabaseUrl: String(config.supabaseUrl ?? ''),
    supabasePublishableKey: String(config.supabasePublishableKey ?? ''),
  }),
  onUpdated: () => emit('updated'),
})
const v = computed(() =>
  buildParticipantDrawerView(d, props.participant, props.classes, formatDateTimeDe, formatDateDe),
)
const onOpenChange = (next: boolean) => {
  if (!next && d.busy.value) return
  open.value = next
}
</script>
<template>
  <USlideover
    :open="open"
    :dismissible="!d.busy.value"
    :title="participant?.display_name ?? 'Teilnehmende-Details'"
    description="Referenz, Klasse, Kursaktivitäten, Prüfungsergebnisse und Verlauf."
    :ui="{ content: 'w-full max-w-2xl' }"
    @update:open="onOpenChange"
  >
    <template #header>
      <div class="grid min-w-0 gap-1">
        <h2 class="font-display text-lg font-semibold wrap-anywhere">
          {{ participant?.display_name ?? 'Teilnehmende-Details' }}
        </h2>
        <div v-if="v.badges.length" class="flex flex-wrap items-center gap-1.5 text-xs">
          <UBadge v-for="b in v.badges" :key="b.label" v-bind="b" />
        </div>
      </div>
    </template>
    <template #body>
      <div v-if="participant" class="grid min-w-0 gap-5 text-sm">
        <section :class="[DRAWER_UI.card, 'bg-elevated/40']">
          <h3 class="font-display font-semibold">Unternehmenszuordnung</h3>
          <form class="grid gap-2" @submit.prevent="d.saveReference()">
            <UFormField label="Interne Referenz" name="company_reference">
              <UInput
                :model-value="d.referenceValue.value"
                :maxlength="COMPANY_REFERENCE_LIMIT"
                autocomplete="off"
                placeholder="z. B. Personalnummer oder Kostenstelle"
                class="w-full"
                :disabled="d.busy.value"
                @update:model-value="d.setReferenceInput(String($event ?? ''))"
              />
            </UFormField>
            <UAlert v-if="d.refAlert.value" v-bind="d.refAlert.value" />
            <div class="flex flex-wrap gap-2">
              <UButton
                v-if="d.referenceStale.value"
                v-bind="DRAWER_UI.outline"
                type="button"
                label="Aktuellen Stand übernehmen"
                @click="d.referenceDraft.value = null"
              />
              <UButton
                v-bind="DRAWER_UI.outline"
                type="submit"
                icon="i-lucide-save"
                label="Referenz speichern"
                :loading="d.referenceSaving.value"
                :disabled="d.busy.value || !d.referenceChanged.value"
              />
            </div>
          </form>
          <USeparator />
          <form class="grid gap-2" @submit.prevent="d.saveClass()">
            <UFormField label="Klasse" name="class_id">
              <USelect
                :model-value="toSelectValue(d.classValue.value)"
                :items="v.classItems"
                value-key="value"
                label-key="label"
                class="w-full"
                :disabled="d.busy.value"
                @update:model-value="d.setClassInput(fromSelectValue($event))"
              />
            </UFormField>
            <UAlert v-if="d.classAlert.value" v-bind="d.classAlert.value" />
            <UButton
              v-bind="DRAWER_UI.outlineStart"
              type="submit"
              icon="i-lucide-graduation-cap"
              label="Klasse speichern"
              :loading="d.classSaving.value"
              :disabled="d.busy.value || !d.classChanged.value"
            />
          </form>
        </section>

        <section :class="DRAWER_UI.card" aria-label="Kursaktivität">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <h3 class="font-display font-semibold">Kursaktivität</h3>
            <UButton
              v-if="lmsEnabled"
              v-bind="v.assignToggle"
              @click="d.assignOpen.value ? (d.assignOpen.value = false) : d.openAssign()"
            />
          </div>
          <UAlert
            v-if="d.assignNotice.value"
            color="success"
            variant="subtle"
            role="status"
            :description="d.assignNotice.value"
          />
          <template v-if="d.assignOpen.value && lmsEnabled">
            <form
              class="flex flex-wrap items-end gap-2"
              @submit.prevent="d.loadAssignable(d.assignSearch.value, false)"
            >
              <SearchField
                v-model="d.assignSearch.value"
                class="min-w-44 flex-1"
                label="Kurse nach Titel suchen"
                placeholder="Kurstitel"
                :disabled="d.assignSaving.value || d.assignLoading.value"
              />
              <UButton
                v-bind="DRAWER_UI.outline"
                type="submit"
                label="Suchen"
                :disabled="d.assignSaving.value || d.assignLoading.value"
              />
            </form>
            <AsyncState
              v-if="d.assignLoading.value && !v.assignRows.length"
              state="loading"
              variant="inline"
            />
            <p v-else-if="!v.assignRows.length" class="text-xs text-muted">
              Keine weiteren verfügbaren Kurse gefunden.
            </p>
            <ul v-else class="divide-y divide-hairline rounded-lg border border-hairline px-3">
              <li v-for="c in v.assignRows" :key="c.runId" class="py-2">
                <UCheckbox
                  :model-value="c.checked"
                  :disabled="c.disabled"
                  @update:model-value="d.toggleAssignCourse(c.runId, $event === true)"
                >
                  <template #label>
                    <span class="grid gap-0.5 text-sm wrap-anywhere">
                      <span class="font-medium">{{ c.title }}</span>
                      <span class="text-xs text-muted">{{ c.when }}</span>
                    </span>
                  </template>
                </UCheckbox>
              </li>
            </ul>
            <UAlert
              v-if="d.assignError.value"
              v-bind="DRAWER_UI.errAlert"
              :description="d.assignError.value"
            />
            <div class="flex flex-wrap items-center gap-2">
              <UButton
                v-if="d.assignHasMore.value"
                v-bind="DRAWER_UI.outline"
                label="Weitere Kurse"
                :loading="d.assignLoading.value"
                @click="d.loadAssignable(d.assignSearch.value, true)"
              />
              <UButton
                size="sm"
                :label="`In ${d.assignSelected.value.length} Kurs(e) einschreiben`"
                :loading="d.assignSaving.value"
                :disabled="d.assignSaving.value || !d.assignSelected.value.length"
                @click="d.submitAssignment()"
              />
            </div>
          </template>
          <template v-else>
            <AsyncState
              v-if="d.overviewLoading.value && !v.overviewRows.length"
              state="loading"
              variant="inline"
            />
            <div v-else-if="d.overviewError.value" class="grid gap-2">
              <UAlert v-bind="DRAWER_UI.errAlert" description="Kursübersicht konnte nicht geladen werden." />
              <UButton v-bind="DRAWER_UI.outlineStart" label="Erneut laden" @click="d.loadOverview(false)" />
            </div>
            <p v-else-if="!v.overviewRows.length" class="text-xs text-muted">Noch keine Kurse zugeordnet.</p>
            <ul v-else class="divide-y divide-hairline">
              <li v-for="row in v.overviewRows" :key="row.key" class="grid gap-1 py-2.5 first:pt-0 last:pb-0">
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <UButton v-bind="row.link" />
                  <UBadge v-if="row.badge" v-bind="row.badge" />
                </div>
                <span class="text-xs text-muted">{{ row.when }}</span>
                <span class="text-xs tabular-nums">{{ row.counts }}</span>
              </li>
            </ul>
            <UButton
              v-if="d.overviewHasMore.value && !d.overviewError.value"
              v-bind="DRAWER_UI.outlineStart"
              label="Weitere Kurse laden"
              :loading="d.overviewLoading.value"
              @click="d.loadOverview(true)"
            />
          </template>
        </section>

        <section :class="DRAWER_UI.card" aria-label="Prüfungsergebnisse">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <h3 class="font-display font-semibold">Veröffentlichte Prüfungsergebnisse</h3>
            <UButton
              v-bind="DRAWER_UI.outline"
              icon="i-lucide-award"
              :aria-expanded="d.examsOpen.value"
              :label="d.examsOpen.value ? 'Ausblenden' : 'Ergebnisse anzeigen'"
              @click="d.toggleExams()"
            />
          </div>
          <template v-if="d.examsOpen.value">
            <AsyncState v-if="d.examsLoading.value" state="loading" variant="inline" />
            <UAlert
              v-else-if="d.examsError.value"
              v-bind="DRAWER_UI.errAlert"
              description="Prüfungsergebnisse konnten nicht geladen werden."
            />
            <p v-else-if="!v.examRows.length" class="text-xs text-muted">
              Keine veröffentlichten Prüfungsergebnisse vorhanden.
            </p>
            <div v-else class="grid gap-2">
              <UBadge
                v-if="d.examResults.value?.average != null"
                color="info"
                variant="subtle"
                class="justify-self-start tabular-nums"
                :label="`Durchschnitt: ${d.examResults.value.average} %`"
              />
              <ul class="divide-y divide-hairline">
                <li
                  v-for="r in v.examRows"
                  :key="r.key"
                  class="flex flex-wrap items-center justify-between gap-2 py-2"
                >
                  <UButton v-bind="r.link" />
                  <UBadge v-bind="r.badge" />
                </li>
              </ul>
            </div>
          </template>
        </section>

        <section :class="DRAWER_UI.card" aria-label="Aktivitätsverlauf">
          <h3 class="font-display font-semibold">Verlauf</h3>
          <AsyncState
            v-if="d.historyLoading.value && !v.historyRows.length"
            state="loading"
            variant="inline"
          />
          <div v-else-if="d.historyError.value" class="grid gap-2">
            <UAlert v-bind="DRAWER_UI.errAlert" description="Verlauf konnte nicht geladen werden." />
            <UButton
              v-bind="DRAWER_UI.outlineStart"
              label="Erneut laden"
              @click="d.loadHistory(v.historyRows.length > 0)"
            />
          </div>
          <p v-else-if="!v.historyRows.length" class="text-xs text-muted">
            Keine Verlaufseinträge vorhanden.
          </p>
          <ol v-else class="divide-y divide-hairline">
            <li
              v-for="e in v.historyRows"
              :key="e.id"
              class="flex flex-wrap items-center justify-between gap-2 py-2 first:pt-0 last:pb-0"
            >
              <span class="font-medium">{{ e.label }}</span>
              <time class="text-xs text-muted tabular-nums" :datetime="e.at">{{ e.text }}</time>
            </li>
          </ol>
          <UButton
            v-if="d.historyHasMore.value && !d.historyError.value"
            v-bind="DRAWER_UI.outlineStart"
            label="Ältere Einträge laden"
            :loading="d.historyLoading.value"
            @click="d.loadHistory(true)"
          />
        </section>
      </div>
    </template>
    <template #footer>
      <div class="flex justify-end">
        <UButton
          v-bind="DRAWER_UI.outline"
          label="Schließen"
          :disabled="d.busy.value"
          @click="onOpenChange(false)"
        />
      </div>
    </template>
  </USlideover>
</template>
