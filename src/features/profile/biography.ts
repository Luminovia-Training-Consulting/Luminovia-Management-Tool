/** Older profiles can contain one or both translations. Keep one stable value across UI languages. */
export function biography(profile: {
  bio_de?: string | null;
  bio_en?: string | null;
}) {
  return profile.bio_de?.trim() || profile.bio_en?.trim() || "";
}
