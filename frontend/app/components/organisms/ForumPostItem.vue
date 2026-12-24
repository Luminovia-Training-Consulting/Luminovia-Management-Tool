<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { postPermissions, type ForumContext, type ForumPost, type ForumAction } from '~/lib/forum'
import { formatDateTimeDe } from '~/lib/format-cache'
import { forumMessage, forumToText } from '~/lib/forum-document'
import ForumDocument from '~/components/molecules/ForumDocument.vue'
import Badge from '~/components/ui/Badge.vue'
import Textarea from '~/components/ui/Textarea.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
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
const editError = ref('')
function resetForm() {
  mode.value = null
  reason.value = ''
  draftText.value = ''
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
  draftText.value = forumToText(props.post.content)
  editError.value = ''
  mode.value = 'edit'
}
function submit() {
  const id = props.post.id
  if (mode.value === 'edit') {
    editError.value = ''
    try {
      const content = forumMessage(draftText.value)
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
  <Card
    :id="'post-' + post.id"
    :accent="accepted ? 'mint' : 'blue'"
    class="list-row-virtual scroll-mt-24 space-y-4 rounded-2xl p-5"
  >
    <p v-if="post.deleted_at" class="text-sm text-muted-foreground">Beitrag gelöscht</p>
    <template v-else>
      <header class="flex flex-wrap items-center gap-2 text-sm">
        <strong class="font-display">{{ post.author_name || 'Mitglied' }}</strong>
        <span class="text-muted-foreground tabular-nums"
          >{{ formatDateTimeDe(post.created_at) }} {{ post.edited_at ? '· bearbeitet' : '' }}</span
        >
        <Badge v-if="accepted" variant="success">Lösung</Badge>
      </header>
      <ForumDocument :node="post.content" />
      <form v-if="mode" class="grid gap-3" @submit.prevent="submit">
        <template v-if="mode === 'edit'">
          <label class="grid gap-1 text-sm font-medium"
            >Beitrag bearbeiten<Textarea
              v-model="draftText"
              required
              rows="5"
              maxlength="40000"
              placeholder="## Überschrift oder > Zitat"
              :disabled="busy"
          /></label>
          <p v-if="editError" role="alert" class="text-xs text-destructive">{{ editError }}</p>
        </template>
        <label v-else-if="mode === 'report'" class="grid gap-1 text-sm font-medium"
          >Grund der Meldung<Textarea
            v-model="reason"
            required
            minlength="5"
            maxlength="2000"
            :disabled="busy"
        /></label>
        <p v-else>Beitrag endgültig löschen?</p>
        <div class="flex flex-wrap gap-2">
          <Button
            :disabled="busy"
            type="submit"
            shape="pill"
            :variant="mode === 'remove' ? 'destructive' : 'default'"
            >{{
              mode === 'remove'
                ? 'Löschen bestätigen'
                : mode === 'report'
                  ? 'Meldung senden'
                  : 'Änderungen speichern'
            }}</Button
          >
          <Button variant="outline" shape="pill" :disabled="busy" @click="mode = null">Abbrechen</Button>
        </div>
      </form>
      <footer v-else class="flex flex-wrap gap-1.5">
        <Button
          v-if="rights.quote"
          size="sm"
          shape="pill"
          variant="secondary"
          :disabled="busy"
          @click="emit('action', { action: 'quote', id: post.id })"
          >Zitieren</Button
        >
        <Button
          v-if="rights.accept"
          size="sm"
          shape="pill"
          variant="ghost"
          :disabled="busy"
          @click="emit('action', { action: 'accept', id: post.id })"
          >{{ accepted ? 'Lösung zurücknehmen' : 'Als Lösung markieren' }}</Button
        >
        <Button v-if="rights.edit" size="sm" shape="pill" variant="ghost" :disabled="busy" @click="edit"
          >Bearbeiten</Button
        >
        <Button
          v-if="rights.report"
          size="sm"
          shape="pill"
          variant="ghost"
          :disabled="busy"
          @click="mode = 'report'"
          >Melden</Button
        >
        <Button
          v-if="rights.remove"
          size="sm"
          shape="pill"
          variant="ghost"
          :disabled="busy"
          @click="mode = 'remove'"
          >Löschen</Button
        >
      </footer></template
    >
  </Card>
</template>
