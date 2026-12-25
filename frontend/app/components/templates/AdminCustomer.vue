<script setup lang="ts">
import { computed } from 'vue'
import type { AdminContext } from '~/lib/admin'
import { fromSelectValue, toSelectValue } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import {
  WIZARD_STEPS,
  useAdminCustomerWizard,
  type WizardStepId,
} from '~/composables/admin/useAdminCustomerWizard'
import PageHeader from '~/components/atoms/PageHeader.vue'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import AdminCustomerAssetsStep from '~/components/organisms/AdminCustomerAssetsStep.vue'
import AdminCustomerBrandStep from '~/components/organisms/AdminCustomerBrandStep.vue'
import AdminCustomerExpertPanel from '~/components/organisms/AdminCustomerExpertPanel.vue'
import AdminCustomerReviewStep from '~/components/organisms/AdminCustomerReviewStep.vue'
import AdminCustomerSupportStep from '~/components/organisms/AdminCustomerSupportStep.vue'
import AdminCustomerTargetStep from '~/components/organisms/AdminCustomerTargetStep.vue'

const props = defineProps<{ ctx: AdminContext }>()

const {
  companies,
  companyItems,
  id,
  current,
  draft,
  proposal,
  failed,
  busy,
  message,
  messageTone,
  retry,
  activeStep,
  activeStepIndex,
  expertMode,
  analysis,
  stepperItems,
  setField,
  regenerateRequestId,
  insertScaffold,
  formatDraftJson,
  goPrevStep,
  goNextStep,
  inspect,
  submit,
  download,
} = useAdminCustomerWizard(() => props.ctx)

const totalStepErrors = computed(() =>
  Object.values(analysis.value.stepErrorCounts).reduce((sum, count) => sum + count, 0),
)

const isFirstStep = computed(() => activeStepIndex.value <= 0)
const isLastStep = computed(() => activeStepIndex.value >= WIZARD_STEPS.length - 1)

function onStepChange(next: string | number | undefined) {
  if (typeof next === 'string' && WIZARD_STEPS.some((step) => step.value === next)) {
    activeStep.value = next as WizardStepId
  }
}
</script>

<template>
  <section class="grid min-w-0 gap-4">
    <PageHeader
      :level="2"
      accent="lilac"
      title="White-Label-Einrichtung"
      description="Ein Entwurf speichert die Einrichtung beim ausgewählten Unternehmen. Er startet keine Installation und versendet keine Einladung."
    />

    <div v-if="companies" class="flex flex-wrap items-end gap-2">
      <label class="grid min-w-60 flex-1 gap-1 text-sm font-medium"
        >Unternehmen<USelect
          :model-value="toSelectValue(id)"
          :items="companyItems"
          value-key="value"
          label-key="label"
          class="w-full"
          :disabled="busy"
          @update:model-value="id = fromSelectValue($event)"
      /></label>
      <UButton
        v-if="!id"
        type="button"
        color="primary"
        variant="soft"
        class="rounded-full"
        :disabled="busy"
        @click="retry++"
        >Neu laden</UButton
      >
    </div>

    <AsyncState v-if="failed" :state="failed" @retry="retry++" />
    <AsyncState v-else-if="!companies || (id && !current)" state="loading" />
    <UCard
      v-else-if="current"
      :class="portalCardClass({ accent: 'lilac' })"
      :ui="{ body: 'grid min-w-0 gap-4 p-4' }"
    >
      <div class="flex flex-wrap items-center justify-between gap-3">
        <div class="flex flex-wrap items-center gap-2">
          <strong class="font-display text-base font-semibold tabular-nums"
            >Einrichtungsentwurf · Revision {{ current.revision }}</strong
          >
          <UBadge v-if="analysis.syntaxError" color="error" variant="soft" size="sm">JSON-Fehler</UBadge>
          <UBadge v-else-if="totalStepErrors > 0" color="warning" variant="soft" size="sm">
            {{ totalStepErrors }} {{ totalStepErrors === 1 ? 'Hinweis' : 'Hinweise' }}
          </UBadge>
          <UBadge v-else-if="analysis.validated" color="success" variant="soft" size="sm">
            Formal gültig
          </UBadge>
        </div>

        <div v-if="!proposal" class="flex flex-wrap items-center gap-3">
          <USwitch v-model="expertMode" label="Expertenmodus (JSON)" size="sm" :disabled="busy" />
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-file-plus-2"
            class="rounded-full"
            :disabled="busy"
            @click="insertScaffold"
          >
            Vorlage einfügen
          </UButton>
        </div>
      </div>

      <p class="text-sm text-muted">
        Die E-Mail-Adresse der ersten Administration muss als Unternehmenskontakt hinterlegt sein. Keine
        Passwörter oder Schlüssel eingeben.
      </p>

      <template v-if="!proposal">
        <AdminCustomerExpertPanel
          v-if="expertMode"
          :draft="draft"
          :analysis="analysis"
          :busy="busy"
          @update:draft="draft = $event"
          @select-file="inspect"
          @format="formatDraftJson"
        />

        <div
          v-else-if="!draft.trim()"
          class="grid gap-3 rounded-xl border border-hairline bg-surface-muted/30 p-4 text-sm"
        >
          <p class="font-medium">Noch kein Einrichtungsentwurf vorhanden</p>
          <p class="text-muted">
            Starte mit der Starter-Vorlage im geführten Assistenten oder importiere eine vorhandene
            JSON-Datei. Alternativ kannst du oben den Expertenmodus (JSON) aktivieren.
          </p>
          <div class="flex flex-wrap items-center gap-3">
            <UButton
              type="button"
              color="primary"
              variant="soft"
              icon="i-lucide-wand-sparkles"
              class="rounded-full"
              :disabled="busy"
              @click="insertScaffold"
            >
              Mit Vorlage starten
            </UButton>
          </div>
          <PortalFilePicker
            label="JSON-Entwurf auswählen und prüfen"
            accept=".json,application/json"
            :disabled="busy"
            @select="inspect"
          />
        </div>

        <div v-else-if="!analysis.parsedObject" class="grid gap-3">
          <UAlert
            color="error"
            variant="subtle"
            icon="i-lucide-alert-circle"
            role="alert"
            title="JSON kann nicht im Assistenten angezeigt werden"
            :description="analysis.syntaxError || 'Der gespeicherte Text ist kein gültiges JSON-Objekt.'"
          />
          <div class="flex flex-wrap gap-2">
            <UButton
              type="button"
              color="primary"
              variant="soft"
              icon="i-lucide-braces"
              class="rounded-full"
              @click="expertMode = true"
            >
              Im Expertenmodus beheben
            </UButton>
          </div>
        </div>

        <template v-else>
          <UStepper
            :model-value="activeStep"
            :items="stepperItems"
            :linear="false"
            size="sm"
            class="w-full"
            @update:model-value="onStepChange"
          >
            <template #brand>
              <div class="pt-4">
                <AdminCustomerBrandStep
                  :parsed-object="analysis.parsedObject"
                  :field-errors="analysis.fieldErrors"
                  :busy="busy"
                  @update-field="setField"
                  @regenerate-request-id="regenerateRequestId"
                />
              </div>
            </template>

            <template #target>
              <div class="pt-4">
                <AdminCustomerTargetStep
                  :parsed-object="analysis.parsedObject"
                  :field-errors="analysis.fieldErrors"
                  :busy="busy"
                  @update-field="setField"
                />
              </div>
            </template>

            <template #assets>
              <div class="pt-4">
                <AdminCustomerAssetsStep
                  :parsed-object="analysis.parsedObject"
                  :field-errors="analysis.fieldErrors"
                  :busy="busy"
                  @update-field="setField"
                />
              </div>
            </template>

            <template #support>
              <div class="pt-4">
                <AdminCustomerSupportStep
                  :parsed-object="analysis.parsedObject"
                  :field-errors="analysis.fieldErrors"
                  :busy="busy"
                  @update-field="setField"
                />
              </div>
            </template>

            <template #review>
              <div class="pt-4">
                <AdminCustomerReviewStep :parsed-object="analysis.parsedObject" :analysis="analysis" />
              </div>
            </template>
          </UStepper>

          <div class="flex flex-wrap items-center justify-between gap-2 border-t border-hairline/80 pt-3">
            <UButton
              type="button"
              color="neutral"
              variant="outline"
              size="sm"
              icon="i-lucide-arrow-left"
              class="rounded-full"
              :disabled="busy || isFirstStep"
              @click="goPrevStep"
            >
              Zurück
            </UButton>
            <UButton
              type="button"
              color="neutral"
              variant="outline"
              size="sm"
              trailing-icon="i-lucide-arrow-right"
              class="rounded-full"
              :disabled="busy || isLastStep"
              @click="goNextStep"
            >
              Weiter
            </UButton>
          </div>
        </template>
      </template>

      <AdminCustomerReviewStep
        v-else
        :parsed-object="analysis.parsedObject"
        :analysis="analysis"
        :proposal="proposal"
      />

      <UAlert
        v-if="message"
        :color="messageTone === 'destructive' ? 'error' : messageTone"
        variant="subtle"
        :role="messageTone === 'destructive' ? 'alert' : 'status'"
        :description="message"
      />

      <div class="flex flex-wrap gap-2">
        <UButton
          type="button"
          color="primary"
          variant="solid"
          class="rounded-full"
          :disabled="!draft || busy"
          @click="submit"
          >{{ proposal ? 'Entwurf bestätigen' : 'Entwurf prüfen' }}</UButton
        >
        <UButton
          v-if="proposal"
          type="button"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="proposal = undefined"
          >Abbrechen</UButton
        >
        <UButton
          v-if="current.settings"
          type="button"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="download"
          >Gespeichertes JSON laden</UButton
        >
        <UButton
          type="button"
          color="primary"
          variant="soft"
          class="rounded-full"
          :disabled="busy"
          @click="retry++"
          >Neu laden</UButton
        >
      </div>
    </UCard>
  </section>
</template>
