import { useEffect, useMemo, useRef, useState } from "react";
import {
  api,
  isTauriRuntime,
  pickDirectory,
  pickSaveFile,
  pickSingleFile,
} from "../api/tauri";
import { CopyPill } from "../components/CopyPill";
import { DropZone } from "../components/DropZone";
import {
  IconAlertTriangle,
  IconArrowRight,
  IconChevron,
  IconFolderOpen,
  IconInfo,
  IconKey,
  IconLock,
  IconPlus,
  IconX,
} from "../components/Icons";
import type {
  DerivedKeyInfo,
  NearbyConfig,
  PackPreviewResult,
  PackResult,
  ProfileConfig,
  SavedProfile,
  StackHint,
} from "../types/ipc";
import {
  basename,
  buildFallbackFilename,
  bumpPatchVersion,
  formatBytes,
  formatError,
  isNonZeroVersion,
  isStandardTarget,
  utf8ByteLength,
} from "../utils/format";

export interface PackViewProps {
  profiles: SavedProfile[];
  activeProfileId: string | null;
  onSelectProfile: (id: string) => void;
  onOpenProfileModal: (editId: string | null) => void;
  onDeleteProfile: (id: string) => Promise<void>;
  onSaveConfigAsProfile: (config: ProfileConfig, suggestedLabel: string) => Promise<void>;
  productionLock: boolean;
  prefillSii: { binPath: string; nonce: number } | null;
  onInspectEfw: (efwPath: string) => void;
}

const DEFAULT_CONFIG: ProfileConfig = {
  projectName: "SERVO_DRV",
  projectId: "0x10010001",
  hardwareId: "0x00000001",
  hwVerMin: 1,
  hwVerMax: 1,
  target: "MCU",
  fwVersion: "1.0.0.0",
  minAllowVersion: "0",
  foePacketSize: 0,
};

export function PackView({
  profiles,
  activeProfileId,
  onSelectProfile,
  onOpenProfileModal,
  onDeleteProfile,
  onSaveConfigAsProfile,
  productionLock,
  prefillSii,
  onInspectEfw,
}: PackViewProps) {
  const activeProfile = useMemo(
    () => profiles.find((p) => p.id === activeProfileId) ?? null,
    [profiles, activeProfileId],
  );

  const [config, setConfig] = useState<ProfileConfig>(DEFAULT_CONFIG);
  const [stackHint, setStackHint] = useState<StackHint>("ssc");
  const [maxSizeBytes, setMaxSizeBytes] = useState<number | null>(null);
  const [maxSizeInput, setMaxSizeInput] = useState<string>("");
  const [customTargetMode, setCustomTargetMode] = useState(false);

  const [binPath, setBinPath] = useState<string | null>(null);
  const [nearbyConfig, setNearbyConfig] = useState<NearbyConfig | null>(null);
  const [nearbyNotice, setNearbyNotice] = useState<string | null>(null);
  const [importedUnsaved, setImportedUnsaved] = useState<ProfileConfig | null>(null);

  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [siiConfirmed, setSiiConfirmed] = useState(false);

  // Ephemeral signing key: kept in memory only, never persisted to profile or config
  const [signingKeyPath, setSigningKeyPath] = useState<string | null>(null);
  const [derivedKey, setDerivedKey] = useState<DerivedKeyInfo | null>(null);
  const [deriveError, setDeriveError] = useState<string | null>(null);
  const [exportingPubKey, setExportingPubKey] = useState(false);

  const [outDir, setOutDir] = useState<string | null>(null);
  const [customOutPath, setCustomOutPath] = useState<string | null>(null);
  const [overwrite, setOverwrite] = useState(false);

  const [preview, setPreview] = useState<PackPreviewResult | null>(null);
  const [previewError, setPreviewError] = useState<string | null>(null);

  const [packing, setPacking] = useState(false);
  const [packResult, setPackResult] = useState<PackResult | null>(null);
  const [packError, setPackError] = useState<string | null>(null);
  const [ioError, setIoError] = useState<string | null>(null);
  const [confirmDeleteProfile, setConfirmDeleteProfile] = useState(false);

  const lastPrefillNonceRef = useRef<number>(0);

  // Sync form state when active profile changes
  useEffect(() => {
    if (!activeProfile) return;
    setConfig({ ...activeProfile.config });
    setStackHint(activeProfile.stackHint);
    setMaxSizeBytes(activeProfile.maxSizeBytes);
    setMaxSizeInput(
      activeProfile.maxSizeBytes != null ? String(activeProfile.maxSizeBytes) : "",
    );
    setCustomTargetMode(!isStandardTarget(activeProfile.config.target));
    setSiiConfirmed(false);
    setImportedUnsaved(null);
    setConfirmDeleteProfile(false);
  }, [activeProfile]);

  // Clear private key & collapse editing immediately when Production Lock is enabled
  useEffect(() => {
    if (productionLock) {
      setSigningKeyPath(null);
      setDerivedKey(null);
      setDeriveError(null);
      setAdvancedOpen(false);
      setNearbyConfig(null);
      setConfirmDeleteProfile(false);
      if (activeProfile) {
        setConfig({ ...activeProfile.config });
        setStackHint(activeProfile.stackHint);
        setMaxSizeBytes(activeProfile.maxSizeBytes);
        setMaxSizeInput(
          activeProfile.maxSizeBytes != null ? String(activeProfile.maxSizeBytes) : "",
        );
      }
    }
  }, [productionLock, activeProfile]);

  // Handle cross-view handoff from ESI -> SII tab
  useEffect(() => {
    if (!prefillSii || prefillSii.nonce === lastPrefillNonceRef.current) return;
    lastPrefillNonceRef.current = prefillSii.nonce;
    setBinPath(prefillSii.binPath);
    setConfig((prev) => ({ ...prev, target: "SII" }));
    setCustomTargetMode(false);
    setSiiConfirmed(false);
    setPackResult(null);
    setPackError(null);
    if (!productionLock) {
      void detectNearby(prefillSii.binPath);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [prefillSii]);

  // Debounced live preview via Rust backend
  useEffect(() => {
    if (!isTauriRuntime()) return;
    let cancelled = false;
    const timer = window.setTimeout(() => {
      api
        .previewPack({
          binPath,
          projectName: config.projectName,
          projectId: config.projectId,
          hardwareId: config.hardwareId,
          hwVerMin: config.hwVerMin,
          hwVerMax: config.hwVerMax,
          target: config.target,
          fwVersion: config.fwVersion,
          minAllowVersion: config.minAllowVersion,
          foePacketSize: config.foePacketSize,
          maxSizeBytes,
          outDir,
          customOutPath,
        })
        .then((res) => {
          if (!cancelled) {
            setPreview(res);
            setPreviewError(null);
          }
        })
        .catch((err) => {
          if (!cancelled) {
            setPreviewError(formatError(err));
          }
        });
    }, 120);

    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [binPath, config, maxSizeBytes, outDir, customOutPath]);

  // Derive Key ID automatically when private key is chosen
  useEffect(() => {
    if (!signingKeyPath || !isTauriRuntime()) {
      setDerivedKey(null);
      setDeriveError(null);
      return;
    }
    let cancelled = false;
    api
      .derivePublicKey(signingKeyPath, null)
      .then((info) => {
        if (!cancelled) {
          setDerivedKey(info);
          setDeriveError(null);
        }
      })
      .catch((err) => {
        if (!cancelled) {
          setDerivedKey(null);
          setDeriveError(formatError(err));
        }
      });
    return () => {
      cancelled = true;
    };
  }, [signingKeyPath]);

  async function detectNearby(path: string) {
    if (!isTauriRuntime() || productionLock) return;
    try {
      const found = await api.detectNearbyEfwJson(path);
      setNearbyConfig(found);
      setNearbyNotice(null);
    } catch {
      setNearbyConfig(null);
    }
  }

  function handleSelectBinPath(path: string) {
    setBinPath(path);
    setPackResult(null);
    setPackError(null);
    setSiiConfirmed(false);
    void detectNearby(path);
  }

  async function handleBrowseBin() {
    const picked = await pickSingleFile({
      title: "选择纯 App 固件 (.bin)",
      filters: [{ name: "二进制固件", extensions: ["bin"] }],
    });
    if (picked) {
      handleSelectBinPath(picked);
    }
  }

  function handleApplyNearby() {
    if (!nearbyConfig) return;
    setConfig({ ...nearbyConfig.config });
    setCustomTargetMode(!isStandardTarget(nearbyConfig.config.target));
    setStackHint(nearbyConfig.config.foePacketSize > 0 ? "soes" : "ssc");
    setImportedUnsaved({ ...nearbyConfig.config });
    setNearbyNotice(`已载入 ${basename(nearbyConfig.jsonPath)}`);
    setNearbyConfig(null);
    setSiiConfirmed(false);
  }

  async function handleImportJson() {
    setIoError(null);
    const picked = await pickSingleFile({
      title: "导入 ecat-efw.json",
      filters: [{ name: "JSON 配置文件", extensions: ["json"] }],
    });
    if (!picked) return;
    try {
      const loaded = await api.importEfwJson(picked);
      setConfig({ ...loaded });
      setCustomTargetMode(!isStandardTarget(loaded.target));
      setStackHint(loaded.foePacketSize > 0 ? "soes" : "ssc");
      setImportedUnsaved({ ...loaded });
      setNearbyNotice(`已从 ${basename(picked)} 导入参数`);
      setSiiConfirmed(false);
    } catch (err) {
      setIoError(formatError(err));
    }
  }

  async function handleExportJson() {
    setIoError(null);
    const picked = await pickSaveFile({
      title: "导出标准 ecat-efw.json",
      defaultPath: "ecat-efw.json",
      filters: [{ name: "JSON 配置文件", extensions: ["json"] }],
    });
    if (!picked) return;
    try {
      const savedPath = await api.exportEfwJson(picked, config, true);
      setNearbyNotice(`已导出 ${basename(savedPath)}`);
    } catch (err) {
      setIoError(formatError(err));
    }
  }

  async function handlePickSigningKey() {
    const picked = await pickSingleFile({
      title: "选择 32B Ed25519 私钥种子（仅本次内存使用）",
      filters: [{ name: "密钥文件", extensions: ["bin", "key", "seed", "hex", "txt"] }],
    });
    if (picked) {
      setSigningKeyPath(picked);
    }
  }

  async function handleExportPublicKey() {
    if (!signingKeyPath) return;
    const picked = await pickSaveFile({
      title: "导出 32B 受信公钥文件",
      defaultPath: "trusted-pubkey.bin",
      filters: [{ name: "公钥文件", extensions: ["bin", "pub"] }],
    });
    if (!picked) return;
    setExportingPubKey(true);
    setDeriveError(null);
    try {
      const info = await api.derivePublicKey(signingKeyPath, picked);
      setDerivedKey(info);
    } catch (err) {
      setDeriveError(formatError(err));
    } finally {
      setExportingPubKey(false);
    }
  }

  async function handlePickOutDir() {
    const dir = await pickDirectory("选择输出目录");
    if (dir) {
      setOutDir(dir);
      setCustomOutPath(null);
    }
  }

  async function handlePickCustomOutPath() {
    const picked = await pickSaveFile({
      title: "指定输出 .efw 路径",
      defaultPath: canonicalFilename,
      filters: [{ name: "EFW 升级包", extensions: ["efw"] }],
    });
    if (picked) {
      setCustomOutPath(picked);
    }
  }

  function updateStackPreset(preset: StackHint) {
    setStackHint(preset);
    if (preset === "ssc") {
      setConfig((prev) => ({ ...prev, foePacketSize: 0 }));
    } else if (preset === "soes") {
      setConfig((prev) => ({
        ...prev,
        foePacketSize: prev.foePacketSize > 0 ? prev.foePacketSize : 128,
      }));
    }
  }

  const canonicalFilename =
    preview?.canonicalFilename ||
    buildFallbackFilename(config.projectName, config.target, config.fwVersion);
  const filenameBytes =
    preview?.filenameBytes ?? utf8ByteLength(canonicalFilename);
  const filenameOverLimit =
    filenameBytes > 31 || (preview !== null && !preview.filenameValid);
  const filenameGaugeState = filenameOverLimit
    ? "danger"
    : filenameBytes >= 28
      ? "warn"
      : "ok";

  const isSiiTarget = config.target.trim().toUpperCase() === "SII";
  const binSize = preview?.binSize ?? null;
  const binZeroError = binSize !== null && binSize === 0;
  const binOverMaxSize =
    binSize !== null && maxSizeBytes !== null && binSize > maxSizeBytes;
  const siiOddBytesError =
    isSiiTarget && binSize !== null && binSize > 0 && binSize % 2 !== 0;
  const antiRollbackActive = isNonZeroVersion(config.minAllowVersion);

  const hasBlockingErrors =
    !binPath ||
    filenameOverLimit ||
    binZeroError ||
    siiOddBytesError ||
    (isSiiTarget && !siiConfirmed) ||
    (preview !== null && preview.errors.length > 0) ||
    Boolean(deriveError);

  async function handlePack() {
    if (!binPath || hasBlockingErrors) return;
    setPacking(true);
    setPackError(null);
    setPackResult(null);
    try {
      const res = await api.packEfw({
        binPath,
        projectName: config.projectName.trim(),
        projectId: config.projectId.trim(),
        hardwareId: config.hardwareId.trim(),
        hwVerMin: config.hwVerMin,
        hwVerMax: config.hwVerMax,
        target: config.target.trim().toUpperCase(),
        fwVersion: config.fwVersion.trim(),
        minAllowVersion: config.minAllowVersion.trim() || "0.0.0.0",
        foePacketSize: config.foePacketSize,
        outPath: customOutPath,
        outDir,
        overwrite,
        signingKeyPath: productionLock ? null : signingKeyPath,
        publicKeyOutPath: null,
      });
      setPackResult(res);
    } catch (err) {
      setPackError(formatError(err));
    } finally {
      setPacking(false);
    }
  }

  return (
    <div className="view-stack">
      {productionLock && (
        <div className="lock-ribbon">
          <IconLock size={15} />
          <span>
            <strong>产线只读模式已锁定</strong>：已锁定模板「
            {activeProfile?.label ?? "未选择"}」，参数修改与私钥签名已隐藏。
          </span>
        </div>
      )}

      {/* Step 1: Select Profile */}
      <section className="card">
        <div className="card__step-head">
          <span className="step-num">1</span>
          <div className="card__step-titles">
            <h2 className="card__title">选择机型模板</h2>
            <p className="card__desc">
              预设项目标识、硬件版本范围与协议栈参数，减少重复录入。
            </p>
          </div>
          {nearbyNotice && <span className="inline-note">{nearbyNotice}</span>}
        </div>

        <div className="profile-bar">
          <select
            className="select profile-bar__select"
            value={activeProfileId ?? ""}
            onChange={(e) => {
              onSelectProfile(e.target.value);
              setConfirmDeleteProfile(false);
            }}
            aria-label="选择机型模板"
          >
            {profiles.length === 0 && <option value="">暂无已保存模板</option>}
            {profiles.map((p) => (
              <option key={p.id} value={p.id}>
                {p.label}（{p.config.projectName} · {p.config.target} ·{" "}
                {p.stackHint.toUpperCase()}）
              </option>
            ))}
          </select>

          {!productionLock && (
            <div className="profile-bar__actions">
              <button
                type="button"
                className="btn btn--secondary btn--sm"
                onClick={() => onOpenProfileModal(activeProfileId)}
              >
                {activeProfile ? "编辑模板" : "新建模板"}
              </button>
              <button
                type="button"
                className="btn btn--ghost btn--sm"
                onClick={() => onOpenProfileModal(null)}
              >
                <IconPlus size={14} />
                新建
              </button>
              <button
                type="button"
                className="btn btn--ghost btn--sm"
                onClick={() => void handleImportJson()}
              >
                导入 ecat-efw.json
              </button>
              <button
                type="button"
                className="btn btn--ghost btn--sm"
                onClick={() => void handleExportJson()}
              >
                导出 ecat-efw.json
              </button>
              {activeProfile &&
                (confirmDeleteProfile ? (
                  <div className="inline-confirm">
                    <button
                      type="button"
                      className="btn btn--danger btn--xs"
                      onClick={() => {
                        setConfirmDeleteProfile(false);
                        void onDeleteProfile(activeProfile.id);
                      }}
                    >
                      确认删除
                    </button>
                    <button
                      type="button"
                      className="btn btn--ghost btn--xs"
                      onClick={() => setConfirmDeleteProfile(false)}
                    >
                      取消
                    </button>
                  </div>
                ) : (
                  <button
                    type="button"
                    className="btn btn--ghost btn--sm btn--danger-text"
                    onClick={() => setConfirmDeleteProfile(true)}
                  >
                    删除
                  </button>
                ))}
            </div>
          )}
        </div>

        <div className="profile-summary-strip">
          <span className="meta-chip mono">
            项目ID {config.projectId}
          </span>
          <span className="meta-chip mono">
            硬件ID {config.hardwareId}
          </span>
          <span className="meta-chip mono">
            HW v{config.hwVerMin}..{config.hwVerMax}
          </span>
          <span className="meta-chip mono">目标 {config.target}</span>
          <span className="meta-chip mono">
            FoE 填充 {config.foePacketSize > 0 ? `${config.foePacketSize} B` : "关闭"}
          </span>
          {maxSizeBytes !== null && (
            <span className="meta-chip mono">
              上限 {formatBytes(maxSizeBytes)}
            </span>
          )}
          {importedUnsaved && !productionLock && (
            <button
              type="button"
              className="btn btn--ghost btn--xs"
              onClick={() => {
                void onSaveConfigAsProfile(
                  config,
                  `${config.projectName} (${config.target})`,
                ).then(() => {
                  setImportedUnsaved(null);
                  setNearbyNotice("已保存为本地模板");
                });
              }}
            >
              + 保存当前参数为模板
            </button>
          )}
        </div>

        {ioError && <div className="alert alert--error">{ioError}</div>}
      </section>

      {/* Step 2: Drop .bin firmware */}
      <section className="card">
        <div className="card__step-head">
          <span className="step-num">2</span>
          <div className="card__step-titles">
            <h2 className="card__title">拖入 .bin 固件镜像</h2>
            <p className="card__desc">
              请拖入纯 App 固件，勿选 Boot+App 合并镜像。
            </p>
          </div>
        </div>

        {nearbyConfig && !productionLock && (
          <div className="nearby-banner">
            <div className="nearby-banner__text">
              <IconInfo size={15} />
              <span>
                发现同目录 <code>ecat-efw.json</code>（
                <strong className="mono">
                  {nearbyConfig.config.projectName} · {nearbyConfig.config.target} · V
                  {nearbyConfig.config.fwVersion}
                </strong>
                ），点击载入
              </span>
            </div>
            <div className="nearby-banner__actions">
              <button
                type="button"
                className="btn btn--primary btn--xs"
                onClick={handleApplyNearby}
              >
                载入配置
              </button>
              <button
                type="button"
                className="icon-btn"
                aria-label="忽略同目录配置"
                onClick={() => setNearbyConfig(null)}
              >
                <IconX size={14} />
              </button>
            </div>
          </div>
        )}

        <DropZone
          filePath={binPath}
          fileSizeText={binSize !== null ? formatBytes(binSize) : null}
          emptyTitle="拖拽 .bin 固件文件到此处"
          emptyHint="请拖入纯 App 固件，勿选 Boot+App 合并镜像"
          browseLabel="浏览 .bin 文件"
          acceptExtensions={["bin"]}
          onDropFiles={(paths) => {
            if (paths[0]) handleSelectBinPath(paths[0]);
          }}
          onBrowse={() => void handleBrowseBin()}
          onClear={() => {
            setBinPath(null);
            setNearbyConfig(null);
            setPackResult(null);
          }}
        />

        {binZeroError && (
          <div className="alert alert--error">
            所选固件文件大小为 0 B，无法生成有效升级包。
          </div>
        )}
        {binOverMaxSize && maxSizeBytes !== null && binSize !== null && (
          <div className="alert alert--warn">
            <IconAlertTriangle size={15} />
            <span>
              当前固件体积 {formatBytes(binSize)} 超出模板上限{" "}
              {formatBytes(maxSizeBytes)}（超出{" "}
              {(binSize - maxSizeBytes).toLocaleString("en-US")} B），请核对是否误选了合并镜像。
            </span>
          </div>
        )}
      </section>

      {/* Step 3: Firmware version & live canonical filename preview */}
      <section className="card">
        <div className="card__step-head">
          <span className="step-num">3</span>
          <div className="card__step-titles">
            <h2 className="card__title">填写固件版本与实时预览</h2>
            <p className="card__desc">
              自动生成符合 TwinCAT 31 字节限制的规范 FoE 请求文件名。
            </p>
          </div>
        </div>

        <div className="version-row">
          <label className="field version-row__input">
            <span className="field__label">固件版本号（M.m.p.b）</span>
            <div className="input-group">
              <input
                type="text"
                className="input mono"
                placeholder="1.2.3.0"
                value={config.fwVersion}
                onChange={(e) =>
                  setConfig((prev) => ({ ...prev, fwVersion: e.target.value }))
                }
              />
              <button
                type="button"
                className="btn btn--secondary"
                title="小版本号 +1（M.m.p.b 的 p+1）"
                onClick={() =>
                  setConfig((prev) => ({
                    ...prev,
                    fwVersion: bumpPatchVersion(prev.fwVersion),
                  }))
                }
              >
                +1
              </button>
            </div>
          </label>

          <div className="filename-preview-box">
            <div className="filename-preview-box__head">
              <span className="field__label">规范 FoE 文件名预览</span>
              <span
                className={`gauge-pill gauge-pill--${filenameGaugeState} mono`}
              >
                {filenameBytes} / 31 B
              </span>
            </div>
            <div className="filename-preview-box__name mono">
              {canonicalFilename}
            </div>
            <div className="gauge-track" aria-hidden="true">
              <div
                className={`gauge-fill gauge-fill--${filenameGaugeState}`}
                style={{
                  width: `${Math.min(100, Math.round((filenameBytes / 31) * 100))}%`,
                }}
              />
            </div>
            <div className="filename-preview-box__foot">
              {filenameOverLimit ? (
                <span className="text-danger">
                  已超出 31 字节上限，请缩短项目简称或版本号后再生成。
                </span>
              ) : filenameGaugeState === "warn" ? (
                <span className="text-warn">
                  已接近 TwinCAT FoE 31 字节上限，建议保持简短。
                </span>
              ) : (
                <span className="text-muted">
                  长度充裕，可直接用于 TwinCAT FoE 请求。
                </span>
              )}
            </div>
          </div>
        </div>

        {/* Live padding & resolved output preview chips */}
        {(preview?.paddingBytes || preview?.resolvedOutPath) && (
          <div className="preview-meta-bar">
            {preview.paddingBytes > 0 && (
              <span className="badge badge--info">
                将追加 {preview.paddingBytes} B 的 0xFF 尾部填充（防 FoE 空包，最终载荷{" "}
                {preview.finalPayloadSize?.toLocaleString("en-US")} B）
              </span>
            )}
            {preview.resolvedOutPath && (
              <span
                className="preview-meta-bar__path mono"
                title={preview.resolvedOutPath}
              >
                输出至：{preview.resolvedOutPath}
              </span>
            )}
          </div>
        )}

        {/* Anti-rollback reminder when collapsed */}
        {antiRollbackActive && !advancedOpen && (
          <div className="alert alert--warn">
            <IconAlertTriangle size={15} />
            <span>
              防回滚下限已启用（<strong className="mono">{config.minAllowVersion}</strong>
              ）：设备刷入后降级下限将不可逆提升，无法再刷回旧版本。
            </span>
          </div>
        )}

        {/* SII high-risk guardrail (always visible whenever target == SII) */}
        {isSiiTarget && (
          <div className="alert alert--danger-soft">
            <div className="alert__content">
              <div className="alert__title">
                <IconAlertTriangle size={16} />
                <span>SII EEPROM 升级高风险核对</span>
                {binSize !== null && (
                  <span
                    className={`badge ${siiOddBytesError ? "badge--danger" : "badge--ok"}`}
                  >
                    {siiOddBytesError
                      ? `奇数长度错误 (${binSize} B)`
                      : `偶数长度校验通过 (${binSize} B)`}
                  </span>
                )}
              </div>
              <p className="alert__desc">
                目标为 <strong>SII</strong> 时，写入错误镜像可能导致 EtherCAT 从站无法被主站扫描识别。
              </p>
              <label className="checkbox-row">
                <input
                  type="checkbox"
                  checked={siiConfirmed}
                  onChange={(e) => setSiiConfirmed(e.target.checked)}
                />
                <span>我已核对 SII 镜像来源并确认本次高风险打包操作</span>
              </label>
            </div>
          </div>
        )}

        {/* Backend preview errors / warnings */}
        {previewError && <div className="alert alert--error">{previewError}</div>}
        {preview && preview.errors.length > 0 && (
          <div className="alert alert--error">
            <ul className="compact-list">
              {preview.errors.map((msg, i) => (
                <li key={i}>{msg}</li>
              ))}
            </ul>
          </div>
        )}
        {preview && preview.warnings.length > 0 && (
          <div className="alert alert--warn">
            <ul className="compact-list">
              {preview.warnings.map((msg, i) => (
                <li key={i}>{msg}</li>
              ))}
            </ul>
          </div>
        )}
      </section>

      {/* Collapsible Advanced Settings (default collapsed, hidden in Production Lock) */}
      {!productionLock && (
        <section className="card card--collapsible">
          <button
            type="button"
            className="accordion-trigger"
            aria-expanded={advancedOpen}
            onClick={() => setAdvancedOpen((v) => !v)}
          >
            <div className="accordion-trigger__left">
              <span className="card__title">高级设置</span>
              <span className="accordion-summary">
                目标 {config.target} ·{" "}
                {config.foePacketSize > 0
                  ? `FoE 填充 ${config.foePacketSize} B`
                  : "不填充"}
                {antiRollbackActive ? ` · 防回滚 ${config.minAllowVersion}` : ""}
                {signingKeyPath ? " · 已加载 Ed25519ph 私钥" : " · 未签名"}
              </span>
            </div>
            <IconChevron
              size={16}
              className={`chevron ${advancedOpen ? "is-open" : ""}`}
            />
          </button>

          {advancedOpen && (
            <div className="accordion-body">
              {/* Target selector */}
              <div className="adv-block">
                <div className="adv-block__title">升级目标（Target）</div>
                <div className="target-selector-row">
                  {(["MCU", "FPGA", "SII", "EEPROM"] as const).map((t) => (
                    <button
                      key={t}
                      type="button"
                      className={`chip-btn ${!customTargetMode && config.target.toUpperCase() === t ? "is-active" : ""}`}
                      onClick={() => {
                        setCustomTargetMode(false);
                        setConfig((prev) => ({ ...prev, target: t }));
                        setSiiConfirmed(false);
                      }}
                    >
                      {t}
                    </button>
                  ))}
                  <button
                    type="button"
                    className={`chip-btn ${customTargetMode ? "is-active" : ""}`}
                    onClick={() => {
                      setCustomTargetMode(true);
                      if (isStandardTarget(config.target)) {
                        setConfig((prev) => ({ ...prev, target: "T0005" }));
                      }
                      setSiiConfirmed(false);
                    }}
                  >
                    自定义 (T0005~TFFFF)
                  </button>
                  {customTargetMode && (
                    <input
                      type="text"
                      className="input input--sm mono"
                      style={{ width: 120 }}
                      placeholder="T0005"
                      value={config.target}
                      onChange={(e) =>
                        setConfig((prev) => ({
                          ...prev,
                          target: e.target.value.toUpperCase(),
                        }))
                      }
                    />
                  )}
                </div>
              </div>

              {/* Protocol Stack & FoE Packet Size */}
              <div className="adv-block">
                <div className="adv-block__title">协议栈与 FoE 空包规避填充</div>
                <div className="form-grid-2">
                  <div className="field">
                    <span className="field__label">从站协议栈预设</span>
                    <div className="segmented">
                      <button
                        type="button"
                        className={`segmented__btn ${stackHint === "ssc" ? "is-active" : ""}`}
                        onClick={() => updateStackPreset("ssc")}
                      >
                        SSC（默认不填充）
                      </button>
                      <button
                        type="button"
                        className={`segmented__btn ${stackHint === "soes" ? "is-active" : ""}`}
                        onClick={() => updateStackPreset("soes")}
                      >
                        SOES（推荐填载荷）
                      </button>
                      <button
                        type="button"
                        className={`segmented__btn ${stackHint === "other" ? "is-active" : ""}`}
                        onClick={() => updateStackPreset("other")}
                      >
                        自定义
                      </button>
                    </div>
                  </div>

                  <label className="field">
                    <span className="field__label">
                      FoE 单包载荷大小（字节，0 为关闭）
                    </span>
                    <input
                      type="number"
                      min={0}
                      className="input mono"
                      value={config.foePacketSize}
                      onChange={(e) =>
                        setConfig((prev) => ({
                          ...prev,
                          foePacketSize: Math.max(0, Number(e.target.value) || 0),
                        }))
                      }
                    />
                  </label>
                </div>
                {preview && preview.paddingBytes > 0 && (
                  <div className="inline-hint-badge">
                    检测到总长度恰好为 {config.foePacketSize} B 整数倍，打包时将自动在末尾追加{" "}
                    <strong>{preview.paddingBytes} B</strong> 的 <code>0xFF</code> 填充字节。
                  </div>
                )}
              </div>

              {/* Identity & Hardware Limits */}
              <div className="adv-block">
                <div className="adv-block__title">设备标识与硬件兼容范围</div>
                <div className="form-grid-3">
                  <label className="field">
                    <span className="field__label">项目简称（文件名首段）</span>
                    <input
                      type="text"
                      className="input mono"
                      value={config.projectName}
                      onChange={(e) =>
                        setConfig((prev) => ({ ...prev, projectName: e.target.value }))
                      }
                    />
                  </label>
                  <label className="field">
                    <span className="field__label">Project ID</span>
                    <input
                      type="text"
                      className="input mono"
                      value={config.projectId}
                      onChange={(e) =>
                        setConfig((prev) => ({ ...prev, projectId: e.target.value }))
                      }
                    />
                  </label>
                  <label className="field">
                    <span className="field__label">Hardware ID</span>
                    <input
                      type="text"
                      className="input mono"
                      value={config.hardwareId}
                      onChange={(e) =>
                        setConfig((prev) => ({ ...prev, hardwareId: e.target.value }))
                      }
                    />
                  </label>
                  <label className="field">
                    <span className="field__label">最低硬件版本 (hwVerMin)</span>
                    <input
                      type="number"
                      min={0}
                      max={65535}
                      className="input mono"
                      value={config.hwVerMin}
                      onChange={(e) =>
                        setConfig((prev) => ({
                          ...prev,
                          hwVerMin: Math.max(0, Math.min(65535, Number(e.target.value) || 0)),
                        }))
                      }
                    />
                  </label>
                  <label className="field">
                    <span className="field__label">最高硬件版本 (hwVerMax)</span>
                    <input
                      type="number"
                      min={0}
                      max={65535}
                      className="input mono"
                      value={config.hwVerMax}
                      onChange={(e) =>
                        setConfig((prev) => ({
                          ...prev,
                          hwVerMax: Math.max(0, Math.min(65535, Number(e.target.value) || 0)),
                        }))
                      }
                    />
                  </label>
                  <label className="field">
                    <span className="field__label">体积上限检查（字节，可选）</span>
                    <input
                      type="text"
                      className="input mono"
                      placeholder="留空不限制"
                      value={maxSizeInput}
                      onChange={(e) => {
                        const raw = e.target.value;
                        setMaxSizeInput(raw);
                        const n = Number(raw.trim());
                        setMaxSizeBytes(
                          raw.trim() && Number.isInteger(n) && n > 0 ? n : null,
                        );
                      }}
                    />
                  </label>
                </div>
              </div>

              {/* Anti-rollback */}
              <div className="adv-block">
                <div className="adv-block__title">防回滚版本下限（Anti-Rollback）</div>
                <div className="form-grid-2">
                  <label className="field">
                    <span className="field__label">
                      最低允许版本（minAllowVersion，填 0.0.0.0 表示不启用）
                    </span>
                    <input
                      type="text"
                      className="input mono"
                      placeholder="0.0.0.0"
                      value={config.minAllowVersion}
                      onChange={(e) =>
                        setConfig((prev) => ({
                          ...prev,
                          minAllowVersion: e.target.value,
                        }))
                      }
                    />
                  </label>
                </div>
                {antiRollbackActive && (
                  <div className="alert alert--warn">
                    <IconAlertTriangle size={15} />
                    <span>
                      <strong>高风险提醒</strong>：防回滚下限非零（
                      <code className="mono">{config.minAllowVersion}</code>
                      ）。设备成功激活此固件后，Bootloader 版本下限将<strong>不可逆</strong>
                      抬升，后续将拒绝所有低于该版本的固件降级！
                    </span>
                  </div>
                )}
              </div>

              {/* Optional Ed25519ph Signing */}
              <div className="adv-block">
                <div className="adv-block__title">
                  <IconKey size={14} />
                  <span>可选 Ed25519ph 固件签名</span>
                </div>
                <p className="privacy-note">
                  私钥仅本次内存使用，绝不保存到模板、配置文件或日志。
                </p>
                <div className="path-picker-row">
                  <div
                    className="path-display mono"
                    title={signingKeyPath ?? ""}
                  >
                    {signingKeyPath
                      ? basename(signingKeyPath)
                      : "未选择私钥（默认生成未签名升级包）"}
                  </div>
                  <button
                    type="button"
                    className="btn btn--secondary btn--sm"
                    onClick={() => void handlePickSigningKey()}
                  >
                    选择 32B 私钥
                  </button>
                  {signingKeyPath && (
                    <button
                      type="button"
                      className="icon-btn icon-btn--danger"
                      title="清除私钥引用"
                      onClick={() => setSigningKeyPath(null)}
                    >
                      <IconX size={14} />
                    </button>
                  )}
                </div>

                {deriveError && (
                  <div className="alert alert--error">{deriveError}</div>
                )}

                {derivedKey && (
                  <div className="derived-key-box">
                    <div className="derived-key-box__row">
                      <CopyPill
                        compact
                        label="Key ID (8B)"
                        value={derivedKey.keyIdHex}
                      />
                      <button
                        type="button"
                        className="btn btn--secondary btn--xs"
                        disabled={exportingPubKey}
                        onClick={() => void handleExportPublicKey()}
                      >
                        {exportingPubKey ? "导出中..." : "导出 32B 公钥"}
                      </button>
                    </div>
                    {derivedKey.savedPath && (
                      <div className="derived-key-box__saved">
                        <span className="mono" title={derivedKey.savedPath}>
                          公钥已导出：{derivedKey.savedPath}
                        </span>
                        <button
                          type="button"
                          className="btn btn--ghost btn--xs"
                          onClick={() =>
                            derivedKey.savedPath &&
                            void api.revealInFolder(derivedKey.savedPath)
                          }
                        >
                          在文件夹中显示
                        </button>
                      </div>
                    )}
                  </div>
                )}
              </div>

              {/* Output Settings */}
              <div className="adv-block">
                <div className="adv-block__title">输出位置与覆盖策略</div>
                <div className="form-grid-2">
                  <div className="field">
                    <span className="field__label">输出目录（默认与 .bin 同目录）</span>
                    <div className="path-picker-row">
                      <div className="path-display mono" title={outDir ?? ""}>
                        {outDir ?? "跟随输入 .bin 所在目录"}
                      </div>
                      <button
                        type="button"
                        className="btn btn--secondary btn--sm"
                        onClick={() => void handlePickOutDir()}
                      >
                        选择目录
                      </button>
                      {outDir && (
                        <button
                          type="button"
                          className="icon-btn icon-btn--danger"
                          title="恢复默认目录"
                          onClick={() => setOutDir(null)}
                        >
                          <IconX size={14} />
                        </button>
                      )}
                    </div>
                  </div>

                  <div className="field">
                    <span className="field__label">自定义完整输出路径（可选）</span>
                    <div className="path-picker-row">
                      <div
                        className="path-display mono"
                        title={customOutPath ?? ""}
                      >
                        {customOutPath
                          ? basename(customOutPath)
                          : "自动按规范文件名命名"}
                      </div>
                      <button
                        type="button"
                        className="btn btn--secondary btn--sm"
                        onClick={() => void handlePickCustomOutPath()}
                      >
                        指定路径
                      </button>
                      {customOutPath && (
                        <button
                          type="button"
                          className="icon-btn icon-btn--danger"
                          title="清除自定义输出路径"
                          onClick={() => setCustomOutPath(null)}
                        >
                          <IconX size={14} />
                        </button>
                      )}
                    </div>
                  </div>
                </div>

                <label className="checkbox-row">
                  <input
                    type="checkbox"
                    checked={overwrite}
                    onChange={(e) => setOverwrite(e.target.checked)}
                  />
                  <span>允许覆盖已有同名文件（默认关闭以防止误覆写发布包）</span>
                </label>
              </div>
            </div>
          )}
        </section>
      )}

      {/* Primary Action Bar */}
      <div className="cta-bar">
        <button
          type="button"
          className="btn btn--primary btn--lg"
          disabled={packing || hasBlockingErrors}
          onClick={() => void handlePack()}
        >
          {packing ? "正在生成升级包..." : "生成升级包"}
        </button>
        {!binPath && (
          <span className="cta-bar__hint">请先在步骤 2 拖入或选择 .bin 固件</span>
        )}
      </div>

      {packError && <div className="alert alert--error">{packError}</div>}

      {/* Delivery Result Card */}
      {packResult && (
        <section className="card result-card">
          <div className="result-card__head">
            <div className="result-card__title-group">
              <span className="status-dot status-dot--ok" />
              <h3 className="result-card__title">升级包已生成</h3>
              <span className="badge badge--neutral mono">
                {packResult.targetCanonical} · V{packResult.fwVersionFormatted}
              </span>
              <span
                className={`badge ${packResult.signed ? "badge--ok" : "badge--neutral"}`}
              >
                {packResult.signed ? "Ed25519ph 已签名" : "未签名"}
              </span>
              <span className="badge badge--neutral mono">
                总大小 {formatBytes(packResult.totalSize)}
              </span>
            </div>

            <div className="result-card__actions">
              <button
                type="button"
                className="btn btn--secondary btn--sm"
                onClick={() => void api.revealInFolder(packResult.outPath)}
              >
                <IconFolderOpen size={14} />
                在文件夹中显示
              </button>
              <button
                type="button"
                className="btn btn--ghost btn--sm"
                onClick={() => onInspectEfw(packResult.outPath)}
              >
                立即查验此包
                <IconArrowRight size={14} />
              </button>
            </div>
          </div>

          {/* Highlighted TwinCAT FoE Request Filename */}
          <div className="hero-copy-block">
            <div className="hero-copy-block__label">
              TwinCAT FoE 请求名（含 <code>.efw</code>，点击直接复制）
            </div>
            <CopyPill
              hero
              fullWidth
              value={packResult.foeFilename}
              meta={`${packResult.filenameBytes} / 31 B`}
            />
          </div>

          {packResult.paddingBytes > 0 && (
            <div className="inline-hint-badge">
              已自动追加 <strong>{packResult.paddingBytes} B</strong> 的{" "}
              <code>0xFF</code> 尾部填充（最终载荷{" "}
              {packResult.payloadSize.toLocaleString("en-US")} B，总大小{" "}
              {packResult.totalSize.toLocaleString("en-US")} B）。
            </div>
          )}

          {/* Checksums & Key ID Elastic Pills */}
          <div className="copy-pills-grid">
            <CopyPill
              fullWidth
              label="SHA-256"
              value={packResult.fileSha256}
            />
            <CopyPill label="Header CRC32" value={packResult.headerCrc32} />
            <CopyPill label="Payload CRC32" value={packResult.payloadCrc32} />
            {packResult.signed && packResult.keyIdHex && (
              <CopyPill label="Key ID" value={packResult.keyIdHex} />
            )}
            <CopyPill
              fullWidth
              label="输出路径"
              value={packResult.outPath}
            />
          </div>

          {/* Compact 2-line TwinCAT guardrail tip */}
          <div className="twincat-tip">
            <div>
              TwinCAT 烧录步骤：<code>Online → Bootstrap → Download</code>，填入上方
              FoE 请求名。
            </div>
            <div>
              安全提示：<strong>切勿误点 Write EEPROM</strong>，以免覆写从站 SII
              配置导致设备离线。
            </div>
          </div>
        </section>
      )}
    </div>
  );
}
