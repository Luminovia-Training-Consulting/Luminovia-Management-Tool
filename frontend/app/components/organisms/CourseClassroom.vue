<script setup lang="ts">
import {
  CalendarCheck2,
  CheckCircle2,
  ContactRound,
  ListChecks,
  MessageSquareText,
  MessagesSquare,
  NotebookPen,
  Star,
  Users,
  Video,
} from 'lucide-vue-next'
import Disclosure from '~/components/ui/Disclosure.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Card from '~/components/ui/Card.vue'
import { ref, watch } from 'vue'
import { courseTime } from '~/lib/course-library'
import { mayShare, type ClassroomChange, type CourseWorkspace } from '~/lib/course-workspace'
import Select from '~/components/ui/Select.vue'
import Input from '~/components/ui/Input.vue'
import Textarea from '~/components/ui/Textarea.vue'
import Button from '~/components/ui/Button.vue'
const props = defineProps<{ room: CourseWorkspace; zone: string | null; busy: boolean; locked: boolean }>()
defineEmits<{ change: [action: ClassroomChange] }>()
const editing = ref(false)
const url = ref(props.room.link?.url ?? '')
const company = ref(!!props.room.link?.company_platform)
const contact = ref(props.room.selectedContact ?? '')
const label = ref('')
const visible = ref(false)
const checkIn = ref('')
const body = ref(props.room.notebook?.body ?? '')
const rating = ref(props.room.feedback ? String(props.room.feedback.rating) : '')
const comment = ref(props.room.feedback?.comment ?? '')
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
function statusVariant(value: string | null | undefined) {
  if (value === 'attended' || value === 'present') return 'success'
  if (value === 'absent') return 'destructive'
  if (value === 'excused') return 'warning'
  if (value === 'reported') return 'info'
  return 'secondary'
}
</script>
<template>
  <Alert v-if="!room.lms" tone="info">
    Das LMS ist für diesen Kurs deaktiviert. Reguläre Kursdateien findest du unter Materialien.
  </Alert>
  <fieldset v-else class="grid min-w-0 gap-4 text-sm" :disabled="busy || locked">
    <Card
      accent="mint"
      surface="hero"
      class="flex min-w-0 flex-wrap items-center justify-between gap-3 rounded-2xl p-4 sm:p-5"
    >
      <div class="grid min-w-0 gap-1">
        <p class="text-xs font-semibold uppercase tracking-wide text-tone">Kursraum</p>
        <h3 class="font-display text-lg font-semibold tracking-tight wrap-anywhere">
          {{ room.title || 'Aktiver Unterrichtsraum' }}
        </h3>
        <div class="flex flex-wrap items-center gap-2 pt-0.5">
          <Badge variant="success">LMS aktiv</Badge>
          <Badge v-if="zone" variant="neutral">{{ zone }}</Badge>
          <Badge v-if="room.roster?.length" variant="secondary" class="tabular-nums">
            {{ room.roster.length }} Teilnehmende
          </Badge>
        </div>
      </div>
      <div class="flex flex-wrap gap-2">
        <Button v-if="!room.academy" as-child variant="tinted" shape="pill" size="sm">
          <NuxtLink to="/chat">
            <MessagesSquare class="size-4" aria-hidden="true" />
            Kurschat öffnen
          </NuxtLink>
        </Button>
        <Button v-if="room.meeting" as-child variant="outline" shape="pill" size="sm">
          <a :href="room.meeting" target="_blank" rel="noopener noreferrer">
            <Video class="size-4" aria-hidden="true" />
            Online-Kurs
          </a>
        </Button>
      </div>
    </Card>
    <Card v-if="room.roster?.length" accent="lilac" class="grid min-w-0 gap-3 rounded-2xl p-4">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h3 class="font-display flex items-center gap-2 font-semibold">
          <Users class="size-4 text-tone" aria-hidden="true" />
          Teilnehmende
        </h3>
        <Badge variant="secondary" class="tabular-nums">{{ room.roster.length }}</Badge>
      </div>
      <ul class="divide-y divide-hairline/80">
        <li
          v-for="person in room.roster"
          :key="person.user_id"
          class="flex flex-wrap items-center justify-between gap-2 py-2"
        >
          <span class="font-medium wrap-anywhere">{{ person.name }}</span>
          <Badge :variant="person.status === 'completed' ? 'success' : 'secondary'">
            {{ rosterStatuses[person.status] ?? person.status }}
          </Badge>
        </li>
      </ul>
    </Card>
    <Card v-if="room.link" accent="blue" class="grid min-w-0 gap-3 rounded-2xl p-4">
      <h3 class="font-display flex items-center gap-2 font-semibold">
        <Video class="size-4 text-tone" aria-hidden="true" />
        Online-Unterricht
      </h3>
      <p v-if="room.link.company_platform">Der Zugang erfolgt über die Firmenplattform.</p>
      <Button v-else-if="room.meeting" as-child variant="outline" shape="pill" class="justify-self-start"
        ><a :href="room.meeting" target="_blank" rel="noopener noreferrer">Online-Kurs öffnen</a></Button
      >
      <p v-else class="text-muted-foreground">Kein verwendbarer Kurslink hinterlegt.</p>
      <template
        v-if="!room.academy && room.link.can_edit && room.link.version !== undefined && mayShare(room)"
      >
        <Button
          v-if="!editing"
          variant="outline"
          shape="pill"
          class="justify-self-start"
          @click="editing = true"
          >LMS-Zugang ändern</Button
        >
        <form
          v-else
          class="grid min-w-0 gap-3"
          @submit.prevent="$emit('change', { kind: 'meeting', url, company })"
        >
          <p class="text-xs text-muted-foreground">
            Dieser Link gilt für den LMS-Kursraum. Die Firmenplattform ersetzt auch hinterlegte Zugänge
            einzelner Termine.
          </p>
          <Button
            variant="outline"
            shape="pill"
            class="justify-self-start"
            :aria-pressed="company"
            @click="company = !company"
            >{{ company ? 'Firmenplattform aktiv' : 'Firmenplattform verwenden' }}</Button
          >
          <label v-if="!company" class="grid min-w-0 gap-1 text-sm">
            <span class="font-medium">LMS-Meeting-URL</span>
            <Input
              v-model="url"
              autocomplete="off"
              type="url"
              maxlength="2048"
              placeholder="https://…"
              :spellcheck="false"
            />
          </label>
          <div class="flex flex-wrap gap-2">
            <Button
              type="submit"
              shape="pill"
              :disabled="
                company === !!room.link.company_platform && (company || url.trim() === (room.link.url ?? ''))
              "
              >{{ !company && !url.trim() ? 'LMS-Zugang entfernen' : 'LMS-Zugang speichern' }}</Button
            >
            <Button variant="ghost" shape="pill" @click="editing = false">Abbrechen</Button>
          </div>
        </form>
      </template>
    </Card>
    <Card
      v-if="room.contact || room.contacts.length"
      accent="mint"
      class="grid min-w-0 gap-3 rounded-2xl p-4"
    >
      <h3 class="font-display flex items-center gap-2 font-semibold">
        <ContactRound class="size-4 text-tone" aria-hidden="true" />
        Kontakt
      </h3>
      <div v-if="room.contact" class="space-y-0.5 wrap-anywhere">
        <p class="font-medium">{{ room.contact.name }}</p>
        <p v-if="room.contact.email" class="text-muted-foreground">{{ room.contact.email }}</p>
        <p v-if="room.contact.phone" class="text-muted-foreground">{{ room.contact.phone }}</p>
      </div>
      <template v-if="room.access.manager && room.settingsVersion !== undefined && room.contacts.length">
        <Select v-model="contact" aria-label="Kurskontakt"
          ><option value="">Firmenstandard</option>
          <option v-for="row in room.contacts" :key="row.id" :value="row.id">{{ row.name }}</option></Select
        >
        <Button
          variant="outline"
          shape="pill"
          class="justify-self-start"
          :disabled="contact === (room.selectedContact ?? '')"
          @click="$emit('change', { kind: 'contact', id: contact })"
          >Kontakt übernehmen</Button
        >
      </template>
    </Card>
    <Card
      v-if="room.access.manager || room.preparation.length"
      accent="peach"
      class="grid min-w-0 gap-3 rounded-2xl p-4"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h3 class="font-display flex items-center gap-2 font-semibold">
          <ListChecks class="size-4 text-tone" aria-hidden="true" />
          Vorbereitung
        </h3>
        <Badge
          :variant="
            room.preparation.length && room.preparation.every((row) => row.done) ? 'success' : 'secondary'
          "
        >
          {{ room.preparation.filter((row) => row.done).length }} / {{ room.preparation.length }} erledigt
        </Badge>
      </div>
      <ul class="divide-y divide-hairline/80">
        <li v-for="row in room.preparation" :key="row.id" class="grid gap-1 py-2">
          <Button
            v-if="room.access.staff && row.version !== undefined"
            variant="outline"
            shape="pill"
            class="min-w-0 justify-start whitespace-normal text-left wrap-anywhere"
            :aria-pressed="row.done"
            @click="$emit('change', { kind: 'toggle', id: row.id })"
            >{{ row.done ? 'Erledigt' : 'Offen' }} · {{ row.label }}</Button
          >
          <span v-else class="flex flex-wrap items-center gap-2 wrap-anywhere">
            <Badge :variant="row.done ? 'success' : 'secondary'">{{ row.done ? 'Erledigt' : 'Offen' }}</Badge>
            <span>{{ row.label }}</span>
          </span>
          <p v-if="row.client_visible && room.access.staff" class="text-xs text-muted-foreground">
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
          <Input v-model="label" required maxlength="300" />
        </label>
        <div class="flex flex-wrap gap-2">
          <Button variant="outline" shape="pill" :aria-pressed="visible" @click="visible = !visible">{{
            visible ? 'Für die Firma sichtbar' : 'Nur für das Team'
          }}</Button>
          <Button type="submit" shape="pill" :disabled="!label.trim()">Aufgabe hinzufügen</Button>
        </div>
      </form>
    </Card>
    <Card v-if="room.sessions.length" accent="yellow" class="grid min-w-0 gap-3 rounded-2xl p-4">
      <h3 class="font-display flex items-center gap-2 font-semibold">
        <CalendarCheck2 class="size-4 text-tone" aria-hidden="true" />
        Meine Teilnahme
      </h3>
      <ol class="divide-y divide-hairline/80">
        <li v-for="slot in room.sessions" :key="slot.id" class="grid gap-2 py-2.5">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <p class="font-medium">{{ courseTime(slot.starts_at, zone) }}</p>
            <Badge :variant="statusVariant(slot.personal_register_status || slot.attendance)">
              {{ statuses[slot.personal_register_status || slot.attendance || ''] ?? 'Keine Meldung' }}
            </Badge>
          </div>
          <template v-if="!room.academy && slot.can_check_in && !slot.attendance">
            <Button
              v-if="checkIn !== slot.id"
              variant="outline"
              size="sm"
              shape="pill"
              class="justify-self-start"
              @click="checkIn = slot.id"
              >Anwesenheit melden</Button
            >
            <div v-else class="flex flex-wrap gap-2">
              <Button size="sm" shape="pill" @click="$emit('change', { kind: 'attendance', id: slot.id })"
                >Ich bin anwesend</Button
              >
              <Button size="sm" variant="ghost" shape="pill" @click="checkIn = ''">Abbrechen</Button>
            </div>
          </template>
        </li>
      </ol>
    </Card>
    <Alert v-if="room.completion" tone="success" class="flex items-center gap-2">
      <CheckCircle2 class="size-4 shrink-0" aria-hidden="true" />
      <span>Kurs abgeschlossen · {{ courseTime(room.completion.created_at, zone) }}</span>
    </Alert>
    <Disclosure v-if="room.notebook" trigger-class="font-semibold" label="Mein Notizbuch">
      <template #icon><NotebookPen class="size-4 text-primary" aria-hidden="true" /></template>
      <form class="grid gap-2" @submit.prevent="$emit('change', { kind: 'notebook', body })">
        <label class="grid gap-1 text-sm">
          <span class="font-medium">Persönliche Kursnotizen</span>
          <Textarea v-model="body" maxlength="12000" rows="6" />
        </label>
        <Button type="submit" shape="pill" class="justify-self-start" :disabled="room.notebook.body === body">
          Notizen speichern
        </Button>
      </form>
    </Disclosure>
    <Disclosure v-if="room.feedback !== undefined" trigger-class="font-semibold" label="Kursfeedback">
      <template #icon><Star class="size-4 text-primary" aria-hidden="true" /></template>
      <form
        class="grid gap-2"
        @submit.prevent="$emit('change', { kind: 'feedback', rating: Number(rating), comment })"
      >
        <label class="grid gap-1 text-sm">
          <span class="font-medium">Kurs bewerten</span>
          <Select required v-model="rating">
            <option value="">Bitte wählen</option>
            <option v-for="n in 5" :key="n" :value="String(n)">{{ n }} von 5</option>
          </Select>
        </label>
        <label class="grid gap-1 text-sm">
          <span class="font-medium">Kommentar</span>
          <Textarea v-model="comment" maxlength="2000" />
        </label>
        <Button type="submit" shape="pill" class="justify-self-start" :disabled="!rating"
          >Feedback speichern</Button
        >
      </form>
    </Disclosure>
    <Disclosure v-if="room.summary" trigger-class="font-semibold">
      <template #icon><MessageSquareText class="size-4 text-primary" aria-hidden="true" /></template>
      <template #summary>Rückmeldungen ({{ room.summary.count }})</template>
      <p v-if="room.summary.average !== null">Durchschnitt {{ room.summary.average }} von 5</p>
      <p
        v-for="(text, index) in room.summary.comments"
        :key="index"
        class="mt-2 wrap-anywhere whitespace-pre-wrap"
      >
        {{ text }}
      </p>
    </Disclosure>
    <Alert
      v-if="
        !room.registerSessions.length &&
        !room.notebook &&
        !room.summary &&
        !room.completion &&
        room.feedback === undefined &&
        !room.link &&
        !room.contact &&
        !room.contacts.length &&
        !room.access.manager &&
        !room.preparation.length &&
        !room.sessions.length
      "
      tone="default"
    >
      Keine Unterrichtsinformationen freigegeben.
    </Alert>
  </fieldset>
</template>
