<script setup lang="ts">
import { computed, onScopeDispose, ref } from 'vue'
import { choices, statuses, type Enquiry, type EnquiryContext } from '~/lib/enquiry-desk'
import { shortInstant } from '~/lib/review-command'
import { portalCardClass } from '~/lib/tones'
const props = defineProps<{ item: Enquiry; directory: EnquiryContext }>()
const payload = computed(() => props.item.payload)
const organization = computed(() =>
  props.directory.organisations.find((row) => row.id === props.item.organisation_id),
)
const owner = computed(() => props.directory.staff.find((row) => row.id === props.item.responsible_id))
const telHref = computed(() => {
  const digits = payload.value.phone.replace(/[^\d+]/g, '')
  return digits ? `tel:${digits}` : ''
})
const delivery = { online: 'Online', onsite: 'Vor Ort', flexible: 'Flexibel' }
const copiedField = ref<'email' | 'phone' | 'company' | ''>('')
let copyTimer: ReturnType<typeof setTimeout> | undefined
onScopeDispose(() => clearTimeout(copyTimer))
async function copyValue(field: 'email' | 'phone' | 'company', value: string) {
  if (!value || !navigator.clipboard?.writeText) return
  try {
    await navigator.clipboard.writeText(value)
    copiedField.value = field
    clearTimeout(copyTimer)
    copyTimer = setTimeout(() => {
      copiedField.value = ''
    }, 2000)
  } catch {
    /* Clipboard access may be denied in restricted browser contexts. */
  }
}
function statusColor(value: keyof typeof statuses): 'success' | 'neutral' | 'info' | 'warning' {
  if (value === 'converted') return 'success'
  if (value === 'closed') return 'neutral'
  if (value === 'reviewing') return 'info'
  return 'warning'
}
function eventLabel(action: string) {
  return Object.hasOwn(choices, action)
    ? choices[action as keyof typeof choices]
    : action === 'received'
      ? 'Anfrage eingegangen'
      : 'Änderung'
}
const label = 'text-[0.7rem] font-semibold tracking-[0.12em] text-muted-foreground uppercase'
</script>
<template>
  <div class="grid min-w-0 gap-4 wrap-anywhere">
    <UCard :class="portalCardClass({ accent: 'lilac' })" :ui="{ body: 'grid gap-4' }">
      <div class="flex flex-wrap items-center gap-2">
        <UBadge :color="statusColor(item.status)" :variant="item.status === 'closed' ? 'soft' : 'subtle'">
          {{ statuses[item.status] }}
        </UBadge>
        <span class="text-sm text-muted-foreground tabular-nums">{{ shortInstant(item.received_at) }}</span>
      </div>
      <div>
        <h2 class="font-display text-xl font-bold tracking-tight">{{ payload.topic }}</h2>
        <div class="flex flex-wrap items-center gap-1.5">
          <p class="text-muted-foreground">{{ payload.company_name }}</p>
          <UButton
            type="button"
            color="neutral"
            variant="ghost"
            size="xs"
            square
            class="size-7 rounded-full"
            :aria-label="copiedField === 'company' ? 'Unternehmensname kopiert' : 'Unternehmensname kopieren'"
            :title="copiedField === 'company' ? 'Kopiert' : 'Unternehmensname kopieren'"
            @click="copyValue('company', payload.company_name)"
          >
            <UIcon
              :name="copiedField === 'company' ? 'i-lucide-check' : 'i-lucide-copy'"
              class="size-3.5"
              :class="copiedField === 'company' ? 'text-success' : ''"
              aria-hidden="true"
            />
          </UButton>
        </div>
      </div>
      <p class="leading-relaxed whitespace-pre-wrap">{{ payload.message }}</p>
      <dl class="grid gap-4 border-t border-hairline/80 pt-4 sm:grid-cols-2">
        <div class="grid gap-1">
          <dt :class="label">Kontakt</dt>
          <dd class="grid gap-1">
            <span>{{ payload.contact_name }}</span>
            <span class="flex flex-wrap items-center gap-1">
              <a
                :href="`mailto:${encodeURIComponent(payload.email)}`"
                class="text-primary underline-offset-2 hover:underline"
              >
                {{ payload.email }}
              </a>
              <UButton
                type="button"
                color="neutral"
                variant="ghost"
                size="xs"
                square
                class="size-7 rounded-full"
                :aria-label="copiedField === 'email' ? 'E-Mail-Adresse kopiert' : 'E-Mail-Adresse kopieren'"
                :title="copiedField === 'email' ? 'Kopiert' : 'E-Mail-Adresse kopieren'"
                @click="copyValue('email', payload.email)"
              >
                <UIcon
                  :name="copiedField === 'email' ? 'i-lucide-check' : 'i-lucide-copy'"
                  class="size-3.5"
                  :class="copiedField === 'email' ? 'text-success' : ''"
                  aria-hidden="true"
                />
              </UButton>
            </span>
            <span v-if="payload.phone" class="flex flex-wrap items-center gap-1">
              <a v-if="telHref" :href="telHref" class="text-primary underline-offset-2 hover:underline">
                {{ payload.phone }}
              </a>
              <span v-else>{{ payload.phone }}</span>
              <UButton
                type="button"
                color="neutral"
                variant="ghost"
                size="xs"
                square
                class="size-7 rounded-full"
                :aria-label="copiedField === 'phone' ? 'Telefonnummer kopiert' : 'Telefonnummer kopieren'"
                :title="copiedField === 'phone' ? 'Kopiert' : 'Telefonnummer kopieren'"
                @click="copyValue('phone', payload.phone)"
              >
                <UIcon
                  :name="copiedField === 'phone' ? 'i-lucide-check' : 'i-lucide-copy'"
                  class="size-3.5"
                  :class="copiedField === 'phone' ? 'text-success' : ''"
                  aria-hidden="true"
                />
              </UButton>
            </span>
          </dd>
        </div>
        <div class="grid gap-1">
          <dt :class="label">Unternehmen im Portal</dt>
          <dd>
            {{ organization?.label || (item.organisation_id ? 'Zugeordnet' : 'Noch nicht zugeordnet') }}
          </dd>
        </div>
        <div class="grid gap-1">
          <dt :class="label">Zeitraum und Umfang</dt>
          <dd>{{ payload.preferred_dates || 'Offen' }} · {{ payload.duration || 'Offen' }}</dd>
        </div>
        <div class="grid gap-1">
          <dt :class="label">Durchführung</dt>
          <dd>
            {{ delivery[payload.delivery_type] }} · {{ payload.time_zone }} ·
            {{ payload.locale === 'de' ? 'Deutsch' : 'Englisch' }}
          </dd>
        </div>
        <div class="grid gap-1">
          <dt :class="label">Zuständig</dt>
          <dd>{{ owner?.label || (item.responsible_id ? 'Zugewiesen' : 'Noch nicht zugewiesen') }}</dd>
        </div>
        <div class="grid gap-1">
          <dt :class="label">Einwilligung</dt>
          <dd>Bestätigt · {{ payload.privacy_notice_version }}</dd>
        </div>
      </dl>
      <UButton
        v-if="item.course_run_id"
        :to="'/courses?run=' + item.course_run_id"
        color="neutral"
        variant="outline"
        class="justify-self-start rounded-full border-calendar-peach/55 bg-calendar-peach/10 text-calendar-peach hover:border-calendar-peach hover:bg-calendar-peach/20"
      >
        Kurs öffnen
      </UButton>
    </UCard>
    <UCard :class="portalCardClass({ accent: 'blue' })">
      <h3 class="mb-2 font-display text-lg font-bold tracking-tight">Verlauf</h3>
      <ol class="divide-y divide-hairline/80">
        <li v-for="event in item.history" :key="event.id" class="grid gap-1 py-3">
          <strong class="text-sm">{{ eventLabel(event.action) }}</strong>
          <p v-if="event.reason" class="whitespace-pre-wrap">{{ event.reason }}</p>
          <p class="text-sm text-muted-foreground tabular-nums">
            {{ event.actor_name || 'System' }} · {{ shortInstant(event.created_at) }}
          </p>
        </li>
      </ol>
      <p v-if="!item.history.length" class="mt-2 text-sm text-muted-foreground">Keine Änderungen.</p>
    </UCard>
  </div>
</template>
