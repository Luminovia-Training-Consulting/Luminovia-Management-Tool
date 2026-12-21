<script setup lang="ts">
import { computed, reactive, ref, shallowRef, watch } from 'vue'
import Card from '~/components/ui/Card.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import Button from '~/components/ui/Button.vue'
import EmptyHint from '~/components/atoms/EmptyHint.vue'
import KeyValue from '~/components/atoms/KeyValue.vue'
import StatusNotice from '~/components/atoms/StatusNotice.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import LtiToolForm from '~/components/organisms/LtiToolForm.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  beginLtiLaunch,
  loadCourseLtiTools,
  reviewLtiSelection,
  saveCourseLtiTool,
  type LtiTool,
  type LtiToolDraft,
  type LtiToolList,
} from '~/lib/lti'

const props = defineProps<{
  run: string
  readOnly?: boolean
}>()

const failedMessage =
  'Der Vorgang konnte nicht abgeschlossen werden. Prüfe Berechtigung und Konfiguration. Starte den Kurslink bei Bedarf erneut.'

const client = usePortal()
const { session } = usePortalAuth()
const toolList = shallowRef<LtiToolList | null>(null)
const state = ref<'loading' | 'ready' | 'denied' | 'unavailable'>('loading')
const retry = ref(0)
const manageOpen = ref(false)
const openTools = reactive<Record<string, boolean>>({})
const editing = shallowRef<LtiTool | null | undefined>(undefined)
const editingId = ref('')
const saving = ref(false)
const busy = ref(false)
const formError = ref('')
const actionError = ref('')
let activeController: AbortController | undefined

const canManage = computed(() => Boolean(toolList.value?.can_manage) && !props.readOnly)
const launchable = computed(() =>
  toolList.value?.can_launch ? toolList.value.tools.filter((tool) => tool.active) : [],
)

function resetTransient() {
  editing.value = undefined
  editingId.value = ''
  formError.value = ''
  actionError.value = ''
  saving.value = false
  busy.value = false
  manageOpen.value = false
  for (const key of Object.keys(openTools)) {
    openTools[key] = false
  }
}

watch(
  [() => props.run, () => session.value?.access_token, () => session.value?.user.id, retry],
  (_, old, cleanup) => {
    const controller = new AbortController()
    activeController = controller
    cleanup(() => controller.abort())
    if (
      !old ||
      old[0] !== props.run ||
      old[1] !== session.value?.access_token ||
      old[2] !== session.value?.user.id
    ) {
      resetTransient()
    }
    toolList.value = null
    if (!client || !session.value) {
      state.value = 'denied'
      return
    }
    state.value = 'loading'
    void loadCourseLtiTools(client, props.run, controller.signal)
      .then((data) => {
        if (controller.signal.aborted) return
        toolList.value = data
        state.value = 'ready'
      })
      .catch(() => {
        if (!controller.signal.aborted) state.value = 'unavailable'
      })
  },
  { immediate: true, flush: 'sync' },
)

function openNewTool() {
  editing.value = null
  editingId.value = crypto.randomUUID()
  formError.value = ''
}

function openEditTool(tool: LtiTool) {
  editing.value = tool
  editingId.value = tool.id
  formError.value = ''
}

function closeForm() {
  editing.value = undefined
  editingId.value = ''
  formError.value = ''
}

async function saveTool(draft: LtiToolDraft) {
  if (!client || !session.value || saving.value || !canManage.value || editing.value === undefined) return
  const signal = activeController?.signal
  saving.value = true
  formError.value = ''
  try {
    await saveCourseLtiTool(client, {
      id: editingId.value,
      run_id: props.run,
      expected_version: editing.value?.version ?? 0,
      ...draft,
    })
    if (signal?.aborted) return
    closeForm()
    retry.value++
  } catch {
    if (!signal?.aborted) formError.value = failedMessage
  } finally {
    if (!signal?.aborted) saving.value = false
  }
}

async function launchTool(registration: string, resource?: string, mode?: 'select') {
  if (!client || !session.value || busy.value) return
  const signal = activeController?.signal
  busy.value = true
  actionError.value = ''
  try {
    await beginLtiLaunch(client, { registration, resource, mode })
  } catch {
    if (!signal?.aborted) actionError.value = failedMessage
  } finally {
    if (!signal?.aborted) busy.value = false
  }
}

async function withdrawLink(id: string) {
  if (!client || !session.value || busy.value || !canManage.value) return
  const signal = activeController?.signal
  busy.value = true
  actionError.value = ''
  try {
    await reviewLtiSelection(client, id, 'withdraw')
    if (signal?.aborted) return
    retry.value++
  } catch {
    if (!signal?.aborted) actionError.value = failedMessage
  } finally {
    if (!signal?.aborted) busy.value = false
  }
}
</script>

<template>
  <section class="min-w-0 space-y-4" aria-label="Externe Lernwerkzeuge">
    <h2 class="text-lg font-semibold tracking-tight">Externe Lernwerkzeuge</h2>
    <AsyncState v-if="state === 'loading'" state="loading" />
    <AsyncState v-else-if="state === 'denied'" state="denied" />
    <AsyncState
      v-else-if="state === 'unavailable'"
      state="unavailable"
      message="Die Lernwerkzeuge konnten nicht geladen werden."
      @retry="retry++"
    />
    <template v-else-if="toolList">
      <Card v-if="launchable.length" class="space-y-3">
        <ul class="space-y-3">
          <li v-for="tool in launchable" :key="tool.id" class="space-y-2">
            <Button
              type="button"
              variant="outline"
              :aria-label="`${tool.title} öffnen`"
              :disabled="busy"
              @click="launchTool(tool.id)"
            >
              {{ tool.title }}
            </Button>
            <ul v-if="tool.links?.length" class="space-y-1 pl-4">
              <li v-for="link in tool.links" :key="link.id">
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  :aria-label="`${link.title} öffnen`"
                  :disabled="busy"
                  @click="launchTool(tool.id, link.id)"
                >
                  {{ link.title }}
                </Button>
              </li>
            </ul>
          </li>
        </ul>
      </Card>
      <EmptyHint v-else message="Für diesen Kurs sind keine Lernwerkzeuge verfügbar." />

      <Disclosure v-if="canManage" v-model:open="manageOpen" label="Lernwerkzeuge verwalten">
        <div class="space-y-4">
          <Button type="button" variant="secondary" @click="openNewTool"> Lernwerkzeug registrieren </Button>
          <LtiToolForm
            v-if="editing !== undefined"
            :key="editingId"
            :tool="editing"
            :busy="saving"
            :error="formError"
            @save="saveTool"
            @cancel="closeForm"
          />
          <div v-if="toolList.tools.length" class="space-y-3">
            <Disclosure
              v-for="tool in toolList.tools"
              :key="tool.id"
              :open="Boolean(openTools[tool.id])"
              :label="`Einstellungen für ${tool.title}`"
              @update:open="openTools[tool.id] = $event"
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
                  <Button type="button" variant="secondary" @click="openEditTool(tool)">
                    Registrierung bearbeiten
                  </Button>
                  <Button
                    v-if="tool.can_select"
                    type="button"
                    variant="secondary"
                    :disabled="busy"
                    @click="launchTool(tool.id, undefined, 'select')"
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
                      @click="withdrawLink(link.id)"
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

      <StatusNotice v-if="readOnly && toolList.can_manage" tone="info">
        Für archivierte Kurse können Werkzeuge nicht geändert werden.
      </StatusNotice>
    </template>
    <StatusNotice v-if="actionError" tone="destructive">{{ actionError }}</StatusNotice>
  </section>
</template>
