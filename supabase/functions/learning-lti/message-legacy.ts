import type { AuthorizedLaunch } from "./handler.ts";

export function messageClaims(launch: AuthorizedLaunch) {
  const claim = "https://purl.imsglobal.org/spec/lti/claim/";
  return {
    [claim + "message_type"]: launch.deep_link_data
      ? "LtiDeepLinkingRequest"
      : "LtiResourceLinkRequest",
    [claim + "version"]: "1.3.0",
    [claim + "deployment_id"]: launch.id,
    [claim + "target_link_uri"]: launch.target_uri,
    ...(launch.deep_link_data ? {} : {
      [claim + "resource_link"]: { id: launch.resource_link_id ?? launch.id },
      ...(launch.resource_custom &&
          Object.keys(launch.resource_custom).length > 0
        ? { [claim + "custom"]: launch.resource_custom }
        : {}),
    }),
    [claim + "roles"]: [
      "http://purl.imsglobal.org/vocab/lis/v2/membership#" + launch.role,
    ],
    [claim + "context"]: {
      id: launch.context_id,
      type: ["http://purl.imsglobal.org/vocab/lis/v2/course#CourseOffering"],
    },
  };
}

export function tokenClaims() {
  const iat = Math.floor(Date.now() / 1000);
  return { iat, exp: iat + 120, jti: crypto.randomUUID() };
}
