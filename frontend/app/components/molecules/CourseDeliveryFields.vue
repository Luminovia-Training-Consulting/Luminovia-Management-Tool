<script setup lang="ts">
import { computed } from 'vue'
import { locationLabel, modes, platforms, type CourseVenue, type DeliveryConfig } from '~/lib/course-delivery'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'
const props = defineProps<{
  value: DeliveryConfig
  venues: CourseVenue[]
  inherit?: DeliveryConfig
  companyPlatform: boolean
}>()
const emit = defineEmits<{ change: [value: DeliveryConfig] }>()
const currentMode = computed(() => props.value.mode ?? props.inherit?.mode)
const labels = { meeting_url: 'Meeting-URL', meeting_id: 'Meeting-ID', meeting_access: 'Zugangshinweise' }
const modeItems = computed<PortalSelectItem[]>(() => [
  ...(props.inherit ? [selectItem('Kursstandard', '')] : []),
  ...Object.entries(modes).map(([id, label]) => selectItem(label, id)),
])
const venueItems = computed<PortalSelectItem[]>(() => [
  selectItem(props.inherit ? 'Kursstandard' : 'Ort auswählen', ''),
  ...(props.inherit ? [selectItem('Kein Ort', 'none')] : []),
  ...(props.value.venue_id && !props.venues.some((v) => v.id === props.value.venue_id)
    ? [
        selectItem(
          props.value.venue ? locationLabel(props.value.venue) : 'Gespeicherter Ort',
          props.value.venue_id,
        ),
      ]
    : []),
  ...props.venues.map((venue) => selectItem(locationLabel(venue.details), venue.id)),
])
const platformItems = computed<PortalSelectItem[]>(() => [
  selectItem(props.inherit ? 'Kursstandard' : 'Keine Angabe', ''),
  ...Object.entries(platforms).map(([id, label]) => selectItem(label, id)),
])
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
      <USelect
        :model-value="toSelectValue(value.mode)"
        :items="modeItems"
        value-key="value"
        label-key="label"
        class="w-full"
        @update:model-value="update('mode', fromSelectValue($event))"
      />
    </label>
    <label v-if="currentMode !== 'online'" class="grid min-w-0 gap-1"
      >Veranstaltungsort
      <USelect
        :model-value="toSelectValue(value.venue_id ?? (inherit && value.venue_id === null ? 'none' : ''))"
        :items="venueItems"
        value-key="value"
        label-key="label"
        class="w-full"
        @update:model-value="update('venue_id', fromSelectValue($event))"
      />
    </label>
    <p v-if="companyPlatform" class="text-xs text-muted-foreground">
      Für diesen Kurs gilt die Firmenplattform. Eigene Meeting-Links sind nicht aktiv.
    </p>
    <template v-else-if="currentMode !== 'onsite'">
      <label class="grid gap-1"
        >Online-Plattform
        <USelect
          :model-value="toSelectValue(value.meeting_platform)"
          :items="platformItems"
          value-key="value"
          label-key="label"
          class="w-full"
          @update:model-value="update('meeting_platform', fromSelectValue($event))"
        />
      </label>
      <label v-for="(label, key) in labels" :key="key" class="grid min-w-0 gap-1"
        >{{ label }}
        <UInput
          :model-value="value[key] ?? ''"
          :type="key === 'meeting_url' ? 'url' : 'text'"
          maxlength="2000"
          autocomplete="off"
          :spellcheck="false"
          :placeholder="inherit ? 'Kursstandard' : key === 'meeting_url' ? 'https://…' : ''"
          class="w-full"
          @update:model-value="update(key, String($event ?? ''))"
        />
      </label>
    </template>
    <label class="grid gap-1"
      >Unterrichtshinweise
      <UTextarea
        :model-value="value.teaching_instructions ?? ''"
        :placeholder="inherit ? 'Kursstandard' : ''"
        maxlength="2000"
        class="w-full"
        @update:model-value="update('teaching_instructions', String($event ?? ''))"
      />
    </label>
  </div>
</template>
