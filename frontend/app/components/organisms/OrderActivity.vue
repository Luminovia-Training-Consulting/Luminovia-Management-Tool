<script setup lang="ts">
import { ref } from 'vue'
import { withdrawalLabels, validReason, type OrderContext, type Withdrawal } from '~/lib/order-inspector'
import Alert from '~/components/ui/Alert.vue'
import Textarea from '~/components/ui/Textarea.vue'
import Button from '~/components/ui/Button.vue'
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
        </ol></template
      >
    </template>
    <p v-if="!context || !withdrawal" class="text-muted-foreground">
      Zusatzinformationen sind unvollständig.
      <Button variant="link" @click="$emit('retry')">Neu laden</Button>
    </p>
    <div v-for="item in withdrawal?.items" :key="item.id" class="space-y-1">
      <h3 class="font-medium">Rückgabe · {{ withdrawalLabels[item.status] }}</h3>
      <p>{{ item.reason }}</p>
      <p v-if="item.review_reason">{{ item.review_reason }}</p>
    </div>
    <template v-if="withdrawal?.capability">
      <Button v-if="!active" variant="outline" @click="active = true">Auftrag zurückgeben</Button>
      <form v-else class="space-y-3" @submit.prevent="$emit('withdraw', reason)">
        <p>
          {{
            withdrawal.capability.requires_approval
              ? 'Die Rückgabe muss genehmigt werden. Der Auftrag bleibt bis zur Entscheidung bestehen.'
              : 'Bei Bestätigung gibst du diesen Auftrag und die reservierten Termine sofort frei.'
          }}
        </p>
        <label class="grid gap-1"
          >Begründung {{ withdrawal.capability.requires_approval ? '(mindestens 5 Zeichen)' : '(optional)'
          }}<Textarea v-model="reason" :disabled="busy" maxlength="1000"
        /></label>
        <Button
          type="submit"
          variant="destructive"
          :disabled="busy || !validReason(reason, withdrawal.capability.requires_approval)"
          >{{
            withdrawal.capability.requires_approval ? 'Rückgabe beantragen' : 'Jetzt verbindlich zurückgeben'
          }}</Button
        >
        <Button variant="ghost" :disabled="busy" @click="active = false">Abbrechen</Button>
      </form>
    </template>
    <Alert v-if="failure" tone="destructive">
      Rückgabe nicht bestätigt. Bitte aktualisiere den Auftrag und prüfe den Status.
    </Alert>
    <Button v-if="failure" variant="link" @click="$emit('retry')">Auftrag neu laden</Button>
  </section>
</template>
