<script setup lang="ts">
import { Check, Copy, ExternalLink, LoaderCircle, MailPlus, RefreshCw, Star } from 'lucide-vue-next'
import { computed, ref, watch } from 'vue'
import { RouterLink } from 'vue-router'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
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
        <Button
          type="button"
          size="icon-sm"
          variant="ghost"
          shape="pill"
          aria-label="E-Mail kopieren"
          @click="copy(person.account.email, 'email')"
        >
          <Check v-if="copiedKey === 'email'" class="size-3.5" aria-hidden="true" />
          <Copy v-else class="size-3.5" aria-hidden="true" />
        </Button>
      </div>
      <div class="flex flex-wrap items-center gap-1.5 text-xs text-muted-foreground tabular-nums">
        <code>{{ copyIdValue }}</code>
        <Button
          type="button"
          size="icon-sm"
          variant="ghost"
          shape="pill"
          aria-label="ID kopieren"
          @click="copy(copyIdValue, 'id')"
        >
          <Check v-if="copiedKey === 'id'" class="size-3.5" aria-hidden="true" />
          <Copy v-else class="size-3.5" aria-hidden="true" />
        </Button>
        <span v-if="person.country">{{ person.country }}</span>
        <span v-if="person.time_zone">· {{ person.time_zone }}</span>
      </div>
      <div
        v-if="ratingLabel || verifiedTopics.length || languages.length"
        class="flex flex-wrap items-center gap-1.5 pt-0.5"
      >
        <Badge v-if="ratingLabel" variant="warning" class="gap-1 tabular-nums">
          <Star class="size-3 fill-current" aria-hidden="true" />
          {{ ratingLabel }}
        </Badge>
        <Badge v-for="topic in verifiedTopics" :key="topic.id" variant="secondary" class="wrap-anywhere">
          {{ topic.label_de || topic.label_en || topic.id }}
        </Badge>
        <Badge v-for="lang in languages" :key="lang" variant="outline" class="uppercase">
          {{ lang }}
        </Badge>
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
        <Button
          v-if="details"
          size="sm"
          shape="pill"
          variant="outline"
          :aria-expanded="expanded"
          @click="$emit('toggle')"
          >{{ expanded ? 'Schließen' : person.account ? 'Dokumente prüfen' : 'Profil ansehen' }}</Button
        >
        <Button size="sm" shape="pill" variant="ghost" as-child>
          <RouterLink :to="'/people/' + encodeURIComponent(person.id)">
            <ExternalLink class="size-3.5" aria-hidden="true" />
            Profilseite öffnen
          </RouterLink>
        </Button>
      </div>
    </div>
    <div v-if="person.account || (inspect && person.readiness)" class="grid gap-3">
      <div v-if="person.account" class="flex flex-wrap items-center gap-2">
        <Badge v-for="role in person.account.roles" :key="role" variant="outline">{{
          roles[role] ?? role
        }}</Badge>
        <Badge :variant="person.account.active ? 'success' : 'destructive'">{{
          person.account.active ? 'Aktiv' : 'Gesperrt'
        }}</Badge>
        <Badge v-if="person.account.active && (allowed || person.account.setup_pending)" variant="warning">
          Einrichtung offen
        </Badge>
        <Badge v-if="person.account.email_confirmed_at" variant="success">
          E-Mail bestätigt · {{ formatDateTimeDe(person.account.email_confirmed_at) }}
        </Badge>
        <Badge v-else-if="person.account.invite_status === 'failed'" variant="destructive">
          Mail-Zustellung fehlgeschlagen
        </Badge>
        <Badge v-else-if="person.account.invite_status === 'sent'" variant="warning">
          Einladungsmail gesendet · Bestätigung offen
          <template v-if="person.account.invite_sent_at">
            · {{ formatDateTimeDe(person.account.invite_sent_at) }}
          </template>
        </Badge>
        <Badge v-else variant="secondary">E-Mail nicht bestätigt</Badge>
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
            <Badge :variant="person.readiness.setup ? 'success' : 'warning'">{{
              person.readiness.setup ? 'Eingerichtet' : 'Einrichtung offen'
            }}</Badge>
          </dd>
        </div>
        <div>
          <dt class="mb-1 text-xs text-muted-foreground">Buchung</dt>
          <dd>
            <Badge :variant="person.readiness.booking === 'ready' ? 'success' : 'outline'">{{
              booking[person.readiness.booking]
            }}</Badge>
          </dd>
        </div>
      </dl>
      <Alert
        v-if="status"
        :tone="status === 'requested' ? 'success' : 'destructive'"
        role="status"
        class="flex flex-wrap items-center justify-between gap-2"
      >
        <span>{{ outcomes[status] }}</span>
        <Button
          v-if="status === 'changed' || status === 'unavailable'"
          variant="outline"
          size="sm"
          shape="pill"
          type="button"
          class="text-foreground"
          :disabled="blocked"
          @click="$emit('refresh')"
        >
          <RefreshCw class="size-3.5" aria-hidden="true" />
          Liste aktualisieren
        </Button>
      </Alert>
      <Alert
        v-if="showActivationAction && activationError"
        tone="destructive"
        class="flex flex-wrap items-center justify-between gap-2"
      >
        <span>{{ activationError }}</span>
        <Button
          variant="outline"
          size="sm"
          shape="pill"
          type="button"
          class="text-foreground"
          :disabled="blocked"
          @click="$emit('refresh')"
        >
          <RefreshCw class="size-3.5" aria-hidden="true" />
          Liste aktualisieren
        </Button>
      </Alert>
      <div
        v-if="!confirm && (showResendAction || showActivationAction)"
        class="flex flex-wrap items-center gap-2"
      >
        <Button
          v-if="showResendAction"
          variant="outline"
          size="sm"
          shape="pill"
          type="button"
          :disabled="blocked"
          @click="$emit('resend')"
        >
          <LoaderCircle v-if="busy" aria-hidden="true" class="animate-spin" />
          <MailPlus v-else aria-hidden="true" />
          {{ person.account ? 'Bestätigungsmail erneut senden' : 'Einrichtungslink erneut senden' }}
        </Button>
        <Button
          v-if="showActivationAction && person.account"
          variant="outline"
          size="sm"
          shape="pill"
          :disabled="blocked"
          @click="confirm = true"
          >{{ person.account.active ? 'Konto deaktivieren' : 'Konto aktivieren' }}</Button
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
        <Button
          size="sm"
          shape="pill"
          :variant="person.account.active ? 'destructive' : 'default'"
          :disabled="blocked"
          @click="$emit('activate')"
          >{{ person.account.active ? 'Deaktivieren' : 'Aktivieren' }}</Button
        >
        <Button size="sm" shape="pill" variant="outline" :disabled="blocked" @click="confirm = false"
          >Abbrechen</Button
        >
      </div>
    </div>
  </article>
</template>
