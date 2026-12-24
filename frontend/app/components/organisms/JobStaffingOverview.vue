<script setup lang="ts">
import { RouterLink } from 'vue-router'
import Button from '~/components/ui/Button.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import Select from '~/components/ui/Select.vue'
import type { Booking, StaffAction, assignmentRights, inspectStaffing } from '~/lib/job-staffing'
import { jobTime, type JobDetail } from '~/lib/jobs'

const classId = defineModel<string>('classId', { required: true })

type StaffingInfo = Awaited<ReturnType<typeof inspectStaffing>>['info']
type StaffingOptions = Awaited<ReturnType<typeof inspectStaffing>>['options']

defineProps<{
  job: JobDetail
  result: StaffingInfo
  options?: StaffingOptions
  rights: ReturnType<typeof assignmentRights>
  meeting?: string
  contact?: StaffingInfo['dispatch_contact']
  canBlock?: boolean
  blocking?: boolean
  blockingReasons?: readonly string[]
}>()

const emit = defineEmits<{
  start: [claim?: Booking]
  operate: [action: StaffAction]
  block: [claim: Booking]
  retry: []
}>()
</script>

<template>
  <div class="grid min-w-0 gap-3">
    <p v-if="result.class_name">{{ result.class_name }}</p>
    <a v-if="meeting" :href="meeting" rel="noopener noreferrer" target="_blank" class="text-primary underline"
      >Besprechung öffnen</a
    >
    <address v-if="contact" class="not-italic">
      <strong>{{ contact.name }}</strong>
      <p>{{ contact.email }}</p>
      <p>{{ contact.phone }}</p>
    </address>
    <template v-if="options && rights.dispatch">
      <label>
        Klasse
        <Select v-model="classId">
          <option value="">Keine Klasse</option>
          <option v-for="row in options.classes" :key="row.id" :value="row.id">
            {{ row.name }}
          </option>
        </Select>
      </label>
      <Button
        :disabled="classId === (result.class_id ?? '')"
        variant="outline"
        @click="emit('operate', { action: 'dispatch', classId })"
        >Klasse prüfen</Button
      >
    </template>
    <template v-if="!job.dispatch_only">
      <Button v-if="rights.assign" @click="emit('start')">Lehrkraft zuweisen</Button>
      <p
        v-else-if="blockingReasons?.length && !result.claims.some((c) => c.status === 'confirmed')"
        class="text-xs text-muted-foreground"
      >
        {{ blockingReasons.join(' ') }}
      </p>
      <Disclosure
        v-if="rights.reopen || rights.duplicate || result.can_manage"
        label="Weitere Auftragsaktionen"
        trigger-class="text-xs text-muted-foreground"
        content-class="flex flex-wrap gap-2 pt-2"
      >
        <Button
          v-if="rights.reopen"
          size="sm"
          variant="outline"
          @click="emit('operate', { action: 'reopen' })"
          >Erneut ausschreiben</Button
        >
        <Button
          v-if="rights.duplicate"
          size="sm"
          variant="outline"
          @click="emit('operate', { action: 'duplicate' })"
          >Angebot duplizieren</Button
        >
        <Button v-if="result.can_manage" size="sm" variant="link" as-child>
          <RouterLink :to="{ path: '/changes', query: { job: job.id } }">Änderungen ansehen</RouterLink>
        </Button>
      </Disclosure>
      <p v-if="!result.claims.length">Keine Zuweisungen.</p>
      <section v-for="claim in result.claims" :key="claim.id" class="space-y-2 border-t pt-2">
        <strong>{{ claim.lecturer_name }}</strong>
        <p>
          {{ claim.status === 'confirmed' ? 'Bestätigt' : 'Storniert' }} ·
          {{ jobTime(job.time_zone, claim.created_at) }}
        </p>
        <p v-for="(event, i) in claim.events?.filter((e) => e.reason)" :key="i">
          {{ jobTime(job.time_zone, event.created_at) }} · {{ event.reason }}
        </p>
        <div class="flex flex-wrap gap-2">
          <Button v-if="rights.replace(claim)" size="sm" variant="outline" @click="emit('start', claim)"
            >Lehrkraft wechseln</Button
          >
          <Button
            v-if="rights.cancel(claim)"
            size="sm"
            variant="outline"
            @click="emit('operate', { action: 'cancel', claim: claim.id, why: '' })"
            >Zuweisung stornieren</Button
          >
          <Button
            v-if="canBlock && claim.status === 'confirmed'"
            size="sm"
            variant="outline"
            class="text-danger"
            :disabled="blocking"
            @click="emit('block', claim)"
            >Für Unternehmen sperren</Button
          >
        </div>
      </section>
    </template>
    <Button
      v-if="
        !result.claims.length && job.dispatch_only && !options && !meeting && !contact && !result.class_name
      "
      variant="outline"
      @click="emit('retry')"
      >Keine Daten · Aktualisieren</Button
    >
  </div>
</template>
