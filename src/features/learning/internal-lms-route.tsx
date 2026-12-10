/** Wait for the shared installation flag before any internal LMS data view mounts. */
import { createContext, useContext, type ReactNode } from "react";
import { ErrorState, Loading } from "../../components/common";
import { PageNotFound } from "../../components/page-not-found";
import { portalInternalEdition } from "../../lib/installation-brand";
import { useOnline } from "../../lib/online";
import { useInternalLmsAvailabilityQuery } from "./platform-lms-access";

const LmsAccessChecked = createContext(false);

export function InternalLmsRoute({
  children,
  academy = false,
}: {
  children: ReactNode;
  academy?: boolean;
}) {
  // Academy routes have their own installation and licence boundary.
  const checked = useContext(LmsAccessChecked);
  if (checked || academy || !portalInternalEdition) return children;
  return (
    <CheckInternalLmsAvailability>{children}</CheckInternalLmsAvailability>
  );
}

function CheckInternalLmsAvailability({ children }: { children: ReactNode }) {
  const online = useOnline();
  const availability = useInternalLmsAvailabilityQuery();
  if (availability.data === false) return <PageNotFound />;
  // Preserve the route's offline behavior without waiting for a network read.
  if (availability.data === true || !online)
    return (
      <LmsAccessChecked.Provider value>{children}</LmsAccessChecked.Provider>
    );
  if (availability.isError)
    return <ErrorState retry={() => void availability.refetch()} />;
  return <Loading />;
}
