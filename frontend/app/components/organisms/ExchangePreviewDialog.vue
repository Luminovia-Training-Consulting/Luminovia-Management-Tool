<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import {
  AlertTriangle,
  ArrowUpRight,
  BookOpen,
  Building2,
  CalendarDays,
  Check,
  Coins,
  Copy,
  FileText,
  MapPin,
  Paperclip,
  UserCheck,
} from 'lucide-vue-next'
import type { ExchangePreviewData } from '~/lib/exchange-review'
import { courseJsonExistingMatchHref } from '../../../shared/courses/course-json-import-review'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Separator from '~/components/ui/Separator.vue'
import Tabs, { type TabItem } from '~/components/ui/Tabs.vue'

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

const tabs = computed<TabItem[]>(() => {
  const list: TabItem[] = [{ value: 'overview', label: 'Übersicht' }]
  if (hasContent.value) list.push({ value: 'content', label: 'Inhalte' })
  if (props.preview.delivery) {
    list.push({ value: 'schedule', label: `Termine (${props.preview.sessions.length})` })
  }
  if (props.preview.offer) list.push({ value: 'offer', label: 'Auftrag & Vergütung' })
  list.push({ value: 'attachments', label: `Anhänge (${attachmentTotal.value})` })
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
  <Dialog
    :open="open"
    :title="preview.courseTitle"
    :description="`${preview.kindLabel} · ${preview.fileName}`"
    class="w-[min(56rem,calc(100%-1.5rem))] max-w-4xl"
    @update:open="$emit('update:open', $event)"
  >
    <div class="grid min-w-0 gap-4 text-sm">
      <div class="flex flex-wrap gap-1.5">
        <Badge variant="default">{{ preview.kindLabel }}</Badge>
        <Badge v-if="preview.examRequired" variant="warning">Klausur erforderlich</Badge>
        <Badge v-if="preview.companyMismatch" variant="destructive">Unternehmen abweichend</Badge>
        <Badge v-if="preview.offer?.synthesized" variant="info">Unternehmensauftrag wird erzeugt</Badge>
        <Badge v-if="preview.selectedAssignee" variant="success">
          Dozent überschrieben: {{ preview.selectedAssignee.displayName }}
        </Badge>
      </div>

      <Alert v-if="preview.matches.length || preview.parallel" tone="warning" class="grid gap-1.5">
        <p class="flex items-center gap-1.5 font-semibold">
          <AlertTriangle class="size-4 shrink-0" aria-hidden="true" />Ähnliche &amp; parallele Einträge
        </p>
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
              <ArrowUpRight class="size-3.5 shrink-0" aria-hidden="true" />
            </NuxtLink>
          </li>
        </ul>
      </Alert>

      <Tabs
        v-model="activeTab"
        :items="tabs"
        label="Vorschaubereiche"
        class="min-w-0 gap-4"
        list-class="flex w-full flex-wrap gap-1 rounded-2xl p-1"
        trigger-class="min-h-9 px-3 text-xs"
      >
        <template #overview>
          <div class="grid min-w-0 gap-4">
            <section class="grid min-w-0 gap-2 rounded-xl border border-hairline bg-surface-muted/30 p-4">
              <h4 class="flex items-center gap-2 font-display text-sm font-semibold">
                <Building2 class="size-4 shrink-0 text-primary" aria-hidden="true" />Unternehmen &amp; Meta
              </h4>
              <dl class="grid min-w-0 gap-x-6 gap-y-2 sm:grid-cols-2">
                <div class="min-w-0">
                  <dt class="text-xs text-muted-foreground">Quellunternehmen (Datei)</dt>
                  <dd class="font-medium wrap-anywhere">{{ preview.sourceCompany || 'Nicht angegeben' }}</dd>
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
                  <Badge
                    v-for="(topic, idx) in preview.courseTopics"
                    :key="`${topic.kind}-${topic.label_de}-${idx}`"
                    variant="secondary"
                  >
                    {{ topic.label_de }} ({{ topic.kindLabel }})
                  </Badge>
                </div>
              </div>
            </section>

            <section class="grid min-w-0 gap-2 rounded-xl border border-hairline bg-card p-4">
              <h4 class="flex items-center gap-2 font-display text-sm font-semibold">
                <UserCheck class="size-4 shrink-0 text-primary" aria-hidden="true" />Dozentenzuweisung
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

        <template #content>
          <section v-if="hasContent" class="grid min-w-0 gap-3 rounded-xl border border-hairline bg-card p-4">
            <h4 class="flex items-center gap-2 font-display text-sm font-semibold">
              <BookOpen class="size-4 shrink-0 text-primary" aria-hidden="true" />Inhalte &amp;
              Voraussetzungen
            </h4>
            <div v-if="preview.description" class="grid min-w-0 gap-1">
              <span class="text-xs font-medium text-muted-foreground">Beschreibung</span>
              <p class="whitespace-pre-wrap wrap-anywhere text-foreground">{{ preview.description }}</p>
            </div>
            <Separator v-if="preview.description && (preview.syllabus || preview.prerequisites)" />
            <div v-if="preview.syllabus" class="grid min-w-0 gap-1">
              <span class="text-xs font-medium text-muted-foreground">Lehrplan / Kursinhalt</span>
              <p class="whitespace-pre-wrap wrap-anywhere text-foreground">{{ preview.syllabus }}</p>
            </div>
            <Separator v-if="preview.syllabus && preview.prerequisites" />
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
              <MapPin class="size-4 shrink-0 text-primary" aria-hidden="true" />Durchführung &amp; Termine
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
            <Alert v-if="preview.delivery.needsMeetingLink" tone="info">
              Private Meeting-URLs und Zugangsdaten sind im portablen JSON-Paket nicht enthalten. Bitte nach
              dem Import in den Durchführungseinstellungen des Kurses ergänzen.
            </Alert>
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
                  <CalendarDays class="size-3.5" aria-hidden="true" />
                  {{ preview.sessions.length }}
                  {{ preview.sessions.length === 1 ? 'Termin' : 'Termine' }}
                </span>
                <Badge variant="secondary">Gesamt: {{ preview.totalDurationLabel }}</Badge>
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
                  <Badge variant="neutral">{{ session.durationLabel }}</Badge>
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
              <Coins class="size-4 shrink-0 text-primary" aria-hidden="true" />Auftrag &amp; Vergütung
            </h4>
            <Alert v-if="preview.offer.synthesized" tone="info">
              Die Datei enthält keinen eigenen Auftrag. Durch die gewählte Aktion wird beim Import automatisch
              ein verknüpfter Unternehmensauftrag angelegt.
            </Alert>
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
              <Badge
                v-for="(topic, idx) in preview.offer.topics"
                :key="`offer-${topic.kind}-${topic.label_de}-${idx}`"
                variant="secondary"
              >
                {{ topic.label_de }} ({{ topic.kindLabel }})
              </Badge>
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
            <Alert v-if="preview.offer.internalCustomerPriceLabel" tone="warning">
              Interner Auftragswert:
              <strong class="font-mono">{{ preview.offer.internalCustomerPriceLabel }}</strong> · 100 %
              Plattform · persönliches Honorar 0 €
            </Alert>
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
                  <span class="font-medium">{{ item.kind }}</span> · {{ item.basis }} · {{ item.treatment }} ·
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
              <Paperclip class="size-4 shrink-0 text-primary" aria-hidden="true" />Anhänge &amp; übersprungene
              PDFs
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
                    <FileText class="size-3.5 shrink-0" aria-hidden="true" />{{ item.name }}
                  </p>
                  <p class="text-xs text-muted-foreground">
                    {{ item.category }} · {{ item.audience }} · {{ item.mimeType }}
                  </p>
                </div>
                <Badge variant="secondary">{{ item.sizeLabel }}</Badge>
              </li>
              <li
                v-for="(item, idx) in preview.skippedPdfs"
                :key="`pdf-${idx}`"
                class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-warning/40 bg-warning/10 px-3 py-2"
              >
                <div class="min-w-0">
                  <p class="flex items-center gap-1.5 font-medium break-all">
                    <FileText class="size-3.5 shrink-0" aria-hidden="true" />{{ item.name }}
                  </p>
                  <p class="text-xs text-muted-foreground">
                    {{ item.category }} · {{ item.audience }} · {{ item.mimeType }}
                  </p>
                </div>
                <div class="flex flex-wrap items-center gap-1.5">
                  <Badge variant="warning">PDF wird übersprungen</Badge>
                  <Badge variant="secondary">{{ item.sizeLabel }}</Badge>
                </div>
              </li>
            </ul>
          </section>
        </template>
      </Tabs>
    </div>

    <template #footer>
      <div class="flex flex-wrap justify-between gap-2">
        <Button type="button" variant="ghost" shape="pill" @click="copySummary">
          <Check v-if="copied" class="size-4" aria-hidden="true" />
          <Copy v-else class="size-4" aria-hidden="true" />
          {{ copied ? 'Zusammenfassung kopiert' : 'Zusammenfassung kopieren' }}
        </Button>
        <Button variant="outline" shape="pill" @click="$emit('update:open', false)">Schließen</Button>
      </div>
    </template>
  </Dialog>
</template>
