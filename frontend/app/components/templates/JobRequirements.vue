<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useScopedAction } from '~/composables/useScopedAction'
import {
  matchingRequirements,
  saveRequirements,
  toggleOption,
  type JobMatchingRequirements,
} from '~/lib/job-matching'
import { readTopics } from '~/lib/profile'
import { fetchPortalQuery } from '~/lib/query-client'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'

const props = defineProps<{ job: string }>()
const quickLanguages = ['de', 'en', 'fr', 'es', 'it', 'nl'] as const
const open = ref(false),
  saved = ref(false),
  languages = ref('')
const draft = ref<JobMatchingRequirements>()
const { state, data, busy, error, retry, run } = useScopedAction(
  () => (open.value ? props.job : undefined),
  async (rpc, ctx) => {
    const [record, topics] = await Promise.all([
      matchingRequirements(rpc, props.job),
      fetchPortalQuery(
        {
          userId: ctx.session.user.id,
          key: 'taxonomy:job-topics',
          ttlMs: 120_000,
          signal: ctx.signal,
        },
        (reqSignal) => readTopics(ctx.client, ctx.session, reqSignal),
      ),
    ])
    return { record, topics }
  },
)
const canEdit = computed(() =>
  Boolean(data.value && (data.value.record.can_edit || data.value.record.can_admin_override)),
)
const parsedLanguages = computed(() => {
  const parts = languages.value
    .toLowerCase()
    .split(/[\s,]+/)
    .filter(Boolean)
  return [...new Set(parts)]
})
const languageError = computed(() => {
  if (parsedLanguages.value.length > 12) return 'Maximal 12 Sprachkürzel erlaubt.'
  if (parsedLanguages.value.some((code) => !/^[a-z]{2,3}$/.test(code))) {
    return 'Bitte gültige ISO-Sprachkürzel mit 2–3 Kleinbuchstaben angeben (z. B. de, en).'
  }
  return ''
})
function toggleLanguage(code: string) {
  const current = parsedLanguages.value
  const next = current.includes(code) ? current.filter((item) => item !== code) : [...current, code]
  languages.value = next.join(', ')
}
watch(
  data,
  (value) => {
    saved.value = false
    draft.value = value ? { ...value.record } : undefined
    languages.value = value?.record.teaching_languages.join(', ') ?? ''
  },
  { flush: 'sync' },
)
function submit() {
  const values = draft.value
  if (!values || languageError.value) return
  saved.value = false
  void run(
    (rpc, current) => saveRequirements(rpc, props.job, current.record, values, languages.value),
    (record) => {
      if (data.value) {
        data.value = { ...data.value, record }
        saved.value = true
      }
    },
  )
}
function toggle(value: boolean) {
  open.value = value
}
</script>
<template>
  <PortalDisclosure
    :open="open"
    label="Qualifikationen und Sprachen"
    class="rounded-lg text-sm"
    content-class="space-y-3"
    @toggle="toggle"
  >
    <AsyncState v-if="!data || !draft" :state="state" @retry="retry++" />
    <form v-else @submit.prevent="submit">
      <fieldset class="grid min-w-0 gap-3" :disabled="busy || !canEdit">
        <p
          v-if="!data.record.can_edit && data.record.can_admin_override"
          class="text-xs text-muted-foreground"
        >
          Admin-Bearbeitung für veröffentlichten oder besetzten Auftrag aktiv.
        </p>
        <div class="grid gap-2">
          <label class="grid gap-1">
            Sprachkürzel
            <UInput v-model="languages" class="w-full" :maxlength="60" placeholder="de, en" />
          </label>
          <div class="flex flex-wrap gap-1.5" role="group" aria-label="Schnellauswahl Sprachen">
            <UButton
              v-for="code in quickLanguages"
              :key="code"
              type="button"
              size="sm"
              class="rounded-full"
              :color="parsedLanguages.includes(code) ? 'primary' : 'neutral'"
              :variant="parsedLanguages.includes(code) ? 'solid' : 'outline'"
              :aria-pressed="parsedLanguages.includes(code)"
              :disabled="!parsedLanguages.includes(code) && parsedLanguages.length >= 12"
              @click="toggleLanguage(code)"
            >
              {{ code }}
            </UButton>
          </div>
          <p v-if="languageError" role="alert" class="text-xs text-danger">{{ languageError }}</p>
        </div>
        <p>Fachgebiete · {{ draft.qualification_topics.length }}/20</p>
        <div class="flex max-h-60 flex-wrap gap-2 overflow-auto">
          <UButton
            v-for="topic in data.topics.filter(
              (t) => !t.archived_at || draft?.qualification_topics.includes(t.id),
            )"
            :key="topic.id"
            type="button"
            class="max-w-full"
            size="sm"
            :disabled="
              !draft.qualification_topics.includes(topic.id) && draft.qualification_topics.length >= 20
            "
            :color="draft.qualification_topics.includes(topic.id) ? 'primary' : 'neutral'"
            :variant="draft.qualification_topics.includes(topic.id) ? 'solid' : 'outline'"
            :aria-pressed="draft.qualification_topics.includes(topic.id)"
            @click="draft.qualification_topics = toggleOption(draft.qualification_topics, topic.id)"
            ><span class="truncate">{{ topic.label_de }}</span></UButton
          >
        </div>
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          :aria-pressed="draft.document_evidence_required"
          @click="draft.document_evidence_required = !draft.document_evidence_required"
          >{{ draft.document_evidence_required ? 'Beleg erforderlich' : 'Beleg optional' }}</UButton
        >
        <p v-if="draft.document_evidence_required && !draft.qualification_topics.length" role="alert">
          Mindestens ein Fachgebiet auswählen.
        </p>
        <UButton
          v-if="canEdit"
          type="submit"
          :disabled="
            Boolean(languageError) || (draft.document_evidence_required && !draft.qualification_topics.length)
          "
          >Anforderungen speichern</UButton
        >
      </fieldset>
      <p v-if="error" role="alert">{{ error }}</p>
      <p v-if="saved" role="status">Anforderungen gespeichert.</p>
    </form>
  </PortalDisclosure>
</template>
