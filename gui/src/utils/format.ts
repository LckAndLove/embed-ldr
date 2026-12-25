export function formatError(err: unknown): string {
  if (typeof err === "string") return err;
  if (err instanceof Error) return err.message;
  if (err && typeof err === "object" && "message" in err) {
    const msg = (err as { message?: unknown }).message;
    if (typeof msg === "string") return msg;
  }
  return String(err);
}

export function basename(filePath: string): string {
  const normalized = filePath.replace(/\\/g, "/");
  const idx = normalized.lastIndexOf("/");
  return idx >= 0 ? normalized.slice(idx + 1) : normalized;
}

export function dirname(filePath: string): string {
  const idx = Math.max(filePath.lastIndexOf("/"), filePath.lastIndexOf("\\"));
  return idx > 0 ? filePath.slice(0, idx) : "";
}

export function stem(filePath: string): string {
  const name = basename(filePath);
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(0, dot) : name;
}

export function extensionLower(filePath: string): string {
  const name = basename(filePath);
  const dot = name.lastIndexOf(".");
  return dot >= 0 ? name.slice(dot + 1).toLowerCase() : "";
}

export function formatBytes(bytes: number | null | undefined): string {
  if (bytes == null || Number.isNaN(bytes)) return "—";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) {
    return `${(bytes / 1024).toFixed(2)} KB (${bytes.toLocaleString("en-US")} B)`;
  }
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB (${bytes.toLocaleString("en-US")} B)`;
}

export function formatBytesCompact(bytes: number | null | undefined): string {
  if (bytes == null || Number.isNaN(bytes)) return "—";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export function formatHex32(val: number): string {
  const unsigned = val >>> 0;
  return `0x${unsigned.toString(16).toUpperCase().padStart(8, "0")}`;
}

export function utf8ByteLength(str: string): number {
  return new TextEncoder().encode(str).length;
}

export function isNonZeroVersion(version: string): boolean {
  const trimmed = version.trim();
  if (!trimmed) return false;
  const cleaned = trimmed.replace(/^[vV]/, "");
  if (/^0x[0-9a-fA-F]+$/.test(cleaned)) {
    return parseInt(cleaned, 16) !== 0;
  }
  if (/^\d+$/.test(cleaned)) {
    return parseInt(cleaned, 10) !== 0;
  }
  const parts = cleaned.split(".");
  return parts.some((p) => {
    const n = Number(p);
    return Number.isFinite(n) && n !== 0;
  });
}

/**
 * Increments the patch component (3rd field in M.m.p.b, or last field if fewer).
 */
export function bumpPatchVersion(version: string): string {
  const trimmed = version.trim().replace(/^[vV]/, "");
  if (!trimmed) return "1.0.1.0";
  const parts = trimmed.split(".");
  if (parts.every((p) => /^\d+$/.test(p)) && parts.length >= 1 && parts.length <= 4) {
    const nums = parts.map((p) => parseInt(p, 10));
    while (nums.length < 4) nums.push(0);
    const patchIdx = 2;
    const nextPatch = (nums[patchIdx] ?? 0) + 1;
    if (nextPatch <= 255) {
      nums[patchIdx] = nextPatch;
    } else {
      nums[patchIdx] = 0;
      nums[1] = Math.min(255, (nums[1] ?? 0) + 1);
    }
    return nums.join(".");
  }
  return "1.0.1.0";
}

export function isStandardTarget(target: string): boolean {
  const upper = target.trim().toUpperCase();
  return upper === "MCU" || upper === "FPGA" || upper === "SII" || upper === "EEPROM";
}

export function buildFallbackFilename(
  projectName: string,
  target: string,
  fwVersion: string,
): string {
  const proj = projectName.trim() || "PROJECT";
  const tgt = target.trim().toUpperCase() || "MCU";
  const rawVer = fwVersion.trim().replace(/^[vV]/, "") || "1.0.0.0";
  const parts = rawVer.split(".");
  const ver =
    parts.every((p) => /^\d+$/.test(p)) && parts.length <= 4
      ? [...parts, "0", "0", "0", "0"].slice(0, 4).join(".")
      : rawVer;
  return `${proj}_${tgt}_V${ver}.efw`;
}

export function createClientId(prefix = "id"): string {
  if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
    return `${prefix}_${crypto.randomUUID().slice(0, 8)}`;
  }
  return `${prefix}_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 7)}`;
}

export async function copyToClipboard(text: string): Promise<boolean> {
  try {
    if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // Fallback below
  }
  try {
    const ta = document.createElement("textarea");
    ta.value = text;
    ta.style.position = "fixed";
    ta.style.opacity = "0";
    ta.style.pointerEvents = "none";
    document.body.appendChild(ta);
    ta.select();
    const ok = document.execCommand("copy");
    document.body.removeChild(ta);
    return ok;
  } catch {
    return false;
  }
}
