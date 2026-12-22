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
  permittedActions,
  supportFailure,
  updateTicket,
  type Action,
  type Desk,
  type SupportTicket,
  type TicketEdit,
} from '~/lib/support'
import { uploadDocument } from '~/lib/document-upload'
import { downloadTicketAttachment } from '~/lib/document-download'
import Alert from '~/components/ui/Alert.vue'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
import Badge from '~/components/ui/Badge.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import SupportTicketHistory from '~/components/molecules/SupportTicketHistory.vue'
import SupportTicketActionForm from '~/components/organisms/SupportTicketActionForm.vue'

const props = defineProps<{ ctx: Desk; id: string }>()
const config = useRuntimeConfig().public
const router = useRouter()
const ctrl = new AbortController()
const ctx = { ...props.ctx, signal: AbortSignal.any([ctrl.signal, props.ctx.signal]) }
const current = shallowRef<SupportTicket>()
const reviewed = shallowRef<SupportTicket>()
const action = ref<Action>()
const edit = ref<TicketEdit>()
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
    if (op === 'delete') {
      close()
      await router.replace('/admin/platform/support')
      return
    }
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
    <Card accent="pink" class="grid min-w-0 gap-3 rounded-2xl p-5 wrap-anywhere">
      <div class="flex flex-wrap gap-2">
        <Badge
          :variant="
            current.status === 'resolved'
              ? 'success'
              : current.status === 'closed'
                ? 'secondary'
                : current.status === 'waiting_for_user'
                  ? 'warning'
                  : current.status === 'in_progress'
                    ? 'info'
                    : 'default'
          "
          >{{ states[current.status] }}</Badge><Badge variant="secondary">{{
          priorities[current.priority]
        }}</Badge
        ><Badge variant="outline">{{ categories[current.category] }}</Badge>
      </div>
      <h3 class="font-display text-lg font-semibold">{{ current.title }}</h3>
      <p class="text-sm text-muted-foreground tabular-nums">
        {{ current.requester_name }} · {{ new Date(current.created_at).toLocaleString('de') }} ·
        {{ current.assigned_name || 'Nicht zugewiesen' }} · Version {{ current.version }}
      </p>
      <p class="whitespace-pre-wrap text-sm leading-relaxed">{{ current.description }}</p>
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
          shape="pill"
          :variant="name === 'reply' ? 'default' : name === 'delete' ? 'destructive' : 'outline'"
          :disabled="busy || loading"
          @click="start(name)"
          >{{ actions[name] }}</Button
        >
        <Button variant="ghost" shape="pill" :disabled="busy || loading" @click="load">Aktualisieren</Button>
      </div>
      <SupportTicketActionForm
        v-else-if="edit && reviewed"
        v-model:edit="edit"
        :action="action"
        :reviewed="reviewed"
        :context="ctx.context"
        :staff="ctx.staff"
        :busy="busy"
        :loading="loading"
        :stale="stale"
        :file="file"
        @select-file="select"
        @submit="send"
        @cancel="close"
      />
      <Alert
        v-if="message"
        :tone="changed ? 'warning' : message === 'Ticket aktualisiert.' ? 'success' : 'destructive'"
        >{{ message }}</Alert
      >
    </Card>
    <SupportTicketHistory
      :messages="current.messages"
      :attachments="current.attachments"
      :events="current.events"
      :busy="busy"
      :loading="loading"
      @download="download"
    />
  </div>
</template>
