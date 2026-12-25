export type StackHint = "ssc" | "soes" | "other";

export interface ProfileConfig {
  projectName: string;
  projectId: string;
  hardwareId: string;
  hwVerMin: number;
  hwVerMax: number;
  target: string;
  fwVersion: string;
  minAllowVersion: string;
  foePacketSize: number;
}

export interface SavedProfile {
  id: string;
  label: string;
  stackHint: StackHint;
  maxSizeBytes: number | null;
  trustedPublicKeyPath: string | null;
  config: ProfileConfig;
}

export interface NearbyConfig {
  jsonPath: string;
  config: ProfileConfig;
}

export interface PackPreviewRequest {
  binPath: string | null;
  projectName: string;
  projectId: string;
  hardwareId: string;
  hwVerMin: number;
  hwVerMax: number;
  target: string;
  fwVersion: string;
  minAllowVersion: string;
  foePacketSize: number;
  maxSizeBytes: number | null;
  outDir: string | null;
  customOutPath: string | null;
}

export interface PackPreviewResult {
  canonicalFilename: string;
  filenameBytes: number;
  filenameValid: boolean;
  resolvedOutPath: string | null;
  binSize: number | null;
  paddingBytes: number;
  finalPayloadSize: number | null;
  finalTotalSize: number | null;
  targetId: number | null;
  targetCanonical: string | null;
  fwVersionFormatted: string | null;
  errors: string[];
  warnings: string[];
}

export interface PackRequest {
  binPath: string;
  projectName: string;
  projectId: string;
  hardwareId: string;
  hwVerMin: number;
  hwVerMax: number;
  target: string;
  fwVersion: string;
  minAllowVersion: string;
  foePacketSize: number;
  outPath: string | null;
  outDir: string | null;
  overwrite: boolean;
  signingKeyPath: string | null;
  publicKeyOutPath: string | null;
}

export interface PackResult {
  outPath: string;
  foeFilename: string;
  filenameBytes: number;
  targetCanonical: string;
  targetId: number;
  fwVersionFormatted: string;
  payloadSize: number;
  paddingBytes: number;
  totalSize: number;
  headerCrc32: string;
  payloadCrc32: string;
  fileSha256: string;
  signed: boolean;
  keyIdHex: string | null;
  publicKeyOutPath: string | null;
}

export interface DerivedKeyInfo {
  keyIdHex: string;
  publicKeyHex: string;
  savedPath: string | null;
}

export interface ProfileMatchResult {
  passed: boolean;
  mismatches: string[];
}

export type FilenameMatchStatus = "ok" | "warn" | "error";

export type SignatureStatus =
  | "unsigned"
  | "present_unverified"
  | "verified"
  | "invalid";

export interface InspectResult {
  efwPath: string;
  actualFilename: string;
  expectedSuffix: string;
  filenameMatchStatus: FilenameMatchStatus;
  filenameMatchMessage: string;
  formatVersion: number;
  headerLength: number;
  projectId: string;
  hardwareId: string;
  hwVerMin: number;
  hwVerMax: number;
  targetId: number;
  targetCanonical: string;
  fwVersionFormatted: string;
  fwVersionHex: string;
  minAllowVersionFormatted: string;
  minAllowVersionHex: string;
  payloadLength: number;
  totalSize: number;
  headerCrc32: string;
  payloadCrc32: string;
  fileSha256: string;
  signatureStatus: SignatureStatus;
  signatureMessage: string;
  keyIdHex: string | null;
  profileCheck: ProfileMatchResult | null;
}

export interface UnpackResult {
  outBinPath: string;
  payloadLength: number;
  payloadSha256: string;
}

export interface MergeSegmentInput {
  id: string;
  path: string;
  addr: string | null;
}

export interface MergeWordInput {
  id: string;
  addr: string;
  value: string;
}

export interface MergeConfig {
  segments: MergeSegmentInput[];
  words: MergeWordInput[];
  bigEndian: boolean;
  flashBase: string | null;
  flashSize: string | null;
  fill: number;
  hexOut: string | null;
  binOut: string | null;
}

export interface MergeRequest {
  config: MergeConfig;
  overwrite: boolean;
}

export type RegionKind = "bin" | "hex" | "word";

export interface AnalyzedRegion {
  id: string;
  label: string;
  kind: RegionKind;
  startAddr: number;
  endAddr: number;
  size: number;
  sourcePath: string | null;
}

export interface OverlapIssue {
  regionA: string;
  regionB: string;
  overlapStartHex: string;
  overlapEndHex: string;
  message: string;
}

export interface MergeAnalysis {
  regions: AnalyzedRegion[];
  minAddr: number | null;
  maxEnd: number | null;
  flashBase: number | null;
  flashSize: number | null;
  overlaps: OverlapIssue[];
  outOfBounds: string[];
  errors: string[];
  valid: boolean;
}

export interface MergeResult {
  hexOutPath: string | null;
  binOutPath: string | null;
  hexSize: number | null;
  binSize: number | null;
  segmentCount: number;
  minAddrHex: string;
  maxEndHex: string;
}

export interface EsiDeviceSummary {
  index: number;
  name: string;
  typeName: string;
  productCode: string;
  revisionNo: string;
}

export interface EsiConvertRequest {
  esiPath: string;
  deviceSelector: string | null;
  eepromSize: number | null;
  serial: number;
  symbol: string;
  binOutPath: string | null;
  cHeaderOutPath: string | null;
  compareBinPath: string | null;
  ignoreSerial: boolean;
  semanticCompare: boolean;
}

export interface EsiConvertResult {
  deviceName: string;
  siiSize: number;
  binOutPath: string | null;
  cHeaderOutPath: string | null;
  binSha256: string;
  comparePassed: boolean | null;
  compareSummary: string | null;
  compareDiffs: string[];
}

export interface AppInfo {
  appVersion: string;
  efwSpecVersion: string;
  platform: string;
}
