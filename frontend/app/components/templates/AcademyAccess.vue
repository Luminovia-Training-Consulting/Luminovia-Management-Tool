<script setup lang="ts">
import { ref, shallowRef, onUnmounted } from 'vue'
import { type AdminContext, adminFailure } from '~/lib/admin'
import {
  supportAccess,
  type GrantList,
  type Grant,
  type SupportDetail,
  type AccessRequest,
} from '~/lib/academy-access'
import Alert from '~/components/ui/Alert.vue'
import Input from '~/components/ui/Input.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Select from '~/components/ui/Select.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const { ctx } = defineProps<{ ctx: AdminContext }>()
const list = shallowRef<GrantList>(),
  detail = shallowRef<SupportDetail>()
const busy = ref(false),
  error = ref<'unavailable' | 'denied'>(),
  message = ref(''),
  revoke = ref('')
const scope = ref<'course' | 'installation'>('course'),
  course = ref(''),
  purpose = ref(''),
  email = ref(''),
  duration = ref('60'),
  review = ref(false)
const events = { read: 'Eingesehen', granted: 'Freigegeben', expired: 'Abgelaufen', revoked: 'Widerrufen' }
const statuses = { active: 'Aktiv', expired: 'Abgelaufen', revoked: 'Widerrufen' }
let retry: { key: string; id: string } | undefined
let timer: ReturnType<typeof setTimeout> | undefined
function resetDetail() {
  clearTimeout(timer)
  detail.value = undefined
}
onUnmounted(resetDetail)
async function load() {
  busy.value = true
  error.value = undefined
  list.value = undefined
  revoke.value = ''
  resetDetail()
  try {
    const result = await supportAccess(ctx, { p_action: 'list' })
    if (result.action !== 'list') throw new Error('changed')
    list.value = result
  } catch (cause) {
    error.value = adminFailure(cause)
  } finally {
    busy.value = false
  }
}
void load()
async function run(input: AccessRequest) {
  if (busy.value || ctx.signal.aborted) return
  busy.value = true
  resetDetail()
  message.value = ''
  revoke.value = ''
  try {
    const result = await supportAccess(ctx, input, list.value)
    if (result.action === 'grant' || result.action === 'revoke') {
      message.value = result.action === 'grant' ? 'Freigabe bestätigt.' : 'Freigabe widerrufen.'
      if (result.action === 'grant') {
        retry = undefined
        email.value = course.value = purpose.value = ''
        review.value = false
      }
      await load()
    } else if (result.action === 'audit' || result.action === 'read') {
      detail.value = result
      if (result.action === 'read')
        timer = setTimeout(resetDetail, Math.max(0, Date.parse(result.expires_at) - Date.now()))
    }
  } catch (cause) {
    message.value =
      adminFailure(cause) === 'denied'
        ? 'Keine Berechtigung für diese Aktion.'
        : 'Nicht bestätigt. Prüfe die Eingaben und lade den aktuellen Stand.'
  } finally {
    busy.value = false
  }
}
function select(action: 'revoke' | 'read' | 'audit', item: Grant) {
  void run({ p_action: action, p_payload: { id: item.id } })
}
function grant() {
  if (!review.value) {
    review.value = true
    return
  }
  const fields = {
    scope: scope.value,
    course_id: scope.value === 'course' ? course.value.trim() : null,
    recipient_email: email.value.trim(),
    purpose: purpose.value.trim(),
    duration_minutes: Number(duration.value),
  }
  const key = JSON.stringify(fields)
  if (retry?.key !== key) retry = { key, id: crypto.randomUUID() }
  void run({ p_action: 'grant', p_payload: { ...fields, id: retry.id } })
}
</script>
<template>
  <AsyncState v-if="!list" :state="error ?? 'loading'" @retry="load" />
  <template v-else>
    <Alert v-if="message" tone="info">{{ message }}</Alert>
    <Card
      v-if="list.can_manage && list.can_issue && ctx.academy?.writable"
      accent="mint"
      class="grid min-w-0 gap-3 rounded-2xl p-5"
    >
      <h2 class="font-display text-lg font-semibold tracking-tight">Diagnosezugriff freigeben</h2>
      <p>
        Wähle ein bestätigtes lokales Supportkonto ohne Akademie-Rolle. Der Zugriff ist zeitlich begrenzt.
      </p>
      <form class="grid gap-3" @submit.prevent="grant">
        <fieldset :disabled="busy || review" class="grid min-w-0 gap-3 md:grid-cols-2">
          <label class="grid gap-1"
            >E-Mail des Supportkontos<Input v-model="email" type="email" required maxlength="254"
          /></label>
          <label class="grid gap-1"
            >Bereich<Select v-model="scope"
              ><option value="course">Ein Kurs</option>
              <option value="installation">Gesamte Installation</option></Select
            ></label
          >
          <label v-if="scope === 'course'" class="grid gap-1"
            >Kurs-ID<Input v-model="course" required maxlength="36" minlength="36"
          /></label>
          <label class="grid gap-1"
            >Dauer in Minuten<Input v-model="duration" type="number" min="15" max="1440" step="1" required
          /></label>
          <label class="grid gap-1 md:col-span-2"
            >Zweck der Freigabe<Input v-model="purpose" minlength="8" maxlength="240" required
          /></label>
        </fieldset>
        <div class="flex flex-wrap gap-2">
          <Button type="submit" shape="pill" :disabled="busy">{{
            review ? 'Diagnosezugriff bestätigen' : 'Freigabe prüfen'
          }}</Button>
          <Button v-if="review" variant="outline" shape="pill" :disabled="busy" @click="review = false"
            >Bearbeiten</Button
          >
        </div>
      </form>
    </Card>
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h2 class="font-display text-lg font-semibold tracking-tight">Freigaben</h2>
      <Button variant="outline" shape="pill" :disabled="busy" @click="load">Aktualisieren</Button>
    </div>
    <p v-if="!list.grants.length">Keine Freigaben vorhanden.</p>
    <Card
      v-for="item in list.grants"
      :key="item.id"
      accent="blue"
      class="grid min-w-0 gap-2 rounded-2xl p-4 wrap-anywhere"
    >
      <strong>{{ item.grantee_email }} · {{ statuses[item.status] }}</strong>
      <p>
        {{ item.scope === 'installation' ? 'Installation' : 'Kurs ' + item.course_id }} · bis
        {{ new Date(item.expires_at).toLocaleString('de-DE') }}
      </p>
      <p>{{ item.purpose }}</p>
      <div class="flex flex-wrap gap-2">
        <Button variant="outline" shape="pill" :disabled="busy" @click="select('audit', item)"
          >Protokoll anzeigen</Button
        >
        <template v-if="item.status === 'active'">
          <Button
            v-if="list.can_read && item.grantee_id === ctx.session.user.id"
            shape="pill"
            :disabled="busy"
            @click="select('read', item)"
            >Diagnose lesen</Button
          >
          <template v-if="list.can_manage">
            <Button
              v-if="revoke !== item.id"
              variant="outline"
              shape="pill"
              :disabled="busy"
              @click="revoke = item.id"
              >Widerrufen</Button
            >
            <template v-else>
              <Button variant="destructive" shape="pill" :disabled="busy" @click="select('revoke', item)"
                >Widerruf bestätigen</Button
              >
              <Button variant="ghost" shape="pill" :disabled="busy" @click="revoke = ''">Abbrechen</Button>
            </template>
          </template>
        </template>
      </div>
      <template v-if="detail?.id === item.id">
        <ol v-if="detail.action === 'audit'" class="divide-y divide-hairline/80">
          <li v-for="(row, index) in detail.events" :key="index" class="py-2">
            {{ events[row.kind] }} · {{ new Date(row.at).toLocaleString('de-DE') }} {{ row.actor_id }}
          </li>
        </ol>
        <p v-else-if="detail.diagnostic.scope === 'course'">
          {{ detail.diagnostic.published ? 'Veröffentlicht' : 'Nicht veröffentlicht' }} ·
          {{ detail.diagnostic.session_count }} Termine
        </p>
        <p v-else>{{ detail.diagnostic.edition }} · Lizenz aktiv · Version {{ detail.diagnostic.release }}</p>
        <Button class="justify-self-start" variant="outline" shape="pill" @click="resetDetail"
          >Schließen</Button
        >
      </template>
    </Card>
  </template>
</template>
