import { loadHelpCatalogue, type HelpCatalogue } from './guide'

export function loadInternalHelpCatalogue(): Promise<HelpCatalogue> {
  return loadHelpCatalogue('internal')
}
