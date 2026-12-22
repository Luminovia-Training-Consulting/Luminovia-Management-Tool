<script setup lang="ts">
import { ref, shallowRef } from 'vue'
import { useRoute } from '#app'
import type { AdminContext } from '~/lib/admin'
import { adminFailure } from '~/lib/admin'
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
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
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
const message = ref('')
const retry = shallowRef<Delivery>()
const protocol = ref<Protocol>()
const keys = new Map<string, string>()
const labels = { pending: 'Wartet', running: 'Läuft', succeeded: 'Erfolgreich', failed: 'Fehlgeschlagen' }
async function load() {
  busy.value = true
  editing.value = false
  error.value = undefined
  retry.value = undefined
  protocol.value = undefined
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
async function confirm() {
  if (busy.value || (!retry.value && !protocol.value)) return
  busy.value = true
  message.value = ''
  try {
    if (protocol.value) {
      const result = await testMail(props.ctx, protocol.value)
      message.value =
        'Verbindungstest · ' + labels[result.status] + (result.error_code ? ' · ' + result.error_code : '')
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
  retry.value = undefined
  protocol.value = undefined
}
</script>
<template>
  <section class="grid min-w-0 gap-4">
    <h2 class="font-display text-2xl font-semibold tracking-tight">E-Mail und Zustellung</h2>
    <p v-if="message" role="status">{{ message }}</p>
    <AsyncState v-if="error" :state="error" @retry="load" />
    <AsyncState v-else-if="!config" state="loading" />
    <AdminMailEdit v-else-if="editing" :config="config" :ctx="ctx" @close="editing = false" @saved="load" />
    <template v-else>
      <div class="flex flex-wrap gap-2">
        <Button variant="outline" shape="pill" :disabled="busy" @click="load">Aktualisieren</Button>
        <Button
          v-if="!readOnly"
          shape="pill"
          :disabled="busy || !!protocol || !!retry"
          @click="editing = true"
          >Einstellungen bearbeiten</Button
        >
      </div>
      <p v-if="runtime">
        Relay {{ runtime.relay_configured ? 'konfiguriert' : 'nicht konfiguriert' }} · Einladungen
        {{ runtime.invitations_enabled ? 'aktiv' : 'inaktiv' }}
      </p>
      <p v-else>Versandstatus nicht verfügbar.</p>
      <div class="grid min-w-0 gap-3 md:grid-cols-2">
        <Card
          v-for="name in protocols"
          :key="name"
          accent="lilac"
          class="grid min-w-0 gap-2 rounded-2xl p-4 text-sm wrap-anywhere"
        >
          <strong>{{ name.toUpperCase() }} · {{ config[name].enabled ? 'Aktiv' : 'Inaktiv' }}</strong>
          <p v-if="config[name].host">
            {{ config[name].host }} · {{ config[name].port }} · {{ config[name].security }}
          </p>
          <p>Zugangsdaten {{ config[name].credentials_configured ? 'hinterlegt' : 'fehlen' }}</p>
          <p v-if="config[name].last_test">
            {{ labels[config[name].last_test.status] }} ·
            {{ new Date(config[name].last_test.created_at).toLocaleString('de') }}
            {{ config[name].last_test.error_code }}
          </p>
          <Button
            v-if="!readOnly"
            variant="outline"
            shape="pill"
            :disabled="!config[name].enabled || busy || !!protocol || !!retry"
            @click="protocol = name"
            >Verbindung prüfen</Button
          >
        </Card>
      </div>
      <div v-if="protocol || retry" class="grid min-w-0 gap-2 border-y py-3 wrap-anywhere">
        <p>
          {{
            protocol
              ? protocol.toUpperCase() + '-Verbindung prüfen?'
              : 'Zustellung erneut anfordern für ' + (retry?.recipient || 'Kursbenachrichtigung') + '?'
          }}
        </p>
        <div class="flex flex-wrap gap-2">
          <Button shape="pill" :disabled="busy" @click="confirm">Bestätigen</Button
          ><Button variant="outline" shape="pill" :disabled="busy" @click="cancel">Abbrechen</Button>
        </div>
      </div>
      <h3 class="font-display text-lg font-semibold tracking-tight">Zustellprobleme</h3>
      <AsyncState v-if="!failed" state="unavailable" @retry="load" />
      <template v-else>
        <p v-if="!failed.some((item) => route.query.kind !== 'invitation' || item.kind === 'invitation')">
          Keine Zustellprobleme gemeldet.
        </p>
        <Card
          v-for="item in failed.filter(
            (item) => route.query.kind !== 'invitation' || item.kind === 'invitation',
          )"
          :key="item.kind + item.id"
          accent="peach"
          class="grid min-w-0 gap-2 rounded-2xl p-4 text-sm wrap-anywhere"
        >
          <strong
            >{{ item.kind === 'invitation' ? 'Einladung' : 'Kursnachricht' }} ·
            {{ item.status === 'uncertain' ? 'Zustellung unklar' : 'Fehlgeschlagen' }}</strong
          >
          <p>
            {{ item.recipient }} · {{ new Date(item.failed_at).toLocaleString('de') }} {{ item.error_code }}
          </p>
          <Button
            v-if="mayRetry(ctx, item)"
            class="justify-self-start"
            variant="outline"
            :disabled="!!protocol || !!retry || busy"
            @click="retry = item"
            >Zustellung erneut anfordern</Button
          >
        </Card>
      </template>
    </template>
  </section>
</template>
