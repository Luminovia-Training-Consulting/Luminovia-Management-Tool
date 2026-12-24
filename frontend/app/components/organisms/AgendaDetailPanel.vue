<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { ChevronDown, Copy, Download, Trash2, X } from 'lucide-vue-next'
import type { Appointment } from '~/lib/agenda'
import { tone, tones, type Palette } from '~/lib/agenda-display'
import { getDateTimeFormatter } from '~/lib/format-cache'
import { meetingHref } from '~/lib/agenda-command'
import DetailInspector from '~/components/organisms/DetailInspector.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'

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
    <Card
      accent="blue"
      class="flex max-h-[calc(100dvh-6.25rem)] flex-col overflow-hidden rounded-2xl p-0 shadow-sm"
    >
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
        <Button
          v-if="selected"
          type="button"
          size="icon"
          variant="ghost"
          shape="pill"
          aria-label="Details schließen"
          class="-mt-1 -mr-1.5 shrink-0"
          @click="emit('close')"
        >
          <X class="size-4" aria-hidden="true" />
        </Button>
      </header>
      <div class="min-h-0 flex-1 space-y-2.5 overflow-y-auto p-4">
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
                <Badge variant="secondary" class="px-2 py-0 text-[0.65rem]">{{ kindLabel(item) }}</Badge>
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
            <Button
              type="button"
              variant="ghost"
              size="icon"
              shape="pill"
              class="-mt-0.5 -mr-1 size-7 shrink-0"
              :aria-label="isSelected(item) ? 'Details ausblenden' : 'Details einblenden'"
              :aria-expanded="isSelected(item)"
              @click="isSelected(item) ? emit('close') : emit('select', item)"
            >
              <ChevronDown
                class="size-4 text-muted-foreground transition-transform duration-150"
                :class="isSelected(item) ? 'rotate-180' : ''"
                aria-hidden="true"
              />
            </Button>
          </div>
          <Button
            v-else
            type="button"
            variant="ghost"
            class="flex h-auto w-full items-start justify-between gap-2.5 rounded-none border-l-[3px] px-3.5 py-3 text-left font-normal whitespace-normal hover:bg-surface-muted/50"
            :class="itemTone(item).border"
            :aria-expanded="isSelected(item)"
            @click="isSelected(item) ? emit('close') : emit('select', item)"
          >
            <span class="grid min-w-0 flex-1 gap-1">
              <span class="flex flex-wrap items-center gap-1.5">
                <Badge variant="secondary" class="px-2 py-0 text-[0.65rem]">{{ kindLabel(item) }}</Badge>
                <span class="text-xs text-muted-foreground tabular-nums">{{ itemTime(item) }}</span>
              </span>
              <span class="font-medium leading-snug wrap-anywhere text-foreground">{{ item.title }}</span>
              <span v-if="item.context && !isSelected(item)" class="truncate text-xs text-muted-foreground">{{
                item.context
              }}</span>
            </span>
            <ChevronDown
              class="mt-1 size-4 shrink-0 text-muted-foreground transition-transform duration-150"
              :class="isSelected(item) ? 'rotate-180' : ''"
              aria-hidden="true"
            />
          </Button>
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
              <Button v-if="item.event?.link_url" as-child variant="outline" size="sm">
                <a :href="item.event.link_url" target="_blank" rel="noopener noreferrer">
                  Veranstaltungslink öffnen
                </a>
              </Button>
              <Button variant="outline" size="sm" @click="emit('saveEvent', item)">
                <Download class="size-4" aria-hidden="true" />
                Als ICS herunterladen
              </Button>
              <Button v-if="itemMeeting(item)" as-child variant="outline" size="sm">
                <a :href="itemMeeting(item)" target="_blank" rel="noopener noreferrer">Besprechung öffnen</a>
              </Button>
              <template v-if="!compact && item.personal?.version">
                <Button variant="outline" size="sm" :disabled="busy" @click="emit('edit', item)">
                  Termin bearbeiten
                </Button>
                <Button variant="outline" size="sm" :disabled="busy" @click="emit('duplicate', item)">
                  <Copy class="size-4" aria-hidden="true" />
                  Termin duplizieren
                </Button>
                <div v-if="confirmDeleteKey === itemKey(item)" class="flex flex-wrap gap-2">
                  <Button variant="destructive" size="sm" :disabled="busy" @click="emit('remove', item)">
                    Wirklich löschen
                  </Button>
                  <Button variant="ghost" size="sm" :disabled="busy" @click="confirmDeleteKey = ''">
                    Abbrechen
                  </Button>
                </div>
                <Button
                  v-else
                  variant="ghost"
                  size="sm"
                  class="text-danger hover:bg-danger/10"
                  :disabled="busy"
                  @click="confirmDeleteKey = itemKey(item)"
                >
                  <Trash2 class="size-4" aria-hidden="true" />
                  Termin löschen
                </Button>
              </template>
              <Button v-if="item.job && canOpenOrders" as-child size="sm">
                <NuxtLink :to="{ path: '/orders', query: { job: item.job } }">Auftrag öffnen</NuxtLink>
              </Button>
              <Button v-if="item.run" as-child size="sm" :variant="item.job ? 'outline' : 'default'">
                <NuxtLink :to="{ path: '/courses', query: { run: item.run, view: 'course' } }">
                  Zum Kurs
                </NuxtLink>
              </Button>
            </div>
          </div>
        </article>
      </div>
    </Card>
  </aside>
  <DetailInspector
    v-else
    :open="!!selected"
    :title="selected?.title ?? 'Termin'"
    @update:open="!$event && emit('close')"
  >
    <template #metadata
      ><Badge>{{
        selected?.job ? 'Auftrag' : selected?.run ? 'Kurs' : selected?.published ? 'Veranstaltung' : 'Privat'
      }}</Badge></template
    >
    <div v-if="selected" class="grid gap-3 text-sm">
      <p>{{ rangeLabel }}</p>
      <p v-if="selected.description" class="whitespace-pre-line wrap-anywhere">{{ selected.description }}</p>
      <p v-if="selected.context" class="text-muted-foreground wrap-anywhere">{{ selected.context }}</p>
      <p v-if="selected.topics?.length" class="text-muted-foreground wrap-anywhere">
        {{ selected.topics.join(' · ') }}
      </p>
      <Button v-if="selected.event?.link_url" as-child variant="outline"
        ><a :href="selected.event.link_url" target="_blank" rel="noopener noreferrer"
          >Veranstaltungslink öffnen</a
        ></Button
      >
      <Button variant="outline" @click="emit('saveEvent', selected)">
        <Download class="size-4" aria-hidden="true" />
        Als ICS herunterladen
      </Button>
      <Button v-if="meeting" as-child variant="outline"
        ><a :href="meeting" target="_blank" rel="noopener noreferrer">Besprechung öffnen</a></Button
      >
      <template v-if="!compact && selected.personal?.version">
        <Button variant="outline" :disabled="busy" @click="emit('edit', selected)">Termin bearbeiten</Button>
        <Button variant="outline" :disabled="busy" @click="emit('duplicate', selected)">
          <Copy class="size-4" aria-hidden="true" />
          Termin duplizieren
        </Button>
        <div v-if="confirmDeleteKey === itemKey(selected)" class="flex flex-wrap gap-2">
          <Button variant="destructive" size="sm" :disabled="busy" @click="emit('remove', selected)">
            Wirklich löschen
          </Button>
          <Button variant="ghost" size="sm" :disabled="busy" @click="confirmDeleteKey = ''">
            Abbrechen
          </Button>
        </div>
        <Button
          v-else
          variant="ghost"
          class="text-danger hover:bg-danger/10"
          :disabled="busy"
          @click="confirmDeleteKey = itemKey(selected)"
        >
          <Trash2 class="size-4" aria-hidden="true" />
          Termin löschen
        </Button>
      </template>
      <Button v-if="selected.job && canOpenOrders" as-child
        ><NuxtLink :to="{ path: '/orders', query: { job: selected.job } }">Auftrag öffnen</NuxtLink></Button
      >
      <Button v-if="selected.run" as-child :variant="selected.job ? 'outline' : 'default'"
        ><NuxtLink :to="{ path: '/courses', query: { run: selected.run, view: 'course' } }"
          >Zum Kurs</NuxtLink
        ></Button
      >
    </div>
  </DetailInspector>
</template>
