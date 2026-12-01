import { sessionCacheBoundary } from "../auth/session-cache-boundary";

type AuthSession = { user: { id: string }; access_token: string } | null;

/** Bind an LTI browser handoff to one validated actor and native Auth session. */
export function ltiSessionMatches(expected: AuthSession, current: AuthSession) {
  const expectedBoundary = ltiSessionBoundary(expected?.access_token);
  const currentBoundary = ltiSessionBoundary(current?.access_token);
  return Boolean(
    expected &&
    current &&
    expectedBoundary &&
    currentBoundary &&
    expected.user.id === current.user.id &&
    expectedBoundary === currentBoundary,
  );
}

export function ltiSessionBoundary(accessToken: string | undefined) {
  return sessionCacheBoundary(accessToken);
}
