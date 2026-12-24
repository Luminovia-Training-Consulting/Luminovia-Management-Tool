<script setup lang="ts">
import type { TabsItem } from '@nuxt/ui'
import { computed, ref, watch } from 'vue'
import type { ExchangePreviewData } from '~/lib/exchange-review'
import { courseJsonExistingMatchHref } from '../../../shared/courses/course-json-import-review'

const props = defineProps<{
  open: boolean
  preview: ExchangePreviewData
}>()

defineEmits<{
  'update:open': [value: boolean]
}>()

const activeTab = ref('overview')
const copied = ref(false)
watch(
  () => props.preview.fileName,
  () => {
    activeTab.value = 'overview'
    copied.value = false
  },
)

const hasContent = computed(() =>
  Boolean(props.preview.description || props.preview.syllabus || props.preview.prerequisites),
)
const attachmentTotal = computed(() => props.preview.attachments.length + props.preview.skippedPdfs.length)

const tabs = computed<TabsItem[]>(() => {
  const list: TabsItem[] = [{ value: 'overview', label: 'Übersicht', slot: 'overview' }]
  if (hasContent.value) list.push({ value: 'content', label: 'Inhalte', slot: 'course-content' })
  if (props.preview.delivery) {
    list.push({
      value: 'schedule',
      label: `Termine (${props.preview.sessions.length})`,
      slot: 'schedule',
    })
  }
  if (props.preview.offer) {
    list.push({ value: 'offer', label: 'Auftrag & Vergütung', slot: 'offer' })
  }
  list.push({
    value: 'attachments',
    label: `Anhänge (${attachmentTotal.value})`,
    slot: 'attachments',
  })
  return list
})

async function copySummary() {
  const p = props.preview
  const lines = [
    p.courseTitle,
    `Typ: ${p.kindLabel}`,
    `Datei: ${p.fileName}`,
    p.sourceCompany ? `Quellunternehmen: ${p.sourceCompany}` : '',
    `Zielunternehmen: ${p.targetCompany || 'Ohne Unternehmen (freier Kurs)'}`,
    p.delivery ? `Durchführung: ${p.delivery.deliveryType} (${p.delivery.timeZone})` : '',
    p.sessions.length ? `Termine: ${p.sessions.length} (${p.totalDurationLabel})` : '',
    p.offer?.pricing ? `Gesamtbetrag: ${p.offer.pricing.totalAmountLabel}` : '',
  ].filter(Boolean)
  try {
    await navigator.clipboard.writeText(lines.join('\n'))
    copied.value = true
    setTimeout(() => {
      copied.value = false
    }, 2000)
  } catch {
    copied.value = false
  }
}
</script>

<template>
  <UModal
    :open="open"
    :title="preview.courseTitle"
    :description="`${preview.kindLabel} · ${preview.fileName}`"
    :ui="{
      content: 'max-h-[min(90dvh,48rem)] w-[min(56rem,calc(100%-1.5rem))] max-w-4xl',
      body: 'min-h-0 flex-1 overflow-y-auto',
    }"
    @update:open="$emit('update:open', $event)"
  >
    <template #close="{ ui }">
      <UButton
        type="button"
        icon="i-lucide-x"
        color="neutral"
        variant="ghost"
        square
        aria-label="Schließen"
        :class="ui.close({ class: 'rounded-full' })"
      />
    </template>

    <template #body>
      <div class="grid min-w-0 gap-4 text-sm">
        <div class="flex flex-wrap gap-1.5">
          <UBadge color="primary" variant="subtle">{{ preview.kindLabel }}</UBadge>
          <UBadge v-if="preview.examRequired" color="warning" variant="subtle">Klausur erforderlich</UBadge>
          <UBadge v-if="preview.companyMismatch" color="error" variant="subtle">
            Unternehmen abweichend
          </UBadge>
          <UBadge v-if="preview.offer?.synthesized" color="info" variant="subtle">
            Unternehmensauftrag wird erzeugt
          </UBadge>
          <UBadge v-if="preview.selectedAssignee" color="success" variant="subtle">
            Dozent überschrieben: {{ preview.selectedAssignee.displayName }}
          </UBadge>
        </div>

        <UAlert
          v-if="preview.matches.length || preview.parallel"
          color="warning"
          variant="soft"
          role="status"
          icon="i-lucide-triangle-alert"
          title="Ähnliche & parallele Einträge"
        >
          <template #description>
            <div class="grid gap-1.5">
              <p v-if="preview.parallel" class="text-xs">
                Parallele Gruppe innerhalb dieser Auswahl (Referenz-Eintrag {{ preview.parallel }}).
              </p>
              <ul v-if="preview.matches.length" class="grid gap-1 text-xs">
                <li v-for="match in preview.matches" :key="match.id">
                  <NuxtLink
                    class="inline-flex items-center gap-1 font-medium text-primary underline"
                    :to="courseJsonExistingMatchHref(match)"
                  >
                    {{ match.label }}
                    <UIcon name="i-lucide-arrow-up-right" class="size-3.5 shrink-0" aria-hidden="true" />
                  </NuxtLink>
                </li>
              </ul>
            </div>
          </template>
        </UAlert>

        <UTabs
          :model-value="activeTab"
          :items="tabs"
          aria-label="Vorschaubereiche"
          class="min-w-0 gap-4"
          :ui="{
            list: 'flex w-full flex-wrap gap-1 rounded-2xl p-1',
            trigger: 'min-h-9 px-3 text-xs',
          }"
          @update:model-value="activeTab = String($event)"
        >
          <template #overview>
            <div class="grid min-w-0 gap-4">
              <section class="grid min-w-0 gap-2 rounded-xl border border-hairline bg-surface-muted/30 p-4">
                <h4 class="flex items-center gap-2 font-display text-sm font-semibold">
                  <UIcon name="i-lucide-building-2" class="size-4 shrink-0 text-primary" aria-hidden="true" />
                  Unternehmen &amp; Meta
                </h4>
                <dl class="grid min-w-0 gap-x-6 gap-y-2 sm:grid-cols-2">
                  <div class="min-w-0">
                    <dt class="text-xs text-muted-foreground">Quellunternehmen (Datei)</dt>
                    <dd class="font-medium wrap-anywhere">
                      {{ preview.sourceCompany || 'Nicht angegeben' }}
                    </dd>
                  </div>
                  <div class="min-w-0">
                    <dt class="text-xs text-muted-foreground">Zielunternehmen (Import)</dt>
                    <dd class="font-medium wrap-anywhere">
                      {{ preview.targetCompany || 'Ohne Unternehmen (freier Kurs)' }}
                    </dd>
                  </div>
                  <div class="min-w-0">
                    <dt class="text-xs text-muted-foreground">Unterrichtssprache</dt>
                    <dd class="font-medium">{{ preview.teachingLanguage }}</dd>
                  </div>
                  <div class="min-w-0">
                    <dt class="text-xs text-muted-foreground">Klausurpflicht</dt>
                    <dd class="font-medium">{{ preview.examRequired ? 'Ja' : 'Nein' }}</dd>
                  </div>
                  <div v-if="preview.planningBudget" class="min-w-0 sm:col-span-2">
                    <dt class="text-xs text-muted-foreground">Planungsbudget</dt>
                    <dd class="font-mono font-medium">
                      {{ preview.planningBudget.amountLabel }} · {{ preview.planningBudget.rateUnitLabel }}
                    </dd>
                  </div>
                </dl>
                <div v-if="preview.courseTopics.length" class="grid gap-1.5 pt-1">
                  <span class="text-xs text-muted-foreground">Kursthemen</span>
                  <div class="flex flex-wrap gap-1.5">
                    <UBadge
                      v-for="(topic, idx) in preview.courseTopics"
                      :key="`${topic.kind}-${topic.label_de}-${idx}`"
                      color="neutral"
                      variant="soft"
                    >
                      {{ topic.label_de }} ({{ topic.kindLabel }})
                    </UBadge>
                  </div>
                </div>
              </section>

              <section class="grid min-w-0 gap-2 rounded-xl border border-hairline bg-card p-4">
                <h4 class="flex items-center gap-2 font-display text-sm font-semibold">
                  <UIcon name="i-lucide-user-check" class="size-4 shrink-0 text-primary" aria-hidden="true" />
                  Dozentenzuweisung
                </h4>
                <dl class="grid min-w-0 gap-x-6 gap-y-2 sm:grid-cols-2">
                  <div class="min-w-0">
                    <dt class="text-xs text-muted-foreground">In der Datei angegeben</dt>
                    <dd class="font-medium wrap-anywhere">
                      {{ preview.fileAssignee?.displayName || 'Keine Angabe' }}
                      <span
                        v-if="preview.fileAssignee?.accountId"
                        class="block font-mono text-xs text-muted-foreground"
                      >
                        {{ preview.fileAssignee.accountId }}
                      </span>
                    </dd>
                  </div>
                  <div class="min-w-0">
                    <dt class="text-xs text-muted-foreground">Ausgewählte Zuweisung (Override)</dt>
                    <dd class="font-medium wrap-anywhere">
                      {{ preview.selectedAssignee?.displayName || 'Keine Überschreibung' }}
                      <span
                        v-if="preview.selectedAssignee?.accountId"
                        class="block font-mono text-xs text-muted-foreground"
                      >
                        {{ preview.selectedAssignee.accountId }}
                      </span>
                    </dd>
                  </div>
                </dl>
              </section>
            </div>
          </template>

          <template #course-content>
            <section
              v-if="hasContent"
              class="grid min-w-0 gap-3 rounded-xl border border-hairline bg-card p-4"
            >
              <h4 class="flex items-center gap-2 font-display text-sm font-semibold">
                <UIcon name="i-lucide-book-open" class="size-4 shrink-0 text-primary" aria-hidden="true" />
                Inhalte &amp; Voraussetzungen
              </h4>
              <div v-if="preview.description" class="grid min-w-0 gap-1">
                <span class="text-xs font-medium text-muted-foreground">Beschreibung</span>
                <p class="whitespace-pre-wrap wrap-anywhere text-foreground">{{ preview.description }}</p>
              </div>
              <USeparator v-if="preview.description && (preview.syllabus || preview.prerequisites)" />
              <div v-if="preview.syllabus" class="grid min-w-0 gap-1">
                <span class="text-xs font-medium text-muted-foreground">Lehrplan / Kursinhalt</span>
                <p class="whitespace-pre-wrap wrap-anywhere text-foreground">{{ preview.syllabus }}</p>
              </div>
              <USeparator v-if="preview.syllabus && preview.prerequisites" />
              <div v-if="preview.prerequisites" class="grid min-w-0 gap-1">
                <span class="text-xs font-medium text-muted-foreground">Vorkenntnisse</span>
                <p class="whitespace-pre-wrap wrap-anywhere text-foreground">{{ preview.prerequisites }}</p>
              </div>
            </section>
          </template>

          <template #schedule>
            <section
              v-if="preview.delivery"
              class="grid min-w-0 gap-3 rounded-xl border border-hairline bg-card p-4"
            >
              <h4 class="flex items-center gap-2 font-display text-sm font-semibold">
                <UIcon name="i-lucide-map-pin" class="size-4 shrink-0 text-primary" aria-hidden="true" />
                Durchführung &amp; Termine
              </h4>
              <dl class="grid min-w-0 gap-x-6 gap-y-2 sm:grid-cols-2">
                <div class="min-w-0">
                  <dt class="text-xs text-muted-foreground">Durchführungsart</dt>
                  <dd class="font-medium">{{ preview.delivery.deliveryType }}</dd>
                </div>
                <div class="min-w-0">
                  <dt class="text-xs text-muted-foreground">Zeitzone</dt>
                  <dd class="font-mono text-xs sm:text-sm">{{ preview.delivery.timeZone }}</dd>
                </div>
                <div v-if="preview.delivery.venue" class="min-w-0">
                  <dt class="text-xs text-muted-foreground">Lernort / Adresse</dt>
                  <dd class="font-medium wrap-anywhere">{{ preview.delivery.venue }}</dd>
                </div>
                <div v-if="preview.delivery.defaultMode" class="min-w-0">
                  <dt class="text-xs text-muted-foreground">Standard-Format</dt>
                  <dd class="font-medium">{{ preview.delivery.defaultMode }}</dd>
                </div>
                <div v-if="preview.delivery.defaultVenueName" class="min-w-0">
                  <dt class="text-xs text-muted-foreground">Standard-Standort</dt>
                  <dd class="font-medium wrap-anywhere">{{ preview.delivery.defaultVenueName }}</dd>
                </div>
                <div v-if="preview.delivery.defaultMeetingPlatform" class="min-w-0">
                  <dt class="text-xs text-muted-foreground">Meeting-Plattform</dt>
                  <dd class="font-medium">{{ preview.delivery.defaultMeetingPlatform }}</dd>
                </div>
              </dl>
              <UAlert
                v-if="preview.delivery.needsMeetingLink"
                color="info"
                variant="soft"
                role="status"
                description="Private Meeting-URLs und Zugangsdaten sind im portablen JSON-Paket nicht enthalten. Bitte nach dem Import in den Durchführungseinstellungen des Kurses ergänzen."
              />
              <div
                v-if="preview.delivery.overridesEnabled && preview.delivery.overrides.length"
                class="grid gap-2"
              >
                <span class="text-xs font-medium text-muted-foreground">Abweichende Durchführungen</span>
                <ul class="grid gap-1.5">
                  <li
                    v-for="(override, idx) in preview.delivery.overrides"
                    :key="idx"
                    class="flex flex-wrap items-center justify-between gap-2 rounded-lg bg-surface-muted/50 px-3 py-2 text-xs"
                  >
                    <span class="font-medium">{{ override.rangeLabel }}</span>
                    <span class="text-muted-foreground">
                      {{
                        [override.mode, override.venueName, override.meetingPlatform]
                          .filter(Boolean)
                          .join(' · ')
                      }}
                    </span>
                  </li>
                </ul>
              </div>
              <div class="grid gap-2 pt-1">
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <span class="flex items-center gap-1.5 text-xs font-medium text-muted-foreground">
                    <UIcon name="i-lucide-calendar-days" class="size-3.5" aria-hidden="true" />
                    {{ preview.sessions.length }}
                    {{ preview.sessions.length === 1 ? 'Termin' : 'Termine' }}
                  </span>
                  <UBadge color="neutral" variant="soft">Gesamt: {{ preview.totalDurationLabel }}</UBadge>
                </div>
                <ul class="grid gap-1.5">
                  <li
                    v-for="session in preview.sessions"
                    :key="session.index"
                    class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-hairline/70 px-3 py-2"
                  >
                    <div class="min-w-0">
                      <p class="font-medium wrap-anywhere">{{ session.index }}. {{ session.rangeLabel }}</p>
                      <p class="break-all font-mono text-xs text-muted-foreground">
                        {{ session.startsAtIso }} → {{ session.endsAtIso }}
                      </p>
                    </div>
                    <UBadge color="neutral" variant="outline">{{ session.durationLabel }}</UBadge>
                  </li>
                </ul>
              </div>
            </section>
          </template>

          <template #offer>
            <section
              v-if="preview.offer"
              class="grid min-w-0 gap-3 rounded-xl border border-hairline bg-card p-4"
            >
              <h4 class="flex items-center gap-2 font-display text-sm font-semibold">
                <UIcon name="i-lucide-coins" class="size-4 shrink-0 text-primary" aria-hidden="true" />
                Auftrag &amp; Vergütung
              </h4>
              <UAlert
                v-if="preview.offer.synthesized"
                color="info"
                variant="soft"
                role="status"
                description="Die Datei enthält keinen eigenen Auftrag. Durch die gewählte Aktion wird beim Import automatisch ein verknüpfter Unternehmensauftrag angelegt."
              />
              <dl class="grid min-w-0 gap-x-6 gap-y-2 sm:grid-cols-2">
                <div class="min-w-0">
                  <dt class="text-xs text-muted-foreground">Auftragstitel</dt>
                  <dd class="font-medium wrap-anywhere">{{ preview.offer.title }}</dd>
                </div>
                <div class="min-w-0">
                  <dt class="text-xs text-muted-foreground">Zielgruppe</dt>
                  <dd class="font-medium">{{ preview.offer.audience }}</dd>
                </div>
                <div class="min-w-0">
                  <dt class="text-xs text-muted-foreground">Veröffentlichung</dt>
                  <dd class="font-medium">{{ preview.offer.publication }}</dd>
                </div>
                <div class="min-w-0">
                  <dt class="text-xs text-muted-foreground">Mit Kurs verknüpft</dt>
                  <dd class="font-medium">{{ preview.offer.linkedCourse ? 'Ja' : 'Nein (eigenständig)' }}</dd>
                </div>
                <div v-if="preview.offer.claimDeadline" class="min-w-0">
                  <dt class="text-xs text-muted-foreground">Bewerbungsfrist</dt>
                  <dd class="font-medium">{{ preview.offer.claimDeadline }}</dd>
                </div>
                <div class="min-w-0">
                  <dt class="text-xs text-muted-foreground">Vertrag erforderlich</dt>
                  <dd class="font-medium">{{ preview.offer.requiresContract ? 'Ja' : 'Nein' }}</dd>
                </div>
                <div v-if="preview.offer.location" class="min-w-0 sm:col-span-2">
                  <dt class="text-xs text-muted-foreground">Abweichender Auftragslernort</dt>
                  <dd class="font-medium wrap-anywhere">{{ preview.offer.location }}</dd>
                </div>
              </dl>
              <div v-if="preview.offer.description" class="grid gap-1">
                <span class="text-xs font-medium text-muted-foreground">Auftragsbeschreibung</span>
                <p class="whitespace-pre-wrap wrap-anywhere">{{ preview.offer.description }}</p>
              </div>
              <div v-if="preview.offer.terms" class="grid gap-1">
                <span class="text-xs font-medium text-muted-foreground">Bedingungen</span>
                <p class="whitespace-pre-wrap wrap-anywhere">{{ preview.offer.terms }}</p>
              </div>
              <div v-if="preview.offer.topics.length" class="flex flex-wrap gap-1.5">
                <UBadge
                  v-for="(topic, idx) in preview.offer.topics"
                  :key="`offer-${topic.kind}-${topic.label_de}-${idx}`"
                  color="neutral"
                  variant="soft"
                >
                  {{ topic.label_de }} ({{ topic.kindLabel }})
                </UBadge>
              </div>
              <div
                v-if="preview.offer.pricing"
                class="grid gap-2 rounded-lg bg-surface-muted/40 p-3 sm:grid-cols-2"
              >
                <div>
                  <span class="block text-xs text-muted-foreground">Preisbasis</span>
                  <strong class="font-medium">{{ preview.offer.pricing.basisLabel }}</strong>
                </div>
                <div>
                  <span class="block text-xs text-muted-foreground">Satz &amp; Einheit</span>
                  <strong class="font-mono">
                    {{ preview.offer.pricing.amountLabel }} · {{ preview.offer.pricing.rateUnitLabel }}
                  </strong>
                </div>
                <div>
                  <span class="block text-xs text-muted-foreground">Gesamtbetrag</span>
                  <strong class="font-mono">{{ preview.offer.pricing.totalAmountLabel }}</strong>
                </div>
                <div>
                  <span class="block text-xs text-muted-foreground">Plattformanteil</span>
                  <strong class="font-medium">{{ preview.offer.pricing.platformShareLabel }}</strong>
                </div>
              </div>
              <UAlert
                v-if="preview.offer.internalCustomerPriceLabel"
                color="warning"
                variant="soft"
                role="status"
              >
                <template #description>
                  Interner Auftragswert:
                  <strong class="font-mono">{{ preview.offer.internalCustomerPriceLabel }}</strong> · 100 %
                  Plattform · persönliches Honorar 0 €
                </template>
              </UAlert>
              <div v-if="preview.offer.trainingComponents" class="grid gap-1.5 text-xs">
                <span class="font-medium text-muted-foreground">
                  Vergütungspositionen ({{ preview.offer.trainingComponents.items.length }} ·
                  {{ preview.offer.trainingComponents.unitMinutes }} Min./UE ·
                  {{ preview.offer.trainingComponents.unpaidBreakCount }} Pausen ·
                  {{ preview.offer.trainingComponents.physicalSessionCount }} Vor-Ort-Termine)
                </span>
                <ul class="grid gap-1">
                  <li
                    v-for="(item, idx) in preview.offer.trainingComponents.items"
                    :key="idx"
                    class="rounded-md bg-surface-muted/40 px-2.5 py-1.5"
                  >
                    <span class="font-medium">{{ item.kind }}</span> · {{ item.basis }} ·
                    {{ item.treatment }} ·
                    <span class="font-mono">{{ item.customerRate }}</span>
                    <span v-if="item.agreedRate" class="font-mono"> / vereinbart {{ item.agreedRate }}</span>
                    <span v-if="item.quantity"> · Menge {{ item.quantity }}</span>
                    <span v-if="item.sessionRateCount"> · {{ item.sessionRateCount }} Terminsätze</span>
                    <span v-if="item.reason" class="text-muted-foreground"> — {{ item.reason }}</span>
                  </li>
                </ul>
              </div>
            </section>
          </template>

          <template #attachments>
            <section class="grid min-w-0 gap-2 rounded-xl border border-hairline bg-card p-4">
              <h4 class="flex items-center gap-2 font-display text-sm font-semibold">
                <UIcon name="i-lucide-paperclip" class="size-4 shrink-0 text-primary" aria-hidden="true" />
                Anhänge &amp; übersprungene PDFs
              </h4>
              <p
                v-if="!preview.attachments.length && !preview.skippedPdfs.length"
                class="text-muted-foreground"
              >
                Keine eingebetteten Anhänge enthalten.
              </p>
              <ul v-else class="grid gap-1.5">
                <li
                  v-for="(item, idx) in preview.attachments"
                  :key="`att-${idx}`"
                  class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-hairline/70 px-3 py-2"
                >
                  <div class="min-w-0">
                    <p class="flex items-center gap-1.5 font-medium break-all">
                      <UIcon name="i-lucide-file-text" class="size-3.5 shrink-0" aria-hidden="true" />
                      {{ item.name }}
                    </p>
                    <p class="text-xs text-muted-foreground">
                      {{ item.category }} · {{ item.audience }} · {{ item.mimeType }}
                    </p>
                  </div>
                  <UBadge color="neutral" variant="soft">{{ item.sizeLabel }}</UBadge>
                </li>
                <li
                  v-for="(item, idx) in preview.skippedPdfs"
                  :key="`pdf-${idx}`"
                  class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-warning/40 bg-warning/10 px-3 py-2"
                >
                  <div class="min-w-0">
                    <p class="flex items-center gap-1.5 font-medium break-all">
                      <UIcon name="i-lucide-file-text" class="size-3.5 shrink-0" aria-hidden="true" />
                      {{ item.name }}
                    </p>
                    <p class="text-xs text-muted-foreground">
                      {{ item.category }} · {{ item.audience }} · {{ item.mimeType }}
                    </p>
                  </div>
                  <div class="flex flex-wrap items-center gap-1.5">
                    <UBadge color="warning" variant="subtle">PDF wird übersprungen</UBadge>
                    <UBadge color="neutral" variant="soft">{{ item.sizeLabel }}</UBadge>
                  </div>
                </li>
              </ul>
            </section>
          </template>
        </UTabs>
      </div>
    </template>

    <template #footer>
      <div class="flex flex-wrap justify-between gap-2">
        <UButton
          type="button"
          color="neutral"
          variant="ghost"
          class="rounded-full"
          :icon="copied ? 'i-lucide-check' : 'i-lucide-copy'"
          @click="copySummary"
        >
          {{ copied ? 'Zusammenfassung kopiert' : 'Zusammenfassung kopieren' }}
        </UButton>
        <UButton color="neutral" variant="outline" class="rounded-full" @click="$emit('update:open', false)">
          Schließen
        </UButton>
      </div>
    </template>
  </UModal>
</template>
