<script setup lang="ts">
import { computed } from 'vue'
import { jobCustomer, jobMode, jobTime, jobTotal, type JobDetail } from '~/lib/jobs'

const props = defineProps<{ job: JobDetail }>()
const fee = computed(() => jobTotal(props.job))
</script>

<template>
  <div class="space-y-5 text-sm wrap-anywhere">
    <dl class="grid gap-3">
      <div v-if="jobCustomer(job)">
        <dt class="text-xs text-muted-foreground">Auftraggeber</dt>
        <dd>{{ jobCustomer(job) }}</dd>
      </div>
      <div>
        <dt class="text-xs text-muted-foreground">Durchführung</dt>
        <dd>{{ [jobMode(job), !job.dispatch_only && job.location].filter(Boolean).join(' · ') }}</dd>
      </div>
      <div v-if="fee">
        <dt class="text-xs text-muted-foreground">Gesamthonorar</dt>
        <dd class="font-semibold tabular-nums">{{ fee }}</dd>
      </div>
      <div v-if="!job.dispatch_only && job.status === 'published'">
        <dt class="text-xs text-muted-foreground">Freie Plätze</dt>
        <dd>{{ job.open_positions }} von {{ job.capacity }}</dd>
      </div>
      <div v-if="!job.dispatch_only && job.claim_deadline">
        <dt class="text-xs text-muted-foreground">Annahmefrist</dt>
        <dd>{{ jobTime(job.time_zone, job.claim_deadline) }}</dd>
      </div>
    </dl>
    <p v-if="job.dispatch_only" class="text-muted-foreground">
      Für diesen Auftrag sind nur Dispositionsdaten freigegeben.
    </p>
    <p v-else-if="job.description" class="whitespace-pre-line">{{ job.description }}</p>
    <section class="space-y-2 border-t border-hairline pt-4">
      <h3 class="font-semibold">Termine</h3>
      <p class="text-xs text-muted-foreground">Zeitzone {{ job.time_zone }}</p>
      <ul v-if="job.job_sessions.length" class="space-y-2 tabular-nums">
        <li v-for="slot in job.job_sessions" :key="slot.id">
          {{ jobTime(job.time_zone, slot.starts_at, slot.ends_at) }}
        </li>
      </ul>
      <p v-else>Noch keine Termine geplant.</p>
    </section>
    <section
      v-if="!job.dispatch_only && (job.terms || job.requires_contract)"
      class="space-y-2 border-t border-hairline pt-4"
    >
      <h3 class="font-semibold">Bedingungen</h3>
      <p v-if="job.requires_contract">Vertrag erforderlich</p>
      <p class="whitespace-pre-line">{{ job.terms }}</p>
    </section>
  </div>
</template>
