/** Load the live candidate review only when an operator starts an assignment. */
import { lazy, Suspense, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../../components/ui/button";
import { useOnline } from "../../lib/online";

const ManualAssignmentDialog = lazy(() => import("./manual-assignment-dialog"));

export type ManualAssignmentProps = {
  jobId: string;
  version: number;
  published: boolean;
  replacement?: { claimId: string; lecturer: string };
};

export function ManualAssignment(props: ManualAssignmentProps) {
  const { i18n } = useTranslation();
  const online = useOnline();
  const [started, setStarted] = useState(false);
  const de = i18n.language.startsWith("de");
  const label = props.replacement
    ? de
      ? "Dozent:in wechseln"
      : "Replace lecturer"
    : de
      ? "Dozent:in zuweisen"
      : "Assign lecturer";
  const trigger = (
    <Button
      variant="secondary"
      disabled={started || !online || (!props.replacement && !props.published)}
      onClick={() => setStarted(true)}
    >
      {label}
    </Button>
  );
  return started ? (
    <Suspense fallback={trigger}>
      <ManualAssignmentDialog {...props} triggerLabel={label} />
    </Suspense>
  ) : (
    trigger
  );
}
