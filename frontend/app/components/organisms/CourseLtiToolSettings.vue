<script setup lang="ts">
import KeyValue from '~/components/atoms/KeyValue.vue'
import LtiToolForm from '~/components/organisms/LtiToolForm.vue'
import Button from '~/components/ui/Button.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import type { LtiTool, LtiToolDraft } from '~/lib/lti'

const manageOpen = defineModel<boolean>('manageOpen', { required: true })

defineProps<{
  tools: LtiTool[]
  openTools: Record<string, boolean>
  editing?: LtiTool | null
  editingId: string
  saving: boolean
  busy: boolean
  formError: string
}>()

const emit = defineEmits<{
  openNew: []
  openEdit: [tool: LtiTool]
  toggleTool: [id: string, open: boolean]
  save: [draft: LtiToolDraft]
  cancel: []
  select: [toolId: string]
  withdraw: [linkId: string]
}>()
</script>

<template>
  <Disclosure v-model:open="manageOpen" label="Lernwerkzeuge verwalten">
    <div class="space-y-4">
      <Button type="button" variant="secondary" @click="emit('openNew')"> Lernwerkzeug registrieren </Button>
      <LtiToolForm
        v-if="editing !== undefined"
        :key="editingId"
        :tool="editing"
        :busy="saving"
        :error="formError"
        @save="emit('save', $event)"
        @cancel="emit('cancel')"
      />
      <div v-if="tools.length" class="space-y-3">
        <Disclosure
          v-for="tool in tools"
          :key="tool.id"
          :open="Boolean(openTools[tool.id])"
          :label="`Einstellungen für ${tool.title}`"
          @update:open="emit('toggleTool', tool.id, $event)"
        >
          <div class="space-y-3">
            <dl class="space-y-2">
              <KeyValue label="LTI-Deployment-ID" mono>
                <span class="break-all">{{ tool.id }}</span>
              </KeyValue>
              <KeyValue
                label="Status"
                :value="tool.active ? 'Für diesen Kurs freigegeben' : 'Nicht freigegeben'"
              />
            </dl>
            <div class="flex flex-wrap items-center gap-2">
              <Button type="button" variant="secondary" @click="emit('openEdit', tool)">
                Registrierung bearbeiten
              </Button>
              <Button
                v-if="tool.can_select"
                type="button"
                variant="secondary"
                :disabled="busy"
                @click="emit('select', tool.id)"
              >
                Material aus Werkzeug auswählen
              </Button>
            </div>
            <ul v-if="tool.can_withdraw && tool.links?.length" class="space-y-1">
              <li v-for="link in tool.links" :key="link.id">
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  :disabled="busy"
                  @click="emit('withdraw', link.id)"
                >
                  {{ link.title }} ausblenden
                </Button>
              </li>
            </ul>
          </div>
        </Disclosure>
      </div>
    </div>
  </Disclosure>
</template>
