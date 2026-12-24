<script setup lang="ts">
import { ref } from 'vue'
import { useScopedAction } from '~/composables/useScopedAction'
import { changeDraft, inspectDraft } from '~/lib/job-draft'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ jobId: string; published: boolean }>()
const emit = defineEmits<{ changed: [] }>()
const open = ref(false)
const { run, state, data, busy, error, retry } = useScopedAction(
  () => (open.value ? props.jobId + props.published : undefined),
  (rpc, ctx) => {
    if (!['jobs.manage', 'courses.manage'].every((p) => ctx.permissions.includes(p)))
      throw new Error('denied')
    return inspectDraft(rpc, props.jobId, props.published)
  },
)
function change() {
  void run(changeDraft, () => {
    open.value = false
    emit('changed')
  })
}
</script>
<template>
  <UButton v-if="!open" size="sm" color="neutral" variant="outline" @click="open = true">{{
    published ? 'Angebot zurückziehen' : 'Veröffentlichung prüfen'
  }}</UButton>
  <section v-else class="space-y-2 border-t pt-2">
    <AsyncState v-if="!data" :state="state" @retry="retry++" />
    <template v-else>
      <template v-if="data.preview">
        <p>
          {{
            data.preview.fully_staffed
              ? 'Bereits vollständig besetzt'
              : data.preview.audience === 'company'
                ? 'Firmenintern'
                : 'Auftragsbörse'
          }}
          · {{ data.preview.billable ? 'Mit Abrechnung' : 'Ohne Abrechnung' }}
        </p>
        <p v-if="data.preview.content_ready === false">Die erforderlichen Kursinhalte fehlen noch.</p>
        <p v-if="data.ready && !data.preview.fully_staffed">
          {{
            data.preview.eligible ? 'Geeignete Lehrkräfte vorhanden.' : 'Aktuell keine passenden Lehrkräfte.'
          }}
        </p>
      </template>
      <p v-else-if="data.ready">Das Angebot wird wieder zum Entwurf.</p>
      <p v-if="!data.ready" role="status">Dieser Auftrag kann derzeit nicht geändert werden.</p>
      <p v-if="error" role="alert">{{ error }}</p>
      <div class="flex flex-wrap gap-2">
        <UButton size="sm" :disabled="busy || !data.ready" @click="change">{{
          published ? 'Zurückziehen bestätigen' : 'Veröffentlichung bestätigen'
        }}</UButton>
        <UButton size="sm" :disabled="busy" color="neutral" variant="outline" @click="retry++"
          >Aktualisieren</UButton
        >
      </div>
    </template>
    <UButton size="sm" color="neutral" variant="ghost" :disabled="busy" @click="open = false"
      >Abbrechen</UButton
    >
  </section>
</template>
