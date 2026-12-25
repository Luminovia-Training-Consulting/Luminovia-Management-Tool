<script setup lang="ts">
import { computed } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { useCoursePeerFeedback } from '~/composables/courses/useCoursePeerFeedback'
import { peerFeedbackLabels, type PeerFeedbackContext } from '~/lib/course-peer-feedback'
import { portalCardClass } from '~/lib/tones'

const props = defineProps<{ ctx: PeerFeedbackContext; course: string; staff: boolean }>()
const pf = useCoursePeerFeedback({
  ctx: computed(() => props.ctx),
  course: computed(() => props.course),
  staff: computed(() => props.staff),
})
const s = computed(() => pf.state.value)
const dlBtn = { color: 'neutral', variant: 'outline', size: 'xs', icon: 'i-lucide-download' } as const
const primary = { color: 'primary', size: 'sm', class: 'justify-self-start' } as const
const soft = { color: 'neutral', variant: 'soft', size: 'xs', class: 'justify-self-start' } as const
const outXs = { color: 'neutral', variant: 'outline', size: 'xs', class: 'justify-self-start' } as const
const sel = { valueKey: 'value', labelKey: 'label', class: 'w-full' } as const
</script>

<template>
  <PortalDisclosure
    v-model:open="pf.open.value"
    :label="peerFeedbackLabels.title"
    :class="[portalCardClass({ accent: 'lilac' }), 'min-w-0']"
    trigger-class="font-display text-sm font-semibold"
    content-class="grid min-w-0 gap-4 text-sm"
  >
    <template #icon>
      <UIcon name="i-lucide-messages-square" class="size-4 shrink-0 text-primary" aria-hidden="true" />
    </template>
    <UAlert
      v-if="!pf.online.value"
      color="info"
      variant="subtle"
      role="status"
      icon="i-lucide-wifi-off"
      :description="peerFeedbackLabels.offline"
    />
    <AsyncState v-else-if="pf.loading.value && !s" state="loading" />
    <AsyncState v-else-if="pf.loadError.value && !s" state="unavailable" @retry="pf.reload" />
    <template v-else-if="s">
      <p class="text-xs text-muted">{{ peerFeedbackLabels.privacy }}</p>
      <UFormField v-if="s.rounds.length > 1" label="Feedbackrunde">
        <USelect
          v-bind="sel"
          :model-value="pf.selectedRoundValue.value"
          :items="pf.roundItems.value"
          :disabled="pf.pending.value"
          @update:model-value="pf.onRoundSelect"
        />
      </UFormField>
      <p v-if="s.prompt" class="whitespace-pre-wrap rounded-lg bg-surface-muted/40 p-3">{{ s.prompt }}</p>
      <div v-if="s.assignment_rubric" class="grid gap-1 rounded-xl border border-hairline p-3 text-xs">
        <p class="font-semibold">Kriterien für die Rückmeldung</p>
        <p class="text-muted">{{ s.assignment_rubric.title }} · Version {{ s.assignment_rubric.version }}</p>
        <ul class="grid gap-0.5 pl-4">
          <li v-for="c in s.assignment_rubric.criteria" :key="c">{{ c }}</li>
        </ul>
      </div>
      <p v-if="!s.stage && (!staff || !s.can_moderate)" class="text-xs text-muted">
        Für diesen Kurs ist keine Feedbackrunde geöffnet.
      </p>

      <template v-else-if="staff">
        <template v-if="s.stage === 'collecting'">
          <ul class="grid gap-2.5">
            <li v-for="e in s.entries" :key="e.id" class="grid gap-2 rounded-xl border border-hairline p-3">
              <p class="whitespace-pre-wrap">{{ e.body }}</p>
              <div class="flex flex-wrap items-center gap-2">
                <UButton
                  v-if="e.attachment && s.round_number"
                  v-bind="dlBtn"
                  :loading="pf.downloadingId.value === e.attachment.version_id"
                  @click="void pf.download(e.attachment)"
                  >{{ pf.dlLabel(e.attachment.name) }}</UButton
                >
                <UBadge v-if="e.approved" color="success" variant="subtle">Beitrag geprüft.</UBadge>
                <UButton
                  v-else
                  v-bind="soft"
                  :disabled="pf.pending.value || !s.can_moderate"
                  @click="pf.approveEntry(e.id, e.revision)"
                  >Beitrag freigeben</UButton
                >
              </div>
            </li>
          </ul>
          <p class="text-xs text-muted">
            Mindestens drei freigegebene Beiträge sind erforderlich. Nur diese Beiträge nehmen am Austausch
            teil.
          </p>
          <UButton
            v-bind="primary"
            :disabled="pf.pending.value || !s.can_moderate || pf.approvedEntryCount.value < 3"
            @click="void pf.execute({ action: 'start' })"
            >Peerzuordnung starten</UButton
          >
        </template>
        <template v-else-if="s.stage">
          <ul class="grid gap-2.5">
            <li v-for="r in s.reviews" :key="r.id" class="grid gap-2 rounded-xl border border-hairline p-3">
              <p class="whitespace-pre-wrap">{{ r.feedback }}</p>
              <p
                v-for="(line, i) in pf.scoreLines(r.scores)"
                :key="line"
                :class="i ? 'text-xs text-muted' : 'text-xs font-medium text-default'"
              >
                {{ line }}
              </p>
              <UButton
                v-if="s.stage === 'reviewing' && !r.approved"
                v-bind="soft"
                :disabled="pf.pending.value || !s.can_moderate"
                @click="pf.approveFeedback(r.id)"
                >Rückmeldung freigeben</UButton
              >
              <p v-if="r.dispute" class="whitespace-pre-wrap rounded-lg bg-surface-muted/40 p-2 text-xs">
                {{ r.dispute }}
              </p>
              <p v-if="r.resolution" class="whitespace-pre-wrap text-xs text-muted">{{ r.resolution }}</p>
              <template v-if="r.dispute && !r.resolution && s.can_moderate">
                <UButton v-bind="outXs" @click="pf.toggleResolve(r.id)">Prüfung abschließen</UButton>
                <div v-if="pf.resolveReviewId.value === r.id" class="grid gap-2 pt-1">
                  <UFormField label="Antwort des Lehrteams"
                    ><UTextarea v-model="pf.resolveDraft.value" :rows="2" :maxlength="1000" class="w-full"
                  /></UFormField>
                  <UCheckbox v-model="pf.resolveKeep.value" label="Rückmeldung weiterhin anzeigen" />
                  <UButton
                    v-bind="primary"
                    size="xs"
                    :disabled="pf.pending.value || pf.resolveDraft.value.trim().length < 3"
                    @click="pf.submitResolve(r.id)"
                    >Antwort speichern</UButton
                  >
                </div>
              </template>
            </li>
          </ul>
          <template v-if="s.stage === 'reviewing'">
            <p class="text-xs text-muted">Nur bereits freigegebene Rückmeldungen werden veröffentlicht.</p>
            <UButton
              v-bind="primary"
              :disabled="pf.pending.value || !s.can_moderate || !pf.hasApprovedReview.value"
              @click="void pf.execute({ action: 'release' })"
              >Geprüfte Rückmeldungen veröffentlichen</UButton
            >
          </template>
        </template>
        <UButton
          v-if="pf.canOpenNextRound.value"
          color="neutral"
          variant="outline"
          size="sm"
          class="justify-self-start"
          :icon="pf.nextRoundOpen.value ? 'i-lucide-chevron-up' : 'i-lucide-plus'"
          @click="pf.nextRoundOpen.value = !pf.nextRoundOpen.value"
          >Neue Feedbackrunde</UButton
        >
        <div v-if="pf.showOpenForm.value" class="grid gap-3 rounded-xl border border-hairline p-3">
          <UFormField label="Aufgabenstellung für den Austausch">
            <UTextarea
              v-model="pf.promptDraft.value"
              :rows="3"
              :maxlength="1000"
              :disabled="pf.pending.value || pf.assignmentStale.value"
              class="w-full"
            />
          </UFormField>
          <UFormField
            v-if="s.available_assignments.length || pf.assignmentStale.value"
            label="Bewertungskriterien übernehmen"
          >
            <USelect
              v-bind="sel"
              :model-value="pf.assignmentKey.value"
              :items="pf.assignmentItems.value"
              :disabled="pf.pending.value"
              @update:model-value="pf.onAssignmentSelect"
            />
          </UFormField>
          <UCheckbox
            v-if="pf.selectedAssignment.value"
            v-model="pf.scoredDraft.value"
            label="Bewertungsstufen mit Punkten verwenden"
            :disabled="pf.pending.value"
          />
          <UButton
            v-bind="primary"
            :loading="pf.pending.value"
            :disabled="pf.assignmentStale.value || pf.promptDraft.value.trim().length < 3"
            @click="pf.submitOpenRound"
            >Runde öffnen</UButton
          >
        </div>
      </template>

      <template v-else>
        <template v-if="s.stage === 'collecting'">
          <div v-if="s.can_write" class="grid gap-3">
            <UFormField label="Dein Beitrag"
              ><UTextarea v-model="pf.entryDraft.value" :rows="3" :maxlength="2000" class="w-full"
            /></UFormField>
            <UFormField label="Anhang (optional)" :description="peerFeedbackLabels.attachmentHelp">
              <PortalFilePicker
                label="PDF oder Textdatei auswählen"
                accept=".pdf,.txt,application/pdf,text/plain"
                :disabled="pf.pending.value"
                @select="pf.onSelectAttachment"
              />
            </UFormField>
            <UAlert
              v-if="pf.entryUploadInvalid.value"
              color="error"
              variant="subtle"
              role="alert"
              :description="peerFeedbackLabels.invalidAttachment"
            />
            <UCheckbox
              v-if="s.own_entry?.attachment && !pf.entryUpload.value"
              v-model="pf.removeAttachment.value"
              label="Anhang beim Speichern entfernen"
              :disabled="pf.pending.value"
            />
            <UButton
              v-bind="primary"
              :loading="pf.pending.value"
              :disabled="pf.entryUploadInvalid.value || pf.entryDraft.value.trim().length < 3"
              @click="pf.submitEntry"
            >
              {{
                pf.pending.value && pf.entryUpload.value
                  ? 'Anhang wird geprüft …'
                  : 'Beitrag speichern und teilnehmen'
              }}
            </UButton>
          </div>
          <div v-if="s.own_entry" class="grid gap-2">
            <p v-if="!s.can_write" class="whitespace-pre-wrap">{{ s.own_entry.body }}</p>
            <div class="flex flex-wrap items-center gap-2">
              <UButton
                v-if="s.own_entry.attachment && s.round_number"
                v-bind="dlBtn"
                :loading="pf.downloadingId.value === s.own_entry.attachment.version_id"
                @click="void pf.download(s.own_entry.attachment)"
                >{{ pf.dlLabel(s.own_entry.attachment.name) }}</UButton
              >
              <UBadge :color="s.own_entry.approved ? 'success' : 'neutral'" variant="subtle">{{
                s.own_entry.approved ? 'Beitrag geprüft.' : 'Beitrag wartet auf Prüfung.'
              }}</UBadge>
              <UButton v-if="s.can_write" v-bind="outXs" :disabled="pf.pending.value" @click="pf.withdrawOwn"
                >Beitrag zurückziehen</UButton
              >
            </div>
          </div>
        </template>
        <template v-else-if="s.stage === 'reviewing'">
          <div v-if="s.assignment" class="grid gap-3">
            <h3 class="font-display text-sm font-semibold">Anonymer Beitrag zum Prüfen</h3>
            <p class="whitespace-pre-wrap">{{ s.assignment.body }}</p>
            <UButton
              v-if="s.assignment.attachment && s.round_number"
              v-bind="dlBtn"
              class="justify-self-start"
              :loading="pf.downloadingId.value === s.assignment.attachment.version_id"
              @click="void pf.download(s.assignment.attachment)"
              >{{ pf.dlLabel(s.assignment.attachment.name) }}</UButton
            >
            <template v-if="s.assignment.feedback">
              <p class="whitespace-pre-wrap">{{ s.assignment.feedback }}</p>
              <p
                v-for="(line, i) in pf.scoreLines(s.assignment.scores)"
                :key="line"
                :class="i ? 'text-xs text-muted' : 'text-xs font-medium text-default'"
              >
                {{ line }}
              </p>
            </template>
            <div v-else-if="s.can_write" class="grid gap-3">
              <UFormField label="Deine Rückmeldung"
                ><UTextarea v-model="pf.feedbackDraft.value" :rows="3" :maxlength="2000" class="w-full"
              /></UFormField>
              <UFormField v-for="(c, idx) in s.scoring_rubric ?? []" :key="c.label" :label="c.label">
                <USelect
                  v-bind="sel"
                  :model-value="
                    pf.scoreDrafts.value[idx] !== undefined ? String(pf.scoreDrafts.value[idx]) : undefined
                  "
                  :items="pf.rubricLevelItems(idx)"
                  placeholder="Bewertungsstufe auswählen"
                  @update:model-value="pf.setScoreDraft(idx, $event)"
                />
              </UFormField>
              <UButton
                v-bind="primary"
                :disabled="
                  pf.pending.value || pf.missingRubricScore.value || pf.feedbackDraft.value.trim().length < 3
                "
                @click="pf.submitFeedback"
                >Rückmeldung zur Prüfung abgeben</UButton
              >
            </div>
          </div>
          <p v-else class="text-xs text-muted">Dir wurde kein Beitrag zugeordnet.</p>
        </template>
        <template v-else>
          <h3 class="font-display text-sm font-semibold">Erhaltene Rückmeldung</h3>
          <p v-if="s.received?.feedback" class="whitespace-pre-wrap">{{ s.received.feedback }}</p>
          <p v-else-if="!s.received?.dispute" class="text-xs text-muted">
            Es liegt keine freigegebene Rückmeldung vor.
          </p>
          <p
            v-for="(line, i) in pf.scoreLines(s.received?.scores)"
            :key="line"
            :class="i ? 'text-xs text-muted' : 'text-xs font-medium text-default'"
          >
            {{ line }}
          </p>
          <template v-if="s.received?.dispute">
            <p class="whitespace-pre-wrap rounded-lg bg-surface-muted/40 p-2 text-xs">
              {{ s.received.dispute }}
            </p>
            <p v-if="s.received.resolution" class="whitespace-pre-wrap text-xs">
              {{ s.received.resolution }}
            </p>
            <p v-else class="text-xs text-muted">Das Lehrteam prüft deine Meldung.</p>
          </template>
          <div v-if="s.received?.feedback && !s.received.dispute && s.can_write" class="grid gap-2">
            <UFormField label="Anliegen zur Rückmeldung"
              ><UTextarea v-model="pf.disputeDraft.value" :rows="2" :maxlength="1000" class="w-full"
            /></UFormField>
            <UButton
              color="neutral"
              variant="outline"
              size="sm"
              class="justify-self-start"
              :disabled="pf.pending.value || pf.disputeDraft.value.trim().length < 3"
              @click="pf.submitDispute"
              >Rückmeldung zur Prüfung melden</UButton
            >
          </div>
        </template>
      </template>

      <UAlert
        v-for="a in pf.alerts.value"
        :key="a.text"
        :color="a.color"
        variant="subtle"
        :role="a.role"
        :description="a.text"
      />
      <UButton v-if="pf.conflict.value" v-bind="outXs" @click="pf.reload">Ansicht neu laden</UButton>
    </template>
  </PortalDisclosure>
</template>
