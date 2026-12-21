<script setup lang="ts">
import { computed } from 'vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import Textarea from '~/components/ui/Textarea.vue'
import { locationLabel, modes, platforms, type CourseVenue, type DeliveryConfig } from '~/lib/course-delivery'
const props = defineProps<{
  value: DeliveryConfig
  venues: CourseVenue[]
  inherit?: DeliveryConfig
  companyPlatform: boolean
}>()
const emit = defineEmits<{ change: [value: DeliveryConfig] }>()
const currentMode = computed(() => props.value.mode ?? props.inherit?.mode)
const labels = { meeting_url: 'Meeting-URL', meeting_id: 'Meeting-ID', meeting_access: 'Zugangshinweise' }
function update(key: keyof DeliveryConfig, value?: string) {
  const next = { ...props.value }
  if (!value && (props.inherit || key === 'mode')) delete next[key]
  else Object.assign(next, { [key]: value === 'none' || !value ? null : value })
  if (key === 'venue_id') delete next.venue
  emit('change', next)
}
</script>
<template>
  <div class="grid min-w-0 gap-3">
    <label class="grid min-w-0 gap-1"
      >Durchführungsform
      <Select :model-value="value.mode ?? ''" @update:model-value="update('mode', $event)">
        <option v-if="inherit" value="">Kursstandard</option>
        <option v-for="(label, id) in modes" :key="id" :value="id">{{ label }}</option>
      </Select>
    </label>
    <label v-if="currentMode !== 'online'" class="grid min-w-0 gap-1"
      >Veranstaltungsort
      <Select
        :model-value="value.venue_id ?? (inherit && value.venue_id === null ? 'none' : '')"
        @update:model-value="update('venue_id', $event)"
      >
        <option value="">{{ inherit ? 'Kursstandard' : 'Ort auswählen' }}</option>
        <option v-if="inherit" value="none">Kein Ort</option>
        <option v-if="value.venue_id && !venues.some((v) => v.id === value.venue_id)" :value="value.venue_id">
          {{ value.venue ? locationLabel(value.venue) : 'Gespeicherter Ort' }}
        </option>
        <option v-for="venue in venues" :key="venue.id" :value="venue.id">
          {{ locationLabel(venue.details) }}
        </option>
      </Select>
    </label>
    <p v-if="companyPlatform" class="text-xs text-muted-foreground">
      Für diesen Kurs gilt die Firmenplattform. Eigene Meeting-Links sind nicht aktiv.
    </p>
    <template v-else-if="currentMode !== 'onsite'">
      <label class="grid gap-1"
        >Online-Plattform
        <Select
          :model-value="value.meeting_platform ?? ''"
          @update:model-value="update('meeting_platform', $event)"
        >
          <option value="">{{ inherit ? 'Kursstandard' : 'Keine Angabe' }}</option>
          <option v-for="(label, id) in platforms" :key="id" :value="id">{{ label }}</option>
        </Select>
      </label>
      <label v-for="(label, key) in labels" :key="key" class="grid min-w-0 gap-1"
        >{{ label }}
        <Input
          :model-value="value[key] ?? ''"
          :type="key === 'meeting_url' ? 'url' : 'text'"
          maxlength="2000"
          autocomplete="off"
          :spellcheck="false"
          :placeholder="inherit ? 'Kursstandard' : key === 'meeting_url' ? 'https://…' : ''"
          @update:model-value="update(key, $event)"
        />
      </label>
    </template>
    <label class="grid gap-1"
      >Unterrichtshinweise
      <Textarea
        :model-value="value.teaching_instructions ?? ''"
        :placeholder="inherit ? 'Kursstandard' : ''"
        maxlength="2000"
        @update:model-value="update('teaching_instructions', $event)"
      />
    </label>
  </div>
</template>
