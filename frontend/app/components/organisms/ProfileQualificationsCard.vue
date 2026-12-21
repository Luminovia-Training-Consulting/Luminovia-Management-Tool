<script setup lang="ts">
import AsyncState from '~/components/molecules/AsyncState.vue'
import ProfileTopicPicker from '~/components/molecules/ProfileTopicPicker.vue'
import ProfileEvidence from '~/components/organisms/ProfileEvidence.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import type { Qualification } from '~/lib/profile'
import type { Certificate, Review } from '~/lib/profile-evidence'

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
}>()

const date = new Intl.DateTimeFormat('de', { dateStyle: 'medium' })
function verification(row: Qualification) {
  if (!row.verified) return 'Nicht bestätigt'
  if (row.validUntil && Date.parse(row.validUntil) <= Date.now()) return 'Abgelaufen'
  return row.validUntil ? 'Bestätigt bis ' + date.format(new Date(row.validUntil)) : 'Bestätigt'
}
</script>

<template>
  <Card class="min-w-0 space-y-3">
    <h2 class="font-semibold">Qualifikationen</h2>
    <AsyncState v-if="failed" state="unavailable" @retry="$emit('retry')" />
    <AsyncState v-else-if="!qualifications" state="loading" />
    <p v-else-if="!qualifications.length" class="text-sm text-muted-foreground">
      Keine Qualifikationen hinterlegt.
    </p>
    <ul v-else class="divide-y">
      <li
        v-for="row in qualifications"
        :key="row.id"
        class="flex flex-wrap items-center justify-between gap-2 py-3 text-sm"
      >
        <span class="wrap-anywhere">{{ row.title }} {{ row.archived ? '(archiviert)' : '' }}</span>
        <Badge variant="outline">{{ verification(row) }}</Badge>
        <Button
          size="sm"
          variant="outline"
          :disabled="proofBusy || uploading || editingTopics"
          :aria-expanded="proofTopic === row.id"
          @click="$emit('open-evidence', proofTopic === row.id ? '' : row.id)"
        >
          {{ proofTopic === row.id ? 'Schließen' : 'Nachweis' }}
        </Button>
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
    <p v-if="topicError" class="text-sm text-danger" role="alert">{{ topicError }}</p>
    <Button v-if="topicError" variant="outline" size="sm" @click="$emit('retry-topics')">Neu laden</Button>
    <ProfileTopicPicker
      v-else-if="qualifications && topics.length"
      :topics="topics"
      :busy="editingTopics || proofBusy || uploading"
      @select="$emit('select-topic', $event)"
    />
  </Card>
</template>
