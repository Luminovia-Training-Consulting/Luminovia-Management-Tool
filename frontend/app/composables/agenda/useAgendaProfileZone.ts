import { onUnmounted, ref, watch, type ComputedRef } from 'vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { readProfile, type Profile } from '~/lib/profile'
import { scopedRpc } from '~/lib/scoped-rpc'
import { validZone } from '../../../shared/courses/dates'

export function useAgendaProfileZone(
  actorId: ComputedRef<string>,
  rolesLoaded: ComputedRef<boolean>,
  isGuestOnly: ComputedRef<boolean>,
) {
  const client = usePortal()
  const { session } = usePortalAuth()
  const zone = ref(Intl.DateTimeFormat().resolvedOptions().timeZone)
  let zoneLoadController: AbortController | undefined
  let zoneSaveController: AbortController | undefined
  let lastProfileZone = ''
  let profileZoneLoaded = false

  onUnmounted(() => {
    zoneLoadController?.abort()
    zoneSaveController?.abort()
  })

  watch(
    [actorId, () => Boolean(client), rolesLoaded, isGuestOnly],
    async ([uid, hasClient, loaded, guestOnly]) => {
      zoneLoadController?.abort()
      zoneSaveController?.abort()
      zoneLoadController = undefined
      zoneSaveController = undefined
      if (!uid || !hasClient || !session.value) {
        lastProfileZone = ''
        profileZoneLoaded = false
        return
      }
      if (!loaded || guestOnly) return
      const currentSession = session.value
      const ctrl = new AbortController()
      zoneLoadController = ctrl
      try {
        const profile: Profile = await readProfile(client!, currentSession, ctrl.signal)
        if (ctrl.signal.aborted || actorId.value !== uid) return
        profileZoneLoaded = true
        if (profile.time_zone && validZone(profile.time_zone)) {
          lastProfileZone = profile.time_zone
          if (zone.value !== profile.time_zone) zone.value = profile.time_zone
        }
      } catch {
        if (!ctrl.signal.aborted) profileZoneLoaded = false
      } finally {
        if (zoneLoadController === ctrl) zoneLoadController = undefined
      }
    },
    { immediate: true },
  )

  watch(zone, async (nextZone) => {
    if (
      !profileZoneLoaded ||
      !actorId.value ||
      !client ||
      !session.value ||
      isGuestOnly.value ||
      !validZone(nextZone) ||
      nextZone === lastProfileZone
    ) {
      return
    }
    const uid = actorId.value
    const currentSession = session.value
    zoneSaveController?.abort()
    const ctrl = new AbortController()
    zoneSaveController = ctrl
    try {
      await scopedRpc(
        { client, session: currentSession, signal: ctrl.signal, permissions: [] },
        'save_account_profile',
        { p_payload: { time_zone: nextZone } },
      )
      if (!ctrl.signal.aborted && actorId.value === uid) {
        lastProfileZone = nextZone
      }
    } catch {
      // Keep the chosen display zone locally if profile persistence is unavailable or denied.
    } finally {
      if (zoneSaveController === ctrl) zoneSaveController = undefined
    }
  })

  return { zone }
}
