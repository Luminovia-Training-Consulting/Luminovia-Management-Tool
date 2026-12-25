<script setup lang="ts">
import { computed } from 'vue'
import type { AcademyCustomerDraft } from '../../../shared/branding/academy-customer-draft-schema'
import {
  CUSTOMER_DRAFT_MAX_CHARS,
  formatBytesReadable,
  readDraftField,
  safeThemeColor,
  type CustomerDraftAnalysis,
} from '~/composables/admin/useAdminCustomerWizard'

const props = defineProps<{
  parsedObject: Record<string, unknown> | null
  analysis: CustomerDraftAnalysis
  proposal?: AcademyCustomerDraft
}>()

const source = computed<Record<string, unknown> | null>(() =>
  props.proposal ? (props.proposal as unknown as Record<string, unknown>) : props.parsedObject,
)
const field = (path: readonly string[]) => readDraftField(source.value, path) || '—'
const previewColor = computed(() => safeThemeColor(readDraftField(source.value, ['branding', 'theme_color'])))
const storageLabel = computed(() => {
  const raw = readDraftField(source.value, ['licence', 'limits', 'storage_bytes'])
  const readable = formatBytesReadable(raw)
  return readable ? `${raw} Bytes (${readable})` : raw || '—'
})
const sizeBadgeLabel = computed(() =>
  props.analysis.overLimit
    ? 'Limit überschritten'
    : props.analysis.sizeTone === 'warning'
      ? 'Nahe am Limit'
      : 'Sichere Größe',
)

const sections = computed(() => [
  {
    title: 'Marke & Identität',
    rows: [
      ['Version', field(['version'])],
      ['Anfrage-ID', field(['request_id'])],
      ['Verwendungszweck', field(['purpose'])],
      ['Rechtlicher Name', field(['legal_customer_name'])],
      ['Anzeigename', field(['branding', 'name'])],
      ['Kurzname', field(['branding', 'short_name'])],
      ['Farbschema', field(['branding', 'theme'])],
      ['Designfarbe', field(['branding', 'theme_color'])],
      ['Sprache', field(['preferences', 'locale'])],
      ['Zeitzone', field(['preferences', 'time_zone'])],
    ] as const,
  },
  {
    title: 'Domain & Zielsystem',
    rows: [
      ['Edition', field(['target', 'edition'])],
      ['Portal-Origin', field(['target', 'portal_origin'])],
      ['Domain-Status', field(['target', 'domain_status'])],
      ['TLS-Modus', field(['target', 'tls'])],
      ['Laufzeitverzeichnis', field(['target', 'runtime_directory'])],
      ['Host-Referenz', field(['target', 'host_reference'])],
      ['Datenregion', field(['target', 'data_region'])],
    ] as const,
  },
  {
    title: 'Assets, Admin & Support',
    rows: [
      ['Asset-Referenz', field(['branding', 'approved_assets_reference'])],
      ['Admin-E-Mail', field(['initial_administrator', 'email'])],
      ['Admin-Benutzername', readDraftField(source.value, ['initial_administrator', 'username']) || 'null'],
      ['Support-Referenz', field(['support', 'agreement_reference'])],
      ['Support-E-Mail', field(['support', 'contact_email'])],
    ] as const,
  },
  {
    title: 'Betrieb & Lizenz',
    rows: [
      ['SMTP-Modus', field(['smtp_mode'])],
      ['Backup-Aufbewahrung', `${field(['backup_retention_days'])} Tage`],
      ['Release-Commit', field(['licence', 'release_commit'])],
      ['LMS-Paket', readDraftField(source.value, ['licence', 'lms_package']) || 'Nicht festgelegt'],
      ['Lizenzierte Plätze', field(['licence', 'limits', 'seat_count'])],
      ['Speicherlimit', storageLabel.value],
      ['API-Anfragen/Min.', field(['licence', 'limits', 'api_requests_per_minute'])],
    ] as const,
  },
])
</script>

<template>
  <div class="grid gap-4">
    <UAlert
      v-if="proposal"
      color="success"
      variant="subtle"
      icon="i-lucide-shield-check"
      role="status"
      title="Bereit zur Bestätigung"
      :description="`${proposal.legal_customer_name} · ${proposal.target.portal_origin} · ${proposal.initial_administrator.email} · ${proposal.licence.limits.seat_count} Plätze`"
    />
    <UAlert
      v-else-if="analysis.syntaxError"
      color="error"
      variant="subtle"
      icon="i-lucide-alert-circle"
      role="alert"
      :description="analysis.syntaxError"
    />
    <UAlert
      v-else-if="analysis.schemaIssue"
      color="warning"
      variant="subtle"
      icon="i-lucide-alert-triangle"
      role="alert"
      :description="analysis.schemaIssue"
    />
    <UAlert
      v-else-if="analysis.validated"
      color="success"
      variant="subtle"
      icon="i-lucide-check-circle-2"
      role="status"
      description="Alle Pflichtfelder erfüllen das strikte Einrichtungsschema. Bitte Zusammenfassung prüfen und speichern."
    />

    <div class="grid gap-2 rounded-xl border border-hairline bg-surface-muted/30 p-3">
      <div class="flex flex-wrap items-center justify-between gap-2 text-xs">
        <span class="font-medium">Payload-Größe</span>
        <div class="flex items-center gap-2">
          <span class="text-muted tabular-nums">
            {{ analysis.charCount.toLocaleString('de-DE') }} /
            {{ CUSTOMER_DRAFT_MAX_CHARS.toLocaleString('de-DE') }} Zeichen ({{
              analysis.byteCount.toLocaleString('de-DE')
            }}
            Bytes UTF-8)
          </span>
          <UBadge :color="analysis.sizeTone" variant="soft" size="sm">{{ sizeBadgeLabel }}</UBadge>
        </div>
      </div>
      <UProgress :model-value="analysis.sizePercent" :max="100" :color="analysis.sizeTone" size="sm" />
    </div>

    <div class="grid gap-3 md:grid-cols-2">
      <div
        v-for="section in sections"
        :key="section.title"
        class="grid content-start gap-2 rounded-xl border border-hairline bg-default p-3"
      >
        <div class="flex items-center gap-2">
          <svg
            v-if="section.title === 'Marke & Identität'"
            viewBox="0 0 16 16"
            class="size-3.5 shrink-0 rounded-full"
            aria-hidden="true"
          >
            <rect width="16" height="16" rx="8" :fill="previewColor" />
          </svg>
          <h3 class="font-display text-sm font-semibold">{{ section.title }}</h3>
        </div>
        <dl class="grid gap-1.5 text-xs">
          <div v-for="[label, value] in section.rows" :key="label" class="grid gap-0.5 sm:grid-cols-5">
            <dt class="font-medium text-muted sm:col-span-2">{{ label }}</dt>
            <dd class="font-mono break-all tabular-nums wrap-anywhere sm:col-span-3">{{ value }}</dd>
          </div>
        </dl>
      </div>
    </div>
  </div>
</template>
