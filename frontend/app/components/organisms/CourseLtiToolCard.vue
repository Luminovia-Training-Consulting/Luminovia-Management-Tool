<script setup lang="ts">
import ExportButton from '~/components/atoms/ExportButton.vue'
import KeyValue from '~/components/atoms/KeyValue.vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import type { LtiAgsGradeLineItem, LtiTool } from '~/lib/lti'

defineProps<{
  tool: LtiTool
  open: boolean
  canManage: boolean
  managerRead: boolean
  readOnly: boolean
  busy: boolean
  copiedKey: string
  nrpsDraft: boolean
  jwkDraft: string
  deepLinkDraft: string
  localError: string
  grades: LtiAgsGradeLineItem[] | undefined
  gradesHasMore: boolean
  gradesLoading: boolean
}>()

const emit = defineEmits<{
  'update:open': [value: boolean]
  'update:nrpsDraft': [value: boolean]
  'update:jwkDraft': [value: string]
  'update:deepLinkDraft': [value: string]
  copy: [key: string, value: string | undefined]
  openEdit: []
  select: []
  toggleAgs: []
  submitAdvantage: []
  submitDeepLink: []
  loadGrades: [after: string | null]
  exportAgsCsv: []
  withdraw: [link: { id: string; title: string }]
}>()
</script>

<template>
  <PortalDisclosure
    :open="open"
    :label="`Einstellungen für ${tool.title}`"
    @update:open="emit('update:open', $event)"
  >
    <div class="space-y-4">
      <div v-if="managerRead" class="flex flex-wrap gap-2">
        <UBadge
          :color="tool.nrps_enabled ? 'success' : 'neutral'"
          :variant="tool.nrps_enabled ? 'subtle' : 'outline'"
          >NRPS</UBadge
        >
        <UBadge
          :color="tool.ags_enabled ? 'success' : 'neutral'"
          :variant="tool.ags_enabled ? 'subtle' : 'outline'"
          >AGS</UBadge
        >
        <UBadge
          :color="tool.deep_link_uri ? 'success' : 'neutral'"
          :variant="tool.deep_link_uri ? 'subtle' : 'outline'"
          >Deep-Link</UBadge
        >
      </div>
      <dl class="space-y-2">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <KeyValue label="LTI-Deployment-ID" mono class="min-w-0 flex-1">
            <span class="break-all">{{ tool.id }}</span>
          </KeyValue>
          <UButton
            type="button"
            size="sm"
            color="neutral"
            variant="ghost"
            :icon="copiedKey === `dep:${tool.id}` ? 'i-lucide-check' : 'i-lucide-copy'"
            class="rounded-full"
            @click="emit('copy', `dep:${tool.id}`, tool.id)"
          >
            {{ copiedKey === `dep:${tool.id}` ? 'Kopiert' : 'Kopieren' }}
          </UButton>
        </div>
        <div v-if="tool.client_id" class="flex flex-wrap items-center justify-between gap-2">
          <KeyValue label="Client-ID" mono class="min-w-0 flex-1">
            <span class="break-all">{{ tool.client_id }}</span>
          </KeyValue>
          <UButton
            type="button"
            size="sm"
            color="neutral"
            variant="ghost"
            :icon="copiedKey === `cli:${tool.id}` ? 'i-lucide-check' : 'i-lucide-copy'"
            class="rounded-full"
            @click="emit('copy', `cli:${tool.id}`, tool.client_id)"
          >
            {{ copiedKey === `cli:${tool.id}` ? 'Kopiert' : 'Kopieren' }}
          </UButton>
        </div>
        <KeyValue label="Status" :value="tool.active ? 'Für diesen Kurs freigegeben' : 'Nicht freigegeben'" />
      </dl>
      <div class="flex flex-wrap items-center gap-2">
        <UButton v-if="canManage" type="button" color="neutral" variant="soft" @click="emit('openEdit')">
          Registrierung bearbeiten
        </UButton>
        <UButton
          v-if="!readOnly && tool.can_select"
          type="button"
          color="neutral"
          variant="soft"
          :disabled="busy"
          @click="emit('select')"
        >
          Material aus Werkzeug auswählen
        </UButton>
        <UButton
          v-if="canManage"
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          :disabled="busy"
          @click="emit('toggleAgs')"
        >
          {{ tool.ags_enabled ? 'AGS deaktivieren' : 'AGS aktivieren' }}
        </UButton>
      </div>

      <div
        v-if="canManage"
        class="grid gap-3 rounded-lg border border-hairline bg-surface-muted/30 p-3 text-sm"
      >
        <p class="font-medium">LTI Advantage (RSA-JWK &amp; NRPS)</p>
        <UCheckbox
          :model-value="nrpsDraft"
          :disabled="busy"
          label="Mitgliederliste (NRPS) freigeben"
          @update:model-value="emit('update:nrpsDraft', $event === true)"
        />
        <div class="grid gap-1">
          <label :for="`lti-jwk-${tool.id}`" class="text-sm font-medium leading-none">
            Öffentlicher RSA-JWK (JSON, optional)
          </label>
          <UTextarea
            :id="`lti-jwk-${tool.id}`"
            :model-value="jwkDraft"
            :rows="4"
            class="w-full font-mono text-xs"
            placeholder='{"kty":"RSA","kid":"key-1","n":"...","e":"AQAB"}'
            :disabled="busy"
            @update:model-value="emit('update:jwkDraft', String($event ?? ''))"
          />
        </div>
        <UButton
          type="button"
          size="sm"
          color="neutral"
          variant="outline"
          class="justify-self-start rounded-full"
          :disabled="busy"
          @click="emit('submitAdvantage')"
        >
          Advantage speichern
        </UButton>
      </div>

      <div
        v-if="canManage"
        class="grid gap-2 rounded-lg border border-hairline bg-surface-muted/30 p-3 text-sm"
      >
        <label :for="`lti-dl-${tool.id}`" class="text-sm font-medium leading-none">
          Deep-Linking-Selektor-URL (HTTPS, leer zum Entfernen)
        </label>
        <div class="flex flex-wrap items-center gap-2">
          <UInput
            :id="`lti-dl-${tool.id}`"
            :model-value="deepLinkDraft"
            type="url"
            class="min-w-0 flex-1"
            placeholder="https://tool.example/deep-link"
            :disabled="busy"
            @update:model-value="emit('update:deepLinkDraft', String($event ?? ''))"
          />
          <UButton
            type="button"
            size="sm"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy"
            @click="emit('submitDeepLink')"
          >
            Deep-Link speichern
          </UButton>
        </div>
      </div>
      <div
        v-else-if="tool.deep_link_uri"
        class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-hairline bg-surface-muted/30 p-3 text-sm"
      >
        <KeyValue
          label="Deep-Linking-Selektor-URL"
          :value="tool.deep_link_uri"
          mono
          class="min-w-0 flex-1 break-all"
        />
        <UButton
          type="button"
          size="sm"
          color="neutral"
          variant="ghost"
          :icon="copiedKey === `dl:${tool.id}` ? 'i-lucide-check' : 'i-lucide-copy'"
          class="rounded-full"
          @click="emit('copy', `dl:${tool.id}`, tool.deep_link_uri)"
        >
          {{ copiedKey === `dl:${tool.id}` ? 'Kopiert' : 'Kopieren' }}
        </UButton>
      </div>

      <UAlert v-if="localError" color="error" variant="subtle" role="alert" :description="localError" />

      <div
        v-if="(managerRead && tool.ags_enabled) || tool.view_grades"
        class="grid gap-2 rounded-lg border border-hairline p-3 text-sm"
      >
        <div class="flex flex-wrap items-center justify-between gap-2">
          <span class="font-medium">AGS-Bewertungen</span>
          <div class="flex flex-wrap gap-2">
            <UButton
              type="button"
              size="sm"
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="gradesLoading"
              @click="emit('loadGrades', null)"
            >
              {{ gradesLoading ? 'Lädt …' : 'Bewertungen laden' }}
            </UButton>
            <UButton
              v-if="gradesHasMore && grades?.length"
              type="button"
              size="sm"
              color="neutral"
              variant="ghost"
              class="rounded-full"
              :disabled="gradesLoading"
              @click="emit('loadGrades', grades.at(-1)?.id ?? null)"
            >
              Weitere laden
            </UButton>
            <ExportButton v-if="grades?.length" format="csv" @click="emit('exportAgsCsv')">
              CSV
            </ExportButton>
          </div>
        </div>
        <p v-if="grades && !grades.length" class="text-xs text-muted">Keine AGS-Bewertungen vorhanden.</p>
        <ul v-else-if="grades?.length" class="divide-y divide-hairline text-xs">
          <li v-for="item in grades" :key="item.id" class="grid gap-1 py-2">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <strong>{{ item.label }}</strong>
              <span class="tabular-nums text-muted">
                {{ item.graded }} bewertet · max. {{ item.maximum }}
              </span>
            </div>
            <ul v-if="item.results.length" class="space-y-0.5 ps-3 text-muted">
              <li v-for="res in item.results" :key="res.subject_id" class="tabular-nums">
                {{ res.name }}: {{ res.score ?? '—' }} ({{ res.grading_progress }})
              </li>
            </ul>
          </li>
        </ul>
      </div>

      <ul v-if="!readOnly && tool.can_withdraw && tool.links?.length" class="space-y-1">
        <li v-for="link in tool.links" :key="link.id">
          <UButton
            type="button"
            color="neutral"
            variant="ghost"
            size="sm"
            :disabled="busy"
            @click="emit('withdraw', link)"
          >
            {{ link.title }} ausblenden
          </UButton>
        </li>
      </ul>
    </div>
  </PortalDisclosure>
</template>
