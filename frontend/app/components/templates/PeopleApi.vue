<script setup lang="ts">
import { onMounted, onUnmounted, ref, shallowRef } from 'vue'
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
import Card from '~/components/ui/Card.vue'
import Input from '~/components/ui/Input.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Button from '~/components/ui/Button.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const { ctx, person } = defineProps<{ ctx: PeopleContext; person: Person }>()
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
const names = { 'planning.read': 'Planung lesen', 'planning.write': 'Planung bearbeiten' }
function clear() {
  credential.value = ''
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
  <Card class="m-4 grid min-w-0 gap-4 p-4">
    <h3 class="font-semibold">Planungs-API · {{ person.display_name }}</h3>
    <p v-if="message" role="status">{{ message }}</p>
    <AsyncState v-if="!current" :state="failed ? 'unavailable' : 'loading'" @retry="request()" />
    <template v-else-if="credential">
      <p>
        Der Schlüssel wird nur jetzt angezeigt. Bewahre ihn sicher auf. Beim Tabwechsel wird er ausgeblendet.
      </p>
      <code class="break-all select-all">{{ credential }}</code>
      <Button class="justify-self-start" @click="clear">Schlüssel ausblenden</Button>
    </template>
    <template v-else-if="review">
      <p v-if="review === 'scopes'">
        Neue Freigabe für {{ person.display_name }} ·
        {{ draft.map((scope) => names[scope]).join(', ') || 'Kein Zugriff' }}. Schlüssel mit entfernten
        Rechten werden widerrufen.
      </p>
      <p v-else-if="review === 'issue'">
        Schlüssel „{{ label }}“ für {{ person.display_name }} erstellen?
        {{ grants.map((scope) => names[scope]).join(', ') }} · {{ days }} Tage
      </p>
      <p v-else>
        Schlüssel „{{ current.tokens.find((item) => item.id === target)?.label }}“ unwiderruflich sperren?
      </p>
      <div class="flex flex-wrap gap-2">
        <Button :disabled="busy" @click="request(true)">Bestätigen</Button
        ><Button :disabled="busy" variant="outline" @click="review = undefined">Abbrechen</Button>
      </div>
    </template>
    <template v-else>
      <p v-if="!current.eligible">Dieses Konto kann aktuell keine neuen API-Rechte erhalten.</p>
      <fieldset class="grid min-w-0 gap-1">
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
          class="justify-self-start"
          :disabled="busy || (!current.eligible && !!draft.length)"
          @click="review = 'scopes'"
          >Freigabe ändern</Button
        >
      </fieldset>
      <form
        v-if="current.eligible && current.scopes.length"
        class="grid gap-2"
        @submit.prevent="review = 'issue'"
      >
        <label class="grid gap-1">Schlüsselname<Input v-model="label" maxlength="120" required /></label>
        <label class="grid gap-1"
          >Gültigkeit in Tagen<Input v-model="days" type="number" step="1" min="1" max="90" required
        /></label>
        <Checkbox
          v-for="scope in current.scopes"
          :key="scope"
          :model-value="grants.includes(scope)"
          @update:model-value="toggle(grants, scope, $event)"
          >{{ names[scope] }}</Checkbox
        >
        <Button type="submit" class="justify-self-start" :disabled="busy || !grants.length || !label.trim()"
          >Schlüssel erstellen</Button
        >
      </form>
      <ul class="divide-y">
        <li
          v-for="item in current.tokens"
          :key="item.id"
          class="grid min-w-0 gap-2 py-2 text-sm wrap-anywhere"
        >
          <strong
            >{{ item.label }} ·
            {{
              item.revoked_at
                ? 'Widerrufen'
                : 'Gültig bis ' + new Date(item.expires_at).toLocaleDateString('de-DE')
            }}</strong
          >
          <p>{{ item.scopes.map((scope) => names[scope]).join(', ') }}</p>
          <Button
            v-if="!item.revoked_at"
            variant="outline"
            class="justify-self-start"
            :disabled="busy"
            @click="((target = item.id), (review = 'revoke'))"
            >Widerrufen</Button
          >
        </li>
      </ul>
    </template>
  </Card>
</template>
