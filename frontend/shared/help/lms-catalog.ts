import { loadLmsHelpGuides, type GuideModule } from './guide'

export function loadLmsHelpCatalog(): Promise<GuideModule[]> {
  return loadLmsHelpGuides()
}
