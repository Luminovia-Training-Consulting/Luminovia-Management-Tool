import { validateAvatar } from "./canonical-png";
const variants = {
  icon_192: { side: 192, limit: 262_144 },
  icon_512: { side: 512, limit: 1_000_000 },
  maskable_512: { side: 512, limit: 1_000_000 },
} as const;

type Variant = keyof typeof variants;
export type AcademyPwaImages = Record<Variant, Blob>;

/** Create ordinary sizes and fit the logo inside the maskable safe area. */
export async function prepareAcademyPwaImages(
  file: File,
  themeColor: string,
): Promise<AcademyPwaImages> {
  if (file.type !== "image/png" || file.size > variants.icon_512.limit)
    throw new Error("invalid_icon");
  const { width, height } = await validateAvatar(
    new Uint8Array(await file.arrayBuffer()),
    variants.icon_512.limit + 1,
  );
  if (width !== 512 || height !== 512) throw new Error("invalid_icon");
  const image = await createImageBitmap(file);
  try {
    async function render(variant: Exclude<Variant, "icon_512">) {
      const { side, limit } = variants[variant];
      const canvas = document.createElement("canvas");
      canvas.width = canvas.height = side;
      const context = canvas.getContext("2d", {
        alpha: variant !== "maskable_512",
      });
      if (!context) throw new Error("invalid_icon");
      if (variant === "maskable_512") {
        context.fillStyle = themeColor;
        context.fillRect(0, 0, side, side);
        // The full square fits inside the central circle with a radius of 40%.
        const inset = side * 0.23;
        context.drawImage(
          image,
          inset,
          inset,
          side - 2 * inset,
          side - 2 * inset,
        );
      } else {
        context.drawImage(image, 0, 0, side, side);
      }
      const result = await new Promise<Blob | null>((resolve) =>
        canvas.toBlob(resolve, "image/png"),
      );
      if (!result || result.size > limit) throw new Error("invalid_icon");
      return result;
    }
    const [small, maskable] = await Promise.all([
      render("icon_192"),
      render("maskable_512"),
    ]);
    return { icon_192: small, icon_512: file, maskable_512: maskable };
  } finally {
    image.close();
  }
}
