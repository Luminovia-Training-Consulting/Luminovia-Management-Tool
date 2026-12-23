<script setup lang="ts">
import { ref, shallowRef } from 'vue'
import { useRoute } from '#app'
import { z } from 'zod'
import type { AdminContext } from '~/lib/admin'
import { adminFailure } from '~/lib/admin'
import { formatDateTimeDe } from '~/lib/format-cache'
import { scopedRpc } from '~/lib/scoped-rpc'
import {
  failures,
  mailConfig,
  mailRuntime,
  mayRetry,
  retryDelivery,
  testMail,
  availableProtocols,
  type Protocol,
  type Delivery,
  type MailConfig,
  type MailRuntime,
} from '~/lib/admin-mail'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import AdminMailEdit from '~/components/templates/AdminMailEdit.vue'
const props = defineProps<{ ctx: AdminContext }>()
const protocols = availableProtocols(props.ctx)
const readOnly = props.ctx.academy?.writable === false
const route = useRoute()
const config = shallowRef<MailConfig>()
const runtime = shallowRef<MailRuntime>()
const failed = shallowRef<Delivery[]>()
const error = ref<'unavailable' | 'denied'>()
const editing = ref(false)
const busy = ref(false)
const queueBusy = ref<Protocol>()
const queueFeedback = ref<{ tone: 'success' | 'destructive'; text: string }>()
const message = ref('')
const retry = shallowRef<Delivery>()
const protocol = ref<Protocol>()
const sendToSelf = ref(false)
const keys = new Map<string, string>()
const labels = { pending: 'Wartet', running: 'Läuft', succeeded: 'Erfolgreich', failed: 'Fehlgeschlagen' }
async function load() {
  busy.value = true
  editing.value = false
  error.value = undefined
  retry.value = undefined
  protocol.value = undefined
  sendToSelf.value = false
  queueFeedback.value = undefined
  config.value = runtime.value = failed.value = undefined
  try {
    const result = await mailConfig(props.ctx)
    const [a, b] = await Promise.allSettled([mailRuntime(props.ctx), failures(props.ctx)])
    if (props.ctx.signal.aborted) return
    config.value = result
    if (a.status === 'fulfilled') runtime.value = a.value
    if (b.status === 'fulfilled') failed.value = b.value
  } catch (cause) {
    if (!props.ctx.signal.aborted) error.value = adminFailure(cause)
  } finally {
    busy.value = false
  }
}
void load()
async function queueConnectionTest(target: Protocol) {
  if (
    readOnly ||
    busy.value ||
    queueBusy.value ||
    protocol.value ||
    retry.value ||
    !config.value?.[target].enabled ||
    !config.value[target].credentials_configured ||
    (props.ctx.academy && target !== 'smtp')
  )
    return
  queueBusy.value = target
  queueFeedback.value = undefined
  message.value = ''
  try {
    const raw = await scopedRpc(props.ctx, 'queue_mail_connection_test', { p_protocol: target })
    if (props.ctx.signal.aborted) return
    const ticket = z.string().min(1).safeParse(raw)
    queueFeedback.value = {
      tone: 'success',
      text: ticket.success
        ? `${target.toUpperCase()}-Verbindungstest eingereiht (Ticket ${ticket.data}).`
        : `${target.toUpperCase()}-Verbindungstest wurde eingereiht.`,
    }
  } catch (cause) {
    if (props.ctx.signal.aborted) return
    const status =
      typeof cause === 'object' && cause !== null && 'status' in cause ? Number(cause.status) : undefined
    queueFeedback.value = {
      tone: 'destructive',
      text:
        adminFailure(cause) === 'denied'
          ? 'Keine Berechtigung für diesen Verbindungstest.'
          : status === 400
            ? 'Verbindungstest nicht möglich. Prüfe, ob das Protokoll aktiviert und vollständig konfiguriert ist.'
            : 'Verbindungstest konnte nicht eingereiht werden. Bitte versuche es später erneut.',
    }
  } finally {
    if (!props.ctx.signal.aborted) queueBusy.value = undefined
  }
}
async function confirm() {
  if (busy.value || queueBusy.value || (!retry.value && !protocol.value)) return
  busy.value = true
  message.value = ''
  queueFeedback.value = undefined
  try {
    if (protocol.value) {
      const result = await testMail(props.ctx, protocol.value, sendToSelf.value)
      message.value =
        (sendToSelf.value ? 'Test-E-Mail · ' : 'Verbindungstest · ') +
        labels[result.status] +
        (result.error_code ? ' · ' + result.error_code : '')
    } else if (retry.value) {
      const row = retry.value
      const signature = [row.kind, row.id, row.failed_at, row.recipient].join('|')
      const key = keys.get(signature) ?? crypto.randomUUID()
      keys.set(signature, key)
      const result = await retryDelivery(props.ctx, row, key)
      message.value =
        result === 'in_progress' || result === 'queued' ? 'Versand wird verarbeitet.' : 'Versand bestätigt.'
    }
  } catch {
    message.value = 'Nicht bestätigt. Prüfe den aktuellen Zustellstatus vor einem weiteren Versuch.'
  }
  if (!props.ctx.signal.aborted) await load()
}
function cancel() {
  sendToSelf.value = false
  retry.value = undefined
  protocol.value = undefined
}
</script>
<template>
  <section class="grid min-w-0 gap-4">
    <PageHeader
      :level="2"
      accent="peach"
      title="E-Mail und Zustellung"
      description="Versandserver prüfen, Einstellungen anpassen und Zustellprobleme einsehen."
    >
      <template v-if="config && !editing && !error" #actions>
        <Button variant="tinted" shape="pill" :disabled="busy || !!queueBusy" @click="load"
          >Aktualisieren</Button
        >
        <Button
          v-if="!readOnly"
          variant="brand"
          shape="pill"
          :disabled="busy || !!queueBusy || !!protocol || !!retry"
          @click="((editing = true), (queueFeedback = undefined))"
          >Einstellungen bearbeiten</Button
        >
      </template>
    </PageHeader>
    <Alert v-if="message" tone="info">{{ message }}</Alert>
    <Alert v-if="queueFeedback" :tone="queueFeedback.tone">{{ queueFeedback.text }}</Alert>
    <AsyncState v-if="error" :state="error" @retry="load" />
    <AsyncState v-else-if="!config" state="loading" />
    <AdminMailEdit v-else-if="editing" :config="config" :ctx="ctx" @close="editing = false" @saved="load" />
    <template v-else>
      <Card v-if="runtime" accent="blue" surface="tinted" class="rounded-2xl p-4 text-sm">
        Relay {{ runtime.relay_configured ? 'konfiguriert' : 'nicht konfiguriert' }} · Einladungen
        {{ runtime.invitations_enabled ? 'aktiv' : 'inaktiv' }}
      </Card>
      <Alert v-else tone="warning">Versandstatus nicht verfügbar.</Alert>
      <div class="grid min-w-0 gap-3 md:grid-cols-2">
        <Card
          v-for="name in protocols"
          :key="name"
          accent="lilac"
          class="grid min-w-0 gap-2 rounded-2xl p-4 text-sm wrap-anywhere"
        >
          <strong class="font-display text-base font-semibold"
            >{{ name.toUpperCase() }} · {{ config[name].enabled ? 'Aktiv' : 'Inaktiv' }}</strong
          >
          <p v-if="config[name].host" class="tabular-nums">
            {{ config[name].host }} · {{ config[name].port }} · {{ config[name].security }}
          </p>
          <p class="text-muted-foreground">
            Zugangsdaten {{ config[name].credentials_configured ? 'hinterlegt' : 'fehlen' }}
          </p>
          <p v-if="config[name].last_test" class="text-muted-foreground tabular-nums">
            {{ labels[config[name].last_test.status] }} ·
            {{ formatDateTimeDe(config[name].last_test.created_at) }}
            {{ config[name].last_test.error_code }}
          </p>
          <Button
            v-if="!readOnly"
            variant="tinted"
            shape="pill"
            class="justify-self-start"
            :disabled="
              !config[name].enabled ||
              !config[name].credentials_configured ||
              busy ||
              !!queueBusy ||
              !!protocol ||
              !!retry
            "
            @click="queueConnectionTest(name)"
            >{{ queueBusy === name ? 'Wird eingereiht …' : 'Verbindungstest senden' }}</Button
          >
          <Button
            v-if="!readOnly"
            variant="outline"
            shape="pill"
            class="justify-self-start"
            :disabled="!config[name].enabled || busy || !!queueBusy || !!protocol || !!retry"
            @click="protocol = name"
            >Verbindung prüfen</Button
          >
          <Button
            v-if="!readOnly && name === 'smtp'"
            variant="outline"
            shape="pill"
            class="justify-self-start"
            :disabled="!config[name].enabled || busy || !!queueBusy || !!protocol || !!retry"
            @click="((protocol = name), (sendToSelf = true))"
            >Test-E-Mail an mich senden</Button
          >
        </Card>
      </div>
      <Card
        v-if="protocol || retry"
        accent="peach"
        surface="tinted"
        class="grid min-w-0 gap-3 rounded-2xl p-4 text-sm wrap-anywhere"
      >
        <p>
          {{
            protocol
              ? sendToSelf
                ? 'Test-E-Mail an dein Konto senden?'
                : protocol.toUpperCase() + '-Verbindung prüfen?'
              : 'Zustellung erneut anfordern für ' + (retry?.recipient || 'Kursbenachrichtigung') + '?'
          }}
        </p>
        <div class="flex flex-wrap gap-2">
          <Button shape="pill" :disabled="busy" @click="confirm">Bestätigen</Button
          ><Button variant="outline" shape="pill" :disabled="busy" @click="cancel">Abbrechen</Button>
        </div>
      </Card>
      <h3 class="font-display text-lg font-semibold tracking-tight">Zustellprobleme</h3>
      <AsyncState v-if="!failed" state="unavailable" @retry="load" />
      <template v-else>
        <p
          v-if="!failed.some((item) => route.query.kind !== 'invitation' || item.kind === 'invitation')"
          class="text-sm text-muted-foreground"
        >
          Keine Zustellprobleme gemeldet.
        </p>
        <Card
          v-for="item in failed.filter(
            (item) => route.query.kind !== 'invitation' || item.kind === 'invitation',
          )"
          :key="item.kind + item.id"
          accent="pink"
          class="list-row-virtual grid min-w-0 gap-2 rounded-2xl p-4 text-sm wrap-anywhere"
        >
          <strong
            >{{ item.kind === 'invitation' ? 'Einladung' : 'Kursnachricht' }} ·
            {{ item.status === 'uncertain' ? 'Zustellung unklar' : 'Fehlgeschlagen' }}</strong
          >
          <p class="tabular-nums">
            {{ item.recipient }} · {{ formatDateTimeDe(item.failed_at) }} {{ item.error_code }}
          </p>
          <Button
            v-if="mayRetry(ctx, item)"
            class="justify-self-start"
            variant="outline"
            shape="pill"
            :disabled="!!protocol || !!retry || busy"
            @click="retry = item"
            >Zustellung erneut anfordern</Button
          >
        </Card>
      </template>
    </template>
  </section>
</template>
