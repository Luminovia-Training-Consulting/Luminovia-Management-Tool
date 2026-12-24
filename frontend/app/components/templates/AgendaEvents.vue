<script setup lang="ts">
import { Trash2 } from 'lucide-vue-next'
import { computed, defineAsyncComponent, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import Textarea from '~/components/ui/Textarea.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
import AgendaInvites from './AgendaInvites.vue'
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)
import type { GlobalEvent } from '../../../shared/calendar/publications-schema'
import {
  managedEvents,
  changeEvent,
  eventForm,
  eventPayload,
  type Cursor,
  type EventAction,
  type EventForm,
} from '~/lib/agenda-tools'
import { courseTime } from '~/lib/course-library'
const props = defineProps<{ day: string; from: Date; to: Date; zone: string }>()
const emit = defineEmits<{ changed: [] }>()
const portal = usePortal()
const { session, permissions } = usePortalAuth()
const { roles } = useSessionRoles(() => permissions.value.includes('courses.manage'))
const isAdmin = computed(() => roles.value.includes('admin') || roles.value.includes('owner'))
const deleteTarget = shallowRef<GlobalEvent>()
const deletionAbort = new AbortController()
onScopeDispose(() => deletionAbort.abort())
const deletionCtx = computed(() =>
  portal && session.value
    ? { client: portal, session: session.value, signal: deletionAbort.signal }
    : undefined,
)
function onEventDeleted() {
  deleteTarget.value = undefined
  notice.value = 'Veranstaltung endgültig gelöscht.'
  reload()
  emit('changed')
}
const query = ref(''),
  filter = ref('')
const pages = shallowRef<Cursor[]>([])
const { value, status, reload, save, busy, notice, warning } = useCourseQuery(
  () => JSON.stringify([props.from, props.to, query.value, pages.value.at(-1)]),
  (ctx) =>
    managedEvents(
      { ...ctx, permissions: permissions.value },
      props.from,
      props.to,
      query.value,
      pages.value.at(-1),
    ),
)
const selected = shallowRef<GlobalEvent>()
const mode = ref<EventAction | 'invite'>()
const form = ref<EventForm>()
const invalid = ref(false)
let pending: string | undefined
const labels = {
  save: 'Veranstaltung speichern',
  publish: 'Veröffentlichen',
  unpublish: 'Veröffentlichung zurücknehmen',
  archive: 'Archivieren',
  recover: 'Wiederherstellen',
}
function choose(action?: typeof mode.value, item?: GlobalEvent) {
  pending = undefined
  mode.value = action
  selected.value = item
  invalid.value = false
  form.value = action === 'save' ? eventForm(props.day, props.zone, item) : undefined
}
watch(value, () => choose())
function search() {
  pages.value = []
  query.value = filter.value.trim()
}
async function submit() {
  const action = mode.value
  if (!action || action === 'invite' || busy.value || warning.value) return
  if (form.value)
    try {
      eventPayload(form.value, selected.value)
    } catch {
      invalid.value = true
      return
    }
  const request = (pending ??= crypto.randomUUID())
  await save((ctx) =>
    changeEvent({ ...ctx, permissions: permissions.value }, selected.value, action, request, form.value),
  )
  if (notice.value) emit('changed')
}
function replay() {
  if (!pending || busy.value) return
  warning.value = ''
  void submit()
}
</script>
<template>
  <div class="grid gap-3 text-sm">
    <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
    <Button v-if="warning && pending" variant="outline" @click="replay">Unverändert erneut senden</Button>
    <AsyncState v-if="!value" :state="status" @retry="reload" />
    <fieldset v-else :disabled="busy || !!warning" class="grid min-w-0 gap-3">
      <template v-if="mode">
        <Button variant="ghost" @click="choose()">Zur Veranstaltungsübersicht</Button>
        <h3 v-if="selected" class="wrap-anywhere font-semibold">{{ selected.title }}</h3>
        <AgendaInvites v-if="mode === 'invite'" :event="selected" />
        <form v-else class="grid min-w-0 gap-3" @submit.prevent="submit">
          <template v-if="form">
            <label>Titel<Input v-model="form.title" required maxlength="200" /></label>
            <label>Beschreibung<Textarea v-model="form.description" maxlength="8000" /></label>
            <label>HTTPS-Link<Input v-model="form.link_url" type="url" maxlength="2000" /></label>
            <label>Zeitzone<Input v-model="form.time_zone" required /></label>
            <label>Beginn<Input v-model="form.starts_at" type="datetime-local" required /></label>
            <label>Ende<Input v-model="form.ends_at" type="datetime-local" required /></label>
            <p v-if="invalid" role="alert" class="text-danger">Bitte Titel, Link und Zeitangaben prüfen.</p>
          </template>
          <p v-else>Diese Aktion für die gesamte Veranstaltung bestätigen?</p>
          <Button type="submit">{{ labels[mode] }}</Button>
        </form>
      </template>
      <template v-else>
        <Button @click="choose('save')">Veranstaltung anlegen</Button>
        <form class="grid gap-2" @submit.prevent="search">
          <label
            >{{
              props.to.getTime() - props.from.getTime() > 10 * 86_400_000
                ? 'Veranstaltungen in diesem Monat'
                : 'Veranstaltungen dieser Woche'
            }}<Input v-model="filter" maxlength="100"
          /></label>
          <Button type="submit" variant="outline">Suchen</Button>
        </form>
        <p v-if="!value.items.length">Keine passenden Veranstaltungen.</p>
        <article v-for="row in value.items" :key="row.id" class="grid gap-2 border-t pt-3">
          <h3 class="wrap-anywhere font-semibold">{{ row.title }}</h3>
          <p>
            {{ courseTime(row.starts_at, row.time_zone) }} ·
            {{ row.archived_at ? 'Archiviert' : row.published ? 'Veröffentlicht' : 'Entwurf' }}
          </p>
          <div class="flex flex-wrap gap-2">
            <Button v-if="row.archived_at" variant="outline" @click="choose('recover', row)"
              >Wiederherstellen</Button
            >
            <template v-else>
              <Button variant="outline" size="sm" @click="choose('save', row)">Bearbeiten</Button>
              <Button
                variant="outline"
                size="sm"
                @click="choose(row.published ? 'unpublish' : 'publish', row)"
                >{{ row.published ? 'Veröffentlichung zurücknehmen' : 'Veröffentlichen' }}</Button
              >
              <Button
                v-if="row.published && Date.parse(row.ends_at) > Date.now()"
                variant="outline"
                size="sm"
                @click="choose('invite', row)"
                >Einladungen verwalten</Button
              >
              <Button variant="ghost" size="sm" @click="choose('archive', row)">Archivieren</Button></template
            >
            <Button
              v-if="isAdmin && deletionCtx"
              variant="ghost"
              size="sm"
              class="text-danger hover:bg-danger/10"
              @click="deleteTarget = row"
            >
              <Trash2 class="size-4" aria-hidden="true" />
              Endgültig löschen
            </Button>
          </div>
        </article>
        <Button v-if="pages.length" variant="outline" @click="pages = pages.slice(0, -1)">Zurück</Button>
        <Button v-if="value.next_cursor" variant="outline" @click="pages = [...pages, value.next_cursor]"
          >Weiter</Button
        >
      </template>
    </fieldset>
    <PermanentDeletionDialog
      v-if="deleteTarget && deletionCtx"
      :open="!!deleteTarget"
      :ctx="deletionCtx"
      kind="global_event"
      :target-id="deleteTarget.id"
      :target-label="deleteTarget.title"
      @update:open="!$event && (deleteTarget = undefined)"
      @deleted="onEventDeleted"
    />
  </div>
</template>
