<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import { courseTime } from '~/lib/course-library'
import { mayShare, type ClassroomChange, type CourseWorkspace } from '~/lib/course-workspace'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
const props = defineProps<{ room: CourseWorkspace; zone: string | null; busy: boolean; locked: boolean }>()
defineEmits<{ change: [action: ClassroomChange] }>()
const editing = ref(false),
  label = ref(''),
  visible = ref(false),
  checkIn = ref('')
const url = ref(props.room.link?.url ?? ''),
  company = ref(!!props.room.link?.company_platform)
const contact = ref(props.room.selectedContact ?? ''),
  body = ref(props.room.notebook?.body ?? '')
const rating = ref(props.room.feedback ? String(props.room.feedback.rating) : '')
const comment = ref(props.room.feedback?.comment ?? '')
const contactItems = computed(() => [
  selectItem('Firmenstandard', ''),
  ...props.room.contacts.map((row) => selectItem(row.name, row.id)),
])
const ratingItems = [
  selectItem('Bitte wählen', ''),
  ...[1, 2, 3, 4, 5].map((n) => selectItem(`${n} von 5`, String(n))),
]
watch(
  () => props.room,
  (next) => {
    url.value = next.link?.url ?? ''
    company.value = !!next.link?.company_platform
    contact.value = next.selectedContact ?? ''
    body.value = next.notebook?.body ?? ''
    rating.value = next.feedback ? String(next.feedback.rating) : ''
    comment.value = next.feedback?.comment ?? ''
    editing.value = false
    checkIn.value = ''
  },
)
const statuses: Record<string, string> = {
  reported: 'Gemeldet',
  attended: 'Anwesend',
  present: 'Anwesend',
  absent: 'Abwesend',
  excused: 'Entschuldigt',
}
const rosterStatuses: Record<string, string> = {
  enrolled: 'Eingeschrieben',
  completed: 'Abgeschlossen',
  withdrawn: 'Abgemeldet',
}
function statusColor(value: string | null | undefined): 'success' | 'error' | 'warning' | 'info' | 'neutral' {
  if (value === 'attended' || value === 'present') return 'success'
  if (value === 'absent') return 'error'
  if (value === 'excused') return 'warning'
  if (value === 'reported') return 'info'
  return 'neutral'
}
const hasRoomContent = (r: CourseWorkspace) =>
  [r.notebook, r.summary, r.completion, r.feedback !== undefined, r.link, r.contact].some(Boolean) ||
  [r.access.manager, r.registerSessions.length, r.contacts.length, r.preparation.length].some(Boolean) ||
  r.sessions.length > 0
</script>
<template>
  <UAlert
    v-if="!room.lms"
    color="info"
    variant="subtle"
    role="status"
    description="Das LMS ist für diesen Kurs deaktiviert. Reguläre Kursdateien findest du unter Materialien."
  />
  <fieldset v-else class="grid min-w-0 gap-4 text-sm" :disabled="busy || locked">
    <UCard
      :class="portalCardClass({ accent: 'mint', surface: 'hero' })"
      :ui="{ body: 'flex min-w-0 flex-wrap items-center justify-between gap-3 p-4 sm:p-5' }"
    >
      <div class="grid min-w-0 gap-1">
        <p class="text-xs font-semibold uppercase tracking-wide text-tone">Kursraum</p>
        <h3 class="font-display text-lg font-semibold tracking-tight wrap-anywhere">
          {{ room.title || 'Aktiver Unterrichtsraum' }}
        </h3>
        <div class="flex flex-wrap items-center gap-2 pt-0.5">
          <UBadge color="success" variant="subtle">LMS aktiv</UBadge>
          <UBadge v-if="zone" color="neutral" variant="outline">{{ zone }}</UBadge>
          <UBadge v-if="room.roster?.length" color="neutral" variant="subtle" class="tabular-nums">
            {{ room.roster.length }} Teilnehmende
          </UBadge>
        </div>
      </div>
      <div class="flex flex-wrap gap-2">
        <UButton
          v-if="!room.academy"
          to="/chat"
          color="primary"
          variant="soft"
          size="sm"
          icon="i-lucide-messages-square"
          class="rounded-full"
        >
          Kurschat öffnen
        </UButton>
        <UButton
          v-if="room.meeting"
          :to="room.meeting"
          target="_blank"
          rel="noopener noreferrer"
          external
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-video"
          class="rounded-full"
        >
          Online-Kurs
        </UButton>
      </div>
    </UCard>
    <UCard
      v-if="room.roster?.length"
      :class="portalCardClass({ accent: 'lilac' })"
      :ui="{ body: 'grid min-w-0 gap-3 p-4' }"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h3 class="font-display flex items-center gap-2 font-semibold">
          <UIcon name="i-lucide-users" class="size-4 text-tone" aria-hidden="true" />
          Teilnehmende
        </h3>
        <UBadge color="neutral" variant="subtle" class="tabular-nums">{{ room.roster.length }}</UBadge>
      </div>
      <ul class="divide-y divide-hairline/80">
        <li
          v-for="person in room.roster"
          :key="person.user_id"
          class="flex flex-wrap items-center justify-between gap-2 py-2"
        >
          <span class="font-medium wrap-anywhere">{{ person.name }}</span>
          <UBadge :color="person.status === 'completed' ? 'success' : 'neutral'" variant="subtle">
            {{ rosterStatuses[person.status] ?? person.status }}
          </UBadge>
        </li>
      </ul>
    </UCard>
    <UCard
      v-if="room.link"
      :class="portalCardClass({ accent: 'blue' })"
      :ui="{ body: 'grid min-w-0 gap-3 p-4' }"
    >
      <h3 class="font-display flex items-center gap-2 font-semibold">
        <UIcon name="i-lucide-video" class="size-4 text-tone" aria-hidden="true" />
        Online-Unterricht
      </h3>
      <p v-if="room.link.company_platform">Der Zugang erfolgt über die Firmenplattform.</p>
      <UButton
        v-else-if="room.meeting"
        :to="room.meeting"
        target="_blank"
        rel="noopener noreferrer"
        external
        color="neutral"
        variant="outline"
        class="justify-self-start rounded-full"
        >Online-Kurs öffnen</UButton
      >
      <p v-else class="text-muted">Kein verwendbarer Kurslink hinterlegt.</p>
      <template
        v-if="!room.academy && room.link.can_edit && room.link.version !== undefined && mayShare(room)"
      >
        <UButton
          v-if="!editing"
          color="neutral"
          variant="outline"
          class="justify-self-start rounded-full"
          @click="editing = true"
          >LMS-Zugang ändern</UButton
        >
        <form
          v-else
          class="grid min-w-0 gap-3"
          @submit.prevent="$emit('change', { kind: 'meeting', url, company })"
        >
          <p class="text-xs text-muted">
            Dieser Link gilt für den LMS-Kursraum. Die Firmenplattform ersetzt auch hinterlegte Zugänge
            einzelner Termine.
          </p>
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            class="justify-self-start rounded-full"
            :aria-pressed="company"
            @click="company = !company"
            >{{ company ? 'Firmenplattform aktiv' : 'Firmenplattform verwenden' }}</UButton
          >
          <label v-if="!company" class="grid min-w-0 gap-1 text-sm">
            <span class="font-medium">LMS-Meeting-URL</span>
            <UInput
              v-model="url"
              autocomplete="off"
              type="url"
              :maxlength="2048"
              placeholder="https://…"
              :spellcheck="false"
              class="w-full"
            />
          </label>
          <div class="flex flex-wrap gap-2">
            <UButton
              type="submit"
              color="primary"
              variant="solid"
              class="rounded-full"
              :disabled="
                company === !!room.link.company_platform && (company || url.trim() === (room.link.url ?? ''))
              "
              >{{ !company && !url.trim() ? 'LMS-Zugang entfernen' : 'LMS-Zugang speichern' }}</UButton
            >
            <UButton
              type="button"
              color="neutral"
              variant="ghost"
              class="rounded-full"
              @click="editing = false"
              >Abbrechen</UButton
            >
          </div>
        </form>
      </template>
    </UCard>
    <UCard
      v-if="room.contact || room.contacts.length"
      :class="portalCardClass({ accent: 'mint' })"
      :ui="{ body: 'grid min-w-0 gap-3 p-4' }"
    >
      <h3 class="font-display flex items-center gap-2 font-semibold">
        <UIcon name="i-lucide-contact-round" class="size-4 text-tone" aria-hidden="true" />
        Kontakt
      </h3>
      <div v-if="room.contact" class="space-y-0.5 wrap-anywhere">
        <p class="font-medium">{{ room.contact.name }}</p>
        <p v-if="room.contact.email" class="text-muted">{{ room.contact.email }}</p>
        <p v-if="room.contact.phone" class="text-muted">{{ room.contact.phone }}</p>
      </div>
      <template v-if="room.access.manager && room.settingsVersion !== undefined && room.contacts.length">
        <USelect
          :model-value="toSelectValue(contact)"
          :items="contactItems"
          aria-label="Kurskontakt"
          class="w-full"
          @update:model-value="contact = fromSelectValue($event)"
        />
        <UButton
          color="neutral"
          variant="outline"
          class="justify-self-start rounded-full"
          :disabled="contact === (room.selectedContact ?? '')"
          @click="$emit('change', { kind: 'contact', id: contact })"
          >Kontakt übernehmen</UButton
        >
      </template>
    </UCard>
    <UCard
      v-if="room.access.manager || room.preparation.length"
      :class="portalCardClass({ accent: 'peach' })"
      :ui="{ body: 'grid min-w-0 gap-3 p-4' }"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h3 class="font-display flex items-center gap-2 font-semibold">
          <UIcon name="i-lucide-list-checks" class="size-4 text-tone" aria-hidden="true" />
          Vorbereitung
        </h3>
        <UBadge
          :color="
            room.preparation.length && room.preparation.every((row) => row.done) ? 'success' : 'neutral'
          "
          variant="subtle"
        >
          {{ room.preparation.filter((row) => row.done).length }} / {{ room.preparation.length }} erledigt
        </UBadge>
      </div>
      <ul class="divide-y divide-hairline/80">
        <li v-for="row in room.preparation" :key="row.id" class="grid gap-1 py-2">
          <UButton
            v-if="room.access.staff && row.version !== undefined"
            color="neutral"
            variant="outline"
            class="min-w-0 justify-start rounded-full whitespace-normal text-left wrap-anywhere"
            :aria-pressed="row.done"
            @click="$emit('change', { kind: 'toggle', id: row.id })"
            >{{ row.done ? 'Erledigt' : 'Offen' }} · {{ row.label }}</UButton
          >
          <span v-else class="flex flex-wrap items-center gap-2 wrap-anywhere">
            <UBadge :color="row.done ? 'success' : 'neutral'" variant="subtle">{{
              row.done ? 'Erledigt' : 'Offen'
            }}</UBadge>
            <span>{{ row.label }}</span>
          </span>
          <p v-if="row.client_visible && room.access.staff" class="text-xs text-muted">
            Für die Firma sichtbar
          </p>
        </li>
      </ul>
      <form
        v-if="room.access.manager"
        class="grid gap-2"
        @submit.prevent="$emit('change', { kind: 'task', label, visible })"
      >
        <label class="grid gap-1 text-sm">
          <span class="font-medium">Neue Aufgabe</span>
          <UInput v-model="label" required :maxlength="300" class="w-full" />
        </label>
        <div class="flex flex-wrap gap-2">
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :aria-pressed="visible"
            @click="visible = !visible"
            >{{ visible ? 'Für die Firma sichtbar' : 'Nur für das Team' }}</UButton
          >
          <UButton
            type="submit"
            color="primary"
            variant="solid"
            class="rounded-full"
            :disabled="!label.trim()"
            >Aufgabe hinzufügen</UButton
          >
        </div>
      </form>
    </UCard>
    <UCard
      v-if="room.sessions.length"
      :class="portalCardClass({ accent: 'yellow' })"
      :ui="{ body: 'grid min-w-0 gap-3 p-4' }"
    >
      <h3 class="font-display flex items-center gap-2 font-semibold">
        <UIcon name="i-lucide-calendar-check-2" class="size-4 text-tone" aria-hidden="true" />
        Meine Teilnahme
      </h3>
      <ol class="divide-y divide-hairline/80">
        <li v-for="slot in room.sessions" :key="slot.id" class="grid gap-2 py-2.5">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <p class="font-medium">{{ courseTime(slot.starts_at, zone) }}</p>
            <UBadge :color="statusColor(slot.personal_register_status || slot.attendance)" variant="subtle">
              {{ statuses[slot.personal_register_status || slot.attendance || ''] ?? 'Keine Meldung' }}
            </UBadge>
          </div>
          <template v-if="!room.academy && slot.can_check_in && !slot.attendance">
            <UButton
              v-if="checkIn !== slot.id"
              color="neutral"
              variant="outline"
              size="sm"
              class="justify-self-start rounded-full"
              @click="checkIn = slot.id"
              >Anwesenheit melden</UButton
            >
            <div v-else class="flex flex-wrap gap-2">
              <UButton
                size="sm"
                color="primary"
                variant="solid"
                class="rounded-full"
                @click="$emit('change', { kind: 'attendance', id: slot.id })"
                >Ich bin anwesend</UButton
              >
              <UButton size="sm" color="neutral" variant="ghost" class="rounded-full" @click="checkIn = ''"
                >Abbrechen</UButton
              >
            </div>
          </template>
        </li>
      </ol>
    </UCard>
    <UAlert
      v-if="room.completion"
      color="success"
      variant="subtle"
      role="status"
      icon="i-lucide-circle-check"
      :description="`Kurs abgeschlossen · ${courseTime(room.completion.created_at, zone)}`"
    />
    <PortalDisclosure v-if="room.notebook" trigger-class="font-semibold" label="Mein Notizbuch">
      <template #icon>
        <UIcon name="i-lucide-notebook-pen" class="size-4 text-primary" aria-hidden="true" />
      </template>
      <form class="grid gap-2" @submit.prevent="$emit('change', { kind: 'notebook', body })">
        <label class="grid gap-1 text-sm">
          <span class="font-medium">Persönliche Kursnotizen</span>
          <UTextarea v-model="body" :maxlength="12000" :rows="6" class="w-full" />
        </label>
        <UButton
          type="submit"
          color="primary"
          variant="solid"
          class="justify-self-start rounded-full"
          :disabled="room.notebook.body === body"
        >
          Notizen speichern
        </UButton>
      </form>
    </PortalDisclosure>
    <PortalDisclosure v-if="room.feedback !== undefined" trigger-class="font-semibold" label="Kursfeedback">
      <template #icon>
        <UIcon name="i-lucide-star" class="size-4 text-primary" aria-hidden="true" />
      </template>
      <form
        class="grid gap-2"
        @submit.prevent="$emit('change', { kind: 'feedback', rating: Number(rating), comment })"
      >
        <label class="grid gap-1 text-sm">
          <span class="font-medium">Kurs bewerten</span>
          <USelect
            :model-value="toSelectValue(rating)"
            :items="ratingItems"
            required
            class="w-full"
            @update:model-value="rating = fromSelectValue($event)"
          />
        </label>
        <label class="grid gap-1 text-sm">
          <span class="font-medium">Kommentar</span>
          <UTextarea v-model="comment" :maxlength="2000" class="w-full" />
        </label>
        <UButton
          type="submit"
          color="primary"
          variant="solid"
          class="justify-self-start rounded-full"
          :disabled="!rating"
          >Feedback speichern</UButton
        >
      </form>
    </PortalDisclosure>
    <PortalDisclosure v-if="room.summary" trigger-class="font-semibold">
      <template #icon>
        <UIcon name="i-lucide-message-square-text" class="size-4 text-primary" aria-hidden="true" />
      </template>
      <template #summary>Rückmeldungen ({{ room.summary.count }})</template>
      <p v-if="room.summary.average !== null">Durchschnitt {{ room.summary.average }} von 5</p>
      <p
        v-for="(text, index) in room.summary.comments"
        :key="index"
        class="mt-2 wrap-anywhere whitespace-pre-wrap"
      >
        {{ text }}
      </p>
    </PortalDisclosure>
    <UAlert
      v-if="!hasRoomContent(room)"
      color="neutral"
      variant="subtle"
      role="status"
      description="Keine Unterrichtsinformationen freigegeben."
    />
  </fieldset>
</template>
