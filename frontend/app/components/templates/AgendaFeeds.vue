<script setup lang="ts">
import { Check, Copy } from 'lucide-vue-next'
import { ref, watch } from 'vue'
import { useRuntimeConfig } from '#app'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { subscriptions, subscriptionKey, rotateFeed, revokeFeed, type Subscription } from '~/lib/agenda-tools'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const config = useRuntimeConfig().public
const { session } = usePortalAuth()
const { value, status, reload, save, busy, notice, warning } = useCourseQuery(() => 'feeds', subscriptions)
const selected = ref<Subscription>()
const mode = ref<'save' | 'revoke'>()
const label = ref('')
const personal = ref(false)
const url = ref('')
const copied = ref(false)
const copyError = ref('')
let key: ReturnType<typeof subscriptionKey> | undefined
function reset() {
  mode.value = selected.value = key = undefined
  label.value = url.value = copyError.value = ''
  copied.value = false
  personal.value = false
}
async function copyUrl() {
  if (!url.value) return
  copyError.value = ''
  try {
    await navigator.clipboard.writeText(url.value)
    copied.value = true
  } catch {
    copied.value = false
    copyError.value = 'Kopieren nicht möglich. Bitte die Adresse manuell markieren und kopieren.'
  }
}
watch(() => session.value?.user.id, reset, { flush: 'sync' })
watch(
  [personal, label],
  () => {
    key = undefined
  },
  { flush: 'sync' },
)
function choose(action: 'save' | 'revoke', row?: Subscription) {
  reset()
  selected.value = row
  mode.value = action
  label.value = row?.label ?? ''
  personal.value = !!row?.include_private
}
async function submit() {
  const row = selected.value
  if (mode.value === 'revoke' && row) {
    await save((ctx) => revokeFeed(ctx, row), 'Abo widerrufen.')
  } else if (mode.value === 'save') {
    key ??= subscriptionKey()
    const current = key
    await save(async (ctx) => {
      const secret = await rotateFeed(ctx, config.supabaseUrl, row, label.value, personal.value, current)
      if (!ctx.signal.aborted) {
        url.value = secret
        copied.value = false
        copyError.value = ''
      }
    }, 'Abo gespeichert.')
  }
  if (!warning.value) {
    mode.value = key = undefined
  }
}
function refresh() {
  reset()
  reload()
}
function replay() {
  if (!key || busy.value) return
  warning.value = ''
  void submit()
}
</script>
<template>
  <div class="grid gap-3 text-sm">
    <CourseFeedback :notice="notice" :warning="warning" @reload="refresh" />
    <Button v-if="warning && mode === 'save'" variant="outline" @click="replay"
      >Unverändert erneut senden</Button
    >
    <template v-if="url">
      <p>
        Dieser persönliche Link ist nur jetzt sichtbar. Wer ihn kennt, kann deinen Kalender abrufen. Bewahre
        ihn vertraulich auf.
      </p>
      <label
        >Abo-Adresse<Input
          :model-value="url"
          readonly
          autocomplete="off"
          @focus="($event.target as HTMLInputElement).select()"
      /></label>
      <div class="flex flex-wrap gap-2">
        <Button type="button" variant="outline" @click="copyUrl">
          <Check v-if="copied" class="size-4" aria-hidden="true" />
          <Copy v-else class="size-4" aria-hidden="true" />
          {{ copied ? 'Kopiert' : 'Adresse kopieren' }}
        </Button>
        <Button @click="reset">Adresse ausblenden</Button>
      </div>
      <p v-if="copyError" role="alert" class="text-xs text-danger">{{ copyError }}</p>
    </template>
    <AsyncState v-else-if="!value" :state="status" @retry="reload" />
    <fieldset v-else :disabled="busy || !!warning" class="grid min-w-0 gap-4">
      <form v-if="mode" class="grid gap-3" @submit.prevent="submit">
        <template v-if="mode === 'save'">
          <label>Bezeichnung<Input v-model="label" required maxlength="80" /></label>
          <label class="flex items-center gap-2"
            ><Checkbox v-model="personal" />Private Termine einschließen</label
          >
          <p v-if="selected">Die bisherige Adresse wird ungültig.</p>
        </template>
        <p v-else>Das Abo „{{ label }}“ und den Zugriff über diese Adresse widerrufen?</p>
        <Button type="submit">{{
          mode === 'revoke' ? 'Abo widerrufen' : selected ? 'Adresse ersetzen' : 'Abo erstellen'
        }}</Button>
        <Button variant="outline" @click="reset">Abbrechen</Button>
      </form>
      <template v-else>
        <Button @click="choose('save')">Neues Kalenderabo</Button>
        <article v-for="row in value" :key="row.id" class="grid gap-2 border-t pt-3">
          <h3 class="wrap-anywhere font-semibold">{{ row.label }}</h3>
          <p>
            {{ row.include_private ? 'Mit privaten Terminen' : 'Nur Aufträge' }} ·
            {{
              row.revoked_at
                ? 'Widerrufen'
                : 'Ablauf am ' + new Date(row.expires_at).toLocaleDateString('de-DE')
            }}
          </p>
          <div v-if="!row.revoked_at" class="flex flex-wrap gap-2">
            <Button variant="outline" size="sm" @click="choose('save', row)">Adresse erneuern</Button
            ><Button variant="ghost" size="sm" @click="choose('revoke', row)">Widerrufen</Button>
          </div>
        </article>
      </template>
    </fieldset>
  </div>
</template>
