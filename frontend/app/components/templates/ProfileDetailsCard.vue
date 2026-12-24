<script setup lang="ts">
import { RotateCcw, Save } from 'lucide-vue-next'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Input from '~/components/ui/Input.vue'
import Textarea from '~/components/ui/Textarea.vue'
import { useToast } from '~/composables/useToast'
import { readOwnProfileDetails, saveOwnProfileDetails, type ProfileDetails } from '~/lib/profile'
import type { RequestContext } from '~/lib/scoped-rpc'

const props = withDefaults(
  defineProps<{
    ctx: RequestContext
    showTeachingExperience?: boolean
  }>(),
  { showTeachingExperience: true },
)
const toast = useToast()

const details = shallowRef<ProfileDetails>()
const country = ref('')
const languagesText = ref('')
const labelsText = ref('')
const experience = ref('')
const loading = ref(true)
const loadFailed = ref(false)
const saving = ref(false)
const notice = ref('')
const error = ref('')
let controller: AbortController | undefined

function parseList(value: string) {
  return value
    .split(',')
    .map((entry) => entry.trim())
    .filter(Boolean)
}

function formatTeachingMinutes(minutes: number) {
  const hours = Math.floor(minutes / 60)
  const rest = minutes % 60
  if (hours <= 0) return `${minutes} Min.`
  return rest > 0 ? `${minutes} Min. (${hours} Std. ${rest} Min.)` : `${minutes} Min. (${hours} Std.)`
}

const parsedLabelsCount = computed(() => parseList(labelsText.value).length)

const dirty = computed(() => {
  if (!details.value) return false
  return (
    country.value.trim() !== details.value.country ||
    experience.value !== details.value.teaching_experience ||
    parseList(languagesText.value).join('|') !== details.value.languages.join('|') ||
    parseList(labelsText.value).join('|') !== details.value.labels.join('|')
  )
})

function clearMessages() {
  notice.value = ''
  error.value = ''
}

function resetDraft() {
  if (!details.value) return
  country.value = details.value.country
  languagesText.value = details.value.languages.join(', ')
  labelsText.value = details.value.labels.join(', ')
  experience.value = details.value.teaching_experience
  clearMessages()
}

async function load() {
  controller?.abort()
  controller = new AbortController()
  const signal = AbortSignal.any([controller.signal, props.ctx.signal])
  loading.value = true
  loadFailed.value = false
  clearMessages()
  try {
    const loaded = await readOwnProfileDetails(props.ctx.client, props.ctx.session, signal)
    if (signal.aborted) return
    details.value = loaded
    country.value = loaded.country
    languagesText.value = loaded.languages.join(', ')
    labelsText.value = loaded.labels.join(', ')
    experience.value = loaded.teaching_experience
  } catch {
    if (!signal.aborted) loadFailed.value = true
  } finally {
    if (!signal.aborted) loading.value = false
  }
}

async function save() {
  if (!details.value || saving.value) return
  controller?.abort()
  controller = new AbortController()
  const signal = AbortSignal.any([controller.signal, props.ctx.signal])
  saving.value = true
  clearMessages()
  try {
    const languages = parseList(languagesText.value)
    const labels = parseList(labelsText.value)
    await saveOwnProfileDetails(
      props.ctx.client,
      props.ctx.session,
      {
        country: country.value,
        teaching_experience: experience.value,
        languages,
        labels,
      },
      signal,
    )
    if (signal.aborted) return
    const refreshed = await readOwnProfileDetails(props.ctx.client, props.ctx.session, signal)
    if (signal.aborted) return
    details.value = refreshed
    country.value = refreshed.country
    languagesText.value = refreshed.languages.join(', ')
    labelsText.value = refreshed.labels.join(', ')
    experience.value = refreshed.teaching_experience
    notice.value = 'Weitere Angaben gespeichert.'
    toast.success('Weitere Angaben gespeichert.')
  } catch (reason) {
    if (signal.aborted) return
    const message =
      reason instanceof Error && reason.message === 'profile_details_invalid'
        ? 'Bitte prüfe Land (max. 100 Zeichen), Sprachen (max. 15 Einträge à 50 Zeichen), Schwerpunkte (max. 20 Einträge à 40 Zeichen) und Lehrerfahrung (max. 4000 Zeichen).'
        : 'Angaben konnten nicht gespeichert werden. Bitte versuche es erneut.'
    error.value = message
    toast.danger(message)
  } finally {
    if (!signal.aborted) saving.value = false
  }
}

watch(
  () => props.ctx.session.user.id,
  () => void load(),
  { immediate: true, flush: 'sync' },
)
onScopeDispose(() => controller?.abort())
</script>

<template>
  <Card accent="sky" class="min-w-0 rounded-2xl">
    <AsyncState v-if="loading" state="loading" />
    <AsyncState v-else-if="loadFailed" state="unavailable" @retry="load" />
    <form
      v-else-if="details"
      class="grid gap-4"
      :aria-busy="saving"
      @submit.prevent="save"
      @input="clearMessages"
    >
      <header class="flex flex-wrap items-baseline justify-between gap-2">
        <h2 class="text-lg font-semibold">Weitere Angaben</h2>
        <p
          v-if="showTeachingExperience && details.teaching_minutes !== null"
          class="text-sm text-muted-foreground tabular-nums"
        >
          Unterrichtszeit:
          <strong class="font-medium text-foreground">{{
            formatTeachingMinutes(details.teaching_minutes)
          }}</strong>
        </p>
      </header>
      <div class="grid gap-4 sm:grid-cols-2">
        <div class="space-y-2">
          <label class="text-sm font-medium" for="profile-country">Land</label>
          <Input
            id="profile-country"
            v-model="country"
            autocomplete="country-name"
            maxlength="100"
            :disabled="saving"
          />
        </div>
        <div class="space-y-2">
          <label class="text-sm font-medium" for="profile-languages">Sprachen (kommagetrennt)</label>
          <Input
            id="profile-languages"
            v-model="languagesText"
            placeholder="Deutsch, Englisch"
            :disabled="saving"
          />
        </div>
      </div>
      <div class="space-y-2">
        <label class="text-sm font-medium" for="profile-labels">
          Schwerpunkte / Schlagwörter (kommagetrennt)
        </label>
        <Input
          id="profile-labels"
          v-model="labelsText"
          placeholder="Kommunikation, Führung, Excel"
          :disabled="saving"
          aria-describedby="labels-count"
        />
        <p
          id="labels-count"
          class="text-right text-xs tabular-nums"
          :class="parsedLabelsCount > 20 ? 'text-destructive' : 'text-muted-foreground'"
        >
          {{ parsedLabelsCount }} / 20
        </p>
      </div>
      <div v-if="showTeachingExperience" class="space-y-2">
        <label class="text-sm font-medium" for="profile-teaching-experience">Lehrerfahrung</label>
        <Textarea
          id="profile-teaching-experience"
          v-model="experience"
          maxlength="4000"
          rows="4"
          :disabled="saving"
          aria-describedby="experience-count"
        />
        <p id="experience-count" class="text-right text-xs text-muted-foreground tabular-nums">
          {{ experience.length }} / 4000
        </p>
      </div>
      <Alert v-if="notice" tone="success">{{ notice }}</Alert>
      <Alert v-if="error" tone="destructive">{{ error }}</Alert>
      <div class="flex flex-wrap gap-3">
        <Button type="submit" :disabled="saving || !dirty || parsedLabelsCount > 20">
          <Save aria-hidden="true" />{{ saving ? 'Wird gespeichert …' : 'Weitere Angaben speichern' }}
        </Button>
        <Button v-if="dirty" type="button" variant="outline" :disabled="saving" @click="resetDraft">
          <RotateCcw aria-hidden="true" />Zurücksetzen
        </Button>
      </div>
    </form>
  </Card>
</template>
