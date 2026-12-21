import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { uploadDocument } from './document-upload'
import type { ProfileFile } from './profile'

export { acceptedFiles, uploadFailure } from './document-upload'

export async function uploadProfileFile(
  client: SupabaseClient,
  session: Session,
  config: { supabaseUrl: string; supabasePublishableKey: string },
  kind: ProfileFile['kind'],
  file: File,
  request: string,
  caller: AbortSignal,
) {
  return uploadDocument(client, session, config, { scope: 'personal', kind }, file, request, caller)
}
