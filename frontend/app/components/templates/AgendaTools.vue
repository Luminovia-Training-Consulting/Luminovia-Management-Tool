<script setup lang="ts">
import { defineAsyncComponent, ref, watch, computed } from 'vue'
import { useRoute, useRouter } from '#app'
import { z } from 'zod'
import { usePortalAuth } from '~/composables/usePortalAuth'
import type { Palette } from '~/lib/agenda-display'
const AgendaColors = defineAsyncComponent(() => import('./AgendaColors.vue'))
const AgendaTransfer = defineAsyncComponent(() => import('./AgendaTransfer.vue'))
const AgendaFeeds = defineAsyncComponent(() => import('./AgendaFeeds.vue'))
const AgendaEvents = defineAsyncComponent(() => import('./AgendaEvents.vue'))
const AgendaInvites = defineAsyncComponent(() => import('./AgendaInvites.vue'))
const AgendaAvailability = defineAsyncComponent(() => import('./AgendaAvailability.vue'))
defineProps<{ day: string; from: Date; to: Date }>()
defineEmits<{ changed: []; colors: [palette: Palette] }>()
const zone = defineModel<string>('zone', { required: true })
const { permissions } = usePortalAuth()
const labels = {
  events: 'Veranstaltungen verwalten',
  invitations: 'Meine Einladungen',
  availability: 'Verfügbarkeiten',
  transfer: 'Import und Export',
  feeds: 'Kalenderabos',
  colors: 'Kalenderfarben',
}
const panel = ref<keyof typeof labels | 'home'>()
const route = useRoute(),
  router = useRouter()
const direct = computed(() => z.uuid().safeParse(route.query.invitation).data?.toLowerCase())
watch(
  [direct, () => route.hash],
  ([id, hash]) => {
    if (id || hash === '#calendar-invitations') panel.value = 'invitations'
  },
  { immediate: true },
)
function clearLink() {
  if (!direct.value && route.hash !== '#calendar-invitations') return
  void router.replace({ query: { ...route.query, invitation: undefined }, hash: '' })
}
function backHome() {
  clearLink()
  panel.value = 'home'
}
function close() {
  panel.value = undefined
  clearLink()
}
const zones = [
  ...new Set([
    Intl.DateTimeFormat().resolvedOptions().timeZone,
    'UTC',
    ...Intl.supportedValuesOf('timeZone'),
  ]),
]
const zoneItems = zones.map((name) => ({ label: name, value: name }))
</script>
<template>
  <UButton color="neutral" variant="outline" @click="panel = 'home'">Kalenderoptionen</UButton>
  <UModal
    :open="!!panel"
    :title="!panel || panel === 'home' ? 'Kalenderoptionen' : labels[panel]"
    description="Ansicht, Veranstaltungen und persönliche Termine"
    :ui="{
      content: 'max-h-[92dvh] w-[min(48rem,calc(100%-2rem))] max-w-none border-t-[3px] border-t-primary/70',
      header: 'surface-hero tone-blue',
      body: 'min-h-0 flex-1 overflow-y-auto overscroll-contain p-5',
    }"
    @update:open="!$event && close()"
  >
    <template #body>
      <div v-if="panel && panel !== 'home'" class="mb-4 border-b border-hairline pb-3">
        <UButton
          color="neutral"
          variant="ghost"
          size="sm"
          icon="i-lucide-arrow-left"
          class="-ml-2 rounded-full"
          @click="backHome"
        >
          Zurück zu Kalenderoptionen
        </UButton>
      </div>
      <div v-if="panel === 'home'" class="grid gap-3 text-sm">
        <label class="grid gap-1"
          >Anzeigezeitzone<USelect
            v-model="zone"
            :items="zoneItems"
            value-key="value"
            label-key="label"
            class="w-full"
        /></label>
        <p class="text-xs text-muted-foreground">
          Ändert nur diese Ansicht. Gespeicherte Zeiten bleiben unverändert.
        </p>
        <template v-for="(label, key) in labels" :key="key">
          <UButton
            v-if="key !== 'events' || permissions.includes('courses.manage')"
            color="neutral"
            variant="outline"
            @click="panel = key"
            >{{ label }}</UButton
          >
        </template>
      </div>
      <AgendaEvents
        v-else-if="panel === 'events' && permissions.includes('courses.manage')"
        :day="day"
        :from="from"
        :to="to"
        :zone="zone"
        @changed="$emit('changed')"
      />
      <template v-else-if="panel === 'invitations'">
        <UButton v-if="direct" color="neutral" variant="outline" class="mb-4" @click="clearLink"
          >Alle Einladungen</UButton
        >
        <AgendaInvites :key="direct" :direct="direct" />
      </template>
      <AgendaTransfer v-else-if="panel === 'transfer'" :day="day" :zone="zone" @changed="$emit('changed')" />
      <AgendaAvailability
        v-else-if="panel === 'availability'"
        :from="from"
        :to="to"
        :zone="zone"
        @changed="$emit('changed')"
      />
      <AgendaFeeds v-else-if="panel === 'feeds'" />
      <AgendaColors v-else-if="panel === 'colors'" @saved="$emit('colors', $event)" />
    </template>
  </UModal>
</template>
