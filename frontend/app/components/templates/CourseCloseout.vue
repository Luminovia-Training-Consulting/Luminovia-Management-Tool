<script setup lang="ts">
import { computed, ref, shallowRef, onScopeDispose } from 'vue'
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
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import { abortSignalAny } from '~/lib/abort-signal'
const props = defineProps<{ ctx: RequestContext; run: string; zone: string }>()
const controller = new AbortController()
onScopeDispose(() => controller.abort())
const ctx = { ...props.ctx, signal: abortSignalAny([controller.signal, props.ctx.signal]) }
const review = shallowRef<Review>(),
  busy = ref(false),
  error = ref(false),
  approved = ref(false)
const choices = ref<Partial<Record<Kind, string>>>({})
const staffItems = computed(() => [
  selectItem('Bitte auswählen', ''),
  ...(review.value?.staff ?? []).map((person) => selectItem(person.name, person.id)),
])
function setChoice(kind: Kind, value: unknown) {
  const next = fromSelectValue(value)
  choices.value = { ...choices.value, [kind]: next || undefined }
  approved.value = false
}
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
  <UCard
    id="course-closeout"
    :class="portalCardClass({ accent: 'peach' })"
    :ui="{ body: 'grid gap-3 p-4 text-sm' }"
  >
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h2 class="font-display font-semibold">Kursabschluss</h2>
      <UButton color="neutral" variant="outline" class="rounded-full" :disabled="busy" @click="load()"
        >Stand prüfen</UButton
      >
    </div>
    <UAlert
      v-if="error"
      color="error"
      variant="subtle"
      role="alert"
      description="Kursstand nicht bestätigt. Bitte vor einem weiteren Versuch erneut prüfen."
    />
    <template v-if="review">
      <UAlert
        v-if="review.confirmed_at"
        color="success"
        variant="subtle"
        role="status"
        :description="`Abschluss bestätigt am ${dateTime(review.confirmed_at, 'de', zone)}`"
      />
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
            <USelect
              :model-value="toSelectValue(choices[kind])"
              :items="staffItems"
              :disabled="busy"
              @update:model-value="setChoice(kind, $event)"
            />
          </label></div
      ></template>
      <template v-if="review.can_close && !review.confirmed_at">
        <UCheckbox
          v-model="approved"
          :disabled="busy"
          label="Ich habe den Stand geprüft und möchte den Kurs abschließen. Für offene Nachweise werden Aufgaben angelegt."
        />
        <UButton
          class="justify-self-start rounded-full"
          :disabled="!approved || busy || outstanding(review).some((k) => !choices[k])"
          @click="load(true)"
          >Kursabschluss bestätigen</UButton
        >
      </template>
    </template>
  </UCard>
</template>
