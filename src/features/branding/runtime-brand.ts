/** DOM-free runtime brand holder shared by exporters, download helpers and React providers. */
import { installationBrand } from "../../lib/installation-brand";

type RuntimeBrand = {
  name: string;
  shortName: string;
};

let runtimeBrand: RuntimeBrand = {
  name: installationBrand.name,
  shortName: installationBrand.shortName,
};

/** Read the active runtime brand for non-React exporters and download helpers. */
export function getRuntimeBrand(): RuntimeBrand {
  return runtimeBrand;
}

/** Update the active runtime brand without importing DOM or i18next in utility bundles. */
export function setRuntimeBrand(next: RuntimeBrand) {
  runtimeBrand = {
    name: next.name.trim() || installationBrand.name,
    shortName: next.shortName.trim() || installationBrand.shortName,
  };
}

/** Sanitize the active short brand name for use in download filenames without control-char regexes. */
export function runtimeBrandFilenameStem(): string {
  let out = "";
  let inInvalidRun = false;
  for (const ch of runtimeBrand.shortName) {
    const code = ch.charCodeAt(0);
    const invalid = code <= 0x1f || code === 0x7f || '<>:"/\\|?*'.includes(ch);
    if (invalid) {
      if (!inInvalidRun) {
        out += "_";
        inInvalidRun = true;
      }
    } else {
      out += ch;
      inInvalidRun = false;
    }
  }
  return out.trim().replace(/[. ]+$/, "") || "Luminovia";
}
