<script setup lang="ts">
import { AlertTriangle } from 'lucide-vue-next'
import { RouterLink } from 'vue-router'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import type { TemplatePlan, RunPlan } from '~/lib/template-removal'

defineProps<{
  plan?: TemplatePlan | RunPlan
  run?: boolean
  linked: { id: string }[]
  busy: boolean
  failure?: string
}>()
const acknowledged = defineModel<boolean>('acknowledged', { required: true })
const confirmation = defineModel<string>('confirmation', { required: true })
defineEmits<{ confirm: []; cancel: []; retry: [] }>()
const dependencyNames: Record<string, string> = {
  'public.course_runs': 'Kursdurchführungen',
  'public.course_sessions': 'Kurstermine',
  'public.jobs': 'Aufträge',
  'public.job_sessions': 'Auftragstermine',
  'public.job_claims': 'Auftragszusagen',
  'public.assignment_sessions': 'Zuweisungstermine',
  'public.claim_events': 'Zuweisungsverlauf',
  'public.chat_rooms': 'Chaträume',
  'public.chat_members': 'Chatmitglieder',
  'public.messages': 'Nachrichten',
  'public.documents': 'Dokumente',
  'public.document_versions': 'Dokumentversionen',
  'public.invoices': 'Rechnungen',
  'public.invoice_items': 'Rechnungspositionen',
  'public.payment_records': 'Zahlungen',
  'public.course_enrolments': 'Einschreibungen',
  'public.notifications': 'Benachrichtigungen',
  'public.support_tickets': 'Supportanfragen',
  'public.website_enquiries': 'Webseitenanfragen',
  'private.course_resources': 'Kursmaterialien',
  'private.course_resource_acknowledgements': 'Materialbestätigungen',
  'private.course_attendance': 'Anwesenheitslisten',
  'private.course_teaching_outlines': 'Unterrichtsplanungen',
  'private.course_access_preparation': 'Zugangsvorbereitungen',
  'private.course_material_metadata_revisions': 'Materialversionen',
  'private.course_run_job_requests': 'Auftragsanfragen',
  'private.claim_revenue_ledger': 'Honorar- und Umsatzbuchungen',
  'private.company_lecturer_decisions': 'Dozentenentscheidungen',
  'private.job_dispatch': 'Dispositionsdaten',
  'private.course_weighted_policies': 'Bewertungsschemata',
  'private.wiki_revision_course_templates': 'Wiki-Verknüpfungen',
}
</script>

<template>
  <section class="space-y-4 border-t border-hairline pt-4 text-sm" aria-label="Löschvorschau">
    <h3 class="flex items-center gap-2 font-semibold text-danger">
      <AlertTriangle class="size-4" aria-hidden="true" />{{ run ? 'Durchführung' : 'Vorlage' }} endgültig
      löschen
    </h3>
    <p v-if="busy" role="status">Anfrage wird verarbeitet …</p>
    <p v-else-if="failure" role="alert">{{ failure }}</p>
    <div v-else-if="linked.length" class="space-y-2">
      <p role="alert">Diese Vorlage wird noch verwendet. Verknüpfte Kurse verhindern die Löschung.</p>
      <Button
        v-for="(run, index) in linked"
        :key="run.id"
        as-child
        variant="link"
        class="w-full justify-start px-0"
      >
        <RouterLink :to="{ path: '/courses', query: { run: run.id } }"
          >Durchführung {{ index + 1 }} öffnen</RouterLink
        >
      </Button>
    </div>
    <template v-else-if="plan">
      <p class="font-medium wrap-anywhere">{{ plan.label }}</p>
      <div v-if="!plan.can_confirm || plan.blockers.length" role="alert">
        <p>Geschützte Verknüpfungen verhindern die Löschung.</p>
        <ul class="mt-2 list-inside list-disc">
          <li v-for="(blocker, index) in plan.blockers" :key="index">
            {{ dependencyNames[blocker.kind] ?? 'Weitere Abhängigkeiten' }} ({{ blocker.count }})
          </li>
        </ul>
      </div>
      <template v-else>
        <p>
          Die {{ run ? 'Durchführung' : 'Vorlage' }} und die folgenden Zuordnungen werden unwiderruflich
          gelöscht. Es gibt keinen Papierkorb.
        </p>
        <ul v-if="plan.kind === 'course_run'" class="list-inside list-disc wrap-anywhere">
          <li v-for="(count, name) in plan.counts" :key="name">
            {{ dependencyNames[name] ?? name }} ({{ count }})
          </li>
        </ul>
        <ul v-else class="list-inside list-disc">
          <li>Themenzuordnungen ({{ plan.counts['public.course_template_topics'] ?? 0 }})</li>
          <li>Planungsbudgets ({{ plan.counts['private.course_template_planning_budgets'] ?? 0 }})</li>
        </ul>
        <Button
          variant="outline"
          type="button"
          class="w-full whitespace-normal aria-pressed:bg-secondary"
          :aria-pressed="acknowledged"
          @click="acknowledged = !acknowledged"
          >{{ acknowledged ? 'Löschumfang bestätigt' : 'Löschumfang bestätigen' }}</Button
        >
        <label class="grid gap-2">
          Zur Bestätigung DELETE eingeben
          <Input v-model="confirmation" autocomplete="off" autocapitalize="off" :spellcheck="false" />
        </label>
        <Button
          type="button"
          variant="destructive"
          class="w-full whitespace-normal"
          :disabled="!acknowledged || confirmation !== 'DELETE'"
          @click="$emit('confirm')"
          >Jetzt endgültig löschen</Button
        >
      </template>
    </template>
    <div v-if="!busy" class="flex flex-wrap gap-2">
      <Button variant="outline" @click="$emit('cancel')">Abbrechen</Button>
      <Button
        v-if="failure || linked.length || plan?.blockers.length || !plan?.can_confirm"
        variant="ghost"
        @click="$emit('retry')"
      >
        Neu prüfen
      </Button>
    </div>
  </section>
</template>
