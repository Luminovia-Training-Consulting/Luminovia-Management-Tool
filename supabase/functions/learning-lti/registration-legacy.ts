import { bounded } from "./tool-jwt.ts";
import type { ToolConfiguration } from "./dynamic-registration.ts";
type Json = Record<string, unknown>;
const object = (value: unknown): value is Json =>
  !!value && typeof value === "object" && !Array.isArray(value);
export function requestedTool(
  value: unknown,
  toolConfiguration: string,
  https: (value: unknown) => URL | null,
): ToolConfiguration | null {
  if (!object(value)) return null;
  const extension = value[toolConfiguration];
  if (
    !object(extension) || !bounded(value.client_name, 140) ||
    value.application_type !== "web" ||
    value.token_endpoint_auth_method !== "private_key_jwt" ||
    !Array.isArray(value.response_types) ||
    !value.response_types.includes("id_token") ||
    !Array.isArray(value.grant_types) ||
    !value.grant_types.includes("implicit") ||
    !value.grant_types.includes("client_credentials") ||
    !Array.isArray(value.redirect_uris) || value.redirect_uris.length < 1 ||
    value.redirect_uris.length > 10 ||
    !bounded(value.scope ?? "openid", 2048)
  ) return null;

  const login = https(value.initiate_login_uri);
  const redirect = https(value.redirect_uris[0]);
  const jwks = https(value.jwks_uri);
  const target = https(extension.target_link_uri);
  if (
    !login || !redirect || !target || !jwks || extension.domain !== target.host
  ) return null;
  const messages = extension.messages ?? [];
  if (
    !Array.isArray(messages) || messages.length > 15 ||
    messages.some((message) => !object(message))
  ) return null;
  const pickerMessage = messages.find((message) =>
    message.type === "LtiDeepLinkingRequest"
  );
  const picker = pickerMessage
    ? https(pickerMessage.target_link_uri ?? extension.target_link_uri)
    : null;
  if (pickerMessage && !picker) return null;
  return {
    title: value.client_name,
    login: value.initiate_login_uri as string,
    redirect: value.redirect_uris[0] as string,
    target: extension.target_link_uri as string,
    jwks: value.jwks_uri as string,
    picker: picker
      ? (pickerMessage.target_link_uri ?? extension.target_link_uri) as string
      : null,
    scopes: [
      ...new Set(String(value.scope ?? "").split(/\s+/).filter(Boolean)),
    ],
  };
}
