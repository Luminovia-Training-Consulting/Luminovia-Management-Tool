<script setup lang="ts">
import { useRouter, useRuntimeConfig } from '#app'
import { ref, shallowRef, computed, onMounted, onUnmounted } from 'vue'
import { adminFailure } from '~/lib/admin'
import {
  ticket,
  ticketDraft,
  actions,
  categories,
  priorities,
  states,
  relations,
  transitions,
  permittedActions,
  supportFailure,
  updateTicket,
  type Action,
  type Desk,
  type SupportTicket,
} from '~/lib/support'
import { uploadDocument, acceptedFiles } from '~/lib/document-upload'
import { downloadTicketAttachment } from '~/lib/document-download'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
import Badge from '~/components/ui/Badge.vue'
import FilePicker from '~/components/ui/FilePicker.vue'
import Select from '~/components/ui/Select.vue'
import Textarea from '~/components/ui/Textarea.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'

const props = defineProps<{ ctx: Desk; id: string }>()
const config = useRuntimeConfig().public
const router = useRouter()
const ctrl = new AbortController()
const ctx = { ...props.ctx, signal: AbortSignal.any([ctrl.signal, props.ctx.signal]) }
const current = shallowRef<SupportTicket>()
const reviewed = shallowRef<SupportTicket>()
const action = ref<Action>()
const edit = ref<ReturnType<typeof ticketDraft>>()
const busy = ref(false)
const loading = ref(false)
const changed = ref(false)
const error = ref<'unavailable' | 'denied'>()
const message = ref('')
const file = shallowRef<File>()
let transferId = ''
let documentId: string | undefined
const keys = new Map<string, string>()
const stale = computed(
  () => changed.value || (!!reviewed.value && reviewed.value.version !== current.value?.version),
)
function close() {
  reviewed.value = edit.value = action.value = file.value = undefined
  changed.value = false
  message.value = ''
  documentId = undefined
}
function start(value: Action) {
  if (!current.value || busy.value) return
  close()
  action.value = value
  reviewed.value = current.value
  edit.value = ticketDraft(current.value)
}
function select(value: File) {
  file.value = value
  documentId = undefined
  transferId = crypto.randomUUID()
}
async function load() {
  if (busy.value || loading.value || ctx.signal.aborted) return
  loading.value = true
  error.value = undefined
  try {
    const fresh = await ticket(ctx, props.id)
    if (!ctx.signal.aborted) current.value = fresh
  } catch (cause) {
    if (ctx.signal.aborted) return
    current.value = undefined
    if (cause instanceof Error && cause.message === 'staff_link') {
      await router.replace('/admin/platform/support/' + props.id)
      return
    }
    error.value = adminFailure(cause)
  } finally {
    loading.value = false
  }
}
function refresh() {
  if (document.visibilityState === 'visible') void load()
}
let timer: number
onMounted(() => {
  void load()
  timer = window.setInterval(refresh, 30000)
  document.addEventListener('visibilitychange', refresh)
})
onUnmounted(() => {
  ctrl.abort()
  window.clearInterval(timer)
  document.removeEventListener('visibilitychange', refresh)
})
async function send() {
  const snapshot = reviewed.value
  const op = action.value
  const draft = edit.value
  if (!snapshot || !draft || !op || stale.value || busy.value || loading.value) return
  busy.value = true
  message.value = ''
  try {
    if (op === 'attach') {
      if (!file.value) return
      if (!documentId)
        documentId = (
          await uploadDocument(
            ctx.client,
            ctx.session,
            config,
            { scope: 'personal', kind: 'material' },
            file.value,
            transferId,
            ctx.signal,
          )
        ).id
    }
    await updateTicket(ctx, snapshot, op, draft, keys, documentId)
    if (ctx.signal.aborted) return
    close()
    message.value = 'Ticket aktualisiert.'
  } catch (cause) {
    if (ctx.signal.aborted) return
    changed.value = ['PT409', '40001'].includes((cause as { code?: string })?.code ?? '')
    message.value = supportFailure(cause)
  } finally {
    busy.value = false
  }
  await load()
}
async function download(item: SupportTicket['attachments'][number]) {
  if (busy.value || loading.value) return
  busy.value = true
  message.value = ''
  try {
    const fresh = await ticket(ctx, props.id)
    const match = fresh.attachments.find((row) => row.id === item.id)
    if (
      !match ||
      match.document_id !== item.document_id ||
      match.version_id !== item.version_id ||
      match.internal !== item.internal
    )
      throw new Error('changed')
    await downloadTicketAttachment({
      ...ctx,
      config,
      documentId: match.document_id,
      versionId: match.version_id,
      name: match.name,
    })
  } catch {
    message.value = 'Anhang nicht verfügbar oder kein Zugriff.'
  } finally {
    busy.value = false
  }
}
</script>
<template>
  <AsyncState v-if="error" :state="error" @retry="load" />
  <AsyncState v-else-if="!current" state="loading" />
  <div v-else class="grid min-w-0 max-w-4xl gap-4">
    <Card class="grid min-w-0 gap-3 p-4 wrap-anywhere">
      <div class="flex flex-wrap gap-2">
        <Badge>{{ states[current.status] }}</Badge><Badge variant="secondary">{{
          priorities[current.priority]
        }}</Badge
        ><Badge variant="outline">{{ categories[current.category] }}</Badge>
      </div>
      <h3 class="text-lg font-semibold">{{ current.title }}</h3>
      <p class="text-sm text-muted-foreground">
        {{ current.requester_name }} · {{ new Date(current.created_at).toLocaleString('de') }} ·
        {{ current.assigned_name || 'Nicht zugewiesen' }} · Version {{ current.version }}
      </p>
      <p class="whitespace-pre-wrap">{{ current.description }}</p>
      <template v-for="[key, source, label] in relations" :key="key"
        ><p v-if="current[key]" class="text-sm">
          {{ label }} ·
          {{ ctx.context[source].find((item) => item.id === current?.[key])?.label || 'Verknüpft' }}
        </p></template
      >
      <div v-if="!action" class="flex flex-wrap gap-2">
        <Button
          v-for="name in permittedActions(ctx, current)"
          :key="name"
          :variant="name === 'reply' ? 'default' : 'outline'"
          :disabled="busy || loading"
          @click="start(name)"
          >{{ actions[name] }}</Button
        >
        <Button variant="ghost" :disabled="busy || loading" @click="load">Aktualisieren</Button>
      </div>
      <form v-else-if="edit && reviewed" class="grid min-w-0 gap-3" @submit.prevent="send">
        <strong>{{ actions[action] }} · Version {{ reviewed.version }}</strong>
        <p v-if="stale" role="alert" class="text-danger">
          Das Ticket hat sich geändert. Sichere deinen Entwurf und öffne die Aktion nach Prüfung des neuen
          Stands erneut.
        </p>
        <label v-if="action === 'reply' || action === 'internal_note'"
          >{{ action === 'reply' ? 'Öffentliche Antwort' : 'Nur für das Supportteam'
          }}<Textarea v-model="edit.body" required maxlength="12000" rows="5" :disabled="busy"
        /></label>
        <template v-if="action === 'status' || action === 'reopen'">
          <label v-if="action === 'status'"
            >Neuer Status<Select v-model="edit.status" :disabled="busy"
              ><option v-for="state in transitions[reviewed.status]" :key="state" :value="state">
                {{ states[state] }}
              </option></Select
            ></label
          >
          <label
            >Begründung<Textarea v-model="edit.reason" maxlength="2000" required :disabled="busy"
          /></label>
        </template>
        <label v-if="action === 'assign'"
          >Zuständig<Select v-model="edit.assignee" :disabled="busy"
            ><option value="">Nicht zugewiesen</option>
            <option v-for="person in ctx.context.staff" :key="person.id" :value="person.id">
              {{ person.name }}
            </option></Select
          ></label
        >
        <label v-if="action === 'priority'"
          >Priorität<Select v-model="edit.priority" :disabled="busy"
            ><option v-for="(label, key) in priorities" :key="key" :value="key">{{ label }}</option></Select
          ></label
        >
        <template v-if="action === 'links'"
          ><label v-for="[key, source, label] in relations" :key="key"
            >{{ label
            }}<Select v-model="edit[key]" :disabled="busy"
              ><option value="">Keine Verknüpfung</option>
              <option v-for="item in ctx.context[source]" :key="item.id" :value="item.id">
                {{ item.label }}
              </option></Select
            ></label
          ></template
        >
        <template v-if="action === 'attach'">
          <FilePicker label="Anhang auswählen" :accept="acceptedFiles" :disabled="busy" @select="select" />
          <p v-if="file">{{ file.name }}</p>
          <p class="text-sm">
            Die Datei wird unter deinen persönlichen Materialien gespeichert und anschließend mit dem Ticket
            verknüpft.
          </p>
          <Button
            v-if="ctx.staff"
            :aria-pressed="edit.internal"
            variant="outline"
            :disabled="busy"
            @click="edit.internal = !edit.internal"
            >{{ edit.internal ? 'Nur für das Supportteam' : 'Für alle Ticketbeteiligten' }}</Button
          >
        </template>
        <div class="flex flex-wrap gap-2">
          <Button type="submit" :disabled="busy || loading || stale || (action === 'attach' && !file)">{{
            action === 'reply'
              ? 'Antwort senden'
              : action === 'internal_note'
                ? 'Interne Notiz speichern'
                : 'Änderung bestätigen'
          }}</Button>
          <Button variant="outline" :disabled="busy" @click="close">Abbrechen</Button>
        </div>
      </form>
      <p v-if="message" role="status">{{ message }}</p>
    </Card>
    <section v-if="current.messages.length" class="grid min-w-0 gap-2">
      <h3 class="font-semibold">Verlauf</h3>
      <Card v-for="entry in current.messages" :key="entry.id" class="grid min-w-0 gap-1 p-4 wrap-anywhere">
        <strong v-if="entry.internal">Interne Notiz</strong>
        <span class="text-sm text-muted-foreground"
          >{{ entry.author_name }} · {{ new Date(entry.created_at).toLocaleString('de') }}</span
        >
        <p class="whitespace-pre-wrap">{{ entry.body }}</p></Card
      >
    </section>
    <div v-if="current.attachments.length" class="grid min-w-0 justify-items-start gap-2">
      <strong>Anhänge</strong>
      <Button
        v-for="item in current.attachments"
        :key="item.id"
        variant="outline"
        class="h-auto max-w-full whitespace-normal wrap-anywhere"
        :disabled="busy || loading"
        @click="download(item)"
        >{{ item.internal ? 'Intern · ' : '' }}{{ item.name }}</Button
      >
    </div>
    <details v-if="current.events.length">
      <summary class="cursor-pointer">Änderungshistorie</summary>
      <ul class="grid gap-2 py-2 text-sm">
        <li v-for="event in current.events" :key="event.id" class="wrap-anywhere">
          {{ new Date(event.created_at).toLocaleString('de') }} · {{ event.actor_name }} ·
          {{ actions[event.action as Action] ?? event.action }} {{ event.new_status }} {{ event.reason }}
        </li>
      </ul>
    </details>
  </div>
</template>
