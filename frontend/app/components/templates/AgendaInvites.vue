<script setup lang="ts">
import { ref, shallowRef } from 'vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { usePortalAuth } from '~/composables/usePortalAuth'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
import {
  invitations,
  recipients,
  respond,
  invite,
  type Cursor,
  type Invitation,
  type Reply,
} from '~/lib/agenda-tools'
import type { GlobalEvent } from '../../../shared/calendar/publications-schema'
import { courseTime } from '~/lib/course-library'
const props = defineProps<{ event?: GlobalEvent; direct?: string }>()
const { permissions } = usePortalAuth()
const labels = { pending: 'Offen', accepted: 'Zugesagt', tentative: 'Vielleicht', declined: 'Abgesagt' }
const answers = { accepted: 'Zusagen', tentative: 'Vielleicht', declined: 'Absagen' }
const search = ref(''),
  filter = ref('')
const pages = shallowRef<Cursor[]>([])
const { value, status, reload, save, busy, notice, warning } = useCourseQuery(
  () =>
    JSON.stringify([props.event?.id, props.event?.version, search.value, pages.value.at(-1), props.direct]),
  async (ctx) =>
    props.event
      ? {
          kind: 'manage' as const,
          ...(await recipients({ ...ctx, permissions: permissions.value }, props.event, search.value)),
        }
      : { kind: 'own' as const, ...(await invitations(ctx, pages.value.at(-1), props.direct)) },
)
function reply(row: Invitation, answer: Reply) {
  void save((ctx) => respond(ctx, row, answer), 'Antwort gespeichert.')
}
function update(row: { user_code: string; revision: number }, enabled: boolean) {
  const item = props.event
  if (item)
    void save(
      (ctx) => invite({ ...ctx, permissions: permissions.value }, item, row, enabled),
      enabled ? 'Einladung gespeichert.' : 'Einladung zurückgezogen.',
    )
}
</script>
<template>
  <div class="grid gap-3 text-sm">
    <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
    <AsyncState v-if="!value" :state="status" @retry="reload" />
    <fieldset v-else :disabled="busy || !!warning" class="grid min-w-0 gap-4">
      <template v-if="value.kind === 'manage'">
        <form class="grid gap-2" @submit.prevent="search = filter.trim()">
          <label
            >Name oder Benutzercode<Input v-model="filter" required minlength="2" maxlength="100" /></label
          ><Button type="submit" :disabled="filter.trim().length < 2">Person suchen</Button>
        </form>
        <p v-if="search && !value.found.length">Keine weiteren Treffer.</p>
        <div v-for="row in value.found" :key="row.user_code" class="grid gap-2">
          <p>{{ row.name }} · {{ row.user_code }}</p>
          <Button variant="outline" @click="update(row, true)">Einladen</Button>
        </div>
        <h3 class="font-semibold">Einladungsliste · {{ value.roster.length }}</h3>
        <div v-for="row in value.roster" :key="row.user_code" class="grid gap-2 border-t pt-3">
          <p>{{ row.name }} · {{ row.withdrawn ? 'Zurückgezogen' : labels[row.response] }}</p>
          <Button variant="outline" @click="update(row, row.withdrawn)">{{
            row.withdrawn ? 'Erneut einladen' : 'Einladung zurückziehen'
          }}</Button>
        </div>
      </template>
      <template v-else>
        <p v-if="!value.items.length">Keine Einladungen.</p>
        <article v-for="row in value.items" :key="row.event_id" class="grid gap-2 border-b pb-3">
          <h3 class="font-semibold">{{ row.title }}</h3>
          <p>
            {{ courseTime(row.starts_at, row.time_zone) }} – {{ courseTime(row.ends_at, row.time_zone) }} ·
            {{ row.time_zone }}
          </p>
          <p>{{ labels[row.response] }}</p>
          <div v-if="Date.parse(row.ends_at) > Date.now()" class="flex flex-wrap gap-2">
            <Button
              v-for="(label, choice) in answers"
              :key="choice"
              variant="outline"
              size="sm"
              :disabled="choice === row.response"
              @click="reply(row, choice)"
              >{{ label }}</Button
            >
          </div>
        </article>
        <Button v-if="pages.length" variant="outline" @click="pages = pages.slice(0, -1)">Zurück</Button>
        <Button v-if="value.next_cursor" variant="outline" @click="pages = [...pages, value.next_cursor]"
          >Weiter</Button
        >
      </template>
    </fieldset>
  </div>
</template>
