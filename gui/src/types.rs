use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProfileConfig {
    pub project_name: String,
    pub project_id: String,
    pub hardware_id: String,
    pub hw_ver_min: u16,
    pub hw_ver_max: u16,
    pub target: String,
    pub fw_version: String,
    pub min_allow_version: String,
    pub foe_packet_size: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SavedProfile {
    pub id: String,
    pub label: String,
    pub stack_hint: String,
    pub max_size_bytes: Option<u64>,
    pub trusted_public_key_path: Option<String>,
    pub config: ProfileConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NearbyConfig {
    pub json_path: String,
    pub config: ProfileConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackPreviewRequest {
    pub bin_path: Option<String>,
    pub project_name: String,
    pub project_id: String,
    pub hardware_id: String,
    pub hw_ver_min: u16,
    pub hw_ver_max: u16,
    pub target: String,
    pub fw_version: String,
    pub min_allow_version: String,
    pub foe_packet_size: u32,
    pub max_size_bytes: Option<u64>,
    pub out_dir: Option<String>,
    pub custom_out_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackPreviewResult {
    pub canonical_filename: String,
    pub filename_bytes: usize,
    pub filename_valid: bool,
    pub resolved_out_path: Option<String>,
    pub bin_size: Option<u64>,
    pub padding_bytes: usize,
    pub final_payload_size: Option<u64>,
    pub final_total_size: Option<u64>,
    pub target_id: Option<u16>,
    pub target_canonical: Option<String>,
    pub fw_version_formatted: Option<String>,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackRequest {
    pub bin_path: String,
    pub project_name: String,
    pub project_id: String,
    pub hardware_id: String,
    pub hw_ver_min: u16,
    pub hw_ver_max: u16,
    pub target: String,
    pub fw_version: String,
    pub min_allow_version: String,
    pub foe_packet_size: u32,
    pub out_path: Option<String>,
    pub out_dir: Option<String>,
    pub overwrite: bool,
    pub signing_key_path: Option<String>,
    pub public_key_out_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackResult {
    pub out_path: String,
    pub foe_filename: String,
    pub filename_bytes: usize,
    pub target_canonical: String,
    pub target_id: u16,
    pub fw_version_formatted: String,
    pub payload_size: u64,
    pub padding_bytes: usize,
    pub total_size: u64,
    pub header_crc32: String,
    pub payload_crc32: String,
    pub file_sha256: String,
    pub signed: bool,
    pub key_id_hex: Option<String>,
    pub public_key_out_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DerivedKeyInfo {
    pub key_id_hex: String,
    pub public_key_hex: String,
    pub saved_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileMatchResult {
    pub passed: bool,
    pub mismatches: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InspectResult {
    pub efw_path: String,
    pub actual_filename: String,
    pub expected_suffix: String,
    pub filename_match_status: String,
    pub filename_match_message: String,
    pub format_version: u16,
    pub header_length: u16,
    pub project_id: String,
    pub hardware_id: String,
    pub hw_ver_min: u16,
    pub hw_ver_max: u16,
    pub target_id: u16,
    pub target_canonical: String,
    pub fw_version_formatted: String,
    pub fw_version_hex: String,
    pub min_allow_version_formatted: String,
    pub min_allow_version_hex: String,
    pub payload_length: u64,
    pub total_size: u64,
    pub header_crc32: String,
    pub payload_crc32: String,
    pub file_sha256: String,
    pub signature_status: String,
    pub signature_message: String,
    pub key_id_hex: Option<String>,
    pub profile_check: Option<ProfileMatchResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnpackResult {
    pub out_bin_path: String,
    pub payload_length: u64,
    pub payload_sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MergeSegmentInput {
    pub id: String,
    pub path: String,
    pub addr: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MergeWordInput {
    pub id: String,
    pub addr: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MergeConfig {
    pub segments: Vec<MergeSegmentInput>,
    pub words: Vec<MergeWordInput>,
    pub big_endian: bool,
    pub flash_base: Option<String>,
    pub flash_size: Option<String>,
    pub fill: u8,
    pub hex_out: Option<String>,
    pub bin_out: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeRequest {
    pub config: MergeConfig,
    pub overwrite: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalyzedRegion {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub start_addr: u64,
    pub end_addr: u64,
    pub size: u64,
    pub source_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlapIssue {
    pub region_a: String,
    pub region_b: String,
    pub overlap_start_hex: String,
    pub overlap_end_hex: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeAnalysis {
    pub regions: Vec<AnalyzedRegion>,
    pub min_addr: Option<u64>,
    pub max_end: Option<u64>,
    pub flash_base: Option<u64>,
    pub flash_size: Option<u64>,
    pub overlaps: Vec<OverlapIssue>,
    pub out_of_bounds: Vec<String>,
    pub errors: Vec<String>,
    pub valid: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeResult {
    pub hex_out_path: Option<String>,
    pub bin_out_path: Option<String>,
    pub hex_size: Option<u64>,
    pub bin_size: Option<u64>,
    pub segment_count: usize,
    pub min_addr_hex: String,
    pub max_end_hex: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EsiDeviceSummary {
    pub index: usize,
    pub name: String,
    pub type_name: String,
    pub product_code: String,
    pub revision_no: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EsiConvertRequest {
    pub esi_path: String,
    pub device_selector: Option<String>,
    pub eeprom_size: Option<u32>,
    pub serial: u32,
    pub symbol: String,
    pub bin_out_path: Option<String>,
    pub c_header_out_path: Option<String>,
    pub compare_bin_path: Option<String>,
    pub ignore_serial: bool,
    pub semantic_compare: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EsiConvertResult {
    pub device_name: String,
    pub sii_size: usize,
    pub bin_out_path: Option<String>,
    pub c_header_out_path: Option<String>,
    pub bin_sha256: String,
    pub compare_passed: Option<bool>,
    pub compare_summary: Option<String>,
    pub compare_diffs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub app_version: String,
    pub efw_spec_version: String,
    pub platform: String,
}
