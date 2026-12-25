<script setup lang="ts">
import { useToast } from '#imports'
import { computed } from 'vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useCourseReuse } from '~/composables/courses/useCourseReuse'
import { courseTitle, type CourseDetail } from '~/lib/course-library'
import { formatCopySessionRange, formatOfferReviewSummary } from '~/lib/course-reuse'
import { portalCardClass } from '~/lib/tones'

const props = defineProps<{
  course: CourseDetail
}>()

const open = defineModel<boolean>('open', { required: true })

const emit = defineEmits<{
  created: [courseRunId: string]
}>()

const portal = usePortal()
const { session, permissions } = usePortalAuth()
const toast = useToast()

const reuse = useCourseReuse({
  course: computed(() => props.course),
  open: computed(() => open.value),
  createContext(signal) {
    if (!portal || !session.value) return undefined
    return { client: portal, session: session.value, signal, permissions: permissions.value }
  },
  onCreated(courseRunId) {
    toast.add({
      title: 'Kursentwurf erstellt',
      description: 'Die Kurskopie wurde als Entwurf gespeichert.',
      color: 'success',
    })
    open.value = false
    emit('created', courseRunId)
  },
})

const descriptionText = computed(() =>
  [courseTitle(props.course), props.course.organisations?.name].filter(Boolean).join(' · '),
)
</script>

<template>
  <UModal
    v-model:open="open"
    title="Kurskopie erstellen"
    :description="descriptionText"
    :ui="{
      content: 'max-h-[92dvh] w-[min(46rem,calc(100%-2rem))] max-w-none',
      body: 'min-h-0 flex-1 overflow-y-auto p-5',
      footer: 'flex flex-wrap items-center justify-end gap-2 border-t border-hairline px-5 py-3.5',
    }"
  >
    <template #body>
      <div class="grid min-w-0 gap-4 text-sm">
        <UAlert
          color="info"
          variant="subtle"
          icon="i-lucide-info"
          description="Der neue Kurs bleibt ein Entwurf. Meeting-Links, Zugangsdaten und bisherige Nachweise werden nicht übernommen."
        />
        <UAlert
          v-if="!reuse.online.value"
          color="warning"
          variant="subtle"
          role="status"
          icon="i-lucide-wifi-off"
          description="Kurskopien können nur mit aktiver Internetverbindung geprüft und erstellt werden."
        />

        <div class="grid gap-3 sm:grid-cols-2">
          <UFormField label="Kursinhalt und Vorlage" class="min-w-0">
            <USelect
              :model-value="reuse.options.value.template"
              :items="reuse.templateModeItems.value"
              value-key="value"
              label-key="label"
              :disabled="reuse.pending.value"
              class="w-full"
              @update:model-value="reuse.setTemplateMode"
            />
          </UFormField>
          <UFormField
            v-if="reuse.options.value.template !== 'reuse'"
            label="Name der neuen Vorlage"
            required
            class="min-w-0"
          >
            <UInput
              :model-value="reuse.options.value.title"
              maxlength="200"
              :disabled="reuse.pending.value"
              class="w-full"
              @update:model-value="reuse.updateOptions({ title: String($event ?? '') })"
            />
          </UFormField>
        </div>

        <div class="grid gap-3 sm:grid-cols-2">
          <UFormField label="Terminplan" class="min-w-0">
            <USelect
              :model-value="reuse.options.value.schedule"
              :items="reuse.scheduleModeItems.value"
              value-key="value"
              label-key="label"
              :disabled="reuse.pending.value"
              class="w-full"
              @update:model-value="reuse.setScheduleMode"
            />
          </UFormField>
          <UFormField
            v-if="reuse.options.value.schedule === 'shift'"
            label="Neuer erster Unterrichtstag"
            required
            class="min-w-0"
          >
            <UInput
              :model-value="reuse.options.value.first_day"
              type="date"
              :min="reuse.minFirstDay.value"
              :disabled="reuse.pending.value"
              class="w-full"
              @update:model-value="reuse.updateOptions({ first_day: String($event ?? '') })"
            />
          </UFormField>
        </div>

        <div class="grid gap-2.5 rounded-xl border border-hairline bg-surface-muted/40 p-4">
          <p class="text-xs font-semibold text-muted">Optionen für die Übernahme</p>
          <UCheckbox
            :model-value="reuse.options.value.delivery"
            label="Durchführungsform je Termin und Meeting-Plattform"
            :disabled="reuse.pending.value"
            @update:model-value="reuse.updateOptions({ delivery: $event === true })"
          />
          <UCheckbox
            :model-value="reuse.options.value.venue"
            label="Strukturierte Orte dieses Unternehmens"
            :disabled="reuse.pending.value || !reuse.options.value.delivery || !reuse.hasOrganisation.value"
            @update:model-value="reuse.updateOptions({ venue: $event === true })"
          />
          <UCheckbox
            :model-value="reuse.options.value.preparation"
            label="Vorbereitungsaufgaben als offen übernehmen"
            :disabled="reuse.pending.value"
            @update:model-value="reuse.updateOptions({ preparation: $event === true })"
          />
          <UCheckbox
            :model-value="reuse.options.value.contact"
            label="Aktive Kontaktperson dieses Unternehmens"
            :disabled="reuse.pending.value || !reuse.hasOrganisation.value"
            @update:model-value="reuse.updateOptions({ contact: $event === true })"
          />
          <UCheckbox
            :model-value="reuse.options.value.materials"
            label="Eigene zur Wiederverwendung freigegebene Kursmaterialien"
            :disabled="reuse.pending.value || !reuse.hasOrganisation.value"
            @update:model-value="reuse.updateOptions({ materials: $event === true })"
          />
        </div>

        <UAlert
          v-if="reuse.offersError.value"
          color="error"
          variant="subtle"
          role="alert"
          description="Vergütungsvorlagen für diesen Kurs konnten nicht geladen werden."
        />

        <div v-if="reuse.offers.value.length && reuse.options.value.schedule !== 'none'" class="grid gap-3">
          <UFormField
            label="Vergütung aus einem bestehenden Angebot als Entwurf übernehmen"
            description="Das Angebot übernimmt den Preis und die allgemeinen Vergütungsregeln. Konditionen und individuelle Terminbeträge werden neu geprüft."
          >
            <USelect
              :model-value="reuse.selectedOfferValue.value"
              :items="reuse.offerSelectItems.value"
              value-key="value"
              label-key="label"
              :disabled="reuse.pending.value"
              class="w-full"
              @update:model-value="reuse.setOfferId"
            />
          </UFormField>
          <UCheckbox
            v-if="reuse.options.value.offer_id"
            :model-value="reuse.options.value.offer_requirements"
            label="Qualifikationen, Sprachen und Nachweisanforderungen übernehmen"
            :disabled="reuse.pending.value"
            @update:model-value="reuse.updateOptions({ offer_requirements: $event === true })"
          />
        </div>

        <UAlert
          v-if="reuse.errorMessage.value"
          color="error"
          variant="subtle"
          role="alert"
          :description="reuse.errorMessage.value"
        />

        <UCard
          v-if="reuse.preview.value"
          :class="[portalCardClass({ accent: 'blue' }), 'min-w-0']"
          :ui="{ body: 'grid gap-3 p-4' }"
        >
          <div class="flex flex-wrap items-center justify-between gap-2">
            <h3 class="font-display text-sm font-semibold text-default">{{ reuse.preview.value.title }}</h3>
            <UBadge color="neutral" variant="outline">{{ reuse.preview.value.time_zone }}</UBadge>
          </div>
          <div v-if="reuse.preview.value.sessions.length" class="grid gap-1.5">
            <p class="text-xs font-medium text-muted">Vorgesehene Termine</p>
            <ul
              class="grid max-h-52 gap-1 overflow-y-auto rounded-lg border border-hairline bg-default p-2.5 text-xs tabular-nums"
            >
              <li v-for="slot in reuse.preview.value.sessions" :key="slot.starts_at">
                {{ formatCopySessionRange(slot, reuse.preview.value.time_zone) }}
              </li>
            </ul>
          </div>
          <p v-else class="text-xs text-muted">Der Entwurf erhält keine Termine.</p>
          <ul class="grid gap-1 text-xs text-default">
            <li v-if="reuse.options.value.preparation">
              {{ reuse.preview.value.preparation_count }} Vorbereitungsaufgaben
            </li>
            <li v-if="reuse.options.value.materials">
              {{ reuse.preview.value.material_count }} wiederverwendbare Materialien
            </li>
            <li v-if="reuse.preview.value.contact">Kontaktperson wird übernommen.</li>
            <li v-if="reuse.preview.value.offer">
              {{ formatOfferReviewSummary(reuse.preview.value.offer) }}
            </li>
            <li v-if="reuse.preview.value.structured_delivery">Durchführungsdaten werden übernommen.</li>
          </ul>
        </UCard>
      </div>
    </template>

    <template #footer>
      <UButton color="neutral" variant="ghost" :disabled="reuse.pending.value" @click="open = false">
        Abbrechen
      </UButton>
      <UButton
        color="neutral"
        variant="outline"
        icon="i-lucide-search-check"
        :loading="reuse.pending.value && !reuse.committing.value"
        :disabled="!reuse.canPreview.value"
        @click="void reuse.runPreview()"
      >
        Kurskopie prüfen
      </UButton>
      <UButton
        color="primary"
        variant="solid"
        icon="i-lucide-copy-plus"
        :loading="reuse.committing.value"
        :disabled="!reuse.online.value || reuse.pending.value || !reuse.preview.value"
        @click="void reuse.runCommit()"
      >
        Kursentwurf erstellen
      </UButton>
    </template>
  </UModal>
</template>
