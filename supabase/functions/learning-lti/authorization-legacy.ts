import type { ProtocolRequest } from "./handler.ts";
const hint = /^[a-f0-9]{64}$/;
const opaque = (value: unknown, capacity: number): value is string =>
  typeof value === "string" && value.length > 0 && value.length <= capacity &&
  !Array.from(value).some((character) =>
    character.charCodeAt(0) < 32 || character.charCodeAt(0) === 127
  );

export function authorization(
  body: Record<string, unknown>,
  httpsUrl: (value: string) => URL,
): ProtocolRequest | null {
  if (
    body.scope !== "openid" || body.response_type !== "id_token" ||
    body.response_mode !== "form_post" || body.prompt !== "none" ||
    !opaque(body.client_id, 255) || !opaque(body.redirect_uri, 1500) ||
    !opaque(body.login_hint, 64) || !hint.test(body.login_hint) ||
    !opaque(body.lti_message_hint, 64) || !hint.test(body.lti_message_hint) ||
    !opaque(body.nonce, 255) || !opaque(body.state, 2048)
  ) return null;
  httpsUrl(body.redirect_uri);
  const {
    client_id,
    redirect_uri,
    login_hint,
    lti_message_hint,
    nonce,
    state,
  } = body;
  return {
    client_id,
    redirect_uri,
    login_hint,
    lti_message_hint,
    nonce,
    state,
  };
}
