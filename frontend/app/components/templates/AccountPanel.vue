<script setup lang="ts">
import { ref, onMounted, watch } from 'vue'
import { useRuntimeConfig } from '#imports'
import { savePortalEmail } from '~/lib/portal-setup'
import { useLocalePreference } from '~/composables/useLocale'
import { hydrateTheme, useThemePreference } from '~/composables/useTheme'
import {
  readAppearance,
  saveAppearance,
  saveName,
  type SettingsContext,
  type Appearance,
} from '~/lib/account-settings'
import { applyDocumentLocale, writeStoredLocale } from '~/lib/i18n'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const { ctx } = defineProps<{ ctx: SettingsContext }>()
const config = useRuntimeConfig().public
const appearance = ref<Appearance>(),
  theme = useThemePreference(),
  locale = useLocalePreference()
const name = ref(''),
  email = ref(''),
  current = ref(ctx.session.user.email),
  busy = ref(false),
  failed = ref(false)
const message = ref(''),
  active = ref('')
function syncLocale(next: Appearance['language']) {
  locale.value = next
  writeStoredLocale(next)
  applyDocumentLocale(next)
}
async function load() {
  if (ctx.signal.aborted) return
  failed.value = false
  try {
    const result = await readAppearance(ctx)
    if (ctx.signal.aborted) return
    name.value = result.display_name
    hydrateTheme(result.appearance.theme)
    appearance.value = { ...result.appearance, theme: theme.value }
    syncLocale(result.appearance.language)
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
  if (!appearance.value) return
  appearance.value = { ...appearance.value, theme: value }
  hydrateTheme(value, { force: true })
  if (!ctx.writable || ctx.signal.aborted) return
  try {
    await saveAppearance(ctx, appearance.value)
  } catch {
    /* Best effort: the choice already applies locally and persists in this browser. */
  }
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
      if (status === 'saved') current.value = email.value.trim()
      message.value =
        status === 'saved' ? 'E-Mail-Adresse geändert.' : 'Prüfe deine Postfächer und bestätige die Änderung.'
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
      syncLocale(savedAppearance.language)
    }
    if (ctx.signal.aborted) return
    message.value = 'Änderungen gespeichert.'
  } catch {
    if (ctx.signal.aborted) return
    message.value = 'Änderung nicht bestätigt. Bitte Eingaben und Verbindung prüfen.'
  } finally {
    if (!ctx.signal.aborted) busy.value = false
  }
}
</script>
<template>
  <div class="grid min-w-0 items-start gap-5 md:grid-cols-2">
    <Card accent="blue" class="grid gap-4 rounded-2xl p-5">
      <h2 class="font-display text-lg font-semibold tracking-tight">Mein Konto</h2>
      <p class="text-sm break-all">{{ current }}</p>
      <p v-if="ctx.session.user.factors" class="text-sm text-muted-foreground">
        {{
          ctx.session.user.factors.some(
            (factor) => factor.factor_type === 'totp' && factor.status === 'verified',
          )
            ? 'Eine Authenticator-App ist bestätigt.'
            : 'Keine bestätigte Authenticator-App hinterlegt.'
        }}
      </p>
      <form v-if="ctx.writable" class="grid gap-2" @submit.prevent="save('email')">
        <label class="grid gap-1"
          >Neue E-Mail-Adresse<Input
            v-model="email"
            type="email"
            maxlength="254"
            autocomplete="email"
            :disabled="busy"
            required
        /></label>
        <Button
          type="submit"
          class="justify-self-start"
          variant="outline"
          shape="pill"
          :disabled="busy || !email.trim() || email.trim().toLowerCase() === current?.toLowerCase()"
          >E-Mail-Adresse ändern</Button
        >
        <p v-if="active === 'email'" role="status">{{ message }}</p>
      </form>
      <div class="flex flex-wrap gap-2">
        <Button v-if="ctx.writable" shape="pill" as-child
          ><NuxtLink to="/auth/password">Passwort ändern</NuxtLink></Button
        >
        <Button v-if="!ctx.academy" as-child variant="tinted" shape="pill"
          ><NuxtLink to="/profile">Profil bearbeiten</NuxtLink></Button
        >
      </div>
    </Card>
    <Card accent="lilac" class="grid gap-4 rounded-2xl p-5">
      <h2 class="font-display text-lg font-semibold tracking-tight">Darstellung und Sprache</h2>
      <AsyncState v-if="!appearance" :state="failed ? 'unavailable' : 'loading'" @retry="load" />
      <template v-else>
        <form v-if="ctx.academy" class="grid gap-2" @submit.prevent="save('name')">
          <label class="grid gap-1"
            >Anzeigename<Input v-model="name" maxlength="120" required :disabled="busy || !ctx.writable"
          /></label>
          <Button type="submit" class="justify-self-start" variant="outline" :disabled="busy || !ctx.writable"
            >Name speichern</Button
          >
          <p v-if="active === 'name'" role="status">{{ message }}</p>
        </form>
        <label class="grid gap-1"
          >Farbschema<Select
            :model-value="appearance.theme"
            :disabled="busy"
            @update:model-value="chooseTheme($event as Appearance['theme'])"
            ><option value="system">System</option>
            <option value="dark">Dunkel</option>
            <option value="light">Hell</option></Select
          ></label
        >
        <label class="grid gap-1"
          >Kontosprache<Select v-model="appearance.language" :disabled="busy || !ctx.writable"
            ><option value="de">Deutsch</option>
            <option value="en">English</option></Select
          ></label
        >
        <Button class="justify-self-start" :disabled="busy || !ctx.writable" @click="save('appearance')"
          >Darstellung speichern</Button
        >
        <p v-if="active === 'appearance'" role="status">{{ message }}</p>
      </template>
    </Card>
  </div>
</template>
