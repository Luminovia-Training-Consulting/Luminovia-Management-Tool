<script setup lang="ts">
import { computed, defineAsyncComponent, onMounted, shallowRef } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CompanyParticipantInviteForm from '~/components/molecules/CompanyParticipantInviteForm.vue'
import CompanyParticipantRow from '~/components/organisms/CompanyParticipantRow.vue'
import CompanyParticipantsBulkModals from '~/components/organisms/CompanyParticipantsBulkModals.vue'
import { useCompanyParticipants } from '~/composables/company/useCompanyParticipants'
import { useInstallation } from '~/composables/useInstallation'
import type { ActiveCompany, CompanyContext } from '~/lib/company-directory'
import type { ManagedParticipant } from '~/lib/company-participants'
import { fromSelectValue, toSelectValue } from '~/lib/select-items'

const CompanyParticipantDetailDrawer = defineAsyncComponent(
  () => import('~/components/templates/CompanyParticipantDetailDrawer.vue'),
)

const props = withDefaults(
  defineProps<{ ctx: CompanyContext; company: ActiveCompany; autoLoad?: boolean; embedded?: boolean }>(),
  { autoLoad: false, embedded: false },
)

const { capabilities } = useInstallation()
const lmsEnabled = computed(() => Boolean(capabilities.value?.lms))

const {
  rows,
  classes,
  courseBuckets,
  selectedIds,
  bulkClassId,
  bulkCoursesOpen,
  bulkCourseSearch,
  bulkCourses,
  bulkCoursesMore,
  bulkCoursesLoading,
  bulkSelectedRuns,
  confirmBulkRemove,
  open,
  failed,
  search,
  classFilter,
  sortBy,
  limit,
  busy,
  notice,
  actionError,
  visible,
  classFilterItems,
  sortItems,
  bulkClassItems,
  exportParticipantsCsv,
  exportParticipantsJson,
  toggleSelect,
  selectAllVisible,
  clearSelection,
  close,
  load,
  invite,
  updateClass,
  applyBulkClass,
  loadBulkCourses,
  openBulkCourses,
  toggleBulkCourse,
  applyBulkCourses,
  applyBulkRemove,
  updateReference,
  loadCourses,
  assignCourses,
  removePerson,
  onClassFilterChange,
  onSortChange,
} = useCompanyParticipants(props)

onMounted(() => {
  if (props.autoLoad) void load()
})

const detailUserId = shallowRef<string>()
const detailOpen = computed({
  get: () => Boolean(detailUserId.value && rows.value?.some((row) => row.user_id === detailUserId.value)),
  set: (next: boolean) => {
    if (!next) detailUserId.value = undefined
  },
})
const detailParticipant = computed<ManagedParticipant | undefined>(() =>
  detailUserId.value ? rows.value?.find((row) => row.user_id === detailUserId.value) : undefined,
)
function closeRoster() {
  detailUserId.value = undefined
  close()
}
</script>

<template>
  <section class="grid min-w-0 gap-4 text-sm" :class="embedded ? '' : 'border-t border-hairline pt-4'">
    <div class="flex flex-wrap items-center gap-2">
      <UButton
        v-if="!autoLoad"
        color="neutral"
        variant="outline"
        class="justify-self-start"
        :aria-expanded="open"
        @click="open ? closeRoster() : load()"
      >
        {{ open ? 'Teilnehmende ausblenden' : 'Teilnehmende anzeigen' }}
      </UButton>
      <UButton
        v-else-if="open"
        color="neutral"
        variant="outline"
        size="sm"
        class="justify-self-start"
        :disabled="busy"
        @click="load()"
      >
        Liste aktualisieren
      </UButton>
      <UButton
        v-if="open && visible.length"
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-download"
        class="rounded-full"
        :disabled="busy"
        @click="exportParticipantsCsv"
      >
        CSV exportieren{{ selectedIds.length ? ` (${selectedIds.length})` : '' }}
      </UButton>
      <UButton
        v-if="open && visible.length"
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-download"
        class="rounded-full"
        :disabled="busy"
        @click="exportParticipantsJson"
      >
        JSON exportieren{{ selectedIds.length ? ` (${selectedIds.length})` : '' }}
      </UButton>
    </div>

    <template v-if="open">
      <AsyncState v-if="failed" :state="failed" @retry="load()" />
      <AsyncState v-else-if="!rows" state="loading" />
      <template v-else>
        <UAlert v-if="notice" color="success" variant="subtle" role="status" :description="notice" />
        <UAlert v-if="actionError" color="error" variant="subtle" role="alert" :description="actionError" />

        <CompanyParticipantInviteForm :busy="busy" @invite="invite" />

        <div class="flex flex-wrap items-center gap-2">
          <SearchField
            v-model="search"
            class="w-full sm:min-w-48 sm:flex-1"
            label="Teilnehmende suchen"
            placeholder="Name, ID oder Klasse"
            @update:model-value="limit = 25"
          />
          <USelect
            v-if="classes.length"
            :model-value="toSelectValue(classFilter)"
            :items="classFilterItems"
            class="w-full sm:w-44"
            aria-label="Nach Klasse filtern"
            :disabled="busy"
            @update:model-value="onClassFilterChange"
          />
          <USelect
            :model-value="sortBy"
            :items="sortItems"
            class="w-full sm:w-44"
            aria-label="Teilnehmende sortieren"
            :disabled="busy"
            @update:model-value="onSortChange"
          />
        </div>
        <p role="status" class="text-xs text-muted">{{ visible.length }} von {{ rows.length }} Personen</p>

        <div
          v-if="visible.length"
          class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 p-2.5 text-xs"
          role="region"
          aria-label="Sammelaktionen für Teilnehmende"
        >
          <span class="font-medium tabular-nums">{{ selectedIds.length }} ausgewählt</span>
          <UButton
            size="sm"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy || selectedIds.length === visible.length"
            @click="selectAllVisible"
          >
            Alle auswählen
          </UButton>
          <UButton
            v-if="selectedIds.length"
            size="sm"
            color="neutral"
            variant="ghost"
            class="rounded-full"
            :disabled="busy"
            @click="clearSelection"
          >
            Auswahl aufheben
          </UButton>
          <template v-if="selectedIds.length">
            <div class="flex flex-wrap items-center gap-1.5">
              <USelect
                :model-value="toSelectValue(bulkClassId)"
                :items="bulkClassItems"
                class="w-full sm:w-40"
                aria-label="Klasse für Auswahl"
                :disabled="busy"
                @update:model-value="bulkClassId = fromSelectValue($event)"
              />
              <UButton
                size="sm"
                color="neutral"
                variant="outline"
                class="rounded-full"
                :disabled="busy"
                @click="applyBulkClass"
              >
                Klasse setzen
              </UButton>
            </div>
            <UButton
              v-if="lmsEnabled"
              size="sm"
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="busy"
              @click="openBulkCourses"
            >
              Kurse zuweisen
            </UButton>
            <UButton
              size="sm"
              color="error"
              variant="solid"
              class="rounded-full"
              :disabled="busy"
              @click="confirmBulkRemove = true"
            >
              Entfernen
            </UButton>
          </template>
        </div>

        <AsyncState
          v-if="!rows.length"
          state="empty"
          message="Noch keine Teilnehmenden mit diesem Unternehmen verknüpft."
        />
        <AsyncState
          v-else-if="!visible.length"
          state="empty"
          message="Keine passenden Teilnehmenden für diese Suche."
        />
        <div v-else class="divide-y" role="list">
          <div
            v-for="person in visible.slice(0, limit)"
            :key="person.user_id"
            role="listitem"
            class="flex min-w-0 items-start gap-2"
          >
            <UCheckbox
              class="mt-3 shrink-0"
              :model-value="selectedIds.includes(person.user_id)"
              :disabled="busy"
              :aria-label="person.display_name + ' auswählen'"
              @update:model-value="toggleSelect(person.user_id, $event === true)"
            />
            <CompanyParticipantRow
              class="min-w-0 flex-1"
              :participant="person"
              :classes="classes"
              :busy="busy"
              :lms-enabled="lmsEnabled"
              :courses="courseBuckets[person.user_id]?.items"
              :courses-loading="Boolean(courseBuckets[person.user_id]?.loading)"
              :courses-has-more="Boolean(courseBuckets[person.user_id]?.hasMore)"
              @set-class="updateClass(person, $event)"
              @set-reference="updateReference(person, $event)"
              @load-courses="(q, append) => loadCourses(person.user_id, q, append)"
              @assign-courses="assignCourses(person, $event)"
              @remove="removePerson(person)"
            />
            <UButton
              type="button"
              size="sm"
              square
              color="neutral"
              variant="ghost"
              icon="i-lucide-panel-right-open"
              class="mt-3 shrink-0 rounded-full"
              :aria-label="`${person.display_name}: Details öffnen`"
              :disabled="busy"
              @click="detailUserId = person.user_id"
            />
          </div>
        </div>
        <InfiniteSentinel v-if="limit < visible.length" @visible="limit += 25" />
      </template>
    </template>

    <CompanyParticipantDetailDrawer
      v-if="detailOpen"
      v-model:open="detailOpen"
      :ctx="ctx"
      :company="company"
      :participant="detailParticipant"
      :classes="classes"
      :lms-enabled="lmsEnabled"
      @updated="load(true)"
    />

    <CompanyParticipantsBulkModals
      v-model:bulk-course-search="bulkCourseSearch"
      :company-name="company.name"
      :selected-count="selectedIds.length"
      :busy="busy"
      :bulk-courses-open="bulkCoursesOpen"
      :bulk-courses="bulkCourses"
      :bulk-courses-more="bulkCoursesMore"
      :bulk-courses-loading="bulkCoursesLoading"
      :bulk-selected-runs="bulkSelectedRuns"
      :confirm-bulk-remove="confirmBulkRemove"
      @update:bulk-courses-open="bulkCoursesOpen = $event"
      @update:confirm-bulk-remove="confirmBulkRemove = $event"
      @search-courses="loadBulkCourses"
      @toggle-course="toggleBulkCourse"
      @apply-courses="applyBulkCourses"
      @apply-remove="applyBulkRemove"
    />
  </section>
</template>
