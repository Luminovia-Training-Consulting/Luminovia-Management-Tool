import { computed, ref } from 'vue'
import { downloadDocument } from '~/lib/document-download'
import type { PeopleContext, PersonDetails } from '~/lib/people-details'

export type ProfileDocumentRef = { id: string; current_version_id: string; name: string }

type UsePersonProfileDocumentsOptions = {
  getContext: () => PeopleContext | undefined
  getOwnerId: () => string | undefined
  getDetails: () => PersonDetails | undefined
  getConfig: () => Parameters<typeof downloadDocument>[0]['config']
}

export function usePersonProfileDocuments(options: UsePersonProfileDocumentsOptions) {
  const downloading = ref('')
  const downloadError = ref('')

  const profileCertificates = computed<ProfileDocumentRef[]>(() => {
    const value = options.getDetails()
    if (!value || !('certificates' in value) || !Array.isArray(value.certificates)) return []
    const items: unknown[] = value.certificates
    return items.filter(
      (item): item is ProfileDocumentRef =>
        typeof item === 'object' &&
        item !== null &&
        'id' in item &&
        typeof item.id === 'string' &&
        'current_version_id' in item &&
        typeof item.current_version_id === 'string' &&
        'name' in item &&
        typeof item.name === 'string',
    )
  })

  function resetDocuments() {
    downloading.value = ''
    downloadError.value = ''
  }

  async function downloadProfileFile(file: { id: string; current_version_id: string }) {
    const active = options.getContext()
    const ownerId = options.getOwnerId()
    if (!active || !ownerId || active.signal.aborted || downloading.value) return
    downloading.value = file.id
    downloadError.value = ''
    try {
      await downloadDocument({
        ...active,
        config: options.getConfig(),
        documentId: file.id,
        ownerId,
        expectedVersionId: file.current_version_id,
      })
    } catch {
      if (!active.signal.aborted) downloadError.value = file.id
    } finally {
      if (!active.signal.aborted) downloading.value = ''
    }
  }

  return {
    downloading,
    downloadError,
    profileCertificates,
    resetDocuments,
    downloadProfileFile,
  }
}
