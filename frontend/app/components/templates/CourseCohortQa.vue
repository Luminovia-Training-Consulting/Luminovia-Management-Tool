<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  createLocalQaStore,
  filterAndSortQa,
  toggleQaUpvote,
  type CohortQaFilter,
  type CohortQaQuestion,
  type CohortQaSort,
} from '~/lib/lms-advanced'
import { safeRandomUuid } from '~/lib/random-uuid'
import { fromSelectValue, selectItem, type PortalSelectItem } from '~/lib/select-items'

const props = withDefaults(
  defineProps<{
    courseRunId: string
    userId?: string
    authorName?: string
    instructor?: boolean
    disabled?: boolean
  }>(),
  { userId: '', authorName: '', instructor: false, disabled: false },
)

const { session } = usePortalAuth()
const effectiveUserId = computed(() => props.userId || session.value?.user.id || '')
const displayAuthor = computed(
  () => props.authorName.trim() || (props.instructor ? 'Kursleitung' : 'Teilnehmende Person'),
)
const questions = shallowRef<CohortQaQuestion[]>([])
const query = ref('')
const filter = ref<CohortQaFilter>('all')
const sort = ref<CohortQaSort>('recent')
const composerOpen = ref(false)
const draftTitle = ref('')
const draftBody = ref('')
const replyDrafts = ref<Record<string, string>>({})
const replyOpenId = ref<string | null>(null)
const filterItems: PortalSelectItem[] = [
  selectItem('Alle', 'all'),
  selectItem('Offen', 'open'),
  selectItem('Beantwortet', 'answered'),
]
const sortItems: PortalSelectItem[] = [
  selectItem('Neueste', 'recent'),
  selectItem('Stimmen', 'votes'),
  selectItem('Unbeantwortet', 'unanswered'),
]
const store = computed(() => createLocalQaStore(props.courseRunId, effectiveUserId.value))
watch(
  () => [props.courseRunId, effectiveUserId.value],
  () => {
    questions.value = store.value.load()
    composerOpen.value = false
    replyOpenId.value = null
  },
  { immediate: true },
)
const visibleQuestions = computed(() =>
  filterAndSortQa(questions.value, query.value, filter.value, sort.value),
)
const canSubmitQuestion = computed(
  () => !props.disabled && Boolean(effectiveUserId.value) && draftTitle.value.trim().length > 0,
)
function persist(next: CohortQaQuestion[]) {
  questions.value = next
  store.value.save(next)
}
function submitQuestion() {
  if (!canSubmitQuestion.value) return
  const next: CohortQaQuestion = {
    id: safeRandomUuid().toLowerCase(),
    author: displayAuthor.value,
    title: draftTitle.value.trim().slice(0, 140),
    body: draftBody.value.trim().slice(0, 2000),
    createdAt: new Date().toISOString(),
    votes: 1,
    votedByMe: true,
    replies: [],
  }
  persist([next, ...questions.value])
  draftTitle.value = ''
  draftBody.value = ''
  composerOpen.value = false
}
function upvote(id: string) {
  if (!props.disabled) persist(toggleQaUpvote(questions.value, id))
}
function submitReply(questionId: string) {
  const body = (replyDrafts.value[questionId] ?? '').trim().slice(0, 1500)
  if (!body || props.disabled || !effectiveUserId.value) return
  const reply = {
    id: safeRandomUuid().toLowerCase(),
    author: displayAuthor.value,
    isInstructor: props.instructor,
    body,
    createdAt: new Date().toISOString(),
  }
  persist(questions.value.map((q) => (q.id === questionId ? { ...q, replies: [...q.replies, reply] } : q)))
  replyDrafts.value = { ...replyDrafts.value, [questionId]: '' }
  replyOpenId.value = null
}

function formatDate(iso: string): string {
  const parsed = new Date(iso)
  if (Number.isNaN(parsed.getTime())) return ''
  return parsed.toLocaleDateString('de-DE', { day: '2-digit', month: '2-digit', year: 'numeric' })
}
</script>
<template>
  <section class="grid min-w-0 gap-3 text-sm" aria-label="Kohorten-Fragen und Antworten">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex items-center gap-2">
        <span class="font-medium text-default">Kurs-Q&amp;A</span>
        <UBadge color="neutral" variant="subtle">{{ questions.length }}</UBadge>
      </div>
      <UButton
        size="xs"
        color="primary"
        variant="soft"
        :icon="composerOpen ? 'i-lucide-x' : 'i-lucide-message-square-plus'"
        :disabled="disabled || !effectiveUserId"
        @click="composerOpen = !composerOpen"
      >
        {{ composerOpen ? 'Abbrechen' : 'Neue Frage' }}
      </UButton>
    </div>

    <div class="grid gap-2 sm:grid-cols-[1fr_9.5rem_10rem]">
      <UInput
        v-model="query"
        icon="i-lucide-search"
        placeholder="Fragen durchsuchen …"
        aria-label="Fragen durchsuchen"
        class="w-full"
      />
      <USelect
        :model-value="filter"
        :items="filterItems"
        value-key="value"
        label-key="label"
        aria-label="Status filtern"
        @update:model-value="filter = (fromSelectValue($event) || 'all') as CohortQaFilter"
      />
      <USelect
        :model-value="sort"
        :items="sortItems"
        value-key="value"
        label-key="label"
        aria-label="Sortierung"
        @update:model-value="sort = (fromSelectValue($event) || 'recent') as CohortQaSort"
      />
    </div>

    <div v-if="composerOpen" class="grid gap-2 rounded-xl border border-default bg-elevated p-3">
      <UFormField label="Frage">
        <UInput v-model="draftTitle" maxlength="140" placeholder="Kurze Überschrift …" class="w-full" />
      </UFormField>
      <UFormField label="Details (optional)">
        <UTextarea v-model="draftBody" :rows="3" maxlength="2000" class="w-full" />
      </UFormField>
      <div class="flex justify-end gap-2">
        <UButton size="xs" color="neutral" variant="outline" @click="composerOpen = false">Abbrechen</UButton>
        <UButton size="xs" color="primary" :disabled="!canSubmitQuestion" @click="submitQuestion">
          Frage stellen
        </UButton>
      </div>
    </div>

    <p v-if="!visibleQuestions.length" class="rounded-lg border border-default bg-elevated p-3 text-muted">
      Noch keine passenden Fragen in dieser Kohorte.
    </p>

    <div v-else class="grid gap-2.5">
      <article
        v-for="item in visibleQuestions"
        :key="item.id"
        class="grid gap-2 rounded-xl border border-default bg-elevated p-3"
      >
        <div class="flex items-start justify-between gap-3">
          <div class="grid min-w-0 gap-1">
            <div class="flex flex-wrap items-center gap-1.5">
              <h4 class="font-medium text-default wrap-anywhere">{{ item.title }}</h4>
              <UBadge :color="item.replies.length ? 'success' : 'warning'" variant="subtle">
                {{ item.replies.length ? 'Beantwortet' : 'Offen' }}
              </UBadge>
            </div>
            <p class="text-xs text-muted">{{ item.author }} · {{ formatDate(item.createdAt) }}</p>
            <p v-if="item.body" class="whitespace-pre-wrap text-default">{{ item.body }}</p>
          </div>
          <UButton
            size="xs"
            :color="item.votedByMe ? 'primary' : 'neutral'"
            :variant="item.votedByMe ? 'soft' : 'outline'"
            icon="i-lucide-thumbs-up"
            :aria-pressed="item.votedByMe"
            :aria-label="`Stimme für ${item.title}`"
            :disabled="disabled"
            @click="upvote(item.id)"
          >
            {{ item.votes }}
          </UButton>
        </div>

        <div v-if="item.replies.length" class="grid gap-1.5 border-l-2 border-default pl-3">
          <div v-for="reply in item.replies" :key="reply.id" class="grid gap-0.5 rounded-lg bg-default p-2">
            <div class="flex flex-wrap items-center gap-1.5 text-xs">
              <span class="font-medium text-default">{{ reply.author }}</span>
              <UBadge v-if="reply.isInstructor" color="primary" variant="subtle">Kursleitung</UBadge>
              <span class="text-muted">{{ formatDate(reply.createdAt) }}</span>
            </div>
            <p class="whitespace-pre-wrap text-default">{{ reply.body }}</p>
          </div>
        </div>

        <div v-if="replyOpenId === item.id" class="grid gap-2">
          <UTextarea
            :model-value="replyDrafts[item.id] ?? ''"
            :rows="2"
            maxlength="1500"
            placeholder="Antwort schreiben …"
            class="w-full"
            @update:model-value="replyDrafts = { ...replyDrafts, [item.id]: String($event ?? '') }"
          />
          <div class="flex justify-end gap-2">
            <UButton size="xs" color="neutral" variant="outline" @click="replyOpenId = null">
              Abbrechen
            </UButton>
            <UButton
              size="xs"
              color="primary"
              :disabled="disabled || !(replyDrafts[item.id] ?? '').trim()"
              @click="submitReply(item.id)"
            >
              Antworten
            </UButton>
          </div>
        </div>
        <div v-else class="flex justify-start">
          <UButton
            size="xs"
            color="neutral"
            variant="ghost"
            icon="i-lucide-reply"
            :disabled="disabled || !effectiveUserId"
            @click="replyOpenId = item.id"
          >
            Antworten
          </UButton>
        </div>
      </article>
    </div>

    <p class="text-xs text-muted">
      Lokale Sitzungsansicht für diese Kohorte (pro Konto und Kurs getrennt gespeichert).
    </p>
  </section>
</template>
