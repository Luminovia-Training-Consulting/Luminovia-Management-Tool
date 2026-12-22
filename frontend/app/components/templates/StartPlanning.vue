<script setup lang="ts">
import { shallowRef, ref, onScopeDispose } from 'vue'
import { dateTime } from '../../../shared/courses/dates'
import type { AdminContext } from '~/lib/admin'
import { courseStarts, setStart, type StartPlan } from '~/lib/control'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import Select from '~/components/ui/Select.vue'
const props = defineProps<{ ctx: AdminContext }>()
const controller = new AbortController()
onScopeDispose(() => controller.abort())
const ctx = { ...props.ctx, signal: AbortSignal.any([controller.signal, props.ctx.signal]) }
const plan = shallowRef<StartPlan>()
const busy = ref(false),
  error = ref(false),
  run = ref(''),
  owner = ref(''),
  backup = ref('')
const statuses = {
  ready: 'Startklar',
  pending: 'In Vorbereitung',
  overdue: 'Überfällig',
  unscheduled: 'Ohne Termin',
}
const checks = {
  lecturer: 'Lehrkraft',
  agreement: 'Vertrag',
  qualification: 'Qualifikation',
  materials: 'Material',
  delivery: 'Durchführung',
  customer: 'Kunde',
  contact: 'Kontakt',
  sessions: 'Termine',
  instructions: 'Hinweise',
  access: 'Zugang',
  teaching_outline: 'Ablaufplan',
  exam: 'Prüfung',
  tasks: 'Aufgaben',
}
function edit(course: StartPlan['items'][number]) {
  run.value = course.id
  owner.value = course.responsible_id ?? ''
  backup.value = course.backup_id ?? ''
}
async function load(save = false) {
  if (busy.value) return
  busy.value = true
  error.value = false
  try {
    if (save && plan.value) await setStart(ctx, plan.value, run.value, owner.value, backup.value)
    run.value = ''
    plan.value = await courseStarts(ctx)
  } catch {
    error.value = true
  } finally {
    busy.value = false
  }
}
void load()
</script>
<template>
  <Card id="course-starts" accent="peach" class="grid gap-3 rounded-2xl p-4 text-sm">
    <h2 class="font-display font-semibold">Kursstart und Zuständigkeiten</h2>
    <p class="text-xs text-muted-foreground">
      Standardmäßig übernimmt das Management-Team die Kursbereitschaft gemeinsam. Eine einzelne Zuordnung ist
      optional.
    </p>
    <AsyncState v-if="error" state="unavailable" @retry="load()" />
    <AsyncState v-else-if="!plan" state="loading" />
    <p v-else-if="!plan.items.length">Keine anstehenden Kursstarts.</p>
    <template v-else>
      <div v-for="course in plan.items" :key="course.id" class="grid gap-2 border-t border-hairline/80 pt-3">
        <div class="flex flex-wrap justify-between gap-2">
          <NuxtLink class="font-medium underline" :to="{ path: '/courses', query: { run: course.id } }">{{
            course.title
          }}</NuxtLink><span
            >{{ statuses[course.status] }}
            {{ course.starts_at ? ' · ' + dateTime(course.starts_at, 'de', course.time_zone) : '' }}</span
          >
        </div>
        <p>
          {{ course.responsible ?? 'Management (Team)' }}
          {{ course.backup ? ' · Vertretung ' + course.backup : '' }}
          {{ course.deadline ? ' · Frist ' + dateTime(course.deadline, 'de', course.time_zone) : '' }}
        </p>
        <p v-if="course.missing.length">
          Offen · {{ course.missing.map((item) => checks[item]).join(', ') }}
        </p>
        <Disclosure
          v-if="plan.can_manage"
          label="Optionale Einzelzuständigkeit"
          trigger-class="text-xs text-muted-foreground"
          content-class="pt-2"
        >
          <Button
            v-if="run !== course.id"
            class="justify-self-start"
            variant="outline"
            size="sm"
            shape="pill"
            :disabled="busy"
            @click="edit(course)"
            >Zuständigkeit ändern</Button
          >
          <form v-else class="flex flex-wrap items-end gap-2" @submit.prevent="load(true)">
            <label
              >Verantwortlich<Select v-model="owner" required
                ><option value="">Bitte auswählen</option>
                <option v-for="person in plan.staff" :key="person.id" :value="person.id">
                  {{ person.name }}
                </option></Select
              ></label
            >
            <label
              >Vertretung<Select v-model="backup"
                ><option value="">Keine</option>
                <option
                  v-for="person in plan.staff"
                  :key="person.id"
                  :value="person.id"
                  :disabled="owner === person.id"
                >
                  {{ person.name }}
                </option></Select
              ></label
            >
            <Button type="submit" shape="pill" :disabled="busy || !owner || owner === backup"
              >Speichern</Button
            >
            <Button variant="ghost" shape="pill" :disabled="busy" @click="run = ''">Abbrechen</Button>
          </form>
        </Disclosure>
      </div>
    </template>
  </Card>
</template>
