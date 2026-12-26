<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import {
  readPresets,
  presetVenues,
  presetForm,
  presetRequest,
  writePreset,
  type Preset,
} from '~/lib/course-presets'
import type { CompanyContact } from '~/lib/company-directory'
import { modes, platforms, locationLabel } from '~/lib/course-delivery'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'
import { useCourseQuery } from '~/composables/useCourseQuery'
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ company: string; contacts: readonly CompanyContact[] }>()
const open = ref(false)
const { value, status, reload, save, busy, notice, warning } = useCourseQuery(
  () => (open.value ? props.company : ''),
  async (ctx) => {
    const [presets, venues] = await Promise.all([
      readPresets(ctx, props.company),
      presetVenues(ctx, props.company),
    ])
    return { presets, venues }
  },
  { cacheKey: 'course:presets-editor' },
)
const edit = ref<Preset | null>()
const form = ref(presetForm())
const invalid = ref(false)
const archive = ref(false)
const contactItems = computed<PortalSelectItem[]>(() => [
  selectItem('Kein Kontakt', ''),
  ...(form.value.contact && !props.contacts.some((c) => c.id === form.value.contact)
    ? [selectItem('Kontakt nicht geladen', form.value.contact, true)]
    : []),
  ...props.contacts.map((row) =>
    selectItem(row.name || row.email || 'Kontakt', row.id, Boolean(row.archived_at)),
  ),
])
const modeItems: PortalSelectItem[] = [
  selectItem('Keine Vorgabe', ''),
  ...Object.entries(modes).map(([id, label]) => selectItem(label, id)),
]
const venueItems = computed<PortalSelectItem[]>(() => [
  selectItem('Kein Standort', ''),
  ...(value.value?.venues ?? []).map((row) =>
    selectItem(locationLabel(row.details), row.id, Boolean(row.archived_at)),
  ),
])
const platformItems: PortalSelectItem[] = [
  selectItem('Keine Plattform', ''),
  ...Object.entries({ ...platforms, company: 'Firmenplattform' }).map(([id, label]) => selectItem(label, id)),
]
watch(value, () => {
  edit.value = undefined
  invalid.value = archive.value = false
})
function start(row?: Preset) {
  edit.value = row ?? null
  form.value = presetForm(row)
  invalid.value = archive.value = false
}
async function submit() {
  const row = edit.value ?? undefined
  if (!value.value || busy.value || warning.value || edit.value === undefined) return
  let payload
  try {
    if (
      !archive.value &&
      ((form.value.contact && !props.contacts.some((c) => c.id === form.value.contact && !c.archived_at)) ||
        (form.value.mode &&
          form.value.venue &&
          !value.value.venues.some((v) => v.id === form.value.venue && !v.archived_at)))
    )
      throw new Error('unavailable')
    payload =
      archive.value && row
        ? { name: row.name, config: row.config, archived: true }
        : presetRequest(form.value)
  } catch {
    invalid.value = true
    return
  }
  invalid.value = false
  await save(
    (ctx) => writePreset(ctx, props.company, row, payload),
    archive.value ? 'Vorgabe archiviert.' : 'Vorgabe gespeichert.',
  )
}
</script>
<template>
  <UButton color="neutral" variant="outline" @click="open = true">Firmenvorgaben für Kurse</UButton>
  <UModal
    :open="open"
    title="Firmenvorgaben"
    description="Vorgaben lassen sich bei der Kursplanung übernehmen. Bereits geplante Kurse behalten ihre Einstellungen."
    :ui="{
      content: 'max-h-[92dvh] w-[min(46rem,calc(100%-2rem))] max-w-none',
      body: 'min-h-0 flex-1 overflow-y-auto p-5',
    }"
    @update:open="open = $event"
  >
    <template #body>
      <div v-if="open" class="grid gap-3 text-sm">
        <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
        <AsyncState v-if="!value" :state="status" @retry="reload" />
        <template v-else-if="edit === undefined">
          <UButton color="primary" variant="solid" @click="start()">Vorgabe anlegen</UButton>
          <p v-if="!value.presets.length">Keine aktiven Vorgaben.</p>
          <article v-for="row in value.presets" :key="row.id" class="grid gap-2 rounded-lg border p-3">
            <h3 class="font-semibold wrap-anywhere">{{ row.name }}</h3>
            <p>
              {{
                [
                  row.config.time_zone,
                  row.config.delivery && modes[row.config.delivery.mode],
                  row.config.starts_at && row.config.starts_at + ' – ' + row.config.ends_at,
                ]
                  .filter(Boolean)
                  .join(' · ')
              }}
            </p>
            <UButton color="neutral" variant="outline" @click="start(row)">Bearbeiten</UButton>
          </article></template
        >
        <form v-else @submit.prevent="submit">
          <fieldset :disabled="busy || !!warning" class="grid min-w-0 gap-3">
            <p v-if="archive">„{{ edit?.name }}“ für neue Durchführungen archivieren?</p>
            <template v-else>
              <label class="grid gap-1"
                >Name<UInput
                  :model-value="form.name"
                  required
                  maxlength="120"
                  class="w-full"
                  @update:model-value="form.name = String($event ?? '')"
              /></label>
              <label class="grid gap-1"
                >Zeitzone<UInput
                  :model-value="form.zone"
                  placeholder="Europe/Berlin"
                  class="w-full"
                  @update:model-value="form.zone = String($event ?? '')"
              /></label>
              <div class="grid grid-cols-2 gap-2">
                <label class="grid gap-1"
                  >Beginn<UInput
                    type="time"
                    :model-value="form.start"
                    class="w-full"
                    @update:model-value="form.start = String($event ?? '')" /></label
                ><label class="grid gap-1"
                  >Ende<UInput
                    type="time"
                    :model-value="form.end"
                    class="w-full"
                    @update:model-value="form.end = String($event ?? '')"
                /></label>
              </div>
              <label class="grid gap-1"
                >Kontakt<USelect
                  :model-value="toSelectValue(form.contact)"
                  :items="contactItems"
                  value-key="value"
                  label-key="label"
                  class="w-full"
                  @update:model-value="form.contact = fromSelectValue($event)"
              /></label>
              <label class="grid gap-1"
                >Format<USelect
                  :model-value="toSelectValue(form.mode)"
                  :items="modeItems"
                  value-key="value"
                  label-key="label"
                  class="w-full"
                  @update:model-value="form.mode = fromSelectValue($event)"
              /></label>
              <template v-if="form.mode">
                <label class="grid gap-1"
                  >Standort<USelect
                    :model-value="toSelectValue(form.venue)"
                    :items="venueItems"
                    value-key="value"
                    label-key="label"
                    class="w-full"
                    @update:model-value="form.venue = fromSelectValue($event)"
                /></label>
                <label class="grid gap-1"
                  >Plattform<USelect
                    :model-value="toSelectValue(form.platform)"
                    :items="platformItems"
                    value-key="value"
                    label-key="label"
                    class="w-full"
                    @update:model-value="form.platform = fromSelectValue($event)"
                /></label>
                <label class="grid gap-1"
                  >Hinweise für Lehrkräfte<UTextarea
                    :model-value="form.instructions"
                    maxlength="2000"
                    class="w-full"
                    @update:model-value="form.instructions = String($event ?? '')"
                /></label>
              </template>
              <p v-if="invalid" class="text-danger" role="alert">
                Bitte Zeitzone, beide Uhrzeiten und verfügbare Kontakte und Standorte prüfen.
              </p>
            </template>
            <UButton type="submit" :color="archive ? 'error' : 'primary'" variant="solid">{{
              archive ? 'Archivierung bestätigen' : 'Vorgabe speichern'
            }}</UButton>
            <UButton
              v-if="edit && !archive"
              type="button"
              color="neutral"
              variant="outline"
              @click="archive = true"
              >Vorgabe archivieren</UButton
            >
            <UButton type="button" color="neutral" variant="ghost" @click="edit = undefined"
              >Abbrechen</UButton
            >
          </fieldset>
        </form>
      </div>
    </template>
  </UModal>
</template>
