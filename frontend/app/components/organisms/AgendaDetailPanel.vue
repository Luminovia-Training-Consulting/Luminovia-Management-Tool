<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import type { Appointment } from '~/lib/agenda'
import { tone, tones, type Palette } from '~/lib/agenda-display'
import { getDateTimeFormatter } from '~/lib/format-cache'
import { meetingHref } from '~/lib/agenda-command'
import { portalCardClass } from '~/lib/tones'
import DetailInspector from '~/components/organisms/DetailInspector.vue'

const props = defineProps<{
  selected?: Appointment
  dayItems?: Appointment[]
  dayLabel?: string
  dayPanelOpen?: boolean
  zone?: string
  palette?: Palette
  rangeLabel: string
  meeting?: string
  compact?: boolean
  busy?: boolean
  canOpenOrders?: boolean
}>()

const emit = defineEmits<{
  close: []
  select: [item: Appointment]
  saveEvent: [item: Appointment]
  edit: [item: Appointment]
  duplicate: [item: Appointment]
  remove: [item: Appointment]
}>()

const confirmDeleteKey = ref('')
watch(
  () => props.selected,
  () => {
    confirmDeleteKey.value = ''
  },
)

const timeFmt = computed(() =>
  getDateTimeFormatter('de-DE', { timeStyle: 'short', timeZone: props.zone || undefined }),
)
const fullFmt = computed(() =>
  getDateTimeFormatter('de-DE', {
    dateStyle: 'medium',
    timeStyle: 'short',
    timeZone: props.zone || undefined,
  }),
)

function itemKey(item: Appointment) {
  return (item.job ? 'job-' : '') + item.id
}
function isSelected(item: Appointment) {
  return Boolean(
    props.selected && props.selected.id === item.id && Boolean(props.selected.job) === Boolean(item.job),
  )
}
function kindLabel(item: Appointment) {
  return item.job ? 'Auftrag' : item.run ? 'Kurs' : item.published ? 'Veranstaltung' : 'Privat'
}
function itemRange(item: Appointment) {
  if (isSelected(item) && props.rangeLabel) return props.rangeLabel
  return `${fullFmt.value.format(new Date(item.start))} – ${fullFmt.value.format(new Date(item.end))}`
}
function itemTime(item: Appointment) {
  return `${timeFmt.value.format(new Date(item.start))} – ${timeFmt.value.format(new Date(item.end))}`
}
function itemMeeting(item: Appointment) {
  return isSelected(item) ? props.meeting : meetingHref(item.personal?.meeting ?? '')
}
function itemTone(item: Appointment) {
  return tones[tone(item, props.palette)]
}
</script>
<template>
  <aside
    v-if="dayPanelOpen && !compact"
    :aria-label="dayLabel ? `Termine am ${dayLabel}` : 'Tagesansicht'"
    class="sticky top-20 w-80 max-w-full shrink-0 self-start xl:w-[24rem]"
  >
    <UCard
      :class="[
        portalCardClass({ accent: 'blue' }),
        'flex max-h-[calc(100dvh-6.25rem)] flex-col overflow-hidden shadow-sm',
      ]"
      :ui="{
        header: 'shrink-0 p-0',
        body: 'min-h-0 flex-1 space-y-2.5 overflow-y-auto p-4',
      }"
    >
      <template #header>
        <header
          class="flex items-start justify-between gap-3 border-b border-hairline surface-hero tone-blue px-5 py-4"
        >
          <div class="min-w-0">
            <h2 class="font-display text-lg font-semibold tracking-tight wrap-anywhere">
              {{ dayLabel || 'Ausgewählter Tag' }}
            </h2>
            <p class="mt-0.5 text-xs text-muted-foreground tabular-nums">
              {{ (dayItems?.length ?? 0) === 1 ? '1 Termin' : `${dayItems?.length ?? 0} Termine` }}
            </p>
          </div>
          <UButton
            v-if="selected"
            type="button"
            size="sm"
            square
            color="neutral"
            variant="ghost"
            icon="i-lucide-x"
            aria-label="Details schließen"
            class="-mt-1 -mr-1.5 min-h-0 size-11 shrink-0 rounded-full"
            @click="emit('close')"
          />
        </header>
      </template>
      <p
        v-if="!dayItems?.length"
        class="rounded-xl border border-dashed border-hairline p-4 text-sm text-muted-foreground"
      >
        Keine passenden Termine an diesem Tag.
      </p>
      <article
        v-for="item in dayItems"
        :key="itemKey(item)"
        class="overflow-hidden rounded-xl border bg-card transition-colors"
        :class="isSelected(item) ? 'border-primary/50 ring-1 ring-primary/30' : 'border-hairline'"
      >
        <div
          v-if="item.run"
          class="flex items-start justify-between gap-2.5 border-l-[3px] px-3.5 py-3"
          :class="itemTone(item).border"
        >
          <div class="grid min-w-0 flex-1 gap-1">
            <div class="flex flex-wrap items-center gap-1.5">
              <UBadge color="neutral" variant="subtle" class="px-2 py-0 text-[0.65rem]">{{
                kindLabel(item)
              }}</UBadge>
              <span class="text-xs text-muted-foreground tabular-nums">{{ itemTime(item) }}</span>
            </div>
            <NuxtLink
              :to="{ path: '/courses', query: { run: item.run, view: 'course' } }"
              class="font-medium leading-snug text-foreground hover:text-primary hover:underline wrap-anywhere"
            >
              {{ item.title }}
            </NuxtLink>
            <span v-if="item.context && !isSelected(item)" class="truncate text-xs text-muted-foreground">{{
              item.context
            }}</span>
          </div>
          <UButton
            type="button"
            color="neutral"
            variant="ghost"
            size="sm"
            square
            class="-mt-0.5 -mr-1 min-h-0 size-7 shrink-0 rounded-full"
            :aria-label="isSelected(item) ? 'Details ausblenden' : 'Details einblenden'"
            :aria-expanded="isSelected(item)"
            @click="isSelected(item) ? emit('close') : emit('select', item)"
          >
            <UIcon
              name="i-lucide-chevron-down"
              class="size-4 text-muted-foreground transition-transform duration-150"
              :class="isSelected(item) ? 'rotate-180' : ''"
              aria-hidden="true"
            />
          </UButton>
        </div>
        <UButton
          v-else
          type="button"
          color="neutral"
          variant="ghost"
          class="flex h-auto min-h-0 w-full items-start justify-between gap-2.5 rounded-none border-l-[3px] px-3.5 py-3 text-left font-normal whitespace-normal hover:bg-surface-muted/50"
          :class="itemTone(item).border"
          :aria-expanded="isSelected(item)"
          @click="isSelected(item) ? emit('close') : emit('select', item)"
        >
          <span class="grid min-w-0 flex-1 gap-1">
            <span class="flex flex-wrap items-center gap-1.5">
              <UBadge color="neutral" variant="subtle" class="px-2 py-0 text-[0.65rem]">{{
                kindLabel(item)
              }}</UBadge>
              <span class="text-xs text-muted-foreground tabular-nums">{{ itemTime(item) }}</span>
            </span>
            <span class="font-medium leading-snug wrap-anywhere text-foreground">{{ item.title }}</span>
            <span v-if="item.context && !isSelected(item)" class="truncate text-xs text-muted-foreground">{{
              item.context
            }}</span>
          </span>
          <UIcon
            name="i-lucide-chevron-down"
            class="mt-1 size-4 shrink-0 text-muted-foreground transition-transform duration-150"
            :class="isSelected(item) ? 'rotate-180' : ''"
            aria-hidden="true"
          />
        </UButton>
        <div
          v-if="isSelected(item)"
          class="grid gap-2.5 border-t border-hairline/80 bg-surface-muted/25 p-3.5 text-sm"
        >
          <p class="text-xs text-muted-foreground tabular-nums">{{ itemRange(item) }}</p>
          <p v-if="item.description" class="whitespace-pre-line wrap-anywhere">{{ item.description }}</p>
          <p v-if="item.context" class="text-muted-foreground wrap-anywhere">{{ item.context }}</p>
          <p v-if="item.topics?.length" class="text-xs text-muted-foreground wrap-anywhere">
            {{ item.topics.join(' · ') }}
          </p>
          <div class="grid gap-2 pt-1">
            <UButton
              v-if="item.event?.link_url"
              :href="item.event.link_url"
              target="_blank"
              rel="noopener noreferrer"
              external
              color="neutral"
              variant="outline"
              size="sm"
            >
              Veranstaltungslink öffnen
            </UButton>
            <UButton
              color="neutral"
              variant="outline"
              size="sm"
              icon="i-lucide-download"
              @click="emit('saveEvent', item)"
            >
              Als ICS herunterladen
            </UButton>
            <UButton
              v-if="itemMeeting(item)"
              :href="itemMeeting(item)"
              target="_blank"
              rel="noopener noreferrer"
              external
              color="neutral"
              variant="outline"
              size="sm"
            >
              Besprechung öffnen
            </UButton>
            <template v-if="!compact && item.personal?.version">
              <UButton
                color="neutral"
                variant="outline"
                size="sm"
                :disabled="busy"
                @click="emit('edit', item)"
              >
                Termin bearbeiten
              </UButton>
              <UButton
                color="neutral"
                variant="outline"
                size="sm"
                icon="i-lucide-copy"
                :disabled="busy"
                @click="emit('duplicate', item)"
              >
                Termin duplizieren
              </UButton>
              <div v-if="confirmDeleteKey === itemKey(item)" class="flex flex-wrap gap-2">
                <UButton
                  color="error"
                  variant="solid"
                  size="sm"
                  :disabled="busy"
                  @click="emit('remove', item)"
                >
                  Wirklich löschen
                </UButton>
                <UButton
                  color="neutral"
                  variant="ghost"
                  size="sm"
                  :disabled="busy"
                  @click="confirmDeleteKey = ''"
                >
                  Abbrechen
                </UButton>
              </div>
              <UButton
                v-else
                color="error"
                variant="ghost"
                size="sm"
                icon="i-lucide-trash-2"
                :disabled="busy"
                @click="confirmDeleteKey = itemKey(item)"
              >
                Termin löschen
              </UButton>
            </template>
            <UButton
              v-if="item.job && canOpenOrders"
              :to="{ path: '/orders', query: { job: item.job } }"
              color="primary"
              variant="solid"
              size="sm"
            >
              Auftrag öffnen
            </UButton>
            <UButton
              v-if="item.run"
              :to="{ path: '/courses', query: { run: item.run, view: 'course' } }"
              size="sm"
              :color="item.job ? 'neutral' : 'primary'"
              :variant="item.job ? 'outline' : 'solid'"
            >
              Zum Kurs
            </UButton>
          </div>
        </div>
      </article>
    </UCard>
  </aside>
  <DetailInspector
    v-else
    :open="!!selected"
    :title="selected?.title ?? 'Termin'"
    @update:open="!$event && emit('close')"
  >
    <template #metadata
      ><UBadge color="primary" variant="subtle">{{
        selected?.job ? 'Auftrag' : selected?.run ? 'Kurs' : selected?.published ? 'Veranstaltung' : 'Privat'
      }}</UBadge></template
    >
    <div v-if="selected" class="grid gap-3 text-sm">
      <p>{{ rangeLabel }}</p>
      <p v-if="selected.description" class="whitespace-pre-line wrap-anywhere">{{ selected.description }}</p>
      <p v-if="selected.context" class="text-muted-foreground wrap-anywhere">{{ selected.context }}</p>
      <p v-if="selected.topics?.length" class="text-muted-foreground wrap-anywhere">
        {{ selected.topics.join(' · ') }}
      </p>
      <UButton
        v-if="selected.event?.link_url"
        :href="selected.event.link_url"
        target="_blank"
        rel="noopener noreferrer"
        external
        color="neutral"
        variant="outline"
        >Veranstaltungslink öffnen</UButton
      >
      <UButton
        color="neutral"
        variant="outline"
        icon="i-lucide-download"
        @click="emit('saveEvent', selected)"
      >
        Als ICS herunterladen
      </UButton>
      <UButton
        v-if="meeting"
        :href="meeting"
        target="_blank"
        rel="noopener noreferrer"
        external
        color="neutral"
        variant="outline"
        >Besprechung öffnen</UButton
      >
      <template v-if="!compact && selected.personal?.version">
        <UButton color="neutral" variant="outline" :disabled="busy" @click="emit('edit', selected)"
          >Termin bearbeiten</UButton
        >
        <UButton
          color="neutral"
          variant="outline"
          icon="i-lucide-copy"
          :disabled="busy"
          @click="emit('duplicate', selected)"
        >
          Termin duplizieren
        </UButton>
        <div v-if="confirmDeleteKey === itemKey(selected)" class="flex flex-wrap gap-2">
          <UButton color="error" variant="solid" size="sm" :disabled="busy" @click="emit('remove', selected)">
            Wirklich löschen
          </UButton>
          <UButton color="neutral" variant="ghost" size="sm" :disabled="busy" @click="confirmDeleteKey = ''">
            Abbrechen
          </UButton>
        </div>
        <UButton
          v-else
          color="error"
          variant="ghost"
          icon="i-lucide-trash-2"
          :disabled="busy"
          @click="confirmDeleteKey = itemKey(selected)"
        >
          Termin löschen
        </UButton>
      </template>
      <UButton
        v-if="selected.job && canOpenOrders"
        :to="{ path: '/orders', query: { job: selected.job } }"
        color="primary"
        variant="solid"
        >Auftrag öffnen</UButton
      >
      <UButton
        v-if="selected.run"
        :to="{ path: '/courses', query: { run: selected.run, view: 'course' } }"
        :color="selected.job ? 'neutral' : 'primary'"
        :variant="selected.job ? 'outline' : 'solid'"
        >Zum Kurs</UButton
      >
    </div>
  </DetailInspector>
</template>
