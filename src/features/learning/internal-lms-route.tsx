/** Wait for the shared installation flag before any internal LMS data view mounts. */
import type { ReactNode } from "react";
import { ErrorState, Loading } from "../../components/common";
import { PageNotFound } from "../../components/page-not-found";
import { portalInternalEdition } from "../../lib/installation-brand";
import { useOnline } from "../../lib/online";
import { useInternalLmsAvailabilityQuery } from "./platform-lms-access";

export function InternalLmsRoute({
  children,
  academy = false,
}: {
  children: ReactNode;
  academy?: boolean;
}) {
  const online = useOnline();
  const availability = useInternalLmsAvailabilityQuery(!academy);
  // Academy routes have their own installation and licence boundary.
  if (academy || !portalInternalEdition) return children;
  if (availability.data === false) return <PageNotFound />;
  // Preserve the route's offline behavior without waiting for a network read.
  if (availability.data === true || !online) return children;
  if (availability.isError)
    return <ErrorState retry={() => void availability.refetch()} />;
  return <Loading />;
}
