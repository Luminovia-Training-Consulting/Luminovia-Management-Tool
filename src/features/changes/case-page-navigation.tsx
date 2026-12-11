/** Navigation for the single active page in each assignment case list. */
import { useTranslation } from "react-i18next";
import { Button } from "../../components/ui/button";
import type { AssignmentChangeCaseCursor } from "./schema";
import type { useCasePageNavigation } from "./use-case-page-navigation";

/** Keep the return path available when a subsequent page could not load. */
export function CasePageNavigation({
  navigation,
  nextCursor,
}: {
  navigation: ReturnType<typeof useCasePageNavigation>;
  nextCursor?: AssignmentChangeCaseCursor | null;
}) {
  const { t } = useTranslation("changes");
  if (!navigation.hasPrevious && !nextCursor) return null;
  return (
    <nav className="changes-controls" aria-label={t("casePages")}>
      {navigation.hasPrevious && (
        <Button type="button" variant="secondary" onClick={navigation.previous}>
          {t("newerRequests")}
        </Button>
      )}
      {nextCursor && (
        <Button
          type="button"
          variant="secondary"
          onClick={() => navigation.next(nextCursor)}
        >
          {t("olderRequests")}
        </Button>
      )}
    </nav>
  );
}
