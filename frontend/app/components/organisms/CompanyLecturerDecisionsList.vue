<script setup lang="ts">
import { ref } from 'vue'
import { CheckCircle2, RotateCcw, XCircle } from 'lucide-vue-next'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import type { CompanyLecturerDecision, CompanyRejectedLecturer } from '~/lib/company-lecturer-decisions'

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

function statusVariant(status: CompanyLecturerDecision['status']) {
  if (status === 'accepted' || status === 'auto_accepted') return 'success'
  if (status === 'rejected') return 'destructive'
  if (status === 'review_required') return 'warning'
  return 'info'
}

function formatDeadline(value: string) {
  const time = Date.parse(value)
  if (!Number.isFinite(time)) return value
  return new Intl.DateTimeFormat('de-DE', { dateStyle: 'medium', timeStyle: 'short' }).format(new Date(time))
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
      <Button
        size="sm"
        variant="outline"
        class="justify-self-start"
        :disabled="loading || busy"
        @click="$emit('load')"
      >
        {{ decisions ? 'Entscheidungen aktualisieren' : 'Dozentenentscheidungen prüfen' }}
      </Button>
    </div>
    <Alert v-if="notice" tone="success">{{ notice }}</Alert>
    <Alert v-if="error" tone="destructive">{{ error }}</Alert>
    <template v-if="decisions">
      <p v-if="!decisions.length && !rejected?.length" class="text-muted-foreground">
        Noch keine bestätigten oder abgelehnten Zuweisungen.
      </p>
      <ul v-if="decisions.length" class="divide-y rounded-lg border border-hairline bg-card px-3">
        <li v-for="item in decisions" :key="item.claim_id" class="grid gap-2 py-2.5">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <span class="font-medium wrap-anywhere">{{ item.lecturer_name }}</span>
            <Badge :variant="statusVariant(item.status)">{{ statusLabels[item.status] }}</Badge>
          </div>
          <p v-if="item.status === 'pending'" class="text-muted-foreground">
            Entscheidungsfrist bis {{ formatDeadline(item.deadline) }}
          </p>
          <div
            v-if="item.status === 'pending' || item.status === 'auto_accepted' || item.status === 'accepted'"
            class="flex flex-wrap items-center gap-2"
          >
            <Button
              v-if="item.status === 'pending'"
              size="sm"
              variant="outline"
              :disabled="busy"
              @click="$emit('decide', item.claim_id, 'accepted')"
            >
              <CheckCircle2 class="size-4" aria-hidden="true" />
              Akzeptieren
            </Button>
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
                  <Checkbox v-model="blockForCompany">Auch für weitere Kurse sperren</Checkbox>
                  <p class="text-muted-foreground">
                    Es wird kein separater Sperrgrund gespeichert. Bestehende Rechnungen lösen zuerst eine
                    Finanzprüfung aus.
                  </p>
                </div>
                <div class="flex flex-wrap items-center gap-2">
                  <Button size="sm" variant="destructive" :disabled="busy" @click="confirmRejection(item)">
                    {{ item.status === 'accepted' ? 'Entfernung bestätigen' : 'Ablehnung bestätigen' }}
                  </Button>
                  <Button size="sm" variant="ghost" :disabled="busy" @click="cancelRejection">
                    Abbrechen
                  </Button>
                </div>
              </div>
              <Button
                v-else
                size="sm"
                variant="ghost"
                class="text-danger"
                :disabled="busy"
                @click="startRejection(item.claim_id)"
              >
                <XCircle class="size-4" aria-hidden="true" />
                {{ item.status === 'accepted' ? 'Lehrkraft entfernen' : 'Ablehnen' }}
              </Button>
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
            <Button size="sm" variant="outline" :disabled="busy" @click="$emit('release', item.claim_id)">
              <RotateCcw class="size-4" aria-hidden="true" />
              Ablehnung aufheben
            </Button>
          </li>
        </ul>
      </div>
    </template>
  </section>
</template>
