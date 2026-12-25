import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import type {
  AppInfo,
  DerivedKeyInfo,
  EsiConvertRequest,
  EsiConvertResult,
  EsiDeviceSummary,
  InspectResult,
  MergeAnalysis,
  MergeConfig,
  MergeRequest,
  MergeResult,
  NearbyConfig,
  PackPreviewRequest,
  PackPreviewResult,
  PackRequest,
  PackResult,
  ProfileConfig,
  SavedProfile,
  UnpackResult,
} from "../types/ipc";

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export interface FileFilter {
  name: string;
  extensions: string[];
}

export async function pickSingleFile(options: {
  title: string;
  filters?: FileFilter[];
}): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const result = await open({
    title: options.title,
    multiple: false,
    directory: false,
    filters: options.filters,
  });
  return typeof result === "string" ? result : null;
}

export async function pickMultipleFiles(options: {
  title: string;
  filters?: FileFilter[];
}): Promise<string[]> {
  if (!isTauriRuntime()) return [];
  const result = await open({
    title: options.title,
    multiple: true,
    directory: false,
    filters: options.filters,
  });
  if (Array.isArray(result)) return result;
  if (typeof result === "string") return [result];
  return [];
}

export async function pickDirectory(title: string): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const result = await open({
    title,
    multiple: false,
    directory: true,
  });
  return typeof result === "string" ? result : null;
}

export async function pickSaveFile(options: {
  title: string;
  defaultPath?: string;
  filters?: FileFilter[];
}): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const result = await save({
    title: options.title,
    defaultPath: options.defaultPath,
    filters: options.filters,
  });
  return result ?? null;
}

export const api = {
  listProfiles(): Promise<SavedProfile[]> {
    return invoke<SavedProfile[]>("list_profiles", {});
  },

  saveProfile(profile: SavedProfile): Promise<SavedProfile> {
    return invoke<SavedProfile>("save_profile", { profile });
  },

  deleteProfile(id: string): Promise<void> {
    return invoke<void>("delete_profile", { id });
  },

  importEfwJson(path: string): Promise<ProfileConfig> {
    return invoke<ProfileConfig>("import_efw_json", { path });
  },

  exportEfwJson(
    path: string,
    config: ProfileConfig,
    overwrite: boolean,
  ): Promise<string> {
    return invoke<string>("export_efw_json", { path, config, overwrite });
  },

  detectNearbyEfwJson(binPath: string): Promise<NearbyConfig | null> {
    return invoke<NearbyConfig | null>("detect_nearby_efw_json", { binPath });
  },

  previewPack(req: PackPreviewRequest): Promise<PackPreviewResult> {
    return invoke<PackPreviewResult>("preview_pack", { req });
  },

  packEfw(req: PackRequest): Promise<PackResult> {
    return invoke<PackResult>("pack_efw", { req });
  },

  derivePublicKey(
    signingKeyPath: string,
    publicKeyOutPath?: string | null,
  ): Promise<DerivedKeyInfo> {
    return invoke<DerivedKeyInfo>("derive_public_key", {
      signingKeyPath,
      publicKeyOutPath: publicKeyOutPath ?? null,
    });
  },

  inspectEfw(
    efwPath: string,
    publicKeyPath?: string | null,
    expectedProfile?: ProfileConfig | null,
  ): Promise<InspectResult> {
    return invoke<InspectResult>("inspect_efw", {
      efwPath,
      publicKeyPath: publicKeyPath ?? null,
      expectedProfile: expectedProfile ?? null,
    });
  },

  unpackEfw(
    efwPath: string,
    outBinPath: string,
    overwrite: boolean,
    publicKeyPath?: string | null,
  ): Promise<UnpackResult> {
    return invoke<UnpackResult>("unpack_efw", {
      efwPath,
      outBinPath,
      overwrite,
      publicKeyPath: publicKeyPath ?? null,
    });
  },

  importMergeJson(path: string): Promise<MergeConfig> {
    return invoke<MergeConfig>("import_merge_json", { path });
  },

  exportMergeJson(
    path: string,
    config: MergeConfig,
    overwrite: boolean,
  ): Promise<string> {
    return invoke<string>("export_merge_json", { path, config, overwrite });
  },

  analyzeMerge(req: MergeRequest): Promise<MergeAnalysis> {
    return invoke<MergeAnalysis>("analyze_merge", { req });
  },

  executeMerge(req: MergeRequest): Promise<MergeResult> {
    return invoke<MergeResult>("execute_merge", { req });
  },

  parseEsiDevices(esiPath: string): Promise<EsiDeviceSummary[]> {
    return invoke<EsiDeviceSummary[]>("parse_esi_devices", { esiPath });
  },

  convertEsiToSii(req: EsiConvertRequest): Promise<EsiConvertResult> {
    return invoke<EsiConvertResult>("convert_esi_to_sii", { req });
  },

  revealInFolder(path: string): Promise<void> {
    return invoke<void>("reveal_in_folder", { path });
  },

  getAppInfo(): Promise<AppInfo> {
    return invoke<AppInfo>("get_app_info", {});
  },
};
