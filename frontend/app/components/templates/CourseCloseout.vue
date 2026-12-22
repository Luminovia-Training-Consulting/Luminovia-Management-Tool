<script setup lang="ts">
import { ref, shallowRef, onScopeDispose } from 'vue'
import { dateTime } from '../../../shared/courses/dates'
import type { RequestContext } from '~/lib/scoped-rpc'
import {
  reviewCourse,
  closeCourse,
  kindLabels,
  outstanding,
  states,
  type Review,
  type Kind,
} from '~/lib/closeout'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
const props = defineProps<{ ctx: RequestContext; run: string; zone: string }>()
const controller = new AbortController()
onScopeDispose(() => controller.abort())
const ctx = { ...props.ctx, signal: AbortSignal.any([controller.signal, props.ctx.signal]) }
const review = shallowRef<Review>(),
  busy = ref(false),
  error = ref(false),
  approved = ref(false)
const choices = ref<Partial<Record<Kind, string>>>({})
async function load(confirm = false) {
  if (busy.value) return
  busy.value = true
  error.value = false
  try {
    if (confirm) {
      if (!review.value || !approved.value) return
      review.value = await closeCourse(ctx, props.run, review.value, choices.value)
    } else review.value = await reviewCourse(ctx, props.run)
    choices.value = {}
    approved.value = false
  } catch {
    review.value = undefined
    error.value = true
  } finally {
    busy.value = false
  }
}
</script>
<template>
  <Card id="course-closeout" accent="peach" class="grid gap-3 rounded-2xl p-4 text-sm">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h2 class="font-display font-semibold">Kursabschluss</h2>
      <Button variant="outline" shape="pill" :disabled="busy" @click="load()">Stand prüfen</Button>
    </div>
    <Alert v-if="error" tone="destructive">
      Kursstand nicht bestätigt. Bitte vor einem weiteren Versuch erneut prüfen.
    </Alert>
    <template v-if="review">
      <Alert v-if="review.confirmed_at" tone="success">
        Abschluss bestätigt am {{ dateTime(review.confirmed_at, 'de', zone) }}
      </Alert>
      <p v-if="!review.items.length">Keine offenen Nachweise.</p>
      <template v-for="(title, kind) in kindLabels" :key="kind">
        <div
          v-if="review.followups[kind] || outstanding(review).includes(kind)"
          class="grid gap-2 border-t border-hairline/80 pt-3"
        >
          <strong>{{ title }}</strong>
          <NuxtLink
            v-if="review.followups[kind]"
            class="underline"
            :to="{ path: '/workbench', query: { task: review.followups[kind].task_id } }"
            >{{ review.followups[kind].name }} · {{ states[review.followups[kind].state] }}</NuxtLink
          >
          <ul class="max-h-44 overflow-auto">
            <li v-for="(item, index) in review.items.filter((i) => i.kind === kind)" :key="index">
              {{ item.person }} {{ item.session_start ? dateTime(item.session_start, 'de', zone) : '' }}
            </li>
          </ul>
          <label
            v-if="review.can_close && !review.confirmed_at && outstanding(review).includes(kind)"
            class="grid gap-1 text-sm"
          >
            <span class="font-medium">Zuständig für {{ title }}</span>
            <Select v-model="choices[kind]" :disabled="busy" @update:model-value="approved = false">
              <option value="">Bitte auswählen</option>
              <option v-for="person in review.staff" :key="person.id" :value="person.id">
                {{ person.name }}
              </option>
            </Select>
          </label>
        </div></template
      >
      <template v-if="review.can_close && !review.confirmed_at">
        <Checkbox v-model="approved" :disabled="busy"
          >Ich habe den Stand geprüft und möchte den Kurs abschließen. Für offene Nachweise werden Aufgaben
          angelegt.</Checkbox
        >
        <Button
          shape="pill"
          class="justify-self-start"
          :disabled="!approved || busy || outstanding(review).some((k) => !choices[k])"
          @click="load(true)"
          >Kursabschluss bestätigen</Button
        >
      </template>
    </template>
  </Card>
</template>
