<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import { useRuntimeConfig } from '#app'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { subscriptions, subscriptionKey, rotateFeed, revokeFeed, type Subscription } from '~/lib/agenda-tools'
import SearchField from '~/components/atoms/SearchField.vue'
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const config = useRuntimeConfig().public
const { session } = usePortalAuth()
const { value, status, reload, save, busy, notice, warning } = useCourseQuery(() => 'feeds', subscriptions, {
  cacheKey: 'agenda:feeds',
})
const selected = ref<Subscription>()
const mode = ref<'save' | 'revoke'>()
const label = ref('')
const personal = ref(false)
const url = ref('')
const copied = ref(false)
const copyError = ref('')
const statusFilter = ref<'all' | 'active' | 'revoked'>('active')
const statusFilterItems: Array<{ label: string; value: 'all' | 'active' | 'revoked' }> = [
  { label: 'Aktive', value: 'active' },
  { label: 'Widerrufene', value: 'revoked' },
  { label: 'Alle', value: 'all' },
]
const feedSearch = ref('')
const selectedIds = shallowRef<string[]>([])
let key: ReturnType<typeof subscriptionKey> | undefined

const filteredFeeds = computed(() => {
  const term = feedSearch.value.trim().toLocaleLowerCase('de')
  return (value.value ?? []).filter((row) => {
    if (statusFilter.value === 'active' && row.revoked_at) return false
    if (statusFilter.value === 'revoked' && !row.revoked_at) return false
    if (!term) return true
    return row.label.toLocaleLowerCase('de').includes(term)
  })
})
const selectedActiveFeeds = computed(() => {
  const idSet = new Set(selectedIds.value)
  return filteredFeeds.value.filter((row) => idSet.has(row.id) && !row.revoked_at)
})
const hasActiveFiltered = computed(() => filteredFeeds.value.some((row) => !row.revoked_at))
watch(filteredFeeds, (visible) => {
  const valid = new Set(visible.filter((row) => !row.revoked_at).map((row) => row.id))
  const pruned = selectedIds.value.filter((id) => valid.has(id))
  if (pruned.length !== selectedIds.value.length) selectedIds.value = pruned
})

function reset() {
  mode.value = selected.value = key = undefined
  label.value = url.value = copyError.value = ''
  copied.value = false
  personal.value = false
}
function toggleSelect(id: string, checked: boolean) {
  selectedIds.value = checked
    ? selectedIds.value.includes(id)
      ? selectedIds.value
      : [...selectedIds.value, id]
    : selectedIds.value.filter((item) => item !== id)
}
function selectAllActive() {
  selectedIds.value = filteredFeeds.value.filter((row) => !row.revoked_at).map((row) => row.id)
}
function clearSelection() {
  selectedIds.value = []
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
watch(
  () => session.value?.user.id,
  () => {
    reset()
    selectedIds.value = []
  },
  { flush: 'sync' },
)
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
async function bulkRevoke() {
  const targets = selectedActiveFeeds.value
  if (!targets.length || busy.value || warning.value) return
  let ok = 0
  let failed = 0
  await save(
    async (ctx) => {
      for (const row of targets) {
        if (ctx.signal.aborted) return
        try {
          await revokeFeed(ctx, row)
          ok++
        } catch {
          failed++
        }
      }
      if (failed > 0) throw new Error(`${ok} widerrufen, ${failed} fehlgeschlagen.`)
    },
    `${ok || targets.length} Abo(s) widerrufen.`,
  )
  if (!warning.value) selectedIds.value = []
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
  selectedIds.value = []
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
    <UButton
      v-if="warning && mode === 'save'"
      type="button"
      color="neutral"
      variant="outline"
      class="rounded-full"
      @click="replay"
      >Unverändert erneut senden</UButton
    >
    <template v-if="url">
      <p>
        Dieser persönliche Link ist nur jetzt sichtbar. Wer ihn kennt, kann deinen Kalender abrufen. Bewahre
        ihn vertraulich auf.
      </p>
      <label class="grid gap-1"
        >Abo-Adresse<UInput
          :model-value="url"
          readonly
          autocomplete="off"
          @focus="($event.target as HTMLInputElement).select()"
      /></label>
      <div class="flex flex-wrap gap-2">
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :icon="copied ? 'i-lucide-check' : 'i-lucide-copy'"
          @click="copyUrl"
        >
          {{ copied ? 'Kopiert' : 'Adresse kopieren' }}
        </UButton>
        <UButton type="button" color="primary" variant="solid" class="rounded-full" @click="reset"
          >Adresse ausblenden</UButton
        >
      </div>
      <UAlert v-if="copyError" color="error" variant="subtle" role="alert" :description="copyError" />
    </template>
    <AsyncState v-else-if="!value" :state="status" @retry="reload" />
    <fieldset v-else :disabled="busy || !!warning" class="grid min-w-0 gap-4">
      <form v-if="mode" class="grid gap-3" @submit.prevent="submit">
        <template v-if="mode === 'save'">
          <label class="grid gap-1">Bezeichnung<UInput v-model="label" required maxlength="80" /></label>
          <UCheckbox v-model="personal" label="Private Termine einschließen" />
          <p v-if="selected">Die bisherige Adresse wird ungültig.</p>
        </template>
        <p v-else>Das Abo „{{ label }}“ und den Zugriff über diese Adresse widerrufen?</p>
        <UButton type="submit" color="primary" variant="solid" class="rounded-full">{{
          mode === 'revoke' ? 'Abo widerrufen' : selected ? 'Adresse ersetzen' : 'Abo erstellen'
        }}</UButton>
        <UButton type="button" color="neutral" variant="outline" class="rounded-full" @click="reset"
          >Abbrechen</UButton
        >
      </form>
      <template v-else>
        <UButton type="button" color="primary" variant="solid" class="rounded-full" @click="choose('save')"
          >Neues Kalenderabo</UButton
        >
        <div v-if="value.length" class="grid gap-2 sm:grid-cols-[minmax(0,1fr)_auto]">
          <SearchField
            v-if="value.length > 3"
            v-model="feedSearch"
            label="Kalenderabos durchsuchen"
            placeholder="Bezeichnung suchen"
          />
          <USelect
            v-model="statusFilter"
            :items="statusFilterItems"
            value-key="value"
            label-key="label"
            aria-label="Abo-Status filtern"
          />
        </div>
        <div
          v-if="hasActiveFiltered"
          class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/70 bg-surface-muted/30 px-3 py-2 text-xs"
        >
          <span class="font-medium text-muted-foreground tabular-nums"
            >{{ selectedActiveFeeds.length }} ausgewählt</span
          >
          <UButton
            type="button"
            size="sm"
            color="neutral"
            variant="outline"
            class="rounded-full"
            @click="selectAllActive"
            >Alle aktiven</UButton
          >
          <UButton
            v-if="selectedActiveFeeds.length"
            type="button"
            size="sm"
            color="neutral"
            variant="ghost"
            class="rounded-full"
            @click="clearSelection"
          >
            Auswahl aufheben
          </UButton>
          <UButton
            v-if="selectedActiveFeeds.length"
            type="button"
            size="sm"
            color="error"
            variant="solid"
            class="rounded-full"
            @click="bulkRevoke"
          >
            Widerrufen ({{ selectedActiveFeeds.length }})
          </UButton>
        </div>
        <p v-if="!filteredFeeds.length">Keine passenden Kalenderabos.</p>
        <article v-for="row in filteredFeeds" :key="row.id" class="grid gap-2 border-t pt-3">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex min-w-0 items-center gap-2">
              <UCheckbox
                v-if="!row.revoked_at"
                class="min-h-6 shrink-0"
                :model-value="selectedIds.includes(row.id)"
                :aria-label="row.label + ' auswählen'"
                @update:model-value="toggleSelect(row.id, $event === true)"
              />
              <h3 class="wrap-anywhere font-semibold">{{ row.label }}</h3>
            </div>
            <UBadge :color="row.revoked_at ? 'neutral' : 'success'" variant="subtle">
              {{ row.revoked_at ? 'Widerrufen' : 'Aktiv' }}
            </UBadge>
          </div>
          <p class="text-muted-foreground">
            {{ row.include_private ? 'Mit privaten Terminen' : 'Nur Aufträge' }} ·
            {{
              row.revoked_at
                ? 'Widerrufen'
                : 'Ablauf am ' + new Date(row.expires_at).toLocaleDateString('de-DE')
            }}
          </p>
          <div v-if="!row.revoked_at" class="flex flex-wrap gap-2">
            <UButton
              type="button"
              color="neutral"
              variant="outline"
              size="sm"
              class="rounded-full"
              @click="choose('save', row)"
              >Adresse erneuern</UButton
            ><UButton
              type="button"
              color="neutral"
              variant="ghost"
              size="sm"
              class="rounded-full"
              @click="choose('revoke', row)"
              >Widerrufen</UButton
            >
          </div>
        </article>
      </template>
    </fieldset>
  </div>
</template>
