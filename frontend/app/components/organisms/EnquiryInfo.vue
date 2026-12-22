<script setup lang="ts">
import { computed } from 'vue'
import { RouterLink } from 'vue-router'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import { choices, statuses, type Enquiry, type EnquiryContext } from '~/lib/enquiry-desk'
import { shortInstant } from '~/lib/review-command'
const props = defineProps<{ item: Enquiry; directory: EnquiryContext }>()
const payload = computed(() => props.item.payload)
const organization = computed(() =>
  props.directory.organisations.find((row) => row.id === props.item.organisation_id),
)
const owner = computed(() => props.directory.staff.find((row) => row.id === props.item.responsible_id))
const delivery = { online: 'Online', onsite: 'Vor Ort', flexible: 'Flexibel' }
function statusVariant(value: keyof typeof statuses) {
  if (value === 'converted') return 'success'
  if (value === 'closed') return 'secondary'
  if (value === 'reviewing') return 'info'
  return 'warning'
}
function eventLabel(action: string) {
  return Object.hasOwn(choices, action)
    ? choices[action as keyof typeof choices]
    : action === 'received'
      ? 'Anfrage eingegangen'
      : 'Änderung'
}
const label = 'text-[0.7rem] font-semibold tracking-[0.12em] text-muted-foreground uppercase'
</script>
<template>
  <div class="grid min-w-0 gap-4 wrap-anywhere">
    <Card accent="lilac" class="grid gap-4 rounded-2xl">
      <div class="flex flex-wrap items-center gap-2">
        <Badge :variant="statusVariant(item.status)">{{ statuses[item.status] }}</Badge>
        <span class="text-sm text-muted-foreground tabular-nums">{{ shortInstant(item.received_at) }}</span>
      </div>
      <div>
        <h2 class="font-display text-xl font-bold tracking-tight">{{ payload.topic }}</h2>
        <p class="text-muted-foreground">{{ payload.company_name }}</p>
      </div>
      <p class="leading-relaxed whitespace-pre-wrap">{{ payload.message }}</p>
      <dl class="grid gap-4 border-t border-hairline/80 pt-4 sm:grid-cols-2">
        <div class="grid gap-1">
          <dt :class="label">Kontakt</dt>
          <dd>
            {{ payload.contact_name }}<br />{{ payload.email }}<br v-if="payload.phone" />{{ payload.phone }}
          </dd>
        </div>
        <div class="grid gap-1">
          <dt :class="label">Unternehmen im Portal</dt>
          <dd>
            {{ organization?.label || (item.organisation_id ? 'Zugeordnet' : 'Noch nicht zugeordnet') }}
          </dd>
        </div>
        <div class="grid gap-1">
          <dt :class="label">Zeitraum und Umfang</dt>
          <dd>{{ payload.preferred_dates || 'Offen' }} · {{ payload.duration || 'Offen' }}</dd>
        </div>
        <div class="grid gap-1">
          <dt :class="label">Durchführung</dt>
          <dd>
            {{ delivery[payload.delivery_type] }} · {{ payload.time_zone }} ·
            {{ payload.locale === 'de' ? 'Deutsch' : 'Englisch' }}
          </dd>
        </div>
        <div class="grid gap-1">
          <dt :class="label">Zuständig</dt>
          <dd>{{ owner?.label || (item.responsible_id ? 'Zugewiesen' : 'Noch nicht zugewiesen') }}</dd>
        </div>
        <div class="grid gap-1">
          <dt :class="label">Einwilligung</dt>
          <dd>Bestätigt · {{ payload.privacy_notice_version }}</dd>
        </div>
      </dl>
      <Button v-if="item.course_run_id" as-child variant="accent" shape="pill" class="justify-self-start">
        <RouterLink :to="'/courses?run=' + item.course_run_id">Kurs öffnen</RouterLink>
      </Button>
    </Card>
    <Card accent="blue" class="rounded-2xl">
      <h3 class="mb-2 font-display text-lg font-bold tracking-tight">Verlauf</h3>
      <ol class="divide-y divide-hairline/80">
        <li v-for="event in item.history" :key="event.id" class="grid gap-1 py-3">
          <strong class="text-sm">{{ eventLabel(event.action) }}</strong>
          <p v-if="event.reason" class="whitespace-pre-wrap">{{ event.reason }}</p>
          <p class="text-sm text-muted-foreground tabular-nums">
            {{ event.actor_name || 'System' }} · {{ shortInstant(event.created_at) }}
          </p>
        </li>
      </ol>
      <p v-if="!item.history.length" class="mt-2 text-sm text-muted-foreground">Keine Änderungen.</p>
    </Card>
  </div>
</template>
