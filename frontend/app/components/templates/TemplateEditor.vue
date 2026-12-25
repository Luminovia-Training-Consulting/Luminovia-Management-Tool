<script setup lang="ts">
import { computed, onMounted, onScopeDispose, ref, shallowRef, watch } from 'vue'
import ProfileTopicPicker from '~/components/molecules/ProfileTopicPicker.vue'
import { useDirtyGuard } from '~/composables/useDirtyGuard'
import { readTopics, type ProfileTopic } from '~/lib/profile'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import { membershipCompanies, type ContractCompany } from '~/lib/company-contracts'
import { companyLimit } from '~/lib/company-directory'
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
type DraftBaseline = ReturnType<typeof templateDraft>
function cloneBaseline(source: DraftBaseline): DraftBaseline {
  return { ...source, topic_ids: [...source.topic_ids] }
}
const baseline = shallowRef<DraftBaseline>(cloneBaseline(draft.value))
const isDirty = computed(() => {
  const cur = draft.value
  const base = baseline.value
  if (
    cur.title !== base.title ||
    cur.description !== base.description ||
    cur.syllabus !== base.syllabus ||
    cur.prerequisites !== base.prerequisites ||
    cur.exam_required !== base.exam_required ||
    cur.archived !== base.archived ||
    cur.owner !== base.owner ||
    cur.budget_amount !== base.budget_amount ||
    cur.budget_currency !== base.budget_currency ||
    cur.budget_unit !== base.budget_unit ||
    cur.topic_ids.length !== base.topic_ids.length
  ) {
    return true
  }
  return cur.topic_ids.some((id, idx) => id !== base.topic_ids[idx])
})
useDirtyGuard(isDirty)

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
      baseline.value = { ...baseline.value, owner: rows[0].id }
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
    const amount = String(parsed.amount)
    const currency = parsed.currency
    const unit = parsed.rate_unit ?? 'fixed_total'
    draft.value.budget_amount = amount
    draft.value.budget_currency = currency
    draft.value.budget_unit = unit
    baseline.value = {
      ...baseline.value,
      budget_amount: amount,
      budget_currency: currency,
      budget_unit: unit,
    }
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
const ownerItems = computed(() => [
  isStaff.value
    ? selectItem('Plattform (kein Unternehmen)', '')
    : selectItem('Unternehmen auswählen', '', true),
  ...companies.value.map((company) => selectItem(company.name, company.id)),
])
const budgetCurrencyItems = budgetCurrencies.map((currency) => selectItem(currency, currency))
const budgetUnitItems = budgetUnits.map((unit) => selectItem(unit.label, unit.value))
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
function unlockForRetry() {
  failure.value = ''
}
function resetAndReload() {
  failure.value = ''
  const next = templateDraft(props.item)
  draft.value = next
  baseline.value = cloneBaseline(next)
  budgetEdited.value = false
  hadBudget.value = false
  void loadCompanies()
  void loadPlanningBudget()
  if (props.item && draft.value.topic_ids.length > 0 && !topics.value) {
    void loadTopics()
  }
}
function requestClose() {
  if (busy.value) return
  if (
    isDirty.value &&
    typeof window !== 'undefined' &&
    typeof window.confirm === 'function' &&
    !window.confirm('Es gibt ungespeicherte Änderungen. Möchten Sie das Fenster wirklich schließen?')
  ) {
    return
  }
  emit('close')
}
watch(
  () => props.item?.id,
  () => {
    failure.value = ''
    const next = templateDraft(props.item)
    draft.value = next
    baseline.value = cloneBaseline(next)
    budgetEdited.value = false
    hadBudget.value = false
  },
)
async function submit() {
  if (!initial || !client || busy.value || failure.value === unconfirmed) return
  // Custom USelect triggers ignore native :required validation on submit.
  if (canPickOwner.value && !isStaff.value && !draft.value.owner.trim()) {
    failure.value = 'Bitte ein Unternehmen als Eigentümer auswählen.'
    return
  }
  if (
    draft.value.budget_amount.trim() &&
    (!budgetCurrencies.includes(draft.value.budget_currency as (typeof budgetCurrencies)[number]) ||
      !budgetUnits.some((unit) => unit.value === draft.value.budget_unit))
  ) {
    failure.value = 'Bitte Währung und Abrechnungsart für das Planungsbudget auswählen.'
    return
  }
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
    if (!controller.signal.aborted) {
      baseline.value = cloneBaseline(draft.value)
      emit('saved', id)
    }
  } catch (error) {
    failure.value = planningFailure(error)
  } finally {
    busy.value = false
  }
}
</script>
<template>
  <UModal
    open
    :dismissible="!busy"
    :close="!busy"
    :title="item ? 'Vorlage bearbeiten' : 'Vorlage anlegen'"
    description="Die Vorlage enthält die Inhalte für künftige Durchführungen."
    :ui="{ content: 'w-[min(56rem,calc(100%-2rem))] max-w-none max-h-[min(92dvh,56rem)]' }"
    @update:open="!$event && requestClose()"
  >
    <template #body>
      <form class="grid gap-4 text-sm" @submit.prevent="submit">
        <fieldset :disabled="busy || failure === unconfirmed" class="grid gap-4">
          <label class="grid gap-1.5"
            >Titel<UInput
              :model-value="draft.title"
              maxlength="200"
              required
              class="w-full"
              @update:model-value="draft.title = String($event ?? '')"
          /></label>
          <label class="grid gap-1.5"
            >Beschreibung<UTextarea
              :model-value="draft.description"
              maxlength="12000"
              class="w-full"
              @update:model-value="draft.description = String($event ?? '')"
          /></label>
          <label class="grid gap-1.5"
            >Voraussetzungen<UTextarea
              :model-value="draft.prerequisites"
              maxlength="8000"
              class="w-full"
              @update:model-value="draft.prerequisites = String($event ?? '')"
          /></label>
          <label class="grid gap-1.5"
            >Lerninhalte<UTextarea
              :model-value="draft.syllabus"
              maxlength="30000"
              :rows="5"
              class="w-full"
              @update:model-value="draft.syllabus = String($event ?? '')"
          /></label>
          <div class="grid gap-2">
            <h3 class="font-medium">Themen · {{ draft.topic_ids.length }} von 50</h3>
            <UAlert
              v-if="failed"
              color="error"
              variant="subtle"
              role="alert"
              title="Themen konnten nicht geladen werden. Die Auswahl bleibt erhalten."
            />
            <UButton
              v-if="!topics"
              type="button"
              color="neutral"
              variant="outline"
              :disabled="loading"
              @click="loadTopics"
              >{{ loading ? 'Themen werden geladen …' : 'Themen auswählen' }}</UButton
            >
            <template v-else>
              <ul class="divide-y">
                <li
                  v-for="id in draft.topic_ids"
                  :key="id"
                  class="flex items-center justify-between gap-2 py-2"
                >
                  <span class="wrap-anywhere">{{ names.get(id) || 'Thema nicht verfügbar' }}</span>
                  <UButton
                    type="button"
                    size="sm"
                    color="neutral"
                    variant="ghost"
                    :aria-label="(names.get(id) || 'Thema') + ' entfernen'"
                    @click="draft.topic_ids = draft.topic_ids.filter((key) => key !== id)"
                    >Entfernen</UButton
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
            <USelect
              id="template-owner"
              :model-value="toSelectValue(draft.owner)"
              :items="ownerItems"
              value-key="value"
              label-key="label"
              :required="!isStaff"
              :aria-invalid="canPickOwner && !isStaff && !draft.owner.trim() && Boolean(failure)"
              class="w-full"
              @update:model-value="draft.owner = fromSelectValue($event)"
            />
            <UAlert
              v-if="companiesFailed"
              color="error"
              variant="subtle"
              role="alert"
              title="Unternehmen konnten nicht geladen werden."
            />
          </div>
          <fieldset class="grid gap-3 sm:grid-cols-3">
            <legend class="font-medium">Planungsbudget (Honorar)</legend>
            <label class="grid gap-1.5"
              >Betrag<UInput
                :model-value="draft.budget_amount"
                inputmode="decimal"
                :placeholder="hadBudget ? 'Leer lassen zum Entfernen' : 'Unverändert'"
                class="w-full"
                @update:model-value="
                  draft.budget_amount = String($event ?? '');
                  budgetEdited = true
                "
            /></label>
            <label class="grid gap-1.5"
              >Währung<USelect
                :model-value="draft.budget_currency"
                :items="budgetCurrencyItems"
                value-key="value"
                label-key="label"
                class="w-full"
                @update:model-value="
                  draft.budget_currency = String($event ?? 'EUR');
                  budgetEdited = true
                "
            /></label>
            <label class="grid gap-1.5"
              >Abrechnung<USelect
                :model-value="draft.budget_unit"
                :items="budgetUnitItems"
                value-key="value"
                label-key="label"
                class="w-full"
                @update:model-value="
                  draft.budget_unit = String($event ?? 'fixed_total');
                  budgetEdited = true
                "
            /></label>
          </fieldset>
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            :aria-pressed="draft.exam_required"
            @click="draft.exam_required = !draft.exam_required"
            >{{ draft.exam_required ? 'Mit Prüfung' : 'Ohne Prüfung' }}</UButton
          >
          <UButton
            v-if="item"
            type="button"
            color="neutral"
            variant="outline"
            :aria-pressed="draft.archived"
            @click="draft.archived = !draft.archived"
            >{{ draft.archived ? 'Archiviert · Reaktivieren' : 'Aktiv · Archivieren' }}</UButton
          >
        </fieldset>
        <UAlert v-if="failure" color="error" variant="subtle" role="alert" :title="failure" />
        <div class="flex flex-wrap gap-2">
          <UButton
            type="submit"
            color="primary"
            variant="solid"
            :disabled="busy || failure === unconfirmed"
            >{{ busy ? 'Wird gespeichert …' : 'Speichern' }}</UButton
          >
          <template v-if="failure === unconfirmed">
            <UButton type="button" color="neutral" variant="outline" :disabled="busy" @click="unlockForRetry">
              Entsperren &amp; erneut versuchen
            </UButton>
            <UButton type="button" color="neutral" variant="outline" :disabled="busy" @click="resetAndReload">
              Zurücksetzen &amp; neu laden
            </UButton>
          </template>
          <UButton type="button" color="neutral" variant="ghost" :disabled="busy" @click="requestClose"
            >Abbrechen</UButton
          >
        </div>
      </form>
    </template>
  </UModal>
</template>
