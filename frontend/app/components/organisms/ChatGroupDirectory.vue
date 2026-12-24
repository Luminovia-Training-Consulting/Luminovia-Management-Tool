<script setup lang="ts">
import { computed, ref, shallowRef } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import type { ChatGroups, GroupChange } from '~/lib/chat-management'
import { formatDateDe } from '~/lib/format-cache'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'
import type { PickerPage } from '../../../shared/jobs/job-picker'
const props = defineProps<{ data: ChatGroups; busy: boolean; courses?: PickerPage; failed?: boolean }>()
const emit = defineEmits<{ apply: [value: GroupChange]; search: [term: string, more?: boolean] }>()
const course = ref(false),
  job = ref(''),
  search = ref(''),
  term = ref('')
const courseItems = computed<PortalSelectItem[]>(() => [
  selectItem('Bitte wählen', ''),
  ...(props.courses?.items ?? []).map((row) =>
    selectItem(
      `${row.title} · ${row.customer_name}${row.starts_at ? ' ' + formatDateDe(row.starts_at, row.time_zone) : ''}`,
      row.id,
    ),
  ),
])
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
  people = shallowRef<string[]>([]),
  strict = ref(true)
function toggle(id: string) {
  people.value = people.value.includes(id) ? people.value.filter((p) => p !== id) : [...people.value, id]
}
</script>
<template>
  <div class="grid gap-4">
    <section class="space-y-3">
      <h3 class="font-medium">Einladungen</h3>
      <p v-if="!data.inbox.length" class="text-sm text-muted-foreground">Keine offenen Einladungen.</p>
      <article
        v-for="row in data.inbox"
        :key="row.id"
        class="list-row-virtual space-y-2 rounded-lg border p-3 [overflow-wrap:anywhere]"
      >
        <p>{{ row.title }} · {{ row.inviter_name }}</p>
        <div class="flex flex-wrap gap-2">
          <UButton :disabled="busy" @click="$emit('apply', { action: 'respond', id: row.id, accept: true })"
            >Annehmen</UButton
          ><UButton
            color="neutral"
            variant="outline"
            :disabled="busy"
            @click="$emit('apply', { action: 'respond', id: row.id, accept: false })"
            >Ablehnen</UButton
          >
        </div>
      </article>
    </section>
    <form v-if="data.canCreate" @submit.prevent="submit">
      <fieldset :disabled="busy" class="grid min-w-0 gap-3">
        <legend class="mb-2 font-semibold">{{ course ? 'Neuer Kurschat' : 'Neue Themengruppe' }}</legend>
        <UButton
          v-if="data.coursePeople"
          type="button"
          :aria-pressed="course"
          color="neutral"
          variant="outline"
          @click="change"
          >Kursgruppe</UButton
        >
        <template v-if="course">
          <label
            >Auftrag suchen<UInput
              v-model="search"
              class="w-full"
              maxlength="120"
              @keydown.enter.prevent="find"
          /></label>
          <UButton type="button" color="neutral" variant="outline" @click="find">Aufträge suchen</UButton>
          <label
            >Auftrag für den Kurschat<USelect
              :model-value="toSelectValue(job)"
              :items="courseItems"
              value-key="value"
              label-key="label"
              class="w-full"
              required
              @update:model-value="job = fromSelectValue($event)"
          /></label>
          <InfiniteSentinel
            v-if="courses?.has_more && !busy && !failed"
            @visible="emit('search', term, true)"
          />
        </template>
        <label>Gruppenname<UInput v-model="title" class="w-full" required maxlength="120" /></label>
        <UButton
          v-if="!course"
          type="button"
          :aria-pressed="strict"
          color="neutral"
          variant="outline"
          @click="strict = !strict"
          >{{ strict ? 'Nur auf Einladung' : 'Direkte Mitgliedschaft' }}</UButton
        >
        <p>
          {{ !course && strict ? 'Personen einladen' : 'Personen direkt hinzufügen' }} ·
          {{ people.length }}/60
        </p>
        <div class="flex max-h-60 flex-wrap gap-2 overflow-auto">
          <UButton
            v-for="person in course ? data.coursePeople : data.people"
            :key="person.id"
            type="button"
            :aria-pressed="people.includes(person.id)"
            :disabled="people.length >= 60 && !people.includes(person.id)"
            :color="people.includes(person.id) ? 'primary' : 'neutral'"
            :variant="people.includes(person.id) ? 'solid' : 'outline'"
            size="sm"
            class="max-w-full"
            @click="toggle(person.id)"
            ><span class="truncate">{{ person.display_name }}</span></UButton
          >
        </div>
        <UButton type="submit" :disabled="busy || !title.trim() || (course && !job)">{{
          !course && strict && people.length ? 'Gruppe erstellen und einladen' : 'Gruppe erstellen'
        }}</UButton>
      </fieldset>
    </form>
  </div>
</template>
