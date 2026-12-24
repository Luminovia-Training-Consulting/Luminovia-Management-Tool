<script setup lang="ts">
import { meetingHref } from '~/lib/agenda-command'
import { modes, locationLabel, type DeliveryConfig } from '~/lib/course-delivery'
defineProps<{ value: DeliveryConfig }>()
</script>
<template>
  <div class="grid gap-2 text-sm wrap-anywhere">
    <p v-if="value.mode">{{ modes[value.mode] }}</p>
    <template v-if="value.mode !== 'online' && value.venue">
      <p>{{ locationLabel(value.venue) }}</p>
      <p>
        {{
          [
            value.venue.street,
            value.venue.house_number,
            value.venue.address_line,
            value.venue.postal_code,
            value.venue.city,
            value.venue.country,
          ]
            .filter(Boolean)
            .join(' ')
        }}
      </p>
      <template
        v-for="(item, key) in {
          Gebäude: value.venue.building,
          Etage: value.venue.floor,
          Empfang: value.venue.reception,
          Zugang: value.venue.access,
          Anfahrt: value.venue.transport,
          Parken: value.venue.parking,
          Barrierefreiheit: value.venue.accessibility,
          Ausstattung: value.venue.equipment,
        }"
        :key="key"
      >
        <p v-if="item">{{ key }} · {{ item }}</p>
      </template>
    </template>
    <template v-if="value.mode !== 'onsite'">
      <p v-if="value.meeting_platform === 'company'">Zugang über die Firmenplattform</p>
      <template v-else>
        <UButton
          v-if="value.meeting_url && meetingHref(value.meeting_url)"
          :to="value.meeting_url"
          external
          rel="noopener noreferrer"
          target="_blank"
          color="neutral"
          variant="outline"
          >Meeting öffnen</UButton
        >
        <p v-if="value.meeting_id">Meeting-ID · {{ value.meeting_id }}</p>
        <p v-if="value.meeting_access">{{ value.meeting_access }}</p>
      </template>
    </template>
    <p v-if="value.teaching_instructions" class="whitespace-pre-line">{{ value.teaching_instructions }}</p>
  </div>
</template>
