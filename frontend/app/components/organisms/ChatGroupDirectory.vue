<script setup lang="ts">
import { ref } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import type { ChatGroups, GroupChange } from '~/lib/chat-management'
import type { PickerPage } from '../../../shared/jobs/job-picker'
import Select from '~/components/ui/Select.vue'
import Input from '~/components/ui/Input.vue'
import Button from '~/components/ui/Button.vue'
defineProps<{ data: ChatGroups; busy: boolean; courses?: PickerPage; failed?: boolean }>()
const emit = defineEmits<{ apply: [value: GroupChange]; search: [term: string, more?: boolean] }>()
const course = ref(false),
  job = ref(''),
  search = ref(''),
  term = ref('')
function find() {
  term.value = search.value.trim()
  job.value = ''
  emit('search', term.value)
}
function change() {
  course.value = !course.value
  people.value = []
  search.value = ''
  if (course.value) find()
}
function submit() {
  if (course.value) {
    if (job.value)
      emit('apply', { action: 'course', job: job.value, title: title.value, people: people.value })
  } else emit('apply', { action: 'create', title: title.value, people: people.value, strict: strict.value })
}
const title = ref(''),
  people = ref<string[]>([]),
  strict = ref(true)
function toggle(id: string) {
  people.value = people.value.includes(id) ? people.value.filter((p) => p !== id) : [...people.value, id]
}
</script>
<template>
  <div class="grid gap-4">
    <Button
      v-if="data.lounge"
      variant="outline"
      :disabled="busy"
      @click="$emit('apply', { action: 'lounge' })"
      >Dozierenden-Lounge öffnen</Button
    >
    <section class="space-y-3">
      <h3 class="font-medium">Einladungen</h3>
      <p v-if="!data.inbox.length" class="text-sm text-muted-foreground">Keine offenen Einladungen.</p>
      <article
        v-for="row in data.inbox"
        :key="row.id"
        class="space-y-2 rounded-lg border p-3 [overflow-wrap:anywhere]"
      >
        <p>{{ row.title }} · {{ row.inviter_name }}</p>
        <div class="flex flex-wrap gap-2">
          <Button :disabled="busy" @click="$emit('apply', { action: 'respond', id: row.id, accept: true })"
            >Annehmen</Button
          ><Button
            variant="outline"
            :disabled="busy"
            @click="$emit('apply', { action: 'respond', id: row.id, accept: false })"
            >Ablehnen</Button
          >
        </div>
      </article>
    </section>
    <form v-if="data.canCreate" @submit.prevent="submit">
      <fieldset :disabled="busy" class="grid min-w-0 gap-3">
        <legend class="mb-2 font-semibold">{{ course ? 'Neuer Kurschat' : 'Neue Themengruppe' }}</legend>
        <Button v-if="data.coursePeople" :aria-pressed="course" variant="outline" @click="change"
          >Kursgruppe</Button
        >
        <template v-if="course">
          <label
            >Auftrag suchen<Input v-model="search" maxlength="120" @keydown.enter.prevent="find"
          /></label>
          <Button variant="outline" @click="find">Aufträge suchen</Button>
          <label
            >Auftrag für den Kurschat<Select v-model="job" required
              ><option value="">Bitte wählen</option>
              <option v-for="row in courses?.items" :key="row.id" :value="row.id">
                {{ row.title }} · {{ row.customer_name }}
                {{
                  row.starts_at
                    ? new Date(row.starts_at).toLocaleDateString('de-DE', { timeZone: row.time_zone })
                    : ''
                }}
              </option></Select
            ></label
          >
          <InfiniteSentinel
            v-if="courses?.has_more && !busy && !failed"
            @visible="emit('search', term, true)"
          />
        </template>
        <label>Gruppenname<Input v-model="title" required maxlength="120" /></label>
        <Button v-if="!course" :aria-pressed="strict" variant="outline" @click="strict = !strict">{{
          strict ? 'Nur auf Einladung' : 'Direkte Mitgliedschaft'
        }}</Button>
        <p>
          {{ !course && strict ? 'Personen einladen' : 'Personen direkt hinzufügen' }} ·
          {{ people.length }}/60
        </p>
        <div class="flex max-h-60 flex-wrap gap-2 overflow-auto">
          <Button
            v-for="person in course ? data.coursePeople : data.people"
            :key="person.id"
            :aria-pressed="people.includes(person.id)"
            :disabled="people.length >= 60 && !people.includes(person.id)"
            :variant="people.includes(person.id) ? 'default' : 'outline'"
            size="sm"
            class="max-w-full"
            @click="toggle(person.id)"
            ><span class="truncate">{{ person.display_name }}</span></Button
          >
        </div>
        <Button type="submit" :disabled="busy || !title.trim() || (course && !job)">{{
          !course && strict && people.length ? 'Gruppe erstellen und einladen' : 'Gruppe erstellen'
        }}</Button>
      </fieldset>
    </form>
  </div>
</template>
