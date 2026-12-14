/** A failed worker request cannot establish non-delivery. Never release a
 * reservation merely because the response to an Auth request was lost. */
export async function invitationRejected(
    error: unknown,
    classify?: (error: unknown) => Promise<boolean>,
): Promise<boolean> {
    if (classify) return classify(error);
    const legacy = await import("./invitation-rejection-legacy.ts");
    return legacy.definiteInvitationRejection(error);
}
