<script setup lang="ts">
import { Check, Copy } from 'lucide-vue-next'
import { computed, onMounted, onUnmounted, ref, shallowRef } from 'vue'
import {
  accountApi,
  accountApiScopes,
  changeScopes,
  issueToken,
  revokeToken,
  type AccountApi,
  type AccountApiScope,
} from '~/lib/managed-account'
import type { Person } from '~/lib/people-directory'
import type { PeopleContext } from '~/lib/people-details'
import Alert from '~/components/ui/Alert.vue'
import Card from '~/components/ui/Card.vue'
import Input from '~/components/ui/Input.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Button from '~/components/ui/Button.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const { ctx, person, inDialog } = defineProps<{
  ctx: PeopleContext
  person: Person
  inDialog?: boolean
}>()
const emit = defineEmits<{ busy: [value: boolean] }>()
const current = shallowRef<AccountApi>(),
  draft = ref<AccountApiScope[]>([]),
  grants = ref<AccountApiScope[]>([])
const busy = ref(false),
  failed = ref(false),
  message = ref(''),
  label = ref(''),
  days = ref('30')
const review = ref<'scopes' | 'issue' | 'revoke'>(),
  target = ref(''),
  credential = ref('')
const copiedToken = ref(false)
const copiedCurl = ref(false)
const names = { 'planning.read': 'Planung lesen', 'planning.write': 'Planung bearbeiten' }
const curlSnippet = computed(() => {
  const origin = typeof window !== 'undefined' ? window.location.origin : 'https://PORTAL_HOST'
  const tokenPlaceholder = credential.value || '$LUMINOVIA_PLANNING_TOKEN'
  return `curl -sS -H "Authorization: Bearer ${tokenPlaceholder}" "${origin}/backend/functions/v1/planning-api/v1/schedule"`
})
async function copyText(text: string, which: 'token' | 'curl') {
  const targetRef = which === 'token' ? copiedToken : copiedCurl
  try {
    await navigator.clipboard.writeText(text)
    targetRef.value = true
    setTimeout(() => {
      targetRef.value = false
    }, 2000)
  } catch {
    targetRef.value = false
  }
}
function resetForm() {
  label.value = ''
  days.value = '30'
  grants.value = []
}
function resetScopes() {
  draft.value = [...(current.value?.scopes ?? [])]
}
function clear() {
  credential.value = ''
  copiedToken.value = false
  copiedCurl.value = false
}
function toggle(values: AccountApiScope[], scope: AccountApiScope, checked: boolean) {
  const index = values.indexOf(scope)
  if (checked && index < 0) values.push(scope)
  else if (!checked && index >= 0) values.splice(index, 1)
}
async function request(write = false) {
  if (busy.value || ctx.signal.aborted) return
  busy.value = true
  emit('busy', true)
  failed.value = false
  clear()
  message.value = ''
  try {
    if (!navigator.onLine) throw new Error('offline')
    const snapshot = current.value
    const action = review.value
    if (!write || !snapshot) current.value = await accountApi(ctx, person)
    else if (action === 'scopes') current.value = await changeScopes(ctx, person, snapshot, draft.value)
    else if (action === 'issue') {
      const issued = await issueToken(ctx, person, snapshot, grants.value, label.value, Number(days.value))
      current.value = { ...snapshot, tokens: [issued.token, ...snapshot.tokens] }
      if (document.visibilityState === 'visible') credential.value = issued.credential
      else
        message.value =
          'Schlüssel erstellt und ausgeblendet. Wenn du ihn nicht sichern konntest, widerrufe ihn.'
      label.value = ''
    } else if (action === 'revoke') {
      const updated = await revokeToken(ctx, person, snapshot, target.value)
      current.value = {
        ...snapshot,
        tokens: snapshot.tokens.map((item) => (item.id === updated.id ? updated : item)),
      }
    }
    draft.value = [...current.value!.scopes]
    grants.value = []
    if (write && !message.value) message.value = 'Änderung bestätigt.'
  } catch {
    current.value = undefined
    failed.value = true
    message.value = 'Vorgang nicht bestätigt. Bitte vor einem neuen Versuch den aktuellen Stand laden.'
  } finally {
    busy.value = false
    review.value = undefined
    emit('busy', false)
  }
}
onMounted(() => {
  document.addEventListener('visibilitychange', clear)
  void request()
})
onUnmounted(() => {
  document.removeEventListener('visibilitychange', clear)
  clear()
})
</script>
<template>
  <component
    :is="inDialog ? 'div' : Card"
    v-bind="inDialog ? {} : { accent: 'lilac' }"
    :class="inDialog ? 'grid min-w-0 gap-4' : 'm-4 grid min-w-0 gap-4 rounded-2xl p-4'"
  >
    <h3 v-if="!inDialog" class="font-display font-semibold">Planungs-API · {{ person.display_name }}</h3>
    <Alert v-if="message" :tone="failed ? 'destructive' : 'success'">{{ message }}</Alert>
    <AsyncState v-if="!current" :state="failed ? 'unavailable' : 'loading'" @retry="request()" />
    <template v-else-if="credential">
      <Alert tone="warning">
        Der Schlüssel wird nur jetzt angezeigt. Bewahre ihn sicher auf. Beim Tabwechsel wird er ausgeblendet.
      </Alert>
      <div class="flex flex-wrap items-center gap-2">
        <code
          class="min-w-0 flex-1 rounded-lg border border-hairline bg-surface-muted/40 px-3 py-2 font-mono text-xs break-all select-all"
          >{{ credential }}</code
        >
        <Button type="button" variant="outline" size="sm" shape="pill" @click="copyText(credential, 'token')">
          <Check v-if="copiedToken" class="size-3.5" aria-hidden="true" />
          <Copy v-else class="size-3.5" aria-hidden="true" />
          {{ copiedToken ? 'Kopiert' : 'Kopieren' }}
        </Button>
      </div>
      <div class="grid gap-1.5 rounded-lg border border-hairline bg-surface-muted/30 p-3 text-xs">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <span class="font-medium">Beispielaufruf (cURL)</span>
          <Button type="button" variant="ghost" size="sm" shape="pill" @click="copyText(curlSnippet, 'curl')">
            <Check v-if="copiedCurl" class="size-3.5" aria-hidden="true" />
            <Copy v-else class="size-3.5" aria-hidden="true" />
            {{ copiedCurl ? 'Kopiert' : 'cURL kopieren' }}
          </Button>
        </div>
        <pre class="overflow-x-auto font-mono text-xs break-all whitespace-pre-wrap">{{ curlSnippet }}</pre>
      </div>
      <Button shape="pill" class="justify-self-start" @click="clear">Schlüssel ausblenden</Button>
    </template>
    <template v-else-if="review">
      <Alert v-if="review === 'scopes'" tone="info">
        Neue Freigabe für {{ person.display_name }} ·
        {{ draft.map((scope) => names[scope]).join(', ') || 'Kein Zugriff' }}. Schlüssel mit entfernten
        Rechten werden widerrufen.
      </Alert>
      <Alert v-else-if="review === 'issue'" tone="info">
        Schlüssel „{{ label }}“ für {{ person.display_name }} erstellen?
        {{ grants.map((scope) => names[scope]).join(', ') }} · {{ days }} Tage
      </Alert>
      <Alert v-else tone="warning">
        Schlüssel „{{ current.tokens.find((item) => item.id === target)?.label }}“ unwiderruflich sperren?
      </Alert>
      <div class="flex flex-wrap gap-2">
        <Button shape="pill" :disabled="busy" @click="request(true)">Bestätigen</Button
        ><Button shape="pill" :disabled="busy" variant="outline" @click="review = undefined"
          >Abbrechen</Button
        >
      </div>
    </template>
    <template v-else>
      <Alert v-if="!current.eligible" tone="info"
        >Dieses Konto kann aktuell keine neuen API-Rechte erhalten.</Alert
      >
      <fieldset class="grid min-w-0 gap-2">
        <legend class="font-medium">Freigabe für das Konto</legend>
        <Checkbox
          v-for="scope in accountApiScopes"
          :key="scope"
          :disabled="busy || (!current.eligible && !draft.includes(scope))"
          :model-value="draft.includes(scope)"
          @update:model-value="toggle(draft, scope, $event)"
          >{{ names[scope] }}</Checkbox
        >
        <Button
          variant="outline"
          shape="pill"
          class="justify-self-start"
          :disabled="busy || (!current.eligible && !!draft.length)"
          @click="review = 'scopes'"
          >Freigabe ändern</Button
        >
        <Button
          variant="outline"
          shape="pill"
          class="justify-self-start"
          :disabled="busy"
          @click="resetScopes"
          >Abbrechen</Button
        >
      </fieldset>
      <form
        v-if="current.eligible && current.scopes.length"
        class="grid gap-3"
        @submit.prevent="review = 'issue'"
      >
        <label class="grid gap-1 text-sm font-medium"
          >Schlüsselname<Input v-model="label" maxlength="120" required
        /></label>
        <label class="grid gap-1 text-sm font-medium"
          >Gültigkeit in Tagen<Input v-model="days" type="number" step="1" min="1" max="90" required
        /></label>
        <Checkbox
          v-for="scope in current.scopes"
          :key="scope"
          :model-value="grants.includes(scope)"
          @update:model-value="toggle(grants, scope, $event)"
          >{{ names[scope] }}</Checkbox
        >
        <Button
          type="submit"
          shape="pill"
          class="justify-self-start"
          :disabled="busy || !grants.length || !label.trim()"
          >Schlüssel erstellen</Button
        >
        <Button variant="outline" shape="pill" class="justify-self-start" :disabled="busy" @click="resetForm"
          >Abbrechen</Button
        >
      </form>
      <ul class="divide-y divide-hairline/80">
        <li
          v-for="item in current.tokens"
          :key="item.id"
          class="grid min-w-0 gap-2 py-2.5 text-sm wrap-anywhere"
        >
          <strong class="tabular-nums"
            >{{ item.label }} ·
            {{
              item.revoked_at
                ? 'Widerrufen'
                : 'Gültig bis ' + new Date(item.expires_at).toLocaleDateString('de-DE')
            }}</strong
          >
          <p class="text-muted-foreground">{{ item.scopes.map((scope) => names[scope]).join(', ') }}</p>
          <Button
            v-if="!item.revoked_at"
            variant="outline"
            size="sm"
            shape="pill"
            class="justify-self-start"
            :disabled="busy"
            @click="((target = item.id), (review = 'revoke'))"
            >Widerrufen</Button
          >
        </li>
      </ul>
    </template>
  </component>
</template>
