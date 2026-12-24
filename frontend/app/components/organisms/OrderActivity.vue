<script setup lang="ts">
import { ref } from 'vue'
import { withdrawalLabels, validReason, type OrderContext, type Withdrawal } from '~/lib/order-inspector'
import { getDateTimeFormatter } from '~/lib/format-cache'
defineProps<{ context?: OrderContext; withdrawal?: Withdrawal; busy: boolean; failure: boolean }>()
defineEmits<{ retry: []; withdraw: [reason: string] }>()
const active = ref(false)
const reason = ref('')
const format = getDateTimeFormatter('de-DE', { dateStyle: 'medium', timeStyle: 'short' })
</script>
<template>
  <section class="space-y-3 border-t pt-4 text-sm wrap-anywhere">
    <template v-if="context">
      <p v-if="context.group">Gruppe · {{ context.group }}</p>
      <a
        v-if="context.meeting"
        :href="context.meeting"
        target="_blank"
        rel="noopener noreferrer"
        class="block text-primary underline"
        >Besprechung öffnen</a
      >
      <div v-if="context.contact" class="space-y-1">
        <h3 class="font-semibold">Ansprechperson</h3>
        <p>{{ context.contact.name }}</p>
        <p v-if="context.contact.email">{{ context.contact.email }}</p>
        <p v-if="context.contact.phone">{{ context.contact.phone }}</p>
      </div>
      <template v-if="context.events.length">
        <h3 class="font-semibold">Auftragsereignisse</h3>
        <ol class="space-y-3 border-s ps-4">
          <li v-for="(event, index) in context.events" :key="index" class="list-disc marker:text-primary">
            <p>{{ event.label }}</p>
            <time class="text-xs text-muted-foreground" :datetime="event.time">{{
              format.format(new Date(event.time))
            }}</time>
            <p v-if="event.reason" class="whitespace-pre-line">{{ event.reason }}</p>
          </li>
        </ol>
      </template>
    </template>
    <p v-if="!context || !withdrawal" class="text-muted-foreground">
      Zusatzinformationen sind unvollständig.
      <UButton type="button" color="primary" variant="link" @click="$emit('retry')">Neu laden</UButton>
    </p>
    <div v-for="item in withdrawal?.items" :key="item.id" class="space-y-1">
      <h3 class="font-medium">Rückgabe · {{ withdrawalLabels[item.status] }}</h3>
      <p>{{ item.reason }}</p>
      <p v-if="item.review_reason">{{ item.review_reason }}</p>
    </div>
    <template v-if="withdrawal?.capability">
      <UButton v-if="!active" type="button" color="neutral" variant="outline" @click="active = true">
        Auftrag zurückgeben
      </UButton>
      <form v-else class="space-y-3" @submit.prevent="$emit('withdraw', reason)">
        <p>
          {{
            withdrawal.capability.requires_approval
              ? 'Die Rückgabe muss genehmigt werden. Der Auftrag bleibt bis zur Entscheidung bestehen.'
              : 'Bei Bestätigung gibst du diesen Auftrag und die reservierten Termine sofort frei.'
          }}
        </p>
        <label class="grid gap-1">
          Begründung {{ withdrawal.capability.requires_approval ? '(mindestens 5 Zeichen)' : '(optional)' }}
          <UTextarea
            :model-value="reason"
            :disabled="busy"
            maxlength="1000"
            class="w-full"
            @update:model-value="reason = String($event ?? '')"
          />
        </label>
        <UButton
          type="submit"
          color="error"
          variant="solid"
          :disabled="busy || !validReason(reason, withdrawal.capability.requires_approval)"
        >
          {{
            withdrawal.capability.requires_approval ? 'Rückgabe beantragen' : 'Jetzt verbindlich zurückgeben'
          }}
        </UButton>
        <UButton type="button" color="neutral" variant="ghost" :disabled="busy" @click="active = false">
          Abbrechen
        </UButton>
      </form>
    </template>
    <UAlert
      v-if="failure"
      color="error"
      variant="subtle"
      role="alert"
      description="Rückgabe nicht bestätigt. Bitte aktualisiere den Auftrag und prüfe den Status."
    />
    <UButton v-if="failure" type="button" color="primary" variant="link" @click="$emit('retry')">
      Auftrag neu laden
    </UButton>
  </section>
</template>
