<script setup lang="ts">
import { useRuntimeConfig } from '#imports'
import { computed, onScopeDispose, ref, shallowRef } from 'vue'
import { abortSignalAny } from '~/lib/abort-signal'
import {
  buildGdprExportFilename,
  ComplianceApiError,
  downloadJsonBlob,
  GDPR_DELETION_PHRASE_DE,
  GDPR_DELETION_PHRASE_EN,
  GDPR_REASON_MAX_CHARS,
  isGdprDeletionPhraseValid,
  requestGdprExport,
  submitGdprDeletionRequest,
  type GdprExportBundle,
  type GdprRetentionNotice,
} from '~/lib/compliance-security'
import { formatDateTimeDe } from '~/lib/format-cache'
import type { RequestContext } from '~/lib/scoped-rpc'
import { portalCardClass } from '~/lib/tones'

const props = defineProps<{ ctx: RequestContext }>()
const config = useRuntimeConfig().public
const controller = new AbortController()
let copiedTimer: ReturnType<typeof setTimeout> | undefined
onScopeDispose(() => {
  controller.abort()
  clearTimeout(copiedTimer)
})

const exportBusy = ref(false),
  deleteBusy = ref(false),
  exportNotice = ref(''),
  exportError = ref(''),
  copiedDigest = ref(false),
  deleteOpen = ref(false),
  confirmPhrase = ref(''),
  acknowledgeRetention = ref(false),
  reason = ref(''),
  deleteError = ref(''),
  deleteSuccess = ref('')
const exportedBundle = shallowRef<GdprExportBundle>()
const deleteNotices = shallowRef<GdprRetentionNotice[]>([])

const canSubmitDelete = computed(
  () =>
    !deleteBusy.value &&
    isGdprDeletionPhraseValid(confirmPhrase.value) &&
    acknowledgeRetention.value &&
    reason.value.trim().length <= GDPR_REASON_MAX_CHARS,
)
const phraseHelp = `Gib exakt „${GDPR_DELETION_PHRASE_DE}“ oder „${GDPR_DELETION_PHRASE_EN}“ ein.`
const apiOptions = () => ({
  baseUrl: String(config.supabaseUrl ?? ''),
  accessToken: props.ctx.session.access_token,
  apikey: String(config.supabasePublishableKey ?? '') || undefined,
  signal: abortSignalAny([controller.signal, props.ctx.signal]),
})
const errorText = (cause: unknown, fallback: string) =>
  cause instanceof ComplianceApiError ? cause.message : fallback

async function copyDigest() {
  const digest = exportedBundle.value?.sha256
  if (!digest) return
  try {
    await navigator.clipboard.writeText(digest)
    copiedDigest.value = true
    clearTimeout(copiedTimer)
    copiedTimer = setTimeout(() => {
      copiedDigest.value = false
    }, 2000)
  } catch {
    copiedDigest.value = false
  }
}

async function runExport() {
  const opts = apiOptions()
  if (exportBusy.value || deleteBusy.value || opts.signal.aborted) return
  exportBusy.value = true
  exportError.value = ''
  exportNotice.value = ''
  copiedDigest.value = false
  try {
    const bundle = await requestGdprExport(opts)
    if (opts.signal.aborted) return
    exportedBundle.value = bundle
    downloadJsonBlob(buildGdprExportFilename(bundle.exported_at), bundle)
    exportNotice.value = 'Dein DSGVO-Datenexport wurde erstellt und als JSON-Datei heruntergeladen.'
  } catch (cause) {
    if (!opts.signal.aborted) {
      exportError.value = errorText(cause, 'Der Datenexport konnte derzeit nicht erstellt werden.')
    }
  } finally {
    if (!opts.signal.aborted) exportBusy.value = false
  }
}

function openDeleteModal() {
  deleteError.value = ''
  confirmPhrase.value = ''
  acknowledgeRetention.value = false
  reason.value = ''
  deleteOpen.value = true
}

function closeDeleteModal() {
  if (!deleteBusy.value) {
    deleteOpen.value = false
    deleteError.value = ''
  }
}

async function runDeleteRequest() {
  const opts = apiOptions()
  if (!canSubmitDelete.value || opts.signal.aborted) return
  deleteBusy.value = true
  deleteError.value = ''
  try {
    const result = await submitGdprDeletionRequest(opts, {
      confirmation_phrase: confirmPhrase.value,
      acknowledge_legal_retention: acknowledgeRetention.value,
      reason: reason.value,
    })
    if (opts.signal.aborted) return
    deleteNotices.value = result.retention_notices ?? []
    deleteSuccess.value = result.request_id
      ? `Dein Löschantrag wurde entgegengenommen (Referenz: ${result.request_id}).`
      : 'Dein Löschantrag wurde entgegengenommen.'
    deleteOpen.value = false
  } catch (cause) {
    if (!opts.signal.aborted) {
      deleteError.value = errorText(cause, 'Der Löschantrag konnte nicht übermittelt werden.')
    }
  } finally {
    if (!opts.signal.aborted) deleteBusy.value = false
  }
}
</script>

<template>
  <UCard :class="portalCardClass({ accent: 'mint' })" :ui="{ body: 'grid min-w-0 gap-4' }">
    <div class="grid gap-1">
      <div class="flex items-center gap-2">
        <UIcon name="i-lucide-shield-check" class="size-4 text-tone" aria-hidden="true" />
        <h2 class="font-display text-lg font-semibold tracking-tight">Datenschutz &amp; DSGVO</h2>
      </div>
      <p class="text-sm text-muted">
        Exportiere deine Daten als signiertes JSON-Paket oder beantrage die Kontolöschung unter
        Berücksichtigung gesetzlicher Aufbewahrungspflichten (GoBD/HGB, Art. 17 DSGVO).
      </p>
    </div>

    <div class="flex flex-wrap gap-2">
      <UButton
        color="primary"
        icon="i-lucide-download"
        :loading="exportBusy"
        :disabled="exportBusy || deleteBusy"
        @click="runExport"
      >
        Meine Daten exportieren (JSON)
      </UButton>
      <UButton
        color="error"
        variant="soft"
        icon="i-lucide-trash-2"
        :disabled="exportBusy || deleteBusy"
        @click="openDeleteModal"
      >
        Konto löschen beantragen
      </UButton>
    </div>

    <UAlert v-if="exportNotice" color="success" variant="subtle" role="status" :description="exportNotice" />
    <UAlert v-if="exportError" color="error" variant="subtle" role="alert" :description="exportError" />
    <UAlert v-if="deleteSuccess" color="info" variant="subtle" role="status" :description="deleteSuccess" />

    <div
      v-if="exportedBundle"
      class="grid gap-3 rounded-xl border border-hairline bg-surface-muted/35 p-3 text-sm"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex flex-wrap items-center gap-2">
          <UBadge color="neutral" variant="soft">{{ exportedBundle.schema_version }}</UBadge>
          <span class="text-xs text-muted tabular-nums"
            >Erstellt: {{ formatDateTimeDe(exportedBundle.exported_at) }}</span
          >
        </div>
        <UButton
          color="neutral"
          variant="ghost"
          size="sm"
          class="rounded-full"
          :icon="copiedDigest ? 'i-lucide-check' : 'i-lucide-copy'"
          aria-label="SHA-256-Prüfsumme kopieren"
          @click="copyDigest"
        >
          {{ copiedDigest ? 'Kopiert' : 'SHA-256 kopieren' }}
        </UButton>
      </div>
      <div class="grid gap-1">
        <span class="text-xs font-medium text-muted">Kanonische SHA-256-Prüfsumme</span>
        <code class="font-mono text-xs break-all">{{ exportedBundle.sha256 }}</code>
      </div>
      <ul v-if="exportedBundle.retention_notices.length" class="grid gap-2 border-t border-hairline pt-2">
        <li v-for="n in exportedBundle.retention_notices" :key="n.category" class="grid gap-1 text-xs">
          <div class="flex flex-wrap items-center gap-2">
            <span class="font-medium">{{ n.legal_basis }}</span>
            <UBadge color="neutral" variant="outline">{{ n.retention_years }} Jahre</UBadge>
          </div>
          <p class="text-muted">{{ n.description_de }}</p>
        </li>
      </ul>
    </div>

    <ul
      v-if="deleteSuccess && deleteNotices.length"
      class="grid gap-2 rounded-xl border border-hairline bg-surface-muted/35 p-3 text-xs"
    >
      <li v-for="n in deleteNotices" :key="n.category" class="grid gap-1">
        <span class="font-medium">{{ n.legal_basis }} ({{ n.retention_years }} Jahre)</span>
        <span class="text-muted">{{ n.description_de }}</span>
      </li>
    </ul>

    <UModal
      :open="deleteOpen"
      :dismissible="!deleteBusy"
      :close="!deleteBusy"
      title="Konto löschen beantragen"
      @update:open="
        (v) => {
          if (!v) closeDeleteModal()
        }
      "
    >
      <template #body>
        <div class="grid gap-4 text-sm">
          <UAlert
            color="warning"
            variant="subtle"
            role="status"
            description="Nach Art. 17 Abs. 3 lit. b DSGVO bleiben Belege (GoBD / § 147 AO / § 257 HGB, 10 Jahre) und Handelsbriefe (6 Jahre) gesperrt."
          />
          <UAlert v-if="deleteError" color="error" variant="subtle" role="alert" :description="deleteError" />
          <UFormField label="Bestätigungssatz" :help="phraseHelp" required>
            <UInput
              v-model="confirmPhrase"
              :placeholder="GDPR_DELETION_PHRASE_DE"
              autocomplete="off"
              class="w-full"
              :disabled="deleteBusy"
            />
          </UFormField>
          <UCheckbox
            v-model="acknowledgeRetention"
            :disabled="deleteBusy"
            label="Ich bestätige, dass aufbewahrungspflichtige Unterlagen bis zum Fristablauf gesperrt statt gelöscht werden."
          />
          <UFormField label="Grund (optional)" :help="`${reason.trim().length}/${GDPR_REASON_MAX_CHARS}`">
            <UTextarea
              v-model="reason"
              :maxlength="GDPR_REASON_MAX_CHARS"
              :rows="3"
              placeholder="Optionaler Hinweis zu deinem Löschantrag"
              class="w-full"
              :disabled="deleteBusy"
            />
          </UFormField>
        </div>
      </template>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <UButton color="neutral" variant="outline" :disabled="deleteBusy" @click="closeDeleteModal"
            >Abbrechen</UButton
          >
          <UButton color="error" :loading="deleteBusy" :disabled="!canSubmitDelete" @click="runDeleteRequest"
            >Löschantrag absenden</UButton
          >
        </div>
      </template>
    </UModal>
  </UCard>
</template>
