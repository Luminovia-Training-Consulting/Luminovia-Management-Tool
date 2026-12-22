<script setup lang="ts">
import { computed } from 'vue'
import { RouterLink } from 'vue-router'
import {
  allowedDecisions,
  decisionLabels,
  changeStatus,
  type AssignmentChange,
  type Decision,
} from '~/lib/assignment-changes'
import { shortInstant } from '~/lib/review-command'
import AssignmentSnapshot from '~/components/molecules/AssignmentSnapshot.vue'
import Badge from '~/components/ui/Badge.vue'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
const props = defineProps<{ item: AssignmentChange; busy: boolean }>()
defineEmits<{ edit: []; decide: [action: Decision] }>()
const internal = computed(() => !props.item.customer_view && props.item.review_mode !== 'management')
const eventLabels: Record<string, string> = {
  ...decisionLabels,
  created: 'Entwurf angelegt',
  updated: 'Entwurf bearbeitet',
  approved: 'Genehmigt',
  rejected: 'Abgelehnt',
  submitted: 'Eingereicht',
  applied: 'Übernommen',
  withdrawn: 'Zurückgezogen',
  accepted: 'Zugestimmt',
  coordinated: 'Abgestimmt',
}
</script>
<template>
  <Card accent="yellow" class="grid gap-3 rounded-2xl wrap-anywhere">
    <div class="flex flex-wrap items-center gap-2">
      <Badge>{{ changeStatus[item.status] }}</Badge>
      <Badge v-if="item.review_mode === 'management'" variant="outline">Unternehmensanfrage</Badge>
      <span class="text-sm text-muted-foreground"
        >Stand {{ item.version }} · {{ shortInstant(item.updated_at) }}</span
      >
    </div>
    <h2 class="font-display text-lg font-semibold">{{ item.original.title }}</h2>
    <p v-if="item.lecturer_name">{{ item.lecturer_name }}</p>
    <p class="whitespace-pre-wrap">{{ item.reason }}</p>
    <p v-if="item.awaits_location_disclosure">
      Der Veranstaltungsort muss vor der Zustimmung freigegeben werden.
    </p>
    <p v-if="item.awaiting_coordination">Abstimmung ausstehend</p>
    <p v-if="item.shared_schedule">
      Gemeinsamer Termin · {{ item.shared_schedule.accepted }} von
      {{ item.shared_schedule.required }} Zustimmungen
    </p>
    <p v-if="internal" class="text-sm text-muted-foreground">
      Management · {{ item.manager_approved ? 'Zugestimmt' : 'Offen' }} · Lehrkraft ·
      {{ item.lecturer_approved ? 'Zugestimmt' : 'Offen' }}
    </p>
    <div class="flex flex-wrap gap-2">
      <Button
        v-if="internal && item.can_edit"
        variant="outline"
        shape="pill"
        :disabled="busy"
        @click="$emit('edit')"
        >Entwurf bearbeiten</Button
      >
      <Button
        v-for="action in allowedDecisions(item)"
        :key="action"
        :variant="['withdraw', 'reject'].includes(action) ? 'outline' : 'default'"
        shape="pill"
        :disabled="busy"
        @click="$emit('decide', action)"
        >{{ decisionLabels[action] }}</Button
      >
      <Button v-if="item.original.course_run_id" as-child variant="link"
        ><RouterLink :to="'/courses?run=' + item.original.course_run_id">Kurs öffnen</RouterLink></Button
      >
    </div></Card
  >
  <div class="grid items-start gap-4 lg:grid-cols-2">
    <AssignmentSnapshot
      label="Vereinbart"
      :value="item.original"
      :commercial="internal"
      :price="item.customer_price?.original"
    />
    <AssignmentSnapshot
      label="Vorgeschlagen"
      :value="item.proposed"
      :commercial="internal"
      :price="item.customer_price?.proposed"
    />
  </div>
  <Card v-if="item.events.length" accent="blue" class="rounded-2xl"
    ><h3 class="font-display font-semibold">Verlauf</h3>
    <ol class="divide-y divide-hairline/80">
      <li v-for="(event, index) in item.events" :key="index" class="grid gap-1 py-3 wrap-anywhere">
        <strong class="text-sm">{{ eventLabels[event.action] || 'Änderung' }}</strong>
        <p v-if="event.note" class="whitespace-pre-wrap">{{ event.note }}</p>
        <span class="text-sm text-muted-foreground"
          >{{ event.actor_name }} · {{ shortInstant(event.created_at) }}</span
        >
      </li>
    </ol></Card
  >
</template>
