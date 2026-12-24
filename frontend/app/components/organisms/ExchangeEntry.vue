<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import TransferDiagnostic from '~/components/molecules/TransferDiagnostic.vue'
import type { ExchangeLecturerCandidate } from '~/lib/course-exchange'
import {
  NO_COMPANY_VALUE,
  type Destination,
  type ExchangeAssignee,
  type ExchangeAudience,
  type ExchangeMeetingDraft,
  type ReviewRow,
  type RowState,
} from '~/lib/exchange-review'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import { courseJsonExistingMatchHref } from '../../../shared/courses/course-json-import-review'

const props = defineProps<{
  row: ReviewRow
  state?: RowState
  staff: boolean
  locked: boolean
  enabled: boolean
  reviewed: boolean
  companyOptions: Destination[]
  companyOverride: string
  globalCompanyName: string | null
  lecturers: ExchangeLecturerCandidate[]
  lecturersBusy: boolean
  lecturersLoaded: boolean
}>()

const action = defineModel<string>('action', { required: true })
const copy = defineModel<boolean>('copy', { required: true })

const emit = defineEmits<{
  'update:companyOverride': [value: string]
  'update:assignee': [value: ExchangeAssignee | null]
  'update:audience': [value: ExchangeAudience]
  'update:requiresContract': [value: boolean]
  'update:meetingLink': [value: ExchangeMeetingDraft]
  loadLecturers: []
  preview: [key: string]
}>()

const needsAttention = computed(() =>
  Boolean(
    props.row.issue ||
    props.state?.issue ||
    props.state?.receipt ||
    props.row.companyMismatch ||
    (props.row.requiresCompany && !props.enabled) ||
    props.row.matches.length > 0 ||
    props.row.parallel ||
    (props.staff && props.row.needsMeeting && !props.row.meetingReady && props.reviewed && props.enabled),
  ),
)
const expanded = ref(needsAttention.value)
watch(needsAttention, (urgent) => {
  if (urgent) expanded.value = true
})

const actionSummaryLabel = computed(() => {
  switch (action.value) {
    case 'skip':
      return 'Überspringen'
    case 'template':
      return 'Vorlage'
    case 'draft':
      return props.staff ? 'Entwurf' : props.row.offer ? 'Anfrage' : 'Kurs'
    case 'publish':
      return props.row.effectiveAudience === 'marketplace' ? 'Stellenbörse' : 'Unternehmens-Pool'
    case 'assign':
      return props.row.effectiveAssigneeName ? `Zuweisen: ${props.row.effectiveAssigneeName}` : 'Zuweisen'
    default:
      return ''
  }
})

const lecturerOptions = computed(() => {
  const chosen = props.row.selectedAssignee
  if (!chosen || props.lecturers.some((person) => person.id === chosen.id)) return props.lecturers
  return [{ id: chosen.id, display_name: chosen.display_name }, ...props.lecturers]
})

const companyItems = computed<PortalSelectItem[]>(() => {
  const emptyLabel = props.globalCompanyName
    ? 'Standard: ' + props.globalCompanyName
    : props.staff
      ? 'Ohne Unternehmen (nur freie Kurse)'
      : 'Unternehmen wählen'
  const items: PortalSelectItem[] = [selectItem(emptyLabel, '')]
  if (props.staff && props.globalCompanyName && !props.row.requiresCompany) {
    items.push(selectItem('Ohne Unternehmen (nur freie Kurse)', NO_COMPANY_VALUE))
  }
  for (const company of props.companyOptions) {
    items.push(selectItem(company.name, company.id))
  }
  return items
})

const actionItems = computed<PortalSelectItem[]>(() => {
  const items: PortalSelectItem[] = [selectItem('Überspringen', 'skip')]
  if (!props.row.requiredAssignment) {
    items.push(selectItem('Als Vorlage übernehmen', 'template'))
  }
  if (props.row.hasRun && !props.row.requiredAssignment) {
    items.push(
      selectItem(
        props.staff ? 'Als Entwurf übernehmen' : props.row.offer ? 'Anfrage einreichen' : 'Kurs übernehmen',
        'draft',
      ),
    )
  }
  if (props.staff && props.row.canPublish) {
    items.push(
      selectItem(
        props.row.effectiveAudience === 'marketplace'
          ? 'In Stellenbörse veröffentlichen'
          : 'Im Unternehmens-Pool veröffentlichen',
        'publish',
      ),
    )
  }
  if (props.staff && props.row.canAssign && props.row.effectiveAssigneeName) {
    items.push(selectItem(`Verbindlich zuweisen an ${props.row.effectiveAssigneeName}`, 'assign'))
  }
  return items
})

const audienceItems: PortalSelectItem[] = [
  selectItem('Unternehmens-Pool', 'company'),
  selectItem('Stellenbörse', 'marketplace'),
]

const assigneeItems = computed<PortalSelectItem[]>(() => [
  selectItem(props.row.person ? 'Aus Datei: ' + props.row.person : 'Dozierenden wählen …', ''),
  ...lecturerOptions.value.map((person) => selectItem(person.display_name, person.id)),
])

function onAssigneeChange(value: string) {
  if (!value) {
    emit('update:assignee', null)
    return
  }
  const found = lecturerOptions.value.find((person) => person.id === value)
  if (found) emit('update:assignee', { id: found.id, display_name: found.display_name })
}

function onAudienceChange(value: string | undefined) {
  if (value === 'company' || value === 'marketplace') {
    emit('update:audience', value)
  }
}

function onMeetingUrlChange(value: string | undefined) {
  emit('update:meetingLink', { url: value ?? '', companyPlatform: false })
}

function onCompanyPlatformChange(checked: boolean) {
  emit('update:meetingLink', { url: checked ? '' : (props.row.meetingUrl ?? ''), companyPlatform: checked })
}
</script>
<template>
  <UCard
    :class="portalCardClass({ accent: 'blue' })"
    class="list-row-virtual"
    :ui="{ body: 'space-y-2.5 p-4' }"
  >
    <header class="flex flex-wrap items-start justify-between gap-2.5">
      <div class="min-w-0 flex-1 basis-56">
        <div class="flex flex-wrap items-center gap-1.5">
          <h3 class="font-display text-sm font-semibold wrap-anywhere sm:text-base">{{ row.title }}</h3>
          <UBadge v-if="state?.receipt" color="success" variant="subtle">Importiert</UBadge>
          <UBadge v-else-if="state?.status === 'saving'" color="primary" variant="subtle">
            Wird gespeichert
          </UBadge>
          <UBadge v-else-if="state?.status === 'pending'" color="neutral" variant="soft">
            In Warteschlange
          </UBadge>
          <UBadge v-else-if="row.issue || state?.issue" color="error" variant="subtle">
            Prüfung nötig
          </UBadge>
          <UBadge v-else-if="reviewed && enabled" color="success" variant="subtle">Geprüft</UBadge>
          <UBadge v-else color="neutral" variant="soft">Ausstehend</UBadge>
          <UBadge
            v-if="!state?.receipt && reviewed && enabled && actionSummaryLabel"
            color="neutral"
            variant="outline"
          >
            {{ actionSummaryLabel }}
          </UBadge>
        </div>
        <p class="mt-0.5 text-xs text-muted-foreground wrap-anywhere">
          {{ row.description }} · <span class="font-mono">{{ row.name }}</span>
        </p>
        <div
          v-if="row.period || row.amount"
          class="mt-1.5 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs"
        >
          <span v-if="row.period" class="inline-flex items-center gap-1 text-muted-foreground">
            <UIcon name="i-lucide-calendar-days" class="size-3.5 shrink-0 text-tone" aria-hidden="true" />
            {{ row.period }}
          </span>
          <strong v-if="row.amount" class="font-mono tabular-nums">{{ row.amount }}</strong>
        </div>
      </div>
      <div class="flex shrink-0 flex-wrap items-center gap-1.5">
        <UButton
          v-if="row.hasPackage"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-eye"
          class="rounded-full"
          @click="emit('preview', row.key)"
        >
          Vorschau
        </UButton>
        <UButton
          type="button"
          color="neutral"
          variant="ghost"
          size="sm"
          square
          class="rounded-full"
          :aria-expanded="expanded"
          :aria-label="(expanded ? 'Details einklappen: ' : 'Details aufklappen: ') + row.title"
          @click="expanded = !expanded"
        >
          <UIcon
            name="i-lucide-chevron-down"
            :class="['size-4 transition-transform duration-150', expanded && 'rotate-180']"
            aria-hidden="true"
          />
        </UButton>
      </div>
    </header>

    <div v-if="expanded" class="grid min-w-0 gap-3 border-t border-hairline/70 pt-3">
      <div v-if="row.topicNames.length" class="flex flex-wrap gap-1">
        <UBadge v-for="name in row.topicNames" :key="name" color="neutral" variant="soft">
          {{ name }}
        </UBadge>
      </div>
      <p
        v-for="(file, index) in row.attachments"
        :key="index"
        class="flex items-center gap-2 break-all text-sm"
      >
        <UIcon name="i-lucide-paperclip" class="size-4 shrink-0" aria-hidden="true" />{{ file }}
      </p>
      <p
        v-for="(file, index) in row.skippedPdfs"
        :key="'pdf-' + index"
        class="flex items-center gap-2 break-all text-xs text-muted-foreground"
      >
        <UIcon name="i-lucide-paperclip" class="size-3.5 shrink-0" aria-hidden="true" />
        PDF-Anhang wird beim JSON-Import übersprungen:
        {{ file }}
      </p>
      <TransferDiagnostic v-if="row.issue" :issue="row.issue" />
      <template v-else-if="state?.receipt">
        <p class="break-all font-mono text-xs text-muted-foreground">Import-ID {{ state.requestId }}</p>
        <div class="flex flex-wrap gap-2">
          <UButton
            v-if="state.receipt.course_run_id"
            :to="{
              path: '/courses',
              query: {
                run: state.receipt.course_run_id,
                view: 'course',
                section: row.publishHint ? 'delivery' : 'overview',
              },
            }"
            color="neutral"
            variant="outline"
            trailing-icon="i-lucide-arrow-up-right"
            class="rounded-full"
          >
            {{ row.publishHint ? 'Durchführung ergänzen' : 'Kurs öffnen' }}
          </UButton>
          <UButton
            v-else-if="state.receipt.template_id"
            :to="{
              path: '/templates',
              query: { template: state.receipt.template_id },
            }"
            color="neutral"
            variant="outline"
            class="rounded-full"
          >
            Vorlage öffnen
          </UButton>
          <UButton
            v-if="state.receipt.job_id"
            :to="{
              path: state.receipt.published ? '/jobs' : '/job-board',
              query: { job: state.receipt.job_id },
            }"
            color="neutral"
            variant="outline"
            class="rounded-full"
          >
            Auftrag öffnen
          </UButton>
        </div>
      </template>
      <template v-else>
        <FieldLabel v-if="!locked" label="Zielunternehmen (Abweichung)">
          <USelect
            :model-value="toSelectValue(companyOverride)"
            :items="companyItems"
            value-key="value"
            label-key="label"
            :disabled="locked"
            class="w-full"
            @update:model-value="emit('update:companyOverride', fromSelectValue($event))"
          />
        </FieldLabel>
        <p v-if="row.companyMismatch" class="rounded-md bg-warning/10 p-2.5 text-xs text-warning">
          Quellunternehmen „{{ row.sourceCompany }}“ weicht vom Zielunternehmen „{{ row.companyName }}“ ab.
        </p>
        <p v-if="row.requiresCompany && !enabled" class="text-sm text-muted-foreground">
          Wähle ein Zielunternehmen für diesen Eintrag.
        </p>
        <p v-if="staff && row.publishHint" class="rounded-md bg-secondary p-3 text-sm">
          {{ row.publishHint }}
        </p>
        <div
          v-if="staff && row.needsMeeting && reviewed && enabled"
          class="grid gap-2 rounded-md border border-hairline/80 p-3 text-sm"
        >
          <p class="font-medium">Online-Zugang (für direkte Veröffentlichung/Zuweisung)</p>
          <UCheckbox
            :model-value="Boolean(row.companyPlatform)"
            label="Firmenplattform (externer Zugang)"
            :disabled="locked"
            @update:model-value="onCompanyPlatformChange($event === true)"
          />
          <FieldLabel v-if="!row.companyPlatform" label="Meeting-Link (HTTPS)">
            <UInput
              :model-value="row.meetingUrl ?? ''"
              type="url"
              placeholder="https://teams.microsoft.com/..."
              :disabled="locked"
              class="w-full"
              @update:model-value="onMeetingUrlChange(String($event ?? ''))"
            />
          </FieldLabel>
          <p v-if="!row.companyPlatform && row.meetingUrl && !row.meetingReady" class="text-xs text-danger">
            Bitte eine gültige HTTPS-Meeting-URL eingeben oder „Firmenplattform“ wählen.
          </p>
        </div>
        <div
          v-if="row.matches.length || row.parallel"
          class="space-y-1 rounded-md border border-hairline/80 p-3 text-sm"
        >
          <strong>
            {{
              row.matches.length
                ? 'Ähnliche Einträge vorhanden'
                : 'Gleiche Termine und Titel in dieser Auswahl'
            }}
          </strong>
          <NuxtLink
            v-for="match in row.matches"
            :key="match.id"
            class="block text-primary underline"
            :to="courseJsonExistingMatchHref(match)"
          >
            {{ match.label }}
          </NuxtLink>
          <UCheckbox
            :model-value="copy"
            label="Als zusätzliche Kopie anlegen"
            :disabled="locked"
            @update:model-value="copy = $event === true"
          />
        </div>
        <div v-if="reviewed && enabled" class="grid min-w-0 gap-3 sm:grid-cols-2">
          <label class="grid min-w-0 gap-1 text-sm">
            Aktion
            <USelect
              :model-value="action"
              :items="actionItems"
              value-key="value"
              label-key="label"
              :disabled="locked"
              class="w-full"
              @update:model-value="action = fromSelectValue($event)"
            />
          </label>
          <div
            v-if="staff && row.canChangeAudience && action !== 'template' && action !== 'skip'"
            class="grid min-w-0 gap-1.5"
          >
            <FieldLabel label="Kanal">
              <USelect
                :model-value="row.effectiveAudience ?? 'company'"
                :items="audienceItems"
                value-key="value"
                label-key="label"
                :disabled="locked"
                class="w-full"
                @update:model-value="onAudienceChange(fromSelectValue($event))"
              />
            </FieldLabel>
            <UCheckbox
              v-if="row.effectiveAudience === 'marketplace'"
              :model-value="Boolean(row.effectiveRequiresContract)"
              label="Vertrag erforderlich"
              :disabled="locked"
              @update:model-value="emit('update:requiresContract', $event === true)"
            />
          </div>
          <div v-if="staff && row.canAssign" class="grid min-w-0 gap-1.5 sm:col-span-2">
            <FieldLabel label="Dozent für Zuweisung">
              <USelect
                :model-value="toSelectValue(row.selectedAssignee?.id ?? '')"
                :items="assigneeItems"
                value-key="value"
                label-key="label"
                :disabled="locked"
                class="w-full"
                @update:model-value="onAssigneeChange(fromSelectValue($event))"
              />
            </FieldLabel>
            <UButton
              v-if="!lecturersLoaded && !lecturersBusy && !locked"
              color="neutral"
              variant="ghost"
              size="sm"
              class="justify-self-start rounded-full"
              @click="emit('loadLecturers')"
            >
              Dozierende laden
            </UButton>
          </div>
        </div>
        <p
          v-if="
            staff &&
            row.hasRun &&
            !row.offer &&
            row.canSynthesizeOffer &&
            (action === 'publish' || action === 'assign')
          "
          class="text-xs text-muted-foreground"
        >
          Beim Import wird automatisch ein verknüpfter
          {{ row.effectiveAudience === 'marketplace' ? 'Stellenbörsen-Auftrag' : 'Unternehmensauftrag' }}
          angelegt.
        </p>
        <TransferDiagnostic v-if="state?.issue" :issue="state.issue" :request="state.requestId" />
      </template>
    </div>
  </UCard>
</template>
