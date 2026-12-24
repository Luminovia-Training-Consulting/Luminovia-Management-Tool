<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { ArrowUpRight, CalendarDays, ChevronDown, Eye, Paperclip } from 'lucide-vue-next'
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
import { courseJsonExistingMatchHref } from '../../../shared/courses/course-json-import-review'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import Card from '~/components/ui/Card.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import TransferDiagnostic from '~/components/molecules/TransferDiagnostic.vue'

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
  <Card accent="blue" class="list-row-virtual min-w-0 space-y-2.5 rounded-2xl p-4">
    <header class="flex flex-wrap items-start justify-between gap-2.5">
      <div class="min-w-0 flex-1 basis-56">
        <div class="flex flex-wrap items-center gap-1.5">
          <h3 class="font-display text-sm font-semibold wrap-anywhere sm:text-base">{{ row.title }}</h3>
          <Badge v-if="state?.receipt" variant="success">Importiert</Badge>
          <Badge v-else-if="state?.status === 'saving'">Wird gespeichert</Badge>
          <Badge v-else-if="state?.status === 'pending'" variant="secondary">In Warteschlange</Badge>
          <Badge v-else-if="row.issue || state?.issue" variant="destructive">Prüfung nötig</Badge>
          <Badge v-else-if="reviewed && enabled" variant="success">Geprüft</Badge>
          <Badge v-else variant="secondary">Ausstehend</Badge>
          <Badge v-if="!state?.receipt && reviewed && enabled && actionSummaryLabel" variant="outline">
            {{ actionSummaryLabel }}
          </Badge>
        </div>
        <p class="mt-0.5 text-xs text-muted-foreground wrap-anywhere">
          {{ row.description }} · <span class="font-mono">{{ row.name }}</span>
        </p>
        <div
          v-if="row.period || row.amount"
          class="mt-1.5 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs"
        >
          <span v-if="row.period" class="inline-flex items-center gap-1 text-muted-foreground">
            <CalendarDays class="size-3.5 shrink-0 text-tone" aria-hidden="true" />{{ row.period }}
          </span>
          <strong v-if="row.amount" class="font-mono tabular-nums">{{ row.amount }}</strong>
        </div>
      </div>
      <div class="flex shrink-0 flex-wrap items-center gap-1.5">
        <Button
          v-if="row.hasPackage"
          variant="outline"
          size="sm"
          shape="pill"
          @click="emit('preview', row.key)"
        >
          <Eye class="size-3.5" aria-hidden="true" />Vorschau
        </Button>
        <Button
          type="button"
          variant="ghost"
          size="icon-sm"
          shape="pill"
          :aria-expanded="expanded"
          :aria-label="(expanded ? 'Details einklappen: ' : 'Details aufklappen: ') + row.title"
          @click="expanded = !expanded"
        >
          <ChevronDown
            :class="['size-4 transition-transform duration-150', expanded && 'rotate-180']"
            aria-hidden="true"
          />
        </Button>
      </div>
    </header>

    <div v-if="expanded" class="grid min-w-0 gap-3 border-t border-hairline/70 pt-3">
      <div v-if="row.topicNames.length" class="flex flex-wrap gap-1">
        <Badge v-for="name in row.topicNames" :key="name" variant="secondary">{{ name }}</Badge>
      </div>
      <p
        v-for="(file, index) in row.attachments"
        :key="index"
        class="flex items-center gap-2 break-all text-sm"
      >
        <Paperclip class="size-4 shrink-0" aria-hidden="true" />{{ file }}
      </p>
      <p
        v-for="(file, index) in row.skippedPdfs"
        :key="'pdf-' + index"
        class="flex items-center gap-2 break-all text-xs text-muted-foreground"
      >
        <Paperclip class="size-3.5 shrink-0" aria-hidden="true" />PDF-Anhang wird beim JSON-Import
        übersprungen:
        {{ file }}
      </p>
      <TransferDiagnostic v-if="row.issue" :issue="row.issue" />
      <template v-else-if="state?.receipt">
        <p class="break-all font-mono text-xs text-muted-foreground">Import-ID {{ state.requestId }}</p>
        <div class="flex flex-wrap gap-2">
          <Button v-if="state.receipt.course_run_id" as-child variant="outline" shape="pill"
            ><NuxtLink
              :to="{
                path: '/courses',
                query: {
                  run: state.receipt.course_run_id,
                  view: 'course',
                  section: row.publishHint ? 'delivery' : 'overview',
                },
              }"
              >{{ row.publishHint ? 'Durchführung ergänzen' : 'Kurs öffnen' }}
              <ArrowUpRight aria-hidden="true" /></NuxtLink
          ></Button>
          <Button v-else-if="state.receipt.template_id" as-child variant="outline" shape="pill"
            ><NuxtLink
              :to="{
                path: '/templates',
                query: { template: state.receipt.template_id },
              }"
              >Vorlage öffnen</NuxtLink
            ></Button
          >
          <Button v-if="state.receipt.job_id" as-child variant="outline" shape="pill"
            ><NuxtLink
              :to="{
                path: state.receipt.published ? '/jobs' : '/job-board',
                query: { job: state.receipt.job_id },
              }"
              >Auftrag öffnen</NuxtLink
            ></Button
          >
        </div>
      </template>
      <template v-else>
        <FieldLabel v-if="!locked" label="Zielunternehmen (Abweichung)">
          <Select
            :model-value="companyOverride"
            :disabled="locked"
            @update:model-value="emit('update:companyOverride', $event ?? '')"
          >
            <option value="">
              {{
                globalCompanyName
                  ? 'Standard: ' + globalCompanyName
                  : staff
                    ? 'Ohne Unternehmen (nur freie Kurse)'
                    : 'Unternehmen wählen'
              }}
            </option>
            <option v-if="staff && globalCompanyName && !row.requiresCompany" :value="NO_COMPANY_VALUE">
              Ohne Unternehmen (nur freie Kurse)
            </option>
            <option v-for="c in companyOptions" :key="c.id" :value="c.id">
              {{ c.name }}
            </option>
          </Select>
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
          <Checkbox
            :model-value="Boolean(row.companyPlatform)"
            :disabled="locked"
            @update:model-value="onCompanyPlatformChange(Boolean($event))"
          >
            Firmenplattform (externer Zugang)
          </Checkbox>
          <FieldLabel v-if="!row.companyPlatform" label="Meeting-Link (HTTPS)">
            <Input
              :model-value="row.meetingUrl ?? ''"
              type="url"
              placeholder="https://teams.microsoft.com/..."
              :disabled="locked"
              @update:model-value="onMeetingUrlChange"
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
          <strong>{{
            row.matches.length ? 'Ähnliche Einträge vorhanden' : 'Gleiche Termine und Titel in dieser Auswahl'
          }}</strong>
          <NuxtLink
            v-for="match in row.matches"
            :key="match.id"
            class="block text-primary underline"
            :to="courseJsonExistingMatchHref(match)"
            >{{ match.label }}</NuxtLink
          >
          <Checkbox v-model="copy" :disabled="locked">Als zusätzliche Kopie anlegen</Checkbox>
        </div>
        <div v-if="reviewed && enabled" class="grid min-w-0 gap-3 sm:grid-cols-2">
          <label class="grid min-w-0 gap-1 text-sm"
            >Aktion
            <Select v-model="action" :disabled="locked">
              <option value="skip">Überspringen</option>
              <option v-if="!row.requiredAssignment" value="template">Als Vorlage übernehmen</option>
              <option v-if="row.hasRun && !row.requiredAssignment" value="draft">
                {{ staff ? 'Als Entwurf übernehmen' : row.offer ? 'Anfrage einreichen' : 'Kurs übernehmen' }}
              </option>
              <option v-if="staff && row.canPublish" value="publish">
                {{
                  row.effectiveAudience === 'marketplace'
                    ? 'In Stellenbörse veröffentlichen'
                    : 'Im Unternehmens-Pool veröffentlichen'
                }}
              </option>
              <option v-if="staff && row.canAssign && row.effectiveAssigneeName" value="assign">
                Verbindlich zuweisen an {{ row.effectiveAssigneeName }}
              </option>
            </Select>
          </label>
          <div
            v-if="staff && row.canChangeAudience && action !== 'template' && action !== 'skip'"
            class="grid min-w-0 gap-1.5"
          >
            <FieldLabel label="Kanal">
              <Select
                :model-value="row.effectiveAudience ?? 'company'"
                :disabled="locked"
                @update:model-value="onAudienceChange"
              >
                <option value="company">Unternehmens-Pool</option>
                <option value="marketplace">Stellenbörse</option>
              </Select>
            </FieldLabel>
            <Checkbox
              v-if="row.effectiveAudience === 'marketplace'"
              :model-value="Boolean(row.effectiveRequiresContract)"
              :disabled="locked"
              @update:model-value="emit('update:requiresContract', Boolean($event))"
            >
              Vertrag erforderlich
            </Checkbox>
          </div>
          <div v-if="staff && row.canAssign" class="grid min-w-0 gap-1.5 sm:col-span-2">
            <FieldLabel label="Dozent für Zuweisung">
              <Select
                :model-value="row.selectedAssignee?.id ?? ''"
                :disabled="locked"
                @update:model-value="onAssigneeChange($event ?? '')"
              >
                <option value="">
                  {{ row.person ? 'Aus Datei: ' + row.person : 'Dozierenden wählen …' }}
                </option>
                <option v-for="person in lecturerOptions" :key="person.id" :value="person.id">
                  {{ person.display_name }}
                </option>
              </Select>
            </FieldLabel>
            <Button
              v-if="!lecturersLoaded && !lecturersBusy && !locked"
              variant="ghost"
              size="sm"
              shape="pill"
              class="justify-self-start"
              @click="emit('loadLecturers')"
            >
              Dozierende laden
            </Button>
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
  </Card>
</template>
