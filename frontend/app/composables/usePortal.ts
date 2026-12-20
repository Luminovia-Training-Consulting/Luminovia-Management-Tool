import { useNuxtApp } from '#app'
import type { SupabaseClient } from '@supabase/supabase-js'

export function usePortal(): SupabaseClient | null {
  return useNuxtApp().$portal
}
