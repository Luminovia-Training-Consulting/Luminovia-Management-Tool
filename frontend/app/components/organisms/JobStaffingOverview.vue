<script setup lang="ts">
import { computed } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import type { Booking, StaffAction, assignmentRights, inspectStaffing } from '~/lib/job-staffing'
import { jobTime, type JobDetail } from '~/lib/jobs'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'

const classId = defineModel<string>('classId', { required: true })

type StaffingInfo = Awaited<ReturnType<typeof inspectStaffing>>['info']
type StaffingOptions = Awaited<ReturnType<typeof inspectStaffing>>['options']

const props = defineProps<{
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

const classItems = computed<PortalSelectItem[]>(() => [
  selectItem('Keine Klasse', ''),
  ...(props.options?.classes ?? []).map((row) => selectItem(row.name, row.id)),
])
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
      <label class="grid gap-1">
        Klasse
        <USelect
          :model-value="toSelectValue(classId)"
          :items="classItems"
          class="w-full"
          @update:model-value="classId = fromSelectValue($event)"
        />
      </label>
      <UButton
        :disabled="classId === (result.class_id ?? '')"
        color="neutral"
        variant="outline"
        @click="emit('operate', { action: 'dispatch', classId })"
      >
        Klasse prüfen
      </UButton>
    </template>
    <template v-if="!job.dispatch_only">
      <UButton v-if="rights.assign" color="primary" variant="solid" @click="emit('start')">
        Lehrkraft zuweisen
      </UButton>
      <p
        v-else-if="blockingReasons?.length && !result.claims.some((c) => c.status === 'confirmed')"
        class="text-xs text-muted-foreground"
      >
        {{ blockingReasons.join(' ') }}
      </p>
      <PortalDisclosure
        v-if="rights.reopen || rights.duplicate || result.can_manage"
        label="Weitere Auftragsaktionen"
        trigger-class="text-xs text-muted-foreground"
        content-class="flex flex-wrap gap-2 pt-2"
      >
        <UButton
          v-if="rights.reopen"
          size="sm"
          color="neutral"
          variant="outline"
          @click="emit('operate', { action: 'reopen' })"
        >
          Erneut ausschreiben
        </UButton>
        <UButton
          v-if="rights.duplicate"
          size="sm"
          color="neutral"
          variant="outline"
          @click="emit('operate', { action: 'duplicate' })"
        >
          Angebot duplizieren
        </UButton>
        <UButton
          v-if="result.can_manage"
          size="sm"
          color="primary"
          variant="link"
          :to="{ path: '/changes', query: { job: job.id } }"
        >
          Änderungen ansehen
        </UButton>
      </PortalDisclosure>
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
          <UButton
            v-if="rights.replace(claim)"
            size="sm"
            color="neutral"
            variant="outline"
            @click="emit('start', claim)"
          >
            Lehrkraft wechseln
          </UButton>
          <UButton
            v-if="rights.cancel(claim)"
            size="sm"
            color="neutral"
            variant="outline"
            @click="emit('operate', { action: 'cancel', claim: claim.id, why: '' })"
          >
            Zuweisung stornieren
          </UButton>
          <UButton
            v-if="canBlock && claim.status === 'confirmed'"
            size="sm"
            color="neutral"
            variant="outline"
            class="text-danger"
            :disabled="blocking"
            @click="emit('block', claim)"
          >
            Für Unternehmen sperren
          </UButton>
        </div>
      </section>
    </template>
    <UButton
      v-if="
        !result.claims.length && job.dispatch_only && !options && !meeting && !contact && !result.class_name
      "
      color="neutral"
      variant="outline"
      @click="emit('retry')"
    >
      Keine Daten · Aktualisieren
    </UButton>
  </div>
</template>
