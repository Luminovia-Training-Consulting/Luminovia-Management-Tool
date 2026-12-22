<script setup lang="ts">
import { CalendarCheck2, CheckCircle2, ContactRound, ListChecks, Video } from 'lucide-vue-next'
import Disclosure from '~/components/ui/Disclosure.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Card from '~/components/ui/Card.vue'
import { ref } from 'vue'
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
const statuses: Record<string, string> = {
  reported: 'Gemeldet',
  attended: 'Anwesend',
  present: 'Anwesend',
  absent: 'Abwesend',
  excused: 'Entschuldigt',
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
    <Card v-if="room.link" class="grid min-w-0 gap-3 p-4">
      <h3 class="flex items-center gap-2 font-semibold">
        <Video class="size-4 text-primary" aria-hidden="true" />
        Online-Unterricht
      </h3>
      <p v-if="room.link.company_platform">Der Zugang erfolgt über die Firmenplattform.</p>
      <Button v-else-if="room.meeting" as-child variant="outline" class="justify-self-start"
        ><a :href="room.meeting" target="_blank" rel="noopener noreferrer">Online-Kurs öffnen</a></Button
      >
      <p v-else class="text-muted-foreground">Kein verwendbarer Kurslink hinterlegt.</p>
      <template
        v-if="!room.academy && room.link.can_edit && room.link.version !== undefined && mayShare(room)"
      >
        <Button v-if="!editing" variant="outline" class="justify-self-start" @click="editing = true"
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
          <Button variant="outline" :aria-pressed="company" @click="company = !company">{{
            company ? 'Firmenplattform aktiv' : 'Firmenplattform verwenden'
          }}</Button>
          <label v-if="!company" class="grid min-w-0 gap-1"
            >LMS-Meeting-URL<Input
              v-model="url"
              autocomplete="off"
              type="url"
              maxlength="2048"
              placeholder="https://…"
              :spellcheck="false"
          /></label>
          <Button
            type="submit"
            :disabled="
              company === !!room.link.company_platform && (company || url.trim() === (room.link.url ?? ''))
            "
            >{{ !company && !url.trim() ? 'LMS-Zugang entfernen' : 'LMS-Zugang speichern' }}</Button
          >
          <Button variant="ghost" @click="editing = false">Abbrechen</Button>
        </form>
      </template>
    </Card>
    <Card v-if="room.contact || room.contacts.length" class="grid min-w-0 gap-3 p-4">
      <h3 class="flex items-center gap-2 font-semibold">
        <ContactRound class="size-4 text-primary" aria-hidden="true" />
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
          class="justify-self-start"
          :disabled="contact === (room.selectedContact ?? '')"
          @click="$emit('change', { kind: 'contact', id: contact })"
          >Kontakt übernehmen</Button
        >
      </template>
    </Card>
    <Card v-if="room.access.manager || room.preparation.length" class="grid min-w-0 gap-3 p-4">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h3 class="flex items-center gap-2 font-semibold">
          <ListChecks class="size-4 text-primary" aria-hidden="true" />
          Vorbereitung · {{ room.preparation.filter((row) => row.done).length }} von
          {{ room.preparation.length }}
        </h3>
        <Badge
          :variant="
            room.preparation.length && room.preparation.every((row) => row.done) ? 'success' : 'secondary'
          "
        >
          {{ room.preparation.filter((row) => row.done).length }} / {{ room.preparation.length }} erledigt
        </Badge>
      </div>
      <ul class="divide-y">
        <li v-for="row in room.preparation" :key="row.id" class="grid gap-1 py-2">
          <Button
            v-if="room.access.staff && row.version !== undefined"
            variant="outline"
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
        <label class="grid gap-1">Neue Aufgabe<Input v-model="label" required maxlength="300" /></label>
        <Button variant="outline" :aria-pressed="visible" @click="visible = !visible">{{
          visible ? 'Für die Firma sichtbar' : 'Nur für das Team'
        }}</Button>
        <Button type="submit" :disabled="!label.trim()">Aufgabe hinzufügen</Button>
      </form>
    </Card>
    <Card v-if="room.sessions.length" class="grid min-w-0 gap-3 p-4">
      <h3 class="flex items-center gap-2 font-semibold">
        <CalendarCheck2 class="size-4 text-primary" aria-hidden="true" />
        Meine Teilnahme
      </h3>
      <ol class="divide-y">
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
              class="justify-self-start"
              @click="checkIn = slot.id"
              >Anwesenheit melden</Button
            >
            <div v-else class="flex flex-wrap gap-2">
              <Button size="sm" @click="$emit('change', { kind: 'attendance', id: slot.id })"
                >Ich bin anwesend</Button
              >
              <Button size="sm" variant="ghost" @click="checkIn = ''">Abbrechen</Button>
            </div>
          </template>
        </li>
      </ol>
    </Card>
    <Alert v-if="room.completion" tone="success" class="flex items-center gap-2">
      <CheckCircle2 class="size-4 shrink-0" aria-hidden="true" />
      <span>Kurs abgeschlossen · {{ courseTime(room.completion.created_at, zone) }}</span>
    </Alert>
    <Card v-if="room.notebook" class="min-w-0 p-4">
      <Disclosure trigger-class="font-semibold" label="Mein Notizbuch">
        <form class="mt-3 grid gap-2" @submit.prevent="$emit('change', { kind: 'notebook', body })">
          <label>Persönliche Kursnotizen<Textarea v-model="body" maxlength="12000" rows="6" /></label
          ><Button type="submit" :disabled="room.notebook.body === body">Notizen speichern</Button>
        </form>
      </Disclosure>
    </Card>
    <Card v-if="room.feedback !== undefined" class="min-w-0 p-4">
      <Disclosure trigger-class="font-semibold" label="Kursfeedback">
        <form
          class="mt-3 grid gap-2"
          @submit.prevent="$emit('change', { kind: 'feedback', rating: Number(rating), comment })"
        >
          <label
            >Kurs bewerten<Select required v-model="rating"
              ><option value="">Bitte wählen</option>
              <option v-for="n in 5" :key="n" :value="String(n)">{{ n }} von 5</option></Select
            ></label
          >
          <label>Kommentar<Textarea v-model="comment" maxlength="2000" /></label>
          <Button type="submit" :disabled="!rating">Feedback speichern</Button>
        </form>
      </Disclosure>
    </Card>
    <Card v-if="room.summary" class="min-w-0 p-4">
      <Disclosure trigger-class="font-semibold">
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
    </Card>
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
