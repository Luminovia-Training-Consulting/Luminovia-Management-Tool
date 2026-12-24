<script setup lang="ts">
import { ref } from 'vue'
import type { CompanyLecturerDecision, CompanyRejectedLecturer } from '~/lib/company-lecturer-decisions'
import { formatDateTimeDe } from '~/lib/format-cache'

defineProps<{
  decisions?: readonly CompanyLecturerDecision[]
  rejected?: readonly CompanyRejectedLecturer[]
  loading: boolean
  busy: boolean
  error: string
  notice: string
  canBlock?: boolean
}>()

const emit = defineEmits<{
  load: []
  decide: [
    claimId: string,
    decision: 'accepted' | 'rejected',
    options?: { block: boolean; lecturerId: string; lecturerName: string },
  ]
  release: [claimId: string]
}>()

const confirmingReject = ref('')
const blockForCompany = ref(false)

const statusLabels: Record<CompanyLecturerDecision['status'], string> = {
  pending: 'Entscheidung offen',
  accepted: 'Akzeptiert',
  auto_accepted: 'Automatisch akzeptiert',
  rejected: 'Abgelehnt',
  review_required: 'Finanzprüfung',
}

function statusColor(status: CompanyLecturerDecision['status']) {
  if (status === 'accepted' || status === 'auto_accepted') return 'success'
  if (status === 'rejected') return 'error'
  if (status === 'review_required') return 'warning'
  return 'info'
}

function formatDeadline(value: string) {
  const time = Date.parse(value)
  if (!Number.isFinite(time)) return value
  return formatDateTimeDe(time)
}

function startRejection(claimId: string) {
  confirmingReject.value = claimId
  blockForCompany.value = false
}

function cancelRejection() {
  confirmingReject.value = ''
  blockForCompany.value = false
}

function confirmRejection(item: CompanyLecturerDecision) {
  const block = blockForCompany.value
  cancelRejection()
  emit('decide', item.claim_id, 'rejected', {
    block,
    lecturerId: item.lecturer_id,
    lecturerName: item.lecturer_name,
  })
}
</script>

<template>
  <section class="grid min-w-0 gap-2 text-xs">
    <div class="flex flex-wrap items-center gap-2">
      <UButton
        size="sm"
        color="neutral"
        variant="outline"
        class="justify-self-start"
        :disabled="loading || busy"
        @click="$emit('load')"
      >
        {{ decisions ? 'Entscheidungen aktualisieren' : 'Dozentenentscheidungen prüfen' }}
      </UButton>
    </div>
    <UAlert v-if="notice" color="success" variant="subtle" role="status" :description="notice" />
    <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />
    <template v-if="decisions">
      <p v-if="!decisions.length && !rejected?.length" class="text-muted-foreground">
        Noch keine bestätigten oder abgelehnten Zuweisungen.
      </p>
      <ul v-if="decisions.length" class="divide-y rounded-lg border border-hairline bg-card px-3">
        <li v-for="item in decisions" :key="item.claim_id" class="grid gap-2 py-2.5">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <span class="font-medium wrap-anywhere">{{ item.lecturer_name }}</span>
            <UBadge :color="statusColor(item.status)" variant="subtle">{{
              statusLabels[item.status]
            }}</UBadge>
          </div>
          <p v-if="item.status === 'pending'" class="text-muted-foreground">
            Entscheidungsfrist bis {{ formatDeadline(item.deadline) }}
          </p>
          <div
            v-if="item.status === 'pending' || item.status === 'auto_accepted' || item.status === 'accepted'"
            class="flex flex-wrap items-center gap-2"
          >
            <UButton
              v-if="item.status === 'pending'"
              size="sm"
              color="neutral"
              variant="outline"
              icon="i-lucide-circle-check"
              :disabled="busy"
              @click="$emit('decide', item.claim_id, 'accepted')"
            >
              Akzeptieren
            </UButton>
            <template v-if="item.can_reject !== false">
              <div v-if="confirmingReject === item.claim_id" class="grid w-full gap-2 pt-1">
                <span class="text-muted-foreground">
                  {{
                    item.status === 'accepted'
                      ? 'Lehrkraft wirklich aus diesem Kurs entfernen?'
                      : 'Lehrkraft wirklich ablehnen?'
                  }}
                </span>
                <div v-if="canBlock" class="grid gap-1">
                  <UCheckbox
                    :model-value="blockForCompany"
                    label="Auch für weitere Kurse sperren"
                    @update:model-value="blockForCompany = $event === true"
                  />
                  <p class="text-muted-foreground">
                    Es wird kein separater Sperrgrund gespeichert. Bestehende Rechnungen lösen zuerst eine
                    Finanzprüfung aus.
                  </p>
                </div>
                <div class="flex flex-wrap items-center gap-2">
                  <UButton
                    size="sm"
                    color="error"
                    variant="solid"
                    :disabled="busy"
                    @click="confirmRejection(item)"
                  >
                    {{ item.status === 'accepted' ? 'Entfernung bestätigen' : 'Ablehnung bestätigen' }}
                  </UButton>
                  <UButton
                    size="sm"
                    color="neutral"
                    variant="ghost"
                    :disabled="busy"
                    @click="cancelRejection"
                  >
                    Abbrechen
                  </UButton>
                </div>
              </div>
              <UButton
                v-else
                size="sm"
                color="error"
                variant="ghost"
                icon="i-lucide-circle-x"
                :disabled="busy"
                @click="startRejection(item.claim_id)"
              >
                {{ item.status === 'accepted' ? 'Lehrkraft entfernen' : 'Ablehnen' }}
              </UButton>
            </template>
          </div>
        </li>
      </ul>
      <div v-if="rejected?.length" class="grid gap-1.5 pt-1">
        <strong class="font-medium text-muted-foreground">Abgelehnte Lehrkräfte</strong>
        <ul class="divide-y rounded-lg border border-hairline bg-surface-muted/30 px-3">
          <li
            v-for="item in rejected"
            :key="item.claim_id"
            class="flex flex-wrap items-center justify-between gap-2 py-2"
          >
            <span class="wrap-anywhere">{{ item.lecturer_name }}</span>
            <UButton
              size="sm"
              color="neutral"
              variant="outline"
              icon="i-lucide-rotate-ccw"
              :disabled="busy"
              @click="$emit('release', item.claim_id)"
            >
              Ablehnung aufheben
            </UButton>
          </li>
        </ul>
      </div>
    </template>
  </section>
</template>
