<script setup lang="ts">
import { computed } from 'vue'
import ExportButton from '~/components/atoms/ExportButton.vue'
import KeyValue from '~/components/atoms/KeyValue.vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'
import { saveBlob } from '~/lib/document-download'
import { formatBytesDe } from '~/lib/format-cache'
import { scormErrorMessages } from '~/lib/scorm-course'
import type { ScormPackageReview } from '~/lib/scorm-package'

const props = defineProps<{
  hasFile: boolean
  reviewBusy: boolean
  reviewError: string
  report: ScormPackageReview | null
  runtimeAvailable: boolean
  useRuntime: boolean
  publishBusy: boolean
  publishError: string
  publishNotice: string
  online: boolean
}>()

const emit = defineEmits<{
  fileSelect: [file: File]
  inspect: []
  cancel: []
  'update:useRuntime': [value: boolean]
  publish: []
}>()

const errorMessage = computed(() => {
  if (!props.reviewError) return ''
  const base = scormErrorMessages[props.reviewError] ?? scormErrorMessages.invalid_archive
  return `${base} (SCORM_${props.reviewError.toUpperCase()})`
})

function exportReviewJson() {
  if (!props.report) return
  saveBlob(
    new Blob([JSON.stringify({ format: 'luminovia.scorm.review', version: 1, ...props.report }, null, 2)], {
      type: 'application/json',
    }),
    'scorm-review.json',
  )
}
</script>

<template>
  <PortalDisclosure label="SCORM-1.2-Paket prüfen und veröffentlichen">
    <template #icon>
      <UIcon name="i-lucide-file-archive" class="size-4 text-primary" aria-hidden="true" />
    </template>
    <div class="grid min-w-0 gap-3 text-sm">
      <p class="text-muted">
        ZIP-Archive (max. 10 MiB) werden lokal im Browser auf Manifest, Pfade und Dateigrenzen geprüft, bevor
        sie hochgeladen werden.
      </p>
      <PortalFilePicker
        label="SCORM-Paket (.zip) auswählen"
        accept=".zip,application/zip"
        :disabled="reviewBusy || publishBusy"
        @select="emit('fileSelect', $event)"
      />
      <div class="flex flex-wrap gap-2">
        <UButton
          color="primary"
          variant="soft"
          size="sm"
          icon="i-lucide-shield-check"
          class="rounded-full"
          :disabled="!hasFile || reviewBusy || publishBusy"
          @click="emit('inspect')"
        >
          Paket prüfen
        </UButton>
        <UButton
          v-if="reviewBusy"
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          @click="emit('cancel')"
        >
          Abbrechen
        </UButton>
      </div>

      <UAlert
        v-if="reviewBusy"
        color="info"
        variant="subtle"
        role="status"
        description="SCORM-Archiv wird lokal geprüft …"
      />
      <UAlert v-if="errorMessage" color="error" variant="subtle" role="alert" :description="errorMessage" />

      <div v-if="report" class="grid gap-3 rounded-xl border border-default bg-elevated/30 p-3">
        <div class="flex flex-wrap items-start justify-between gap-2">
          <div class="min-w-0 flex-1 space-y-1">
            <h4 class="break-words font-display font-semibold text-default">{{ report.organisation }}</h4>
            <p class="text-xs text-muted tabular-nums">
              {{ report.files }} Dateien · {{ formatBytesDe(report.expandedBytes) }} entpackt
            </p>
          </div>
          <ExportButton format="json" :disabled="reviewBusy || !online" @click="exportReviewJson">
            Prüfbericht JSON
          </ExportButton>
        </div>
        <KeyValue label="SHA-256" :value="report.sha256" mono class="break-all" />
        <p class="text-xs text-muted">
          Prüfbericht ohne Paketdateien. Zum Import wird die ursprüngliche ZIP-Datei benötigt.
        </p>
        <ol class="list-decimal space-y-1 ps-5 text-xs">
          <li v-for="launch in report.launches" :key="launch.id" class="break-words">
            <strong class="text-default">{{ launch.title }}</strong> ·
            <span class="font-mono text-muted">{{ launch.path }}</span>
          </li>
        </ol>

        <UCheckbox
          v-if="runtimeAvailable"
          :model-value="useRuntime"
          :disabled="publishBusy || Boolean(publishNotice)"
          label="Interaktive SCORM-1.2-Laufzeit (isolierte Domain) verwenden"
          @update:model-value="emit('update:useRuntime', $event === true)"
        />
        <p class="text-xs text-muted">
          {{
            useRuntime && runtimeAvailable
              ? 'Interaktive SCOs laufen isoliert auf einer separaten Domain mit SCORM-1.2-Datenmodell.'
              : 'Ohne interaktive Laufzeit werden selbstenthaltene HTML-Seiten skriptfrei in einer Sandbox angezeigt.'
          }}
        </p>
        <div>
          <UButton
            color="primary"
            variant="solid"
            size="sm"
            class="rounded-full"
            :loading="publishBusy"
            :disabled="!online || publishBusy || Boolean(publishNotice)"
            @click="emit('publish')"
          >
            Paket veröffentlichen
          </UButton>
        </div>
      </div>

      <UAlert
        v-if="publishBusy"
        color="info"
        variant="subtle"
        role="status"
        description="SCORM-Paket wird hochgeladen und veröffentlicht …"
      />
      <UAlert
        v-if="publishNotice"
        color="success"
        variant="subtle"
        role="status"
        :description="publishNotice"
      />
      <UAlert v-if="publishError" color="error" variant="subtle" role="alert" :description="publishError" />
    </div>
  </PortalDisclosure>
</template>
