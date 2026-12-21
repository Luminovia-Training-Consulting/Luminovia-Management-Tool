<script setup lang="ts">
import { ref, watch } from 'vue'
import { useScopedAction } from '~/composables/useScopedAction'
import {
  matchingRequirements,
  saveRequirements,
  toggleOption,
  type JobMatchingRequirements,
} from '~/lib/job-matching'
import { readTopics } from '~/lib/profile'
import Button from '~/components/ui/Button.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import Input from '~/components/ui/Input.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ job: string }>()
const open = ref(false),
  saved = ref(false),
  languages = ref('')
const draft = ref<JobMatchingRequirements>()
const { state, data, busy, error, retry, run } = useScopedAction(
  () => (open.value ? props.job : undefined),
  async (rpc, ctx) => {
    const record = await matchingRequirements(rpc, props.job)
    const topics = await readTopics(ctx.client, ctx.session, ctx.signal)
    return { record, topics }
  },
)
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
  if (!values) return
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
  <Disclosure
    :open="open"
    label="Qualifikationen und Sprachen"
    class="rounded-lg text-sm"
    content-class="space-y-3"
    @toggle="toggle"
  >
    <AsyncState v-if="!data || !draft" :state="state" @retry="retry++" />
    <form v-else @submit.prevent="submit">
      <fieldset class="grid min-w-0 gap-3" :disabled="busy || !data.record.can_edit">
        <label>Sprachkürzel<Input v-model="languages" maxlength="60" placeholder="de, en" /></label>
        <p>Fachgebiete · {{ draft.qualification_topics.length }}/20</p>
        <div class="flex max-h-60 flex-wrap gap-2 overflow-auto">
          <Button
            v-for="topic in data.topics.filter(
              (t) => !t.archived_at || draft?.qualification_topics.includes(t.id),
            )"
            :key="topic.id"
            class="max-w-full"
            size="sm"
            :disabled="
              !draft.qualification_topics.includes(topic.id) && draft.qualification_topics.length >= 20
            "
            :variant="draft.qualification_topics.includes(topic.id) ? 'default' : 'outline'"
            :aria-pressed="draft.qualification_topics.includes(topic.id)"
            @click="draft.qualification_topics = toggleOption(draft.qualification_topics, topic.id)"
            ><span class="truncate">{{ topic.label_de }}</span></Button
          >
        </div>
        <Button
          variant="outline"
          :aria-pressed="draft.document_evidence_required"
          @click="draft.document_evidence_required = !draft.document_evidence_required"
          >{{ draft.document_evidence_required ? 'Beleg erforderlich' : 'Beleg optional' }}</Button
        >
        <p v-if="draft.document_evidence_required && !draft.qualification_topics.length" role="alert">
          Mindestens ein Fachgebiet auswählen.
        </p>
        <Button
          v-if="data.record.can_edit"
          type="submit"
          :disabled="draft.document_evidence_required && !draft.qualification_topics.length"
          >Anforderungen speichern</Button
        >
      </fieldset>
      <p v-if="error" role="alert">{{ error }}</p>
      <p v-if="saved" role="status">Anforderungen gespeichert.</p>
    </form>
  </Disclosure>
</template>
