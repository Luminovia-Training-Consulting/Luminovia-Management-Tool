<script setup lang="ts">
import { CalendarDays, Paperclip, ArrowUpRight } from 'lucide-vue-next'
import type { ReviewRow, RowState } from '~/lib/exchange-review'
import { courseJsonExistingMatchHref } from '../../../shared/courses/course-json-import-review'
import Card from '~/components/ui/Card.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Select from '~/components/ui/Select.vue'
import TransferDiagnostic from '~/components/molecules/TransferDiagnostic.vue'
defineProps<{
  row: ReviewRow
  state?: RowState
  staff: boolean
  locked: boolean
  enabled: boolean
  reviewed: boolean
}>()
const action = defineModel<string>('action', { required: true })
const copy = defineModel<boolean>('copy', { required: true })
</script>
<template>
  <Card accent="blue" class="min-w-0 space-y-3 rounded-2xl">
    <header class="flex flex-wrap items-start justify-between gap-3">
      <div class="min-w-0 flex-1 basis-64">
        <p class="break-all font-mono text-xs text-muted-foreground">
          {{ row.name }}
        </p>
        <h3 class="font-display mt-1 break-words font-semibold">{{ row.title }}</h3>
        <p class="text-sm text-muted-foreground">{{ row.description }}</p>
      </div>
      <Badge v-if="state?.receipt" variant="success">Importiert</Badge>
      <Badge v-else-if="state?.status === 'saving'">Wird gespeichert</Badge>
      <Badge v-else-if="state?.status === 'pending'" variant="secondary">In Warteschlange</Badge>
      <Badge v-else-if="row.issue || state?.issue" variant="destructive">Prüfung nötig</Badge>
      <Badge v-else-if="reviewed && enabled" variant="success">Geprüft</Badge>
      <Badge v-else variant="secondary">Ausstehend</Badge>
    </header>
    <div v-if="row.period || row.amount" class="flex flex-wrap justify-between gap-2 text-sm">
      <span v-if="row.period" class="flex items-center gap-2"
        ><CalendarDays class="size-4 shrink-0 text-tone" aria-hidden="true" />{{ row.period }}</span
      >
      <strong v-if="row.amount" class="font-mono">{{ row.amount }}</strong>
    </div>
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
      <Paperclip class="size-3.5 shrink-0" aria-hidden="true" />PDF-Anhang wird beim JSON-Import übersprungen:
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
      <p v-if="row.requiresCompany && !enabled" class="text-sm text-muted-foreground">
        Wähle ein Zielunternehmen für diesen Eintrag.
      </p>
      <p v-if="staff && row.publishHint" class="rounded-md bg-secondary p-3 text-sm">
        {{ row.publishHint }}
      </p>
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
      <label v-if="reviewed && enabled" class="grid gap-1 text-sm"
        >Aktion
        <Select v-model="action" :disabled="locked">
          <option value="skip">Überspringen</option>
          <option v-if="!row.requiredAssignment" value="draft">
            {{ staff ? 'Als Entwurf übernehmen' : row.offer ? 'Anfrage einreichen' : 'Kurs übernehmen' }}
          </option>
          <option v-if="staff && row.offer && !row.publishHint && !row.requiredAssignment" value="publish">
            Auftrag veröffentlichen
          </option>
          <option v-if="staff && row.offer && row.person && !row.publishHint" value="assign">
            Verbindlich zuweisen an {{ row.person }}
          </option>
        </Select>
      </label>
      <TransferDiagnostic v-if="state?.issue" :issue="state.issue" :request="state.requestId" />
    </template>
  </Card>
</template>
