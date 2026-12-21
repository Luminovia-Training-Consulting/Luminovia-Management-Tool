<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { ref, shallowRef, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ProfileTopicPicker from '~/components/molecules/ProfileTopicPicker.vue'
import PeopleQualificationReview from '~/components/organisms/PeopleQualificationReview.vue'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import { companyFailure } from '~/lib/company-directory'
import { downloadQualification } from '~/lib/document-download'
import {
  attestQualification,
  changeManagedTopic,
  managedReview,
  managedTopics,
  type PeopleContext,
} from '~/lib/people-details'
import type { Person } from '~/lib/people-directory'
import type { Qualification } from '~/lib/profile'
import type { Review } from '~/lib/profile-evidence'

const props = defineProps<{ ctx: PeopleContext; person: Person; editable: boolean }>()
const options = shallowRef<{ id: string; title: string }[]>([])
const proposal = ref('')
const config = useRuntimeConfig().public
const topics = shallowRef<Qualification[]>()
const topic = ref('')
const review = shallowRef<Review>()
const loading = ref(false)
const failure = ref<'unavailable' | 'denied'>()
const error = ref('')
const downloading = ref(false)
const retry = ref(0)
const decision = ref<'attest' | 'evidence' | 'revoke'>()
const expiry = ref('')
const saving = ref(false)
const notice = ref('')
const keys = new Map<string, string>()
let controller: AbortController | undefined

async function applyTopic() {
  const { ctx, person } = props
  if (!proposal.value || !props.editable || saving.value || downloading.value) return
  saving.value = true
  error.value = ''
  try {
    await changeManagedTopic(ctx, person, proposal.value, proposal.value !== topic.value)
    if (!ctx.signal.aborted) retry.value++
  } catch {
    if (!ctx.signal.aborted) error.value = 'Änderung nicht bestätigt. Bitte lade die Qualifikationen neu.'
  } finally {
    saving.value = false
    proposal.value = ''
  }
}

function setReview(result: Review) {
  review.value = result
  expiry.value = result.valid_until ? new Date(result.valid_until).toISOString().slice(0, 16) : ''
}

async function save() {
  if (!controller || !review.value || !decision.value || saving.value) return
  const signal = AbortSignal.any([controller.signal, props.ctx.signal])
  saving.value = true
  error.value = notice.value = ''
  try {
    const previous = review.value.valid_until
    const until =
      previous && new Date(previous).toISOString().slice(0, 16) === expiry.value
        ? previous
        : expiry.value
          ? expiry.value + ':00Z'
          : ''
    const key = JSON.stringify([topic.value, review.value.version, decision.value, until])
    const request = keys.get(key) ?? crypto.randomUUID()
    keys.set(key, request)
    const result = await attestQualification(
      { ...props.ctx, signal },
      props.person,
      review.value,
      decision.value,
      until,
      request,
    )
    if (!signal.aborted) {
      setReview(result)
      notice.value = 'Prüfung gespeichert.'
    }
  } catch (cause) {
    if (!signal.aborted)
      error.value =
        cause instanceof Error && cause.message === 'expired'
          ? 'Gültigkeit muss in der Zukunft enden.'
          : 'Nicht bestätigt. Bitte lade die Qualifikation neu.'
  } finally {
    if (!signal.aborted) {
      saving.value = false
      decision.value = undefined
    }
  }
}

watch(
  [() => props.ctx, () => props.person, retry],
  async (_, __, cleanup) => {
    const ctrl = new AbortController()
    cleanup(() => ctrl.abort())
    const signal = AbortSignal.any([props.ctx.signal, ctrl.signal])
    topic.value = ''
    proposal.value = ''
    topics.value = undefined
    failure.value = undefined
    try {
      const result = await managedTopics({ ...props.ctx, signal }, props.person)
      if (!signal.aborted) {
        topics.value = result.rows
        options.value = result.options
      }
    } catch (cause) {
      if (!signal.aborted) failure.value = companyFailure(cause)
    }
  },
  { immediate: true },
)

watch(topic, async (value, _, cleanup) => {
  const ctrl = new AbortController()
  controller = ctrl
  cleanup(() => ctrl.abort())
  const signal = AbortSignal.any([props.ctx.signal, ctrl.signal])
  review.value = undefined
  decision.value = undefined
  notice.value = ''
  error.value = ''
  if (!value) return
  loading.value = true
  try {
    const current = await managedReview({ ...props.ctx, signal }, props.person, value)
    if (!signal.aborted) setReview(current)
  } catch {
    if (!signal.aborted) error.value = 'Freigabe konnte nicht geprüft werden.'
  } finally {
    if (!signal.aborted) loading.value = false
  }
})

async function download() {
  const evidence = review.value?.evidence
  if (
    !controller ||
    !evidence ||
    downloading.value ||
    review.value?.topic_id !== topic.value ||
    review.value.user_id !== props.person.id
  )
    return
  const signal = AbortSignal.any([controller.signal, props.ctx.signal])
  downloading.value = true
  error.value = ''
  try {
    await downloadQualification({
      ...props.ctx,
      config,
      signal,
      evidenceId: evidence.id,
      sha256: evidence.sha256,
      name: evidence.name,
    })
  } catch {
    if (!signal.aborted) error.value = 'Der Nachweis ist nicht mehr verfügbar oder wurde geändert.'
  } finally {
    if (!signal.aborted) downloading.value = false
  }
}
</script>

<template>
  <section class="grid min-w-0 gap-2">
    <h4 class="font-semibold">Qualifikationsprüfung</h4>
    <AsyncState v-if="failure" :state="failure" @retry="retry++" />
    <AsyncState v-else-if="!topics" state="loading" />
    <template v-else-if="proposal">
      <p>
        {{ proposal === topic ? 'Expertise entfernen' : 'Expertise hinzufügen' }} –
        {{ [...topics, ...options].find((item) => item.id === proposal)?.title }}?
      </p>
      <Button size="sm" :disabled="saving" @click="applyTopic">Änderung bestätigen</Button>
      <Button size="sm" variant="outline" :disabled="saving" @click="proposal = ''">Abbrechen</Button>
    </template>
    <p v-else-if="!topics.length" class="text-muted-foreground">Keine Qualifikationen hinterlegt.</p>
    <template v-else>
      <Select
        v-model="topic"
        aria-label="Qualifikation prüfen"
        class="min-w-0"
        :disabled="downloading || saving"
      >
        <option value="">Qualifikation auswählen</option>
        <option v-for="item in topics" :key="item.id" :value="item.id">
          {{ item.title }}{{ item.archived ? ' (archiviert)' : '' }}
        </option>
      </Select>
      <p v-if="topic && loading" role="status">Freigabe wird geprüft …</p>
      <PeopleQualificationReview
        v-if="review"
        v-model:expiry="expiry"
        v-model:decision="decision"
        :review="review"
        :editable="editable"
        :downloading="downloading"
        :saving="saving"
        :notice="notice"
        @download="download"
        @remove-topic="proposal = topic"
        @save="save"
      />
    </template>
    <ProfileTopicPicker
      v-if="editable && topics && !proposal && !decision"
      :topics="options"
      :busy="saving || downloading"
      @select="proposal = $event"
    />
    <p v-if="error" role="alert" class="text-danger">{{ error }}</p>
  </section>
</template>
