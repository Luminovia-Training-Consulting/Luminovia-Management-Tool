<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { UCard } from '#components'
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
import { portalCardClass } from '~/lib/tones'
import PortalToggleGroup, { type ToggleGroupChoice } from '~/components/atoms/PortalToggleGroup.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const { ctx, person, inDialog } = defineProps<{ ctx: PeopleContext; person: Person; inDialog?: boolean }>()
const emit = defineEmits<{ busy: [value: boolean] }>()
const runtimeConfig = useRuntimeConfig()
const current = shallowRef<AccountApi>(),
  draft = ref<AccountApiScope[]>([]),
  grants = ref<AccountApiScope[]>([])
const busy = ref(false),
  failed = ref(false),
  message = ref(''),
  label = ref(''),
  days = ref('30')
const review = ref<'scopes' | 'issue' | 'revoke' | 'bulk-revoke'>(),
  target = ref(''),
  credential = ref('')
const tokenFilter = ref<'all' | 'active' | 'revoked'>('all')
const selectedTokenIds = shallowRef<string[]>([])
const copiedToken = ref(false),
  copiedCurl = ref(false)
let copyTokenTimer: ReturnType<typeof setTimeout> | undefined,
  copyCurlTimer: ReturnType<typeof setTimeout> | undefined
const names = { 'planning.read': 'Planung lesen', 'planning.write': 'Planung bearbeiten' }
const activeTokens = computed(() => (current.value?.tokens ?? []).filter((item) => !item.revoked_at))
const revokedTokens = computed(() => (current.value?.tokens ?? []).filter((item) => Boolean(item.revoked_at)))
const filteredTokens = computed(() => {
  const tokens = current.value?.tokens ?? []
  if (tokenFilter.value === 'active') return tokens.filter((item) => !item.revoked_at)
  if (tokenFilter.value === 'revoked') return tokens.filter((item) => Boolean(item.revoked_at))
  return tokens
})
const tokenFilterChoices = computed<ToggleGroupChoice[]>(() => [
  { value: 'all', label: `Alle (${current.value?.tokens.length ?? 0})` },
  { value: 'active', label: `Aktiv (${activeTokens.value.length})` },
  { value: 'revoked', label: `Widerrufen (${revokedTokens.value.length})` },
])
const activeFilteredTokens = computed(() => filteredTokens.value.filter((item) => !item.revoked_at))
const selectedActiveTokens = computed(() => {
  const idSet = new Set(selectedTokenIds.value)
  return activeFilteredTokens.value.filter((item) => idSet.has(item.id))
})
const curlSnippet = computed(() => {
  const browserOrigin = typeof window !== 'undefined' ? window.location.origin : 'https://PORTAL_HOST'
  const configured = String(runtimeConfig.public.supabaseUrl ?? '').trim()
  let baseUrl = browserOrigin
  if (configured) {
    try {
      baseUrl = new URL(configured, browserOrigin).href.replace(/\/+$/, '')
    } catch {
      baseUrl = browserOrigin
    }
  }
  const tokenPlaceholder = credential.value || '$LUMINOVIA_PLANNING_TOKEN'
  return `curl -sS -H "Authorization: Bearer ${tokenPlaceholder}" "${baseUrl}/functions/v1/planning-api/v1/schedule"`
})
function onTokenFilterChange(value: unknown) {
  if (value === 'all' || value === 'active' || value === 'revoked') {
    tokenFilter.value = value
    const allowed = new Set(activeFilteredTokens.value.map((item) => item.id))
    selectedTokenIds.value = selectedTokenIds.value.filter((id) => allowed.has(id))
  }
}
function toggleTokenSelect(id: string, checked: boolean) {
  if (checked) {
    if (!selectedTokenIds.value.includes(id)) selectedTokenIds.value = [...selectedTokenIds.value, id]
  } else {
    selectedTokenIds.value = selectedTokenIds.value.filter((item) => item !== id)
  }
}
function selectAllActiveTokens() {
  selectedTokenIds.value = activeFilteredTokens.value.map((item) => item.id)
}
function clearTokenSelection() {
  selectedTokenIds.value = []
}
async function copyText(text: string, which: 'token' | 'curl') {
  const targetRef = which === 'token' ? copiedToken : copiedCurl
  try {
    await navigator.clipboard.writeText(text)
    targetRef.value = true
    if (which === 'token') {
      clearTimeout(copyTokenTimer)
      copyTokenTimer = setTimeout(() => {
        copiedToken.value = false
      }, 2000)
    } else {
      clearTimeout(copyCurlTimer)
      copyCurlTimer = setTimeout(() => {
        copiedCurl.value = false
      }, 2000)
    }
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
    if (!write || !snapshot) {
      current.value = await accountApi(ctx, person)
      selectedTokenIds.value = []
    } else if (action === 'scopes') {
      current.value = await changeScopes(ctx, person, snapshot, draft.value)
      selectedTokenIds.value = []
    } else if (action === 'issue') {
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
      selectedTokenIds.value = selectedTokenIds.value.filter((id) => id !== updated.id)
    } else if (action === 'bulk-revoke') {
      const targets = [...selectedActiveTokens.value]
      let latest = snapshot
      let ok = 0
      let errCount = 0
      for (const item of targets) {
        if (ctx.signal.aborted) return
        try {
          const updated = await revokeToken(ctx, person, latest, item.id)
          latest = {
            ...latest,
            tokens: latest.tokens.map((entry) => (entry.id === updated.id ? updated : entry)),
          }
          current.value = latest
          ok++
        } catch {
          errCount++
        }
      }
      selectedTokenIds.value = []
      if (errCount > 0) {
        failed.value = true
        message.value = ok
          ? `${ok} Schlüssel widerrufen, ${errCount} fehlgeschlagen. Bitte Stand prüfen.`
          : `${errCount} Schlüssel konnten nicht widerrufen werden.`
      } else if (ok) message.value = `${ok} Schlüssel widerrufen.`
    }
    draft.value = [...current.value!.scopes]
    grants.value = []
    if (write && !message.value) message.value = 'Änderung bestätigt.'
  } catch {
    current.value = undefined
    selectedTokenIds.value = []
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
  clearTimeout(copyTokenTimer)
  clearTimeout(copyCurlTimer)
  clear()
})
</script>
<template>
  <component
    :is="inDialog ? 'div' : UCard"
    v-bind="inDialog ? {} : { ui: { body: 'grid min-w-0 gap-4' } }"
    :class="
      inDialog ? 'grid min-w-0 gap-4' : [portalCardClass({ accent: 'lilac' }), 'm-4 min-w-0 rounded-2xl']
    "
  >
    <h3 v-if="!inDialog" class="font-display font-semibold">Planungs-API · {{ person.display_name }}</h3>
    <UAlert
      v-if="message"
      :color="failed ? 'error' : 'success'"
      variant="subtle"
      :role="failed ? 'alert' : 'status'"
      :description="message"
    />
    <AsyncState v-if="!current" :state="failed ? 'unavailable' : 'loading'" @retry="request()" />
    <template v-else-if="credential">
      <UAlert
        color="warning"
        variant="subtle"
        role="status"
        description="Der Schlüssel wird nur jetzt angezeigt. Bewahre ihn sicher auf. Beim Tabwechsel wird er ausgeblendet."
      />
      <div class="flex flex-wrap items-center gap-2">
        <code
          class="min-w-0 flex-1 rounded-lg border border-hairline bg-surface-muted/40 px-3 py-2 font-mono text-xs break-all select-all"
          >{{ credential }}</code
        >
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          :icon="copiedToken ? 'i-lucide-check' : 'i-lucide-copy'"
          class="rounded-full"
          @click="copyText(credential, 'token')"
        >
          {{ copiedToken ? 'Kopiert' : 'Kopieren' }}
        </UButton>
      </div>
      <div class="grid gap-1.5 rounded-lg border border-hairline bg-surface-muted/30 p-3 text-xs">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <span class="font-medium">Beispielaufruf (cURL)</span>
          <UButton
            type="button"
            color="neutral"
            variant="ghost"
            size="sm"
            :icon="copiedCurl ? 'i-lucide-check' : 'i-lucide-copy'"
            class="rounded-full"
            @click="copyText(curlSnippet, 'curl')"
          >
            {{ copiedCurl ? 'Kopiert' : 'cURL kopieren' }}
          </UButton>
        </div>
        <pre class="overflow-x-auto font-mono text-xs break-all whitespace-pre-wrap">{{ curlSnippet }}</pre>
      </div>
      <UButton color="primary" variant="solid" class="justify-self-start rounded-full" @click="clear"
        >Schlüssel ausblenden</UButton
      >
    </template>
    <template v-else-if="review">
      <UAlert
        v-if="review === 'scopes'"
        color="info"
        variant="subtle"
        role="status"
        :description="`Neue Freigabe für ${person.display_name} · ${draft.map((scope) => names[scope]).join(', ') || 'Kein Zugriff'}. Schlüssel mit entfernten Rechten werden widerrufen.`"
      />
      <UAlert
        v-else-if="review === 'issue'"
        color="info"
        variant="subtle"
        role="status"
        :description="`Schlüssel „${label}“ für ${person.display_name} erstellen? ${grants.map((scope) => names[scope]).join(', ')} · ${days} Tage`"
      />
      <UAlert
        v-else-if="review === 'bulk-revoke'"
        color="warning"
        variant="subtle"
        role="status"
        :description="`${selectedActiveTokens.length} ausgewählte Schlüssel unwiderruflich sperren?`"
      />
      <UAlert
        v-else
        color="warning"
        variant="subtle"
        role="status"
        :description="`Schlüssel „${current.tokens.find((item) => item.id === target)?.label}“ unwiderruflich sperren?`"
      />
      <div class="flex flex-wrap gap-2">
        <UButton color="primary" variant="solid" class="rounded-full" :disabled="busy" @click="request(true)"
          >Bestätigen</UButton
        ><UButton
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="review = undefined"
          >Abbrechen</UButton
        >
      </div>
    </template>
    <template v-else>
      <UAlert
        v-if="!current.eligible"
        color="info"
        variant="subtle"
        role="status"
        description="Dieses Konto kann aktuell keine neuen API-Rechte erhalten."
      />
      <fieldset class="grid min-w-0 gap-2">
        <legend class="font-medium">Freigabe für das Konto</legend>
        <UCheckbox
          v-for="scope in accountApiScopes"
          :key="scope"
          :disabled="busy || (!current.eligible && !draft.includes(scope))"
          :model-value="draft.includes(scope)"
          :label="names[scope]"
          @update:model-value="toggle(draft, scope, $event === true)"
        />
        <div class="flex flex-wrap gap-2">
          <UButton
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy || (!current.eligible && !!draft.length)"
            @click="review = 'scopes'"
            >Freigabe ändern</UButton
          >
          <UButton
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy"
            @click="resetScopes"
            >Abbrechen</UButton
          >
        </div>
      </fieldset>
      <form
        v-if="current.eligible && current.scopes.length"
        class="grid gap-3"
        @submit.prevent="review = 'issue'"
      >
        <label class="grid gap-1 text-sm font-medium"
          >Schlüsselname<UInput
            :model-value="label"
            maxlength="120"
            required
            class="w-full"
            @update:model-value="label = String($event ?? '')"
        /></label>
        <label class="grid gap-1 text-sm font-medium"
          >Gültigkeit in Tagen<UInput
            :model-value="days"
            type="number"
            step="1"
            min="1"
            max="90"
            required
            class="w-full"
            @update:model-value="days = String($event ?? '')"
        /></label>
        <UCheckbox
          v-for="scope in current.scopes"
          :key="scope"
          :model-value="grants.includes(scope)"
          :label="names[scope]"
          @update:model-value="toggle(grants, scope, $event === true)"
        />
        <div class="flex flex-wrap gap-2">
          <UButton
            type="submit"
            color="primary"
            variant="solid"
            class="rounded-full"
            :disabled="busy || !grants.length || !label.trim()"
            >Schlüssel erstellen</UButton
          >
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy"
            @click="resetForm"
            >Abbrechen</UButton
          >
        </div>
      </form>
      <div v-if="current.tokens.length" class="grid gap-3 border-t border-hairline/80 pt-3">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <PortalToggleGroup
            :model-value="tokenFilter"
            :items="tokenFilterChoices"
            label="Schlüssel nach Status filtern"
            :disabled="busy"
            @update:model-value="onTokenFilterChange"
          />
        </div>
        <div
          v-if="activeFilteredTokens.length"
          class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 px-3 py-2 text-xs"
        >
          <span class="font-medium tabular-nums">{{ selectedActiveTokens.length }} ausgewählt</span>
          <UButton
            v-if="selectedActiveTokens.length < activeFilteredTokens.length"
            size="sm"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy"
            @click="selectAllActiveTokens"
          >
            Alle aktiven auswählen
          </UButton>
          <UButton
            v-if="selectedActiveTokens.length"
            size="sm"
            color="neutral"
            variant="ghost"
            class="rounded-full"
            :disabled="busy"
            @click="clearTokenSelection"
          >
            Auswahl aufheben
          </UButton>
          <UButton
            v-if="selectedActiveTokens.length"
            size="sm"
            color="error"
            variant="solid"
            class="rounded-full"
            :disabled="busy"
            @click="review = 'bulk-revoke'"
          >
            Auswahl widerrufen ({{ selectedActiveTokens.length }})
          </UButton>
        </div>
        <ul v-if="filteredTokens.length" class="divide-y divide-hairline/80">
          <li
            v-for="item in filteredTokens"
            :key="item.id"
            class="grid min-w-0 gap-2 py-2.5 text-sm wrap-anywhere"
          >
            <div class="flex flex-wrap items-start gap-2.5">
              <UCheckbox
                v-if="!item.revoked_at"
                :model-value="selectedTokenIds.includes(item.id)"
                :disabled="busy"
                :aria-label="'Schlüssel auswählen: ' + item.label"
                class="shrink-0"
                @update:model-value="toggleTokenSelect(item.id, $event === true)"
              />
              <div class="grid min-w-0 flex-1 gap-1">
                <strong class="tabular-nums"
                  >{{ item.label }} ·
                  {{
                    item.revoked_at
                      ? 'Widerrufen'
                      : 'Gültig bis ' + new Date(item.expires_at).toLocaleDateString('de-DE')
                  }}</strong
                >
                <p class="text-muted">{{ item.scopes.map((scope) => names[scope]).join(', ') }}</p>
              </div>
            </div>
            <UButton
              v-if="!item.revoked_at"
              color="neutral"
              variant="outline"
              size="sm"
              class="justify-self-start rounded-full"
              :disabled="busy"
              @click="((target = item.id), (review = 'revoke'))"
              >Widerrufen</UButton
            >
          </li>
        </ul>
        <p v-else class="text-sm text-muted">Keine Schlüssel für diesen Filter.</p>
      </div>
    </template>
  </component>
</template>
