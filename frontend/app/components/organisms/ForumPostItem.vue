<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { postPermissions, type ForumContext, type ForumPost, type ForumAction } from '~/lib/forum'
import { formatDateTimeDe } from '~/lib/format-cache'
import { forumMessage, forumToText } from '~/lib/forum-document'
import ForumDocument from '~/components/molecules/ForumDocument.vue'
import { portalCardClass } from '~/lib/tones'
const props = defineProps<{
  context: ForumContext
  post: ForumPost
  busy: boolean
  actionTick?: number
}>()
const emit = defineEmits<{ action: [value: ForumAction] }>()
const rights = computed(() => postPermissions(props.context, props.post))
const accepted = computed(() => props.context.selected?.accepted_post_id === props.post.id)
const mode = ref<'edit' | 'remove' | 'report' | null>(null)
const reason = ref('')
const draftText = ref('')
let originalDraftText = ''
const editError = ref('')
function resetForm() {
  mode.value = null
  reason.value = ''
  draftText.value = ''
  originalDraftText = ''
  editError.value = ''
}
watch(
  () => props.actionTick,
  () => {
    if (mode.value) resetForm()
  },
)
watch(
  () => [props.post.id, props.post.version],
  () => {
    if (mode.value === 'edit') resetForm()
  },
)
function edit() {
  const serialized = forumToText(props.post.content)
  draftText.value = serialized
  originalDraftText = serialized
  editError.value = ''
  mode.value = 'edit'
}
function submit() {
  const id = props.post.id
  if (mode.value === 'edit') {
    editError.value = ''
    try {
      const content =
        draftText.value === originalDraftText ? props.post.content : forumMessage(draftText.value)
      emit('action', { action: 'edit', id, content })
    } catch {
      editError.value = 'Bitte gültigen Beitragstext eingeben.'
    }
    return
  }
  if (mode.value === 'remove') emit('action', { action: 'remove', id })
  if (mode.value === 'report') emit('action', { action: 'report', id, reason: reason.value })
}
</script>
<template>
  <UCard
    :id="'post-' + post.id"
    :class="[
      portalCardClass({ accent: accepted ? 'mint' : 'blue' }),
      'list-row-virtual scroll-mt-24 rounded-2xl',
    ]"
    :ui="{ body: 'space-y-4 p-5' }"
  >
    <p v-if="post.deleted_at" class="text-sm text-muted">Beitrag gelöscht</p>
    <template v-else>
      <header class="flex flex-wrap items-center gap-2 text-sm">
        <strong class="font-display">{{ post.author_name || 'Mitglied' }}</strong>
        <span class="text-muted tabular-nums"
          >{{ formatDateTimeDe(post.created_at) }} {{ post.edited_at ? '· bearbeitet' : '' }}</span
        >
        <UBadge v-if="accepted" color="success" variant="soft">Lösung</UBadge>
      </header>
      <ForumDocument :node="post.content" />
      <form v-if="mode" class="grid gap-3" @submit.prevent="submit">
        <template v-if="mode === 'edit'">
          <label class="grid gap-1 text-sm font-medium"
            >Beitrag bearbeiten<UTextarea
              v-model="draftText"
              required
              :rows="5"
              maxlength="40000"
              placeholder="## Überschrift oder > Zitat"
              :disabled="busy"
          /></label>
          <p v-if="editError" role="alert" class="text-xs text-error">{{ editError }}</p>
        </template>
        <label v-else-if="mode === 'report'" class="grid gap-1 text-sm font-medium"
          >Grund der Meldung<UTextarea
            v-model="reason"
            required
            minlength="5"
            maxlength="2000"
            :disabled="busy"
        /></label>
        <p v-else>Beitrag endgültig löschen?</p>
        <div class="flex flex-wrap gap-2">
          <UButton
            :disabled="busy"
            type="submit"
            class="rounded-full"
            :color="mode === 'remove' ? 'error' : 'primary'"
            variant="solid"
            >{{
              mode === 'remove'
                ? 'Löschen bestätigen'
                : mode === 'report'
                  ? 'Meldung senden'
                  : 'Änderungen speichern'
            }}</UButton
          >
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy"
            @click="mode = null"
            >Abbrechen</UButton
          >
        </div>
      </form>
      <footer v-else class="flex flex-wrap gap-1.5">
        <UButton
          v-if="rights.quote"
          size="sm"
          class="rounded-full"
          color="neutral"
          variant="soft"
          :disabled="busy"
          @click="emit('action', { action: 'quote', id: post.id })"
          >Zitieren</UButton
        >
        <UButton
          v-if="rights.accept"
          size="sm"
          class="rounded-full"
          color="neutral"
          variant="ghost"
          :disabled="busy"
          @click="emit('action', { action: 'accept', id: post.id })"
          >{{ accepted ? 'Lösung zurücknehmen' : 'Als Lösung markieren' }}</UButton
        >
        <UButton
          v-if="rights.edit"
          size="sm"
          class="rounded-full"
          color="neutral"
          variant="ghost"
          :disabled="busy"
          @click="edit"
          >Bearbeiten</UButton
        >
        <UButton
          v-if="rights.report"
          size="sm"
          class="rounded-full"
          color="neutral"
          variant="ghost"
          :disabled="busy"
          @click="mode = 'report'"
          >Melden</UButton
        >
        <UButton
          v-if="rights.remove"
          size="sm"
          class="rounded-full"
          color="neutral"
          variant="ghost"
          :disabled="busy"
          @click="mode = 'remove'"
          >Löschen</UButton
        >
      </footer></template
    >
  </UCard>
</template>
