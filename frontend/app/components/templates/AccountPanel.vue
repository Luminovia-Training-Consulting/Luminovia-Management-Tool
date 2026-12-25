<script setup lang="ts">
import { onMounted, onScopeDispose, ref, watch } from 'vue'
import { useRuntimeConfig } from '#imports'
import { savePortalEmail } from '~/lib/portal-setup'
import { fromSelectValue, selectItem, type PortalSelectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import { useLocale } from '~/composables/useLocale'
import { hydrateTheme, useThemePreference } from '~/composables/useTheme'
import {
  persistUiPreferencePatch,
  readAppearance,
  saveAppearance,
  saveName,
  type SettingsContext,
  type Appearance,
} from '~/lib/account-settings'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ ctx: SettingsContext; factorCount?: number }>()
const { ctx } = props
const config = useRuntimeConfig().public
const appearance = ref<Appearance>(),
  theme = useThemePreference(),
  { locale, hydrateLocale } = useLocale()
const name = ref(''),
  email = ref(''),
  current = ref(ctx.session.user.email),
  busy = ref(false),
  failed = ref(false)
const message = ref(''),
  messageTone = ref<'success' | 'info' | 'destructive'>('success'),
  active = ref(''),
  copiedEmail = ref(false)
const signOutMessage = ref('')
const signOutTone = ref<'success' | 'destructive'>('success')
let copiedTimer: ReturnType<typeof setTimeout> | undefined
onScopeDispose(() => clearTimeout(copiedTimer))
async function copyEmail() {
  if (!current.value) return
  try {
    await navigator.clipboard.writeText(current.value)
    copiedEmail.value = true
    clearTimeout(copiedTimer)
    copiedTimer = setTimeout(() => {
      copiedEmail.value = false
    }, 1800)
  } catch {
    copiedEmail.value = false
  }
}
watch(
  () => ctx.session.user.email,
  (next) => {
    current.value = next
  },
)
async function load() {
  if (ctx.signal.aborted) return
  failed.value = false
  try {
    const result = await readAppearance(ctx)
    if (ctx.signal.aborted) return
    name.value = result.display_name
    hydrateTheme(result.appearance.theme)
    appearance.value = { ...result.appearance, theme: theme.value }
    hydrateLocale(result.appearance.language)
  } catch {
    if (ctx.signal.aborted) return
    failed.value = true
  }
}
onMounted(load)
watch(theme, (value) => {
  if (appearance.value && appearance.value.theme !== value) {
    appearance.value = { ...appearance.value, theme: value }
  }
})
watch(locale, (value) => {
  if (appearance.value && appearance.value.language !== value) {
    appearance.value = { ...appearance.value, language: value }
  }
})
async function chooseTheme(value: Appearance['theme']) {
  if (!appearance.value || busy.value) return
  appearance.value = { ...appearance.value, theme: value }
  hydrateTheme(value, { force: true })
  if (!ctx.writable || ctx.signal.aborted) return
  busy.value = true
  active.value = 'appearance'
  message.value = ''
  try {
    await persistUiPreferencePatch(ctx, { theme: value })
    if (ctx.signal.aborted) return
    messageTone.value = 'success'
    message.value = 'Farbschema gespeichert.'
  } catch {
    if (!ctx.signal.aborted) {
      messageTone.value = 'info'
      message.value = 'Farbschema lokal übernommen; Synchronisierung nicht bestätigt.'
    }
  } finally {
    if (!ctx.signal.aborted) busy.value = false
  }
}
async function signOutOthers() {
  if (busy.value || ctx.signal.aborted) return
  busy.value = true
  signOutMessage.value = ''
  try {
    const { error } = await ctx.client.auth.signOut({ scope: 'others' })
    if (ctx.signal.aborted) return
    if (error) throw error
    signOutTone.value = 'success'
    signOutMessage.value = 'Alle anderen Sitzungen wurden abgemeldet.'
  } catch {
    if (!ctx.signal.aborted) {
      signOutTone.value = 'destructive'
      signOutMessage.value = 'Abmelden der anderen Geräte nicht bestätigt. Bitte erneut versuchen.'
    }
  } finally {
    if (!ctx.signal.aborted) busy.value = false
  }
}
const themeItems: PortalSelectItem[] = [
  selectItem('System', 'system'),
  selectItem('Dunkel', 'dark'),
  selectItem('Hell', 'light'),
]
const languageItems: PortalSelectItem[] = [selectItem('Deutsch', 'de'), selectItem('English', 'en')]
function onThemeChange(raw: unknown) {
  const value = fromSelectValue(raw)
  if (value === 'system' || value === 'dark' || value === 'light') {
    void chooseTheme(value)
  }
}
function onLanguageChange(raw: unknown) {
  const value = fromSelectValue(raw)
  if (appearance.value && (value === 'de' || value === 'en')) {
    appearance.value.language = value
  }
}
function alertColor(tone: 'success' | 'info' | 'destructive'): 'success' | 'info' | 'error' {
  return tone === 'destructive' ? 'error' : tone
}
async function save(key: 'name' | 'appearance' | 'email') {
  if (!ctx.writable || busy.value || ctx.signal.aborted) return
  active.value = key
  busy.value = true
  message.value = ''
  try {
    if (!navigator.onLine) throw new Error('offline')
    if (key === 'email') {
      const status = await savePortalEmail(
        ctx.client,
        ctx.session,
        config.supabaseUrl,
        config.supabasePublishableKey,
        email.value,
      )
      if (ctx.signal.aborted) return
      if (status === 'saved') {
        current.value = email.value.trim()
        messageTone.value = 'success'
        message.value = 'E-Mail-Adresse geändert.'
      } else {
        messageTone.value = 'info'
        message.value = 'Prüfe deine Postfächer und bestätige die Änderung.'
      }
      email.value = ''
      return
    }
    if (key === 'name') {
      const savedName = await saveName(ctx, name.value)
      if (ctx.signal.aborted) return
      name.value = savedName
    } else if (appearance.value) {
      const savedAppearance = await saveAppearance(ctx, appearance.value)
      if (ctx.signal.aborted) return
      appearance.value = savedAppearance
      hydrateTheme(savedAppearance.theme, { force: true })
      hydrateLocale(savedAppearance.language)
    }
    if (ctx.signal.aborted) return
    messageTone.value = 'success'
    message.value = 'Änderungen gespeichert.'
  } catch {
    if (ctx.signal.aborted) return
    messageTone.value = 'destructive'
    message.value = 'Änderung nicht bestätigt. Bitte Eingaben und Verbindung prüfen.'
  } finally {
    if (!ctx.signal.aborted) busy.value = false
  }
}
</script>
<template>
  <div class="grid min-w-0 items-start gap-5 md:grid-cols-2">
    <UCard :class="portalCardClass({ accent: 'blue' })" :ui="{ body: 'grid gap-4 p-5' }">
      <h2 class="font-display text-lg font-semibold tracking-tight">Mein Konto</h2>
      <div class="flex flex-wrap items-center gap-1.5 text-sm break-all">
        <span>{{ current }}</span>
        <UButton
          v-if="current"
          type="button"
          color="neutral"
          variant="ghost"
          size="xs"
          square
          :icon="copiedEmail ? 'i-lucide-check' : 'i-lucide-copy'"
          class="size-7 min-h-7 shrink-0 rounded-full"
          aria-label="E-Mail-Adresse kopieren"
          @click="copyEmail"
        />
      </div>
      <p v-if="props.factorCount !== undefined || ctx.session.user.factors" class="text-sm text-muted">
        {{
          props.factorCount !== undefined
            ? props.factorCount > 0
              ? `${props.factorCount} Authenticator-App${props.factorCount === 1 ? '' : 's'} bestätigt.`
              : 'Keine bestätigte Authenticator-App hinterlegt.'
            : ctx.session.user.factors?.some(
                  (factor) => factor.factor_type === 'totp' && factor.status === 'verified',
                )
              ? 'Eine Authenticator-App ist bestätigt.'
              : 'Keine bestätigte Authenticator-App hinterlegt.'
        }}
      </p>
      <form v-if="ctx.writable" class="grid gap-2" @submit.prevent="save('email')">
        <label class="grid gap-1 text-sm font-medium"
          >Neue E-Mail-Adresse<UInput
            :model-value="email"
            type="email"
            maxlength="254"
            autocomplete="email"
            :disabled="busy"
            required
            @update:model-value="email = String($event ?? '')"
        /></label>
        <UButton
          type="submit"
          class="justify-self-start rounded-full"
          color="neutral"
          variant="outline"
          :disabled="busy || !email.trim() || email.trim().toLowerCase() === current?.toLowerCase()"
          >E-Mail-Adresse ändern</UButton
        >
        <UAlert
          v-if="active === 'email' && message"
          :color="alertColor(messageTone)"
          variant="subtle"
          :role="messageTone === 'destructive' ? 'alert' : 'status'"
          :description="message"
        />
      </form>
      <div class="flex flex-wrap gap-2">
        <UButton v-if="ctx.writable" to="/auth/password" color="primary" class="rounded-full">
          Passwort ändern
        </UButton>
        <UButton v-if="!ctx.academy" to="/profile" color="primary" variant="soft" class="rounded-full">
          Profil bearbeiten
        </UButton>
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="signOutOthers"
        >
          Auf allen anderen Geräten abmelden
        </UButton>
      </div>
      <UAlert
        v-if="signOutMessage"
        :color="alertColor(signOutTone)"
        variant="subtle"
        :role="signOutTone === 'destructive' ? 'alert' : 'status'"
        :description="signOutMessage"
      />
    </UCard>
    <UCard :class="portalCardClass({ accent: 'lilac' })" :ui="{ body: 'grid gap-4 p-5' }">
      <h2 class="font-display text-lg font-semibold tracking-tight">Darstellung und Sprache</h2>
      <AsyncState v-if="!appearance" :state="failed ? 'unavailable' : 'loading'" @retry="load" />
      <template v-else>
        <form v-if="ctx.academy" class="grid gap-2" @submit.prevent="save('name')">
          <label class="grid gap-1 text-sm font-medium"
            >Anzeigename<UInput
              :model-value="name"
              maxlength="120"
              required
              :disabled="busy || !ctx.writable"
              @update:model-value="name = String($event ?? '')"
          /></label>
          <UButton
            type="submit"
            class="justify-self-start"
            color="neutral"
            variant="outline"
            :disabled="busy || !ctx.writable"
            >Name speichern</UButton
          >
          <UAlert
            v-if="active === 'name' && message"
            :color="alertColor(messageTone)"
            variant="subtle"
            :role="messageTone === 'destructive' ? 'alert' : 'status'"
            :description="message"
          />
        </form>
        <label class="grid gap-1 text-sm font-medium"
          >Farbschema<USelect
            :model-value="appearance.theme"
            :items="themeItems"
            value-key="value"
            label-key="label"
            :disabled="busy"
            @update:model-value="onThemeChange"
        /></label>
        <label class="grid gap-1 text-sm font-medium"
          >Kontosprache<USelect
            :model-value="appearance.language"
            :items="languageItems"
            value-key="value"
            label-key="label"
            :disabled="busy || !ctx.writable"
            @update:model-value="onLanguageChange"
        /></label>
        <UButton
          class="justify-self-start"
          color="primary"
          :disabled="busy || !ctx.writable"
          @click="save('appearance')"
          >Darstellung speichern</UButton
        >
        <UAlert
          v-if="active === 'appearance' && message"
          :color="alertColor(messageTone)"
          variant="subtle"
          :role="messageTone === 'destructive' ? 'alert' : 'status'"
          :description="message"
        />
      </template>
    </UCard>
  </div>
</template>
