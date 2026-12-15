// Local compatibility for the mixed Edge handler. The self-host package
// installs the standalone source here because its runtime mounts only files/.
export {
  crc32,
  LEGACY_MAX_AVATAR_SIZE,
  MAX_AVATAR_SIZE,
  validateAvatar,
} from "../../../src/lib/canonical-png.ts";
