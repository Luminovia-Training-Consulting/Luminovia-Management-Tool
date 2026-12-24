<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useClipboardCopy } from '~/composables/useClipboardCopy'
import { formatDateTimeDe } from '~/lib/format-cache'
import type { Person, SendResult } from '~/lib/people-directory'
import { roleNames as roles } from '~/lib/people-management'

const props = defineProps<{
  person: Person
  inspect: boolean
  allowed: boolean
  busy: boolean
  blocked: boolean
  status?: SendResult
  details: boolean
  expanded: boolean
  activation: boolean
  activationError?: string
}>()
defineEmits<{ resend: []; toggle: []; activate: []; refresh: [] }>()
const confirm = ref(false)
const { copiedKey, copy } = useClipboardCopy()

watch(
  () => [props.person.account?.active, props.activationError] as const,
  () => {
    confirm.value = false
  },
)

const verifiedTopics = computed(() => (props.person.topics ?? []).filter((topic) => topic.verified))
const languages = computed(() => (props.person.languages ?? []).filter(Boolean))
const ratingLabel = computed(() => {
  const count = props.person.review_count ?? 0
  const average = props.person.rating_average ?? 0
  if (count <= 0 || !Number.isFinite(average)) return ''
  return `${average.toLocaleString('de-DE', { minimumFractionDigits: 1, maximumFractionDigits: 1 })} (${count})`
})
const copyIdValue = computed(() => props.person.luminovia_user_id ?? props.person.id)
const showResendAction = computed(
  () => props.allowed && props.status !== 'requested' && props.status !== 'denied',
)
const showActivationAction = computed(() => props.activation && Boolean(props.person.account))

const booking = {
  setup: 'Konto noch offen',
  cv: 'Lebenslauf fehlt',
  contract: 'Gültiger Vertrag fehlt',
  ready: 'Buchbar',
}
const outcomes = {
  requested: 'Bestätigungsmail angefordert. Bitte auch den Spamordner prüfen.',
  unavailable: 'Versand nicht bestätigt. Bitte prüfe den Status vor einem erneuten Versuch.',
  denied: 'Für dieses Konto ist kein erneuter Versand möglich.',
  changed: 'Die Kontodaten haben sich geändert. Bitte aktualisiere die Liste.',
}
</script>

<template>
  <article
    class="list-row-virtual grid min-w-0 gap-4 p-5 lg:grid-cols-[minmax(12rem,1fr)_2fr] lg:items-start"
    :class="person.account && !person.account.active && 'bg-danger/5'"
  >
    <div class="min-w-0 space-y-1.5">
      <h3 class="font-display font-semibold wrap-anywhere">
        {{ person.display_name || 'Ohne Anzeigenamen' }}
      </h3>
      <div
        v-if="person.account?.email"
        class="flex flex-wrap items-center gap-1.5 text-xs text-muted-foreground"
      >
        <span class="min-w-0 wrap-anywhere">{{ person.account.email }}</span>
        <UButton
          type="button"
          size="sm"
          square
          color="neutral"
          variant="ghost"
          class="min-h-9 size-9 rounded-full"
          :icon="copiedKey === 'email' ? 'i-lucide-check' : 'i-lucide-copy'"
          aria-label="E-Mail kopieren"
          @click="copy(person.account.email, 'email')"
        />
      </div>
      <div class="flex flex-wrap items-center gap-1.5 text-xs text-muted-foreground tabular-nums">
        <code>{{ copyIdValue }}</code>
        <UButton
          type="button"
          size="sm"
          square
          color="neutral"
          variant="ghost"
          class="min-h-9 size-9 rounded-full"
          :icon="copiedKey === 'id' ? 'i-lucide-check' : 'i-lucide-copy'"
          aria-label="ID kopieren"
          @click="copy(copyIdValue, 'id')"
        />
        <span v-if="person.country">{{ person.country }}</span>
        <span v-if="person.time_zone">· {{ person.time_zone }}</span>
      </div>
      <div
        v-if="ratingLabel || verifiedTopics.length || languages.length"
        class="flex flex-wrap items-center gap-1.5 pt-0.5"
      >
        <UBadge v-if="ratingLabel" color="warning" variant="subtle" class="gap-1 tabular-nums">
          <UIcon name="i-lucide-star" class="size-3" aria-hidden="true" />
          {{ ratingLabel }}
        </UBadge>
        <UBadge
          v-for="topic in verifiedTopics"
          :key="topic.id"
          color="neutral"
          variant="soft"
          class="wrap-anywhere"
        >
          {{ topic.label_de || topic.label_en || topic.id }}
        </UBadge>
        <UBadge v-for="lang in languages" :key="lang" color="neutral" variant="outline" class="uppercase">
          {{ lang }}
        </UBadge>
      </div>
      <p
        v-if="person.account && person.account.last_sign_in_at !== undefined"
        class="text-xs text-muted-foreground tabular-nums"
      >
        {{
          person.account.last_sign_in_at
            ? 'Zuletzt aktiv ' + formatDateTimeDe(person.account.last_sign_in_at)
            : 'Noch nicht angemeldet'
        }}
      </p>
      <p
        v-if="person.bio_de || person.bio_en"
        class="line-clamp-3 text-sm text-muted-foreground wrap-anywhere"
      >
        {{ person.bio_de?.trim() || person.bio_en }}
      </p>
      <div class="flex flex-wrap items-center gap-2 pt-1">
        <UButton
          v-if="details"
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :aria-expanded="expanded"
          @click="$emit('toggle')"
          >{{ expanded ? 'Schließen' : person.account ? 'Dokumente prüfen' : 'Profil ansehen' }}</UButton
        >
        <UButton
          size="sm"
          color="neutral"
          variant="ghost"
          icon="i-lucide-external-link"
          class="rounded-full"
          :to="'/people/' + encodeURIComponent(person.id)"
        >
          Profilseite öffnen
        </UButton>
      </div>
    </div>
    <div v-if="person.account || (inspect && person.readiness)" class="grid gap-3">
      <div v-if="person.account" class="flex flex-wrap items-center gap-2">
        <UBadge v-for="role in person.account.roles" :key="role" color="neutral" variant="outline">{{
          roles[role] ?? role
        }}</UBadge>
        <UBadge :color="person.account.active ? 'success' : 'error'" variant="subtle">{{
          person.account.active ? 'Aktiv' : 'Gesperrt'
        }}</UBadge>
        <UBadge
          v-if="person.account.active && (allowed || person.account.setup_pending)"
          color="warning"
          variant="subtle"
        >
          Einrichtung offen
        </UBadge>
        <UBadge v-if="person.account.email_confirmed_at" color="success" variant="subtle">
          E-Mail bestätigt · {{ formatDateTimeDe(person.account.email_confirmed_at) }}
        </UBadge>
        <UBadge v-else-if="person.account.invite_status === 'failed'" color="error" variant="subtle">
          Mail-Zustellung fehlgeschlagen
        </UBadge>
        <UBadge v-else-if="person.account.invite_status === 'sent'" color="warning" variant="subtle">
          Einladungsmail gesendet · Bestätigung offen
          <template v-if="person.account.invite_sent_at">
            · {{ formatDateTimeDe(person.account.invite_sent_at) }}
          </template>
        </UBadge>
        <UBadge v-else color="neutral" variant="soft">E-Mail nicht bestätigt</UBadge>
      </div>
      <dl v-else-if="person.readiness" class="grid gap-3 sm:grid-cols-3">
        <div>
          <dt class="mb-1 text-xs text-muted-foreground">Einladung</dt>
          <dd class="text-sm">
            {{
              person.readiness.confirmed_after_invite === null
                ? 'Kein Nachweis'
                : person.readiness.confirmed_after_invite
                  ? 'E-Mail bestätigt'
                  : 'Bestätigung offen'
            }}
          </dd>
        </div>
        <div>
          <dt class="mb-1 text-xs text-muted-foreground">Konto</dt>
          <dd>
            <UBadge :color="person.readiness.setup ? 'success' : 'warning'" variant="subtle">{{
              person.readiness.setup ? 'Eingerichtet' : 'Einrichtung offen'
            }}</UBadge>
          </dd>
        </div>
        <div>
          <dt class="mb-1 text-xs text-muted-foreground">Buchung</dt>
          <dd>
            <UBadge
              :color="person.readiness.booking === 'ready' ? 'success' : 'neutral'"
              :variant="person.readiness.booking === 'ready' ? 'subtle' : 'outline'"
              >{{ booking[person.readiness.booking] }}</UBadge
            >
          </dd>
        </div>
      </dl>
      <UAlert
        v-if="status"
        :color="status === 'requested' ? 'success' : 'error'"
        variant="subtle"
        orientation="horizontal"
        role="status"
        :description="outcomes[status]"
      >
        <template v-if="status === 'changed' || status === 'unavailable'" #actions>
          <UButton
            color="neutral"
            variant="outline"
            size="sm"
            type="button"
            icon="i-lucide-refresh-cw"
            class="rounded-full text-foreground"
            :disabled="blocked"
            @click="$emit('refresh')"
          >
            Liste aktualisieren
          </UButton>
        </template>
      </UAlert>
      <UAlert
        v-if="showActivationAction && activationError"
        color="error"
        variant="subtle"
        orientation="horizontal"
        role="alert"
        :description="activationError"
      >
        <template #actions>
          <UButton
            color="neutral"
            variant="outline"
            size="sm"
            type="button"
            icon="i-lucide-refresh-cw"
            class="rounded-full text-foreground"
            :disabled="blocked"
            @click="$emit('refresh')"
          >
            Liste aktualisieren
          </UButton>
        </template>
      </UAlert>
      <div
        v-if="!confirm && (showResendAction || showActivationAction)"
        class="flex flex-wrap items-center gap-2"
      >
        <UButton
          v-if="showResendAction"
          color="neutral"
          variant="outline"
          size="sm"
          type="button"
          class="rounded-full"
          :loading="busy"
          :icon="busy ? undefined : 'i-lucide-mail-plus'"
          :disabled="blocked"
          @click="$emit('resend')"
        >
          {{ person.account ? 'Bestätigungsmail erneut senden' : 'Einrichtungslink erneut senden' }}
        </UButton>
        <UButton
          v-if="showActivationAction && person.account"
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          :disabled="blocked"
          @click="confirm = true"
          >{{ person.account.active ? 'Konto deaktivieren' : 'Konto aktivieren' }}</UButton
        >
      </div>
      <div v-else-if="showActivationAction && person.account && confirm" class="flex flex-wrap gap-2 text-sm">
        <p class="w-full wrap-anywhere">
          {{ person.display_name }}
          {{
            person.account.active
              ? 'den Zugang zum Portal sperren?'
              : 'den Zugang zum Portal wieder erlauben?'
          }}
        </p>
        <UButton
          size="sm"
          :color="person.account.active ? 'error' : 'primary'"
          variant="solid"
          class="rounded-full"
          :disabled="blocked"
          @click="$emit('activate')"
          >{{ person.account.active ? 'Deaktivieren' : 'Aktivieren' }}</UButton
        >
        <UButton
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="blocked"
          @click="confirm = false"
          >Abbrechen</UButton
        >
      </div>
    </div>
  </article>
</template>
