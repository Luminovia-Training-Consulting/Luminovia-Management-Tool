import { loadHelpCatalogue, type HelpCatalogue } from './guide'

export function loadAcademyHelpCatalogue(): Promise<HelpCatalogue> {
  return loadHelpCatalogue('academy')
}
