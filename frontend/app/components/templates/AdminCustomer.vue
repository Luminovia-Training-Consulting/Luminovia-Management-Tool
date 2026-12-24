<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import { adminFailure, brandColorPresets, type AdminContext } from '~/lib/admin'
import {
  type Setup,
  readCustomer,
  customerCompanies,
  parseCustomerDraft,
  readCustomerFile,
  customerIssue,
  saveCustomer,
} from '~/lib/admin-brand'
import { assertCurrent } from '~/lib/portal-setup'
import { saveBlob } from '~/lib/document-download'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ ctx: AdminContext }>()
const companies = shallowRef<Awaited<ReturnType<typeof customerCompanies>>>()
const id = ref('')
const current = shallowRef<Setup>()
const draft = ref('')
const proposal = shallowRef<ReturnType<typeof parseCustomerDraft>>()
const failed = ref<'unavailable' | 'denied'>()
const busy = ref(false)
const message = ref('')
const messageTone = ref<'success' | 'destructive' | 'info'>('info')
const retry = ref(0)

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

const parsedObject = computed<Record<string, unknown> | null>(() => {
  if (!draft.value.trim()) return null
  try {
    const raw: unknown = JSON.parse(draft.value)
    return isRecord(raw) ? raw : null
  } catch {
    return null
  }
})

const companyItems = computed(() => [
  selectItem('Bitte auswählen', ''),
  ...(companies.value ?? []).map((company) => selectItem(company.name, company.id)),
])

const localeItems = [selectItem('Deutsch (de)', 'de'), selectItem('Englisch (en)', 'en')]

function readNested(path: string[]): string {
  let cursor: unknown = parsedObject.value
  for (const key of path) {
    if (!isRecord(cursor)) return ''
    cursor = cursor[key]
  }
  return cursor === undefined || cursor === null ? '' : String(cursor)
}

function updateNested(path: string[], value: string, numeric = false) {
  const base = parsedObject.value ? structuredClone(parsedObject.value) : null
  if (!base) return
  let cursor: Record<string, unknown> = base
  for (let i = 0; i < path.length - 1; i++) {
    const key = path[i]!
    const next = cursor[key]
    if (!isRecord(next)) {
      const created: Record<string, unknown> = {}
      cursor[key] = created
      cursor = created
    } else {
      cursor = next
    }
  }
  const leaf = path.at(-1)!
  cursor[leaf] = numeric ? Number(value) || 0 : value
  draft.value = JSON.stringify(base, null, 2)
}

function insertScaffold() {
  const selectedCompany = companies.value?.find((entry) => entry.id === id.value)
  const label = selectedCompany?.name.slice(0, 120) || 'Musterakademie GmbH'
  const short = label.split(/\s+/)[0]?.slice(0, 20) || 'Akademie'
  const scaffold = {
    version: 1,
    request_id: crypto.randomUUID().toLowerCase(),
    purpose: 'rehearsal',
    legal_customer_name: label,
    branding: {
      name: label.slice(0, 72),
      short_name: short,
      theme: 'light',
      theme_color: brandColorPresets[0].value,
      approved_assets_reference: 'brand-assets-v1',
    },
    initial_administrator: {
      email: 'admin@example.org',
      username: null,
    },
    target: {
      edition: 'customer-self-hosted',
      portal_origin: 'https://academy.example.org',
      domain_status: 'temporary-pending',
      runtime_directory: '/srv/academy-customer',
      host_reference: 'host-01',
      data_region: 'eu-central-1',
      tls: 'acme',
    },
    preferences: {
      locale: 'de',
      time_zone: 'Europe/Berlin',
    },
    smtp_mode: 'capture',
    backup_retention_days: 30,
    support: {
      agreement_reference: 'sla-standard-v1',
      contact_email: 'support@example.org',
    },
    licence: {
      release_commit: '0123456789abcdef0123456789abcdef01234567',
      limits: {
        seat_count: 100,
        storage_bytes: 10737418240,
        api_requests_per_minute: 120,
      },
    },
  }
  draft.value = JSON.stringify(scaffold, null, 2)
  message.value = 'Starter-Vorlage eingefügt. Bitte Platzhalterwerte vor der Prüfung anpassen.'
  messageTone.value = 'info'
}

watch(
  [id, retry],
  async ([, nextRetry], prev, cleanup) => {
    const ctrl = new AbortController()
    cleanup(() => ctrl.abort())
    const ctx = { ...props.ctx, signal: AbortSignal.any([ctrl.signal, props.ctx.signal]) }
    const shouldReloadCompanies = !companies.value || (prev !== undefined && prev[1] !== nextRetry)
    failed.value = undefined
    current.value = proposal.value = undefined
    draft.value = message.value = ''
    messageTone.value = 'info'
    try {
      if (shouldReloadCompanies) {
        const nextCompanies = await customerCompanies(ctx)
        if (ctx.signal.aborted) return
        companies.value = nextCompanies
      }
      if (!id.value || ctx.signal.aborted) return
      const result = await readCustomer(ctx, id.value)
      if (ctx.signal.aborted) return
      current.value = result
      draft.value = result.settings ? JSON.stringify(result.settings, null, 2) : ''
    } catch (cause) {
      if (!ctx.signal.aborted) failed.value = adminFailure(cause)
    }
  },
  { immediate: true },
)
async function inspect(file?: File) {
  if (!current.value || busy.value) return
  busy.value = true
  message.value = ''
  try {
    const next = file ? await readCustomerFile(file) : parseCustomerDraft(draft.value)
    await assertCurrent(props.ctx.client, props.ctx.session)
    props.ctx.signal.throwIfAborted()
    if (file) draft.value = JSON.stringify(next, null, 2)
    proposal.value = next
    message.value = 'Entwurf formal gültig. Bitte prüfe die Zusammenfassung und bestätige.'
    messageTone.value = 'success'
  } catch (cause) {
    message.value = customerIssue(cause)
    messageTone.value = 'destructive'
  } finally {
    busy.value = false
  }
}
async function submit() {
  if (!current.value || busy.value) return
  message.value = ''
  if (!proposal.value) return inspect()
  busy.value = true
  try {
    current.value = await saveCustomer(props.ctx, id.value, current.value, proposal.value)
    draft.value = JSON.stringify(current.value.settings, null, 2)
    message.value = 'Entwurf gespeichert.'
    messageTone.value = 'success'
  } catch (cause) {
    message.value = customerIssue(cause)
    messageTone.value = 'destructive'
  } finally {
    proposal.value = undefined
    busy.value = false
  }
}
async function download() {
  const selected = id.value
  const snapshot = current.value
  if (busy.value || !selected || !snapshot?.settings) return
  busy.value = true
  try {
    const confirmed = await readCustomer(props.ctx, selected)
    if (!confirmed.settings || confirmed.revision !== snapshot.revision) throw new Error('changed')
    await assertCurrent(props.ctx.client, props.ctx.session)
    props.ctx.signal.throwIfAborted()
    if (selected !== id.value || snapshot !== current.value) throw new Error('changed')
    saveBlob(
      new Blob([JSON.stringify(confirmed.settings, null, 2)], { type: 'application/json' }),
      'Kundeneinrichtung.json',
    )
  } catch (cause) {
    message.value = 'EXPORT_FAILED · ' + customerIssue(cause)
    messageTone.value = 'destructive'
  } finally {
    busy.value = false
  }
}
</script>
<template>
  <section class="grid min-w-0 gap-4">
    <PageHeader
      :level="2"
      accent="lilac"
      title="White-Label-Einrichtung"
      description="Ein Entwurf speichert die Einrichtung beim ausgewählten Unternehmen. Er startet keine Installation und versendet keine Einladung."
    />
    <div v-if="companies" class="flex flex-wrap items-end gap-2">
      <label class="grid min-w-60 flex-1 gap-1 text-sm font-medium"
        >Unternehmen<USelect
          :model-value="toSelectValue(id)"
          :items="companyItems"
          value-key="value"
          label-key="label"
          class="w-full"
          :disabled="busy"
          @update:model-value="id = fromSelectValue($event)"
      /></label>
      <UButton
        v-if="!id"
        type="button"
        color="primary"
        variant="soft"
        class="rounded-full"
        :disabled="busy"
        @click="retry++"
        >Neu laden</UButton
      >
    </div>
    <AsyncState v-if="failed" :state="failed" @retry="retry++" />
    <AsyncState v-else-if="!companies || (id && !current)" state="loading" />
    <UCard
      v-else-if="current"
      :class="portalCardClass({ accent: 'lilac' })"
      :ui="{ body: 'grid min-w-0 gap-3 p-4' }"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <strong class="font-display text-base font-semibold tabular-nums"
          >Einrichtungsentwurf · Revision {{ current.revision }}</strong
        >
        <UButton
          v-if="!proposal"
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          :disabled="busy"
          @click="insertScaffold"
        >
          Vorlage einfügen
        </UButton>
      </div>
      <p class="text-sm text-muted-foreground">
        Die E-Mail-Adresse der ersten Administration muss als Unternehmenskontakt hinterlegt sein. Keine
        Passwörter oder Schlüssel eingeben.
      </p>
      <template v-if="!proposal">
        <PortalFilePicker
          label="JSON-Entwurf auswählen und prüfen"
          accept=".json,application/json"
          :disabled="busy"
          @select="inspect"
        />
        <div
          v-if="parsedObject"
          class="grid gap-3 rounded-xl border border-hairline bg-surface-muted/30 p-3 text-sm sm:grid-cols-2"
        >
          <p class="font-medium sm:col-span-2">Schnellbearbeitung</p>
          <div class="grid gap-1">
            <label for="wl-legal-name" class="text-sm font-medium">Rechtlicher Kundenname</label>
            <UInput
              id="wl-legal-name"
              :model-value="readNested(['legal_customer_name'])"
              maxlength="120"
              :disabled="busy"
              @update:model-value="updateNested(['legal_customer_name'], String($event ?? ''))"
            />
          </div>
          <div class="grid gap-1">
            <label for="wl-brand-name" class="text-sm font-medium">Anzeigename (Branding)</label>
            <UInput
              id="wl-brand-name"
              :model-value="readNested(['branding', 'name'])"
              maxlength="72"
              :disabled="busy"
              @update:model-value="updateNested(['branding', 'name'], String($event ?? ''))"
            />
          </div>
          <div class="grid gap-1">
            <label for="wl-brand-short" class="text-sm font-medium">Kurzname</label>
            <UInput
              id="wl-brand-short"
              :model-value="readNested(['branding', 'short_name'])"
              maxlength="20"
              :disabled="busy"
              @update:model-value="updateNested(['branding', 'short_name'], String($event ?? ''))"
            />
          </div>
          <div class="grid gap-1">
            <label for="wl-brand-color" class="text-sm font-medium">Designfarbe (Hex)</label>
            <UInput
              id="wl-brand-color"
              :model-value="readNested(['branding', 'theme_color'])"
              maxlength="7"
              :disabled="busy"
              @update:model-value="updateNested(['branding', 'theme_color'], String($event ?? ''))"
            />
          </div>
          <div class="grid gap-1">
            <label for="wl-admin-email" class="text-sm font-medium">E-Mail erste Administration</label>
            <UInput
              id="wl-admin-email"
              type="email"
              :model-value="readNested(['initial_administrator', 'email'])"
              maxlength="254"
              :disabled="busy"
              @update:model-value="updateNested(['initial_administrator', 'email'], String($event ?? ''))"
            />
          </div>
          <div class="grid gap-1">
            <label for="wl-origin" class="text-sm font-medium">Portal-Origin (HTTPS)</label>
            <UInput
              id="wl-origin"
              type="url"
              :model-value="readNested(['target', 'portal_origin'])"
              maxlength="261"
              :disabled="busy"
              @update:model-value="updateNested(['target', 'portal_origin'], String($event ?? ''))"
            />
          </div>
          <div class="grid gap-1">
            <label for="wl-seats" class="text-sm font-medium">Lizenzierte Plätze</label>
            <UInput
              id="wl-seats"
              type="number"
              min="1"
              :model-value="readNested(['licence', 'limits', 'seat_count'])"
              :disabled="busy"
              @update:model-value="
                updateNested(['licence', 'limits', 'seat_count'], String($event ?? ''), true)
              "
            />
          </div>
          <div class="grid gap-1">
            <label for="wl-locale" class="text-sm font-medium">Sprache</label>
            <USelect
              id="wl-locale"
              :model-value="readNested(['preferences', 'locale']) || undefined"
              :items="localeItems"
              value-key="value"
              label-key="label"
              placeholder="Bitte auswählen"
              class="w-full"
              :disabled="busy"
              @update:model-value="updateNested(['preferences', 'locale'], fromSelectValue($event))"
            />
          </div>
          <div class="grid gap-1 sm:col-span-2">
            <label for="wl-tz" class="text-sm font-medium">Zeitzone</label>
            <UInput
              id="wl-tz"
              :model-value="readNested(['preferences', 'time_zone'])"
              maxlength="80"
              :disabled="busy"
              @update:model-value="updateNested(['preferences', 'time_zone'], String($event ?? ''))"
            />
          </div>
        </div>
        <label class="grid gap-1 text-sm font-medium"
          >JSON-Entwurf<UTextarea
            v-model="draft"
            :rows="16"
            maxlength="65536"
            spellcheck="false"
            class="w-full font-mono text-xs"
            :disabled="busy"
        /></label>
      </template>
      <p v-else class="text-sm tabular-nums wrap-anywhere">
        {{ proposal.legal_customer_name }} · {{ proposal.target.portal_origin }} ·
        {{ proposal.initial_administrator.email }} · {{ proposal.licence.limits.seat_count }} Plätze
      </p>
      <UAlert
        v-if="message"
        :color="messageTone === 'destructive' ? 'error' : messageTone"
        variant="subtle"
        :role="messageTone === 'destructive' ? 'alert' : 'status'"
        :description="message"
      />
      <div class="flex flex-wrap gap-2">
        <UButton
          type="button"
          color="primary"
          variant="solid"
          class="rounded-full"
          :disabled="!draft || busy"
          @click="submit"
          >{{ proposal ? 'Entwurf bestätigen' : 'Entwurf prüfen' }}</UButton
        >
        <UButton
          v-if="proposal"
          type="button"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="proposal = undefined"
          >Abbrechen</UButton
        >
        <UButton
          v-if="current.settings"
          type="button"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="download"
          >Gespeichertes JSON laden</UButton
        >
        <UButton
          type="button"
          color="primary"
          variant="soft"
          class="rounded-full"
          :disabled="busy"
          @click="retry++"
          >Neu laden</UButton
        >
      </div>
    </UCard>
  </section>
</template>
