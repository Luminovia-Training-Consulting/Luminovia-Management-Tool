<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { History } from 'lucide-vue-next'
import { ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ProfileTopicPicker from '~/components/molecules/ProfileTopicPicker.vue'
import PeopleQualificationReview from '~/components/organisms/PeopleQualificationReview.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Select from '~/components/ui/Select.vue'
import { companyFailure } from '~/lib/company-directory'
import { downloadQualification } from '~/lib/document-download'
import { formatDateTimeDe } from '~/lib/format-cache'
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
import { scopedRpc } from '~/lib/scoped-rpc'

const historyItemSchema = z.object({
  id: z.uuid(),
  action: z.string(),
  version: z.number().int(),
  evidence_id: z.uuid().nullable(),
  verified: z.boolean().nullable(),
  valid_until: z.iso.datetime({ offset: true }).nullable(),
  basis: z.string().nullable(),
  actor_name: z.string().nullable(),
  created_at: z.iso.datetime({ offset: true }),
})
const historyPageSchema = z.object({
  items: z.array(historyItemSchema),
  next_cursor: z.object({ at: z.iso.datetime({ offset: true }), id: z.uuid() }).nullable(),
  has_more: z.boolean(),
})
type HistoryItem = z.infer<typeof historyItemSchema>
type HistoryCursor = { at: string; id: string }

const actionLabels: Record<string, string> = {
  attest: 'Bestätigt',
  verified: 'Bestätigt',
  revoke: 'Widerrufen',
  revoked: 'Widerrufen',
  evidence: 'Nachweis aktualisiert',
  evidence_bound: 'Nachweis verknüpft',
  evidence_removed: 'Nachweis entfernt',
  selected: 'Ausgewählt',
  removed: 'Entfernt',
}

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
const historyOpen = ref(false)
const historyTopicId = ref('')
const historyTopicTitle = ref('')
const historyItems = shallowRef<HistoryItem[]>([])
const historyCursor = shallowRef<HistoryCursor | null>(null)
const historyMore = ref(false)
const historyLoading = ref(false)
const historyError = ref<'unavailable' | 'denied'>()
const keys = new Map<string, string>()
let controller: AbortController | undefined
let historyController: AbortController | undefined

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

function closeHistory() {
  historyController?.abort()
  historyController = undefined
  historyOpen.value = false
}

async function loadHistory(append = false) {
  const targetTopicId = historyTopicId.value
  if (!targetTopicId || historyLoading.value) return
  historyController?.abort()
  const ctrl = new AbortController()
  historyController = ctrl
  const signal = AbortSignal.any([props.ctx.signal, ctrl.signal])
  historyLoading.value = true
  historyError.value = undefined
  if (!append) {
    historyItems.value = []
    historyCursor.value = null
    historyMore.value = false
  }
  try {
    const cursor = append ? historyCursor.value : null
    const raw = await scopedRpc({ ...props.ctx, signal }, 'qualification_history', {
      p_user_id: props.person.id,
      p_topic_id: targetTopicId,
      p_before_at: cursor?.at ?? null,
      p_before_id: cursor?.id ?? null,
      p_limit: 20,
    })
    if (signal.aborted) return
    const parsed = historyPageSchema.parse(raw)
    historyItems.value = append ? [...historyItems.value, ...parsed.items] : parsed.items
    historyCursor.value = parsed.next_cursor
    historyMore.value = parsed.has_more
  } catch (cause) {
    if (!signal.aborted) historyError.value = companyFailure(cause)
  } finally {
    if (historyController === ctrl) historyController = undefined
    if (!signal.aborted) historyLoading.value = false
  }
}

function openHistory(topicId: string) {
  const label = topics.value?.find((item) => item.id === topicId)?.title ?? 'Qualifikation'
  historyTopicId.value = topicId
  historyTopicTitle.value = label
  historyOpen.value = true
  void loadHistory(false)
}

watch(
  [() => props.ctx, () => props.person, retry],
  async (_, __, cleanup) => {
    const ctrl = new AbortController()
    cleanup(() => {
      ctrl.abort()
      historyController?.abort()
    })
    const signal = AbortSignal.any([props.ctx.signal, ctrl.signal])
    topic.value = ''
    proposal.value = ''
    topics.value = undefined
    failure.value = undefined
    closeHistory()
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
      <div class="flex flex-wrap items-center gap-2">
        <Select
          v-model="topic"
          aria-label="Qualifikation prüfen"
          class="min-w-48 flex-1"
          :disabled="downloading || saving"
        >
          <option value="">Qualifikation auswählen</option>
          <option v-for="item in topics" :key="item.id" :value="item.id">
            {{ item.title }}{{ item.archived ? ' (archiviert)' : '' }}
          </option>
        </Select>
        <Button
          v-if="topic"
          type="button"
          size="sm"
          variant="outline"
          shape="pill"
          :disabled="historyLoading"
          @click="openHistory(topic)"
        >
          <History class="size-4" aria-hidden="true" />
          Verlauf
        </Button>
      </div>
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
    <Dialog
      v-if="historyOpen"
      :open="historyOpen"
      title="Qualifikationsverlauf"
      :description="historyTopicTitle"
      class="w-[min(42rem,calc(100%-2rem))]"
      @update:open="!$event && closeHistory()"
    >
      <div class="grid gap-3 text-sm">
        <AsyncState v-if="historyError" :state="historyError" @retry="loadHistory(false)" />
        <AsyncState v-else-if="historyLoading && !historyItems.length" state="loading" />
        <AsyncState
          v-else-if="!historyItems.length"
          state="empty"
          message="Noch keine Verlaufseinträge vorhanden."
        />
        <ul v-else class="divide-y divide-hairline/80 rounded-xl border border-hairline bg-surface-muted/30">
          <li v-for="entry in historyItems" :key="entry.id" class="grid gap-1.5 p-3">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex flex-wrap items-center gap-2">
                <Badge
                  :variant="entry.verified ? 'success' : entry.verified === false ? 'warning' : 'outline'"
                >
                  {{ actionLabels[entry.action] ?? entry.action }}
                </Badge>
                <span class="text-xs text-muted-foreground tabular-nums">v{{ entry.version }}</span>
              </div>
              <time class="text-xs text-muted-foreground tabular-nums" :datetime="entry.created_at">
                {{ formatDateTimeDe(entry.created_at) }}
              </time>
            </div>
            <p v-if="entry.actor_name" class="text-xs text-muted-foreground wrap-anywhere">
              Durch: {{ entry.actor_name }}
            </p>
            <p v-if="entry.valid_until" class="text-xs text-muted-foreground tabular-nums">
              Gültig bis: {{ formatDateTimeDe(entry.valid_until) }}
            </p>
            <p v-if="entry.basis" class="text-xs wrap-anywhere">{{ entry.basis }}</p>
          </li>
        </ul>
        <Alert v-if="historyError && historyItems.length" tone="destructive">
          Weitere Einträge konnten nicht geladen werden.
        </Alert>
        <Button
          v-if="historyMore"
          type="button"
          variant="outline"
          size="sm"
          shape="pill"
          class="justify-self-start"
          :disabled="historyLoading"
          @click="loadHistory(true)"
        >
          {{ historyLoading ? 'Wird geladen …' : 'Ältere Einträge laden' }}
        </Button>
      </div>
      <template #footer>
        <div class="flex justify-end">
          <Button type="button" variant="outline" shape="pill" @click="closeHistory">Schließen</Button>
        </div>
      </template>
    </Dialog>
  </section>
</template>
