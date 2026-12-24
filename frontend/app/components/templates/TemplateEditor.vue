<script setup lang="ts">
import { computed, onMounted, onScopeDispose, ref, shallowRef, watch } from 'vue'
import ProfileTopicPicker from '~/components/molecules/ProfileTopicPicker.vue'
import { readTopics, type ProfileTopic } from '~/lib/profile'
import Alert from '~/components/ui/Alert.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Select from '~/components/ui/Select.vue'
import { membershipCompanies, type ContractCompany } from '~/lib/company-contracts'
import { companyLimit } from '~/lib/company-directory'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import Textarea from '~/components/ui/Textarea.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import type { CourseTemplate } from '~/lib/template-library'
import {
  budgetCurrencies,
  budgetUnits,
  canManageTemplates,
  mayPlan,
  planCompanies,
  templateDraft,
  templatePlanningBudget,
  saveTemplate,
  planningFailure,
  unconfirmed,
} from '~/lib/course-planning'

const props = defineProps<{ item?: CourseTemplate }>()
const emit = defineEmits<{ close: []; saved: [id: string] }>()
const client = usePortal()
const { session, permissions } = usePortalAuth()
const { roles } = useSessionRoles(() => !mayPlan(permissions.value))
const initial = session.value
const controller = new AbortController()
onScopeDispose(() => controller.abort())
const draft = ref(templateDraft(props.item))
const budgetEdited = ref(false)
const hadBudget = ref(false)
const failure = ref('')
const busy = ref(false)
const topics = shallowRef<ProfileTopic[]>()
const loading = ref(false)
const failed = ref(false)
const companies = shallowRef<ContractCompany[]>([])
const companiesFailed = ref(false)
const isStaff = computed(() => mayPlan(permissions.value))
const canPickOwner = computed(
  () => canManageTemplates(permissions.value, roles.value) && !props.item?.owner_organisation_id,
)
async function loadCompanies() {
  if (!initial || !client || !canPickOwner.value) return
  companiesFailed.value = false
  try {
    const ctx = {
      session: initial,
      client,
      permissions: permissions.value,
      roles: roles.value,
      signal: controller.signal,
    }
    let rows: ContractCompany[]
    if (isStaff.value) {
      const collected: ContractCompany[] = []
      let after: string | undefined
      for (let page = 0; page < 20; page++) {
        const batch = await planCompanies(ctx, after)
        for (const row of batch) collected.push(row)
        if (batch.length < companyLimit) break
        const nextAfter = batch.at(-1)?.id
        if (!nextAfter || nextAfter === after) break
        after = nextAfter
      }
      rows = collected
    } else {
      rows = await membershipCompanies(ctx)
    }
    if (controller.signal.aborted) return
    companies.value = rows
    if (!isStaff.value && !draft.value.owner && rows.length === 1 && rows[0]) {
      draft.value.owner = rows[0].id
    }
  } catch {
    if (!controller.signal.aborted) companiesFailed.value = true
  }
}
async function loadPlanningBudget() {
  const templateId = props.item?.id
  if (!initial || !client || !templateId || !canManageTemplates(permissions.value, roles.value)) return
  try {
    const parsed = await templatePlanningBudget(
      {
        session: initial,
        client,
        permissions: permissions.value,
        roles: roles.value,
        signal: controller.signal,
      },
      templateId,
    )
    if (controller.signal.aborted || !parsed || budgetEdited.value) return
    hadBudget.value = true
    draft.value.budget_amount = String(parsed.amount)
    draft.value.budget_currency = parsed.currency
    draft.value.budget_unit = parsed.rate_unit ?? 'fixed_total'
  } catch {
    // Planning budget pre-fill is best-effort and must not block template editing.
  }
}
watch(
  () => roles.value.join(','),
  () => {
    void loadCompanies()
    if (!hadBudget.value) void loadPlanningBudget()
  },
  { immediate: true },
)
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
onMounted(() => {
  if (props.item && draft.value.topic_ids.length > 0) {
    void loadTopics()
  }
})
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
      {
        session: initial,
        client,
        permissions: permissions.value,
        roles: roles.value,
        signal: controller.signal,
      },
      {
        ...draft.value,
        ...(hadBudget.value && budgetEdited.value && !draft.value.budget_amount.trim()
          ? { clear_budget: true }
          : {}),
      },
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
  <Dialog
    open
    class="w-[min(56rem,calc(100%-2rem))] max-h-[min(92dvh,56rem)]"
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
          <Alert v-if="failed" tone="destructive"
            >Themen konnten nicht geladen werden. Die Auswahl bleibt erhalten.</Alert
          >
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
        <div v-if="canPickOwner" class="grid gap-1.5">
          <label for="template-owner">Unternehmen (Eigentümer)</label>
          <Select id="template-owner" v-model="draft.owner" :required="!isStaff">
            <option v-if="isStaff" value="">Plattform (kein Unternehmen)</option>
            <option v-else value="" disabled>Unternehmen auswählen</option>
            <option v-for="company in companies" :key="company.id" :value="company.id">
              {{ company.name }}
            </option>
          </Select>
          <Alert v-if="companiesFailed" tone="destructive"> Unternehmen konnten nicht geladen werden. </Alert>
        </div>
        <fieldset class="grid gap-3 sm:grid-cols-3">
          <legend class="font-medium">Planungsbudget (Honorar)</legend>
          <label class="grid gap-1.5"
            >Betrag<Input
              v-model="draft.budget_amount"
              inputmode="decimal"
              :placeholder="hadBudget ? 'Leer lassen zum Entfernen' : 'Unverändert'"
              @update:model-value="budgetEdited = true"
          /></label>
          <label class="grid gap-1.5"
            >Währung<Select v-model="draft.budget_currency" @update:model-value="budgetEdited = true"
              ><option v-for="currency in budgetCurrencies" :key="currency" :value="currency">
                {{ currency }}
              </option></Select
            ></label
          >
          <label class="grid gap-1.5"
            >Abrechnung<Select v-model="draft.budget_unit" @update:model-value="budgetEdited = true"
              ><option v-for="unit in budgetUnits" :key="unit.value" :value="unit.value">
                {{ unit.label }}
              </option></Select
            ></label
          >
        </fieldset>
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
      <Alert v-if="failure" tone="destructive">{{ failure }}</Alert>
      <div class="flex flex-wrap gap-2">
        <Button type="submit" :disabled="busy || failure === unconfirmed">{{
          busy ? 'Wird gespeichert …' : 'Speichern'
        }}</Button>
        <Button variant="ghost" :disabled="busy" @click="emit('close')">Abbrechen</Button>
      </div>
    </form>
  </Dialog>
</template>
