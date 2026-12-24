<script setup lang="ts">
import AsyncState from '~/components/molecules/AsyncState.vue'
import ProfileTopicPicker from '~/components/molecules/ProfileTopicPicker.vue'
import ProfileEvidence from '~/components/organisms/ProfileEvidence.vue'
import { getDateTimeFormatter } from '~/lib/format-cache'
import type { Qualification } from '~/lib/profile'
import type { Certificate, Review } from '~/lib/profile-evidence'
import { portalCardClass } from '~/lib/tones'

defineProps<{
  qualifications?: Qualification[]
  failed: boolean
  topics: { id: string; title: string }[]
  editingTopics: boolean
  topicError: string
  uploading: boolean
  proofTopic: string
  proofReview?: Review
  proofOptions: Certificate[]
  proofMore: boolean
  proofBusy: boolean
  proofNotice: string
  proofError: string
  showPassport?: boolean
  showHistory?: boolean
}>()

defineEmits<{
  retry: []
  'open-evidence': [id: string]
  'save-evidence': [version: string | null]
  'load-evidence': []
  'retry-evidence': [id: string]
  'remove-topic': [id: string]
  'select-topic': [id: string]
  'retry-topics': []
  'open-passport': []
  'open-history': [id: string]
}>()

const date = getDateTimeFormatter('de', { dateStyle: 'medium' })
function verification(row: Qualification) {
  if (!row.verified) return 'Nicht bestätigt'
  if (row.validUntil && Date.parse(row.validUntil) <= Date.now()) return 'Abgelaufen'
  return row.validUntil ? 'Bestätigt bis ' + date.format(new Date(row.validUntil)) : 'Bestätigt'
}
function verificationColor(row: Qualification): 'warning' | 'error' | 'success' {
  if (!row.verified) return 'warning'
  if (row.validUntil && Date.parse(row.validUntil) <= Date.now()) return 'error'
  return 'success'
}
</script>

<template>
  <UCard :class="portalCardClass({ accent: 'yellow' })" :ui="{ body: 'min-w-0 space-y-4 p-5' }">
    <div class="flex flex-wrap items-center justify-between gap-3">
      <div class="flex items-center gap-3">
        <span class="grid size-10 shrink-0 place-items-center rounded-xl bg-tone/15 text-tone">
          <UIcon name="i-lucide-award" class="size-5" aria-hidden="true" />
        </span>
        <h2 class="font-display text-lg font-semibold tracking-tight">Qualifikationen</h2>
      </div>
      <UButton
        v-if="showPassport"
        type="button"
        size="sm"
        color="neutral"
        variant="outline"
        class="rounded-full"
        icon="i-lucide-file-json"
        @click="$emit('open-passport')"
      >
        Qualifikationspass
      </UButton>
    </div>
    <AsyncState v-if="failed" state="unavailable" @retry="$emit('retry')" />
    <AsyncState v-else-if="!qualifications" state="loading" />
    <p v-else-if="!qualifications.length" class="text-sm text-muted-foreground">
      Keine Qualifikationen hinterlegt.
    </p>
    <ul v-else class="divide-y divide-hairline/80">
      <li v-for="row in qualifications" :key="row.id" class="grid gap-3 py-3 text-sm">
        <div class="grid items-center gap-2 sm:grid-cols-[minmax(0,1fr)_minmax(11.5rem,auto)_auto] sm:gap-3">
          <span class="min-w-0 font-medium wrap-anywhere">
            {{ row.title }} {{ row.archived ? '(archiviert)' : '' }}
          </span>
          <div class="flex flex-wrap items-center justify-between gap-2 sm:contents">
            <UBadge :color="verificationColor(row)" variant="subtle" class="w-fit sm:justify-self-start">
              {{ verification(row) }}
            </UBadge>
            <div class="flex flex-wrap items-center gap-1.5">
              <UButton
                v-if="showHistory"
                type="button"
                size="sm"
                color="neutral"
                variant="ghost"
                class="rounded-full"
                icon="i-lucide-history"
                :aria-label="'Verlauf für ' + row.title"
                @click="$emit('open-history', row.id)"
              >
                Verlauf
              </UButton>
              <UButton
                size="sm"
                color="neutral"
                variant="outline"
                class="rounded-full"
                :disabled="proofBusy || uploading || editingTopics"
                :aria-expanded="proofTopic === row.id"
                @click="$emit('open-evidence', proofTopic === row.id ? '' : row.id)"
              >
                {{ proofTopic === row.id ? 'Schließen' : 'Nachweis' }}
              </UButton>
            </div>
          </div>
        </div>
        <ProfileEvidence
          v-if="proofTopic === row.id"
          class="w-full"
          :review="proofReview"
          :archived="row.archived"
          :options="proofOptions"
          :more="proofMore"
          :busy="proofBusy || uploading || editingTopics"
          :notice="proofNotice"
          :error="proofError"
          @save="$emit('save-evidence', $event)"
          @load="$emit('load-evidence')"
          @retry="$emit('retry-evidence', row.id)"
          @remove="$emit('remove-topic', row.id)"
        />
      </li>
    </ul>
    <UAlert v-if="topicError" color="error" variant="subtle" role="alert" :description="topicError" />
    <UButton
      v-if="topicError"
      color="neutral"
      variant="outline"
      size="sm"
      class="rounded-full"
      @click="$emit('retry-topics')"
    >
      Neu laden
    </UButton>
    <ProfileTopicPicker
      v-else-if="qualifications && topics.length"
      :topics="topics"
      :busy="editingTopics || proofBusy || uploading"
      @select="$emit('select-topic', $event)"
    />
  </UCard>
</template>
