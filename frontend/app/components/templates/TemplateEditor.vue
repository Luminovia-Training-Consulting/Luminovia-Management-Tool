<script setup lang="ts">
import { computed, onScopeDispose, ref, shallowRef } from 'vue'
import ProfileTopicPicker from '~/components/molecules/ProfileTopicPicker.vue'
import { readTopics, type ProfileTopic } from '~/lib/profile'
import PanelDrawer from '~/components/molecules/PanelDrawer.vue'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import Textarea from '~/components/ui/Textarea.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import type { CourseTemplate } from '~/lib/template-library'
import { templateDraft, saveTemplate, planningFailure, unconfirmed } from '~/lib/course-planning'

const props = defineProps<{ item?: CourseTemplate }>()
const emit = defineEmits<{ close: []; saved: [id: string] }>()
const client = usePortal()
const { session, permissions } = usePortalAuth()
const initial = session.value
const controller = new AbortController()
onScopeDispose(() => controller.abort())
const draft = ref(templateDraft(props.item))
const failure = ref('')
const busy = ref(false)
const topics = shallowRef<ProfileTopic[]>()
const loading = ref(false)
const failed = ref(false)
const choices = computed(() =>
  (topics.value ?? [])
    .filter((row) => !row.archived_at && !draft.value.topic_ids.includes(row.id))
    .map((row) => ({ id: row.id, title: row.label_de || row.label_en })),
)
const names = computed(() => new Map(topics.value?.map((row) => [row.id, row.label_de || row.label_en])))
async function loadTopics() {
  if (!initial || !client || loading.value) return
  loading.value = true
  failed.value = false
  try {
    topics.value = await readTopics(client, initial, controller.signal)
  } catch {
    failed.value = true
  } finally {
    loading.value = false
  }
}
function addTopic(id: string) {
  if (choices.value.some((row) => row.id === id) && draft.value.topic_ids.length < 50)
    draft.value.topic_ids.push(id)
}
async function submit() {
  if (!initial || !client || busy.value || failure.value === unconfirmed) return
  busy.value = true
  failure.value = ''
  try {
    const id = await saveTemplate(
      { session: initial, client, permissions: permissions.value, signal: controller.signal },
      draft.value,
      props.item,
    )
    if (!controller.signal.aborted) emit('saved', id)
  } catch (error) {
    failure.value = planningFailure(error)
  } finally {
    busy.value = false
  }
}
</script>
<template>
  <PanelDrawer
    open
    :title="item ? 'Vorlage bearbeiten' : 'Vorlage anlegen'"
    description="Die Vorlage enthält die Inhalte für künftige Durchführungen."
    @update:open="!$event && !busy && emit('close')"
  >
    <form class="grid gap-4 text-sm" @submit.prevent="submit">
      <fieldset :disabled="busy || failure === unconfirmed" class="grid gap-4">
        <label class="grid gap-1.5">Titel<Input v-model="draft.title" maxlength="200" required /></label>
        <label class="grid gap-1.5"
          >Beschreibung<Textarea v-model="draft.description" maxlength="12000"
        /></label>
        <label class="grid gap-1.5"
          >Voraussetzungen<Textarea v-model="draft.prerequisites" maxlength="8000"
        /></label>
        <label class="grid gap-1.5"
          >Lerninhalte<Textarea v-model="draft.syllabus" maxlength="30000" rows="5"
        /></label>
        <div class="grid gap-2">
          <h3 class="font-medium">Themen · {{ draft.topic_ids.length }} von 50</h3>
          <p v-if="failed" role="alert">Themen konnten nicht geladen werden. Die Auswahl bleibt erhalten.</p>
          <Button v-if="!topics" variant="outline" :disabled="loading" @click="loadTopics">{{
            loading ? 'Themen werden geladen …' : 'Themen auswählen'
          }}</Button>
          <template v-else>
            <ul class="divide-y">
              <li
                v-for="id in draft.topic_ids"
                :key="id"
                class="flex items-center justify-between gap-2 py-2"
              >
                <span class="wrap-anywhere">{{ names.get(id) || 'Thema nicht verfügbar' }}</span>
                <Button
                  size="sm"
                  variant="ghost"
                  :aria-label="(names.get(id) || 'Thema') + ' entfernen'"
                  @click="draft.topic_ids = draft.topic_ids.filter((key) => key !== id)"
                  >Entfernen</Button
                >
              </li>
            </ul>
            <ProfileTopicPicker
              :topics="choices"
              :busy="busy || draft.topic_ids.length >= 50"
              label="Thema hinzufügen"
              placeholder="Themen suchen"
              @select="addTopic"
            />
          </template>
        </div>
        <Button
          variant="outline"
          :aria-pressed="draft.exam_required"
          @click="draft.exam_required = !draft.exam_required"
          >{{ draft.exam_required ? 'Mit Prüfung' : 'Ohne Prüfung' }}</Button
        >
        <Button
          v-if="item"
          variant="outline"
          :aria-pressed="draft.archived"
          @click="draft.archived = !draft.archived"
          >{{ draft.archived ? 'Archiviert · Reaktivieren' : 'Aktiv · Archivieren' }}</Button
        >
      </fieldset>
      <p v-if="failure" class="text-danger" role="alert">{{ failure }}</p>
      <div class="flex flex-wrap gap-2">
        <Button type="submit" :disabled="busy || failure === unconfirmed">{{
          busy ? 'Wird gespeichert …' : 'Speichern'
        }}</Button>
        <Button variant="ghost" :disabled="busy" @click="emit('close')">Abbrechen</Button>
      </div>
    </form>
  </PanelDrawer>
</template>
