import { useEffect, useMemo, useRef, useState } from "react";
import {
  api,
  isTauriRuntime,
  pickSaveFile,
  pickSingleFile,
} from "../api/tauri";
import { CopyPill } from "../components/CopyPill";
import { DropZone } from "../components/DropZone";
import {
  IconDownload,
  IconFolderOpen,
  IconKey,
  IconLock,
  IconShieldAlert,
  IconShieldCheck,
  IconX,
} from "../components/Icons";
import type {
  InspectResult,
  SavedProfile,
  SignatureStatus,
  UnpackResult,
} from "../types/ipc";
import {
  basename,
  formatBytes,
  formatError,
  isNonZeroVersion,
  stem,
} from "../utils/format";

export interface InspectViewProps {
  profiles: SavedProfile[];
  activeProfileId: string | null;
  productionLock: boolean;
  externalEfw: { path: string; nonce: number } | null;
}

const SIG_STATUS_META: Record<
  SignatureStatus,
  { label: string; tone: "neutral" | "warn" | "ok" | "danger" }
> = {
  unsigned: { label: "未签名", tone: "neutral" },
  present_unverified: { label: "已签名（未验公钥）", tone: "warn" },
  verified: { label: "公钥验签通过", tone: "ok" },
  invalid: { label: "验签失败", tone: "danger" },
};

export function InspectView({
  profiles,
  activeProfileId,
  productionLock,
  externalEfw,
}: InspectViewProps) {
  const [efwPath, setEfwPath] = useState<string | null>(null);
  const [selectedProfileId, setSelectedProfileId] = useState<string>(
    activeProfileId ?? "",
  );
  const [manualPublicKeyPath, setManualPublicKeyPath] = useState<string | null>(
    null,
  );

  const [inspecting, setInspecting] = useState(false);
  const [result, setResult] = useState<InspectResult | null>(null);
  const [inspectError, setInspectError] = useState<string | null>(null);

  const [unpackOverwrite, setUnpackOverwrite] = useState(false);
  const [unpacking, setUnpacking] = useState(false);
  const [unpackResult, setUnpackResult] = useState<UnpackResult | null>(null);
  const [unpackError, setUnpackError] = useState<string | null>(null);

  const lastExternalNonceRef = useRef(0);

  // Sync external EFW file passed from Pack view
  useEffect(() => {
    if (!externalEfw || externalEfw.nonce === lastExternalNonceRef.current) return;
    lastExternalNonceRef.current = externalEfw.nonce;
    setEfwPath(externalEfw.path);
    setUnpackResult(null);
    setUnpackError(null);
  }, [externalEfw]);

  // Keep locked profile synced in Production Lock Mode
  useEffect(() => {
    if (productionLock && activeProfileId) {
      setSelectedProfileId(activeProfileId);
    } else if (!selectedProfileId && activeProfileId && profiles.length > 0) {
      setSelectedProfileId(activeProfileId);
    }
  }, [productionLock, activeProfileId, profiles.length, selectedProfileId]);

  const effectiveProfileId = productionLock
    ? (activeProfileId ?? "")
    : selectedProfileId;

  const expectedProfileObj = useMemo(
    () => profiles.find((p) => p.id === effectiveProfileId) ?? null,
    [profiles, effectiveProfileId],
  );

  const effectivePublicKeyPath = productionLock
    ? (expectedProfileObj?.trustedPublicKeyPath ?? manualPublicKeyPath)
    : (manualPublicKeyPath ?? expectedProfileObj?.trustedPublicKeyPath ?? null);

  // Run inspect_efw whenever input file, profile, or public key changes
  useEffect(() => {
    if (!efwPath || !isTauriRuntime()) {
      setResult(null);
      setInspectError(null);
      return;
    }

    let cancelled = false;
    setInspecting(true);
    setInspectError(null);

    api
      .inspectEfw(
        efwPath,
        effectivePublicKeyPath,
        expectedProfileObj?.config ?? null,
      )
      .then((res) => {
        if (!cancelled) {
          setResult(res);
          setInspectError(null);
        }
      })
      .catch((err) => {
        if (!cancelled) {
          setResult(null);
          setInspectError(formatError(err));
        }
      })
      .finally(() => {
        if (!cancelled) setInspecting(false);
      });

    return () => {
      cancelled = true;
    };
  }, [efwPath, effectivePublicKeyPath, expectedProfileObj]);

  async function handleBrowseEfw() {
    const picked = await pickSingleFile({
      title: "选择待查验的 .efw 升级包",
      filters: [{ name: "EFW 升级包", extensions: ["efw"] }],
    });
    if (picked) {
      setEfwPath(picked);
      setUnpackResult(null);
      setUnpackError(null);
    }
  }

  async function handlePickPublicKey() {
    const picked = await pickSingleFile({
      title: "选择 32B 受信公钥文件",
      filters: [{ name: "公钥文件", extensions: ["bin", "pub", "key", "hex", "txt"] }],
    });
    if (picked) {
      setManualPublicKeyPath(picked);
    }
  }

  async function handleUnpack() {
    if (!efwPath || !result) return;
    const defaultBinName = `${stem(efwPath)}.bin`;
    const outBinPath = await pickSaveFile({
      title: "选择解包输出 .bin 路径",
      defaultPath: defaultBinName,
      filters: [{ name: "二进制固件", extensions: ["bin"] }],
    });
    if (!outBinPath) return;

    setUnpacking(true);
    setUnpackError(null);
    setUnpackResult(null);
    try {
      const res = await api.unpackEfw(
        efwPath,
        outBinPath,
        unpackOverwrite,
        effectivePublicKeyPath,
      );
      setUnpackResult(res);
    } catch (err) {
      setUnpackError(formatError(err));
    } finally {
      setUnpacking(false);
    }
  }

  // Compute Production Gate verdict when profile comparison or Production Lock is active
  const gateVerdict = useMemo(() => {
    if (!result) return null;
    const showGate =
      productionLock ||
      expectedProfileObj !== null ||
      effectivePublicKeyPath !== null;
    if (!showGate) return null;

    const failures: string[] = [];
    const advisories: string[] = [];

    if (productionLock && !expectedProfileObj) {
      failures.push("产线只读模式尚未绑定机型模板，无法执行模板比对。");
    }

    if (result.profileCheck && !result.profileCheck.passed) {
      failures.push(...result.profileCheck.mismatches);
    }

    if (result.signatureStatus === "invalid") {
      failures.push(`数字签名无效：${result.signatureMessage}`);
    } else if (
      effectivePublicKeyPath &&
      result.signatureStatus !== "verified"
    ) {
      const sigLabel = SIG_STATUS_META[result.signatureStatus].label;
      failures.push(
        `已指定受信公钥验签，但升级包未通过验签（当前状态：${sigLabel}）。`,
      );
    } else if (
      !effectivePublicKeyPath &&
      result.signatureStatus === "present_unverified"
    ) {
      advisories.push("升级包含有 Ed25519ph 签名，建议加载 32B 公钥完成验签。");
    }

    if (result.filenameMatchStatus === "error") {
      failures.push(`文件名与包头不一致：${result.filenameMatchMessage}`);
    } else if (result.filenameMatchStatus === "warn") {
      advisories.push(`文件名提示：${result.filenameMatchMessage}`);
    }

    if (isNonZeroVersion(result.minAllowVersionFormatted)) {
      advisories.push(
        `防回滚下限已设为 ${result.minAllowVersionFormatted}，刷入后无法降级到更旧版本。`,
      );
    }

    return {
      passed: failures.length === 0,
      failures,
      advisories,
    };
  }, [result, productionLock, expectedProfileObj, effectivePublicKeyPath]);

  const sigMeta = result ? SIG_STATUS_META[result.signatureStatus] : null;

  return (
    <div className="view-stack">
      {productionLock && (
        <div className="lock-ribbon lock-ribbon--inspect">
          <IconLock size={15} />
          <span>
            <strong>产线放行核验已锁定</strong>：核对模板「
            {expectedProfileObj?.label ?? "未选择"}」
            {effectivePublicKeyPath
              ? ` · 已绑定公钥 ${basename(effectivePublicKeyPath)}`
              : " · 未绑定受信公钥"}
          </span>
        </div>
      )}

      {/* Input Dropzone + Verification Criteria */}
      <section className="card">
        <DropZone
          filePath={efwPath}
          fileSizeText={result ? formatBytes(result.totalSize) : null}
          emptyTitle="拖拽 .efw 升级包到此处开始体检"
          emptyHint="自动校核双 CRC32、包头字段、文件名一致性及可选 Ed25519ph 公钥签名"
          browseLabel="选择 .efw 文件"
          acceptExtensions={["efw"]}
          onDropFiles={(paths) => {
            if (paths[0]) {
              setEfwPath(paths[0]);
              setUnpackResult(null);
              setUnpackError(null);
            }
          }}
          onBrowse={() => void handleBrowseEfw()}
          onClear={() => {
            setEfwPath(null);
            setResult(null);
            setInspectError(null);
            setUnpackResult(null);
          }}
        />

        <div className="inspect-controls">
          <label className="field">
            <span className="field__label">比对机型模板（核验放行基准）</span>
            <select
              className="select"
              value={effectiveProfileId}
              disabled={productionLock}
              onChange={(e) => {
                setSelectedProfileId(e.target.value);
                setManualPublicKeyPath(null);
              }}
            >
              {!productionLock && <option value="">不比对模板（仅解析包头）</option>}
              {profiles.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.label}（{p.config.projectName} · {p.config.target}）
                </option>
              ))}
            </select>
          </label>

          <div className="field">
            <span className="field__label">
              32B 受信公钥（可选，用于 Ed25519ph 验签）
            </span>
            <div className="path-picker-row">
              <div
                className="path-display mono"
                title={effectivePublicKeyPath ?? ""}
              >
                <IconKey size={13} style={{ flexShrink: 0, opacity: 0.6 }} />
                <span>
                  {effectivePublicKeyPath
                    ? basename(effectivePublicKeyPath)
                    : "未指定公钥"}
                </span>
              </div>
              {!(productionLock && expectedProfileObj?.trustedPublicKeyPath) && (
                <>
                  <button
                    type="button"
                    className="btn btn--secondary btn--sm"
                    onClick={() => void handlePickPublicKey()}
                  >
                    选择公钥
                  </button>
                  {manualPublicKeyPath && (
                    <button
                      type="button"
                      className="icon-btn icon-btn--danger"
                      title="清除手动选择的公钥"
                      onClick={() => setManualPublicKeyPath(null)}
                    >
                      <IconX size={14} />
                    </button>
                  )}
                </>
              )}
            </div>
          </div>
        </div>
      </section>

      {inspecting && (
        <div className="card loading-strip">正在解析并校验 .efw 容器与哈希...</div>
      )}

      {inspectError && (
        <div className="gate-banner gate-banner--fail">
          <div className="gate-banner__icon">
            <IconShieldAlert size={34} />
          </div>
          <div className="gate-banner__body">
            <div className="gate-banner__title">红灯拦截 · 升级包解析失败</div>
            <p className="gate-banner__desc">{inspectError}</p>
          </div>
        </div>
      )}

      {/* Big Unmistakable Pass / Block Verification Gate */}
      {result && gateVerdict && (
        <section
          className={`gate-banner ${gateVerdict.passed ? "gate-banner--pass" : "gate-banner--fail"}`}
        >
          <div className="gate-banner__icon">
            {gateVerdict.passed ? (
              <IconShieldCheck size={36} />
            ) : (
              <IconShieldAlert size={36} />
            )}
          </div>
          <div className="gate-banner__body">
            <div className="gate-banner__title">
              {gateVerdict.passed ? "绿灯放行 · 核验通过" : "红灯拦截 · 禁止下发"}
            </div>
            {gateVerdict.passed ? (
              <p className="gate-banner__desc">
                Header/Payload CRC32 校验通过
                {expectedProfileObj
                  ? `，与模板「${expectedProfileObj.label}」的 Project ID / Hardware ID / 目标及硬件版本范围完全一致`
                  : ""}
                {result.signatureStatus === "verified"
                  ? "，且 Ed25519ph 公钥验签通过"
                  : ""}
                。
              </p>
            ) : (
              <ul className="gate-banner__list">
                {gateVerdict.failures.map((item, idx) => (
                  <li key={idx}>{item}</li>
                ))}
              </ul>
            )}

            {gateVerdict.advisories.length > 0 && (
              <div className="gate-banner__advisories">
                {gateVerdict.advisories.map((note, idx) => (
                  <div key={idx} className="gate-advisory-item">
                    注意：{note}
                  </div>
                ))}
              </div>
            )}
          </div>
        </section>
      )}

      {/* Filename Consistency Health Bar + Signature Badge + Metadata Grid */}
      {result && sigMeta && (
        <>
          {/* Filename Consistency Bar */}
          <section
            className={`health-bar health-bar--${result.filenameMatchStatus}`}
          >
            <div className="health-bar__main">
              <div className="health-bar__top">
                <span
                  className={`badge badge--${
                    result.filenameMatchStatus === "ok"
                      ? "ok"
                      : result.filenameMatchStatus === "warn"
                        ? "warn"
                        : "danger"
                  }`}
                >
                  {result.filenameMatchStatus === "ok"
                    ? "文件名一致"
                    : result.filenameMatchStatus === "warn"
                      ? "文件名提醒"
                      : "文件名冲突"}
                </span>
                <span className="health-bar__msg">
                  {result.filenameMatchMessage}
                </span>
              </div>
              <div className="health-bar__names mono">
                磁盘文件名：<strong>{result.actualFilename}</strong>
              </div>
            </div>
            <div className="health-bar__pills">
              <CopyPill
                compact
                label="规范后缀"
                value={result.expectedSuffix}
              />
              {expectedProfileObj && (
                <CopyPill
                  compact
                  label="建议全名"
                  value={`${expectedProfileObj.config.projectName}${
                    result.expectedSuffix.startsWith("_")
                      ? result.expectedSuffix
                      : `_${result.expectedSuffix}`
                  }`}
                />
              )}
            </div>
          </section>

          {/* Signature 4-State Card */}
          <section className="card sig-card">
            <div className="sig-card__left">
              <span className={`sig-badge sig-badge--${sigMeta.tone}`}>
                {sigMeta.label}
              </span>
              <span className="sig-card__message">{result.signatureMessage}</span>
            </div>
            {result.keyIdHex && (
              <CopyPill compact label="Key ID" value={result.keyIdHex} />
            )}
          </section>

          {/* Structured Metadata Grid */}
          <section className="card">
            <div className="card__head-inline">
              <h3 className="card__title">EFW 容器元数据</h3>
              <span className="badge badge--neutral mono">
                EFW v{result.formatVersion} · Header {result.headerLength} B
              </span>
            </div>

            <div className="meta-grid">
              <div className="meta-cell">
                <span className="meta-cell__label">升级目标 (Target)</span>
                <span className="meta-cell__val mono">
                  {result.targetCanonical}{" "}
                  <small className="text-muted">(ID: {result.targetId})</small>
                </span>
              </div>
              <div className="meta-cell">
                <span className="meta-cell__label">固件版本</span>
                <span className="meta-cell__val mono">
                  V{result.fwVersionFormatted}{" "}
                  <small className="text-muted">({result.fwVersionHex})</small>
                </span>
              </div>
              <div className="meta-cell">
                <span className="meta-cell__label">防回滚下限</span>
                <span
                  className={`meta-cell__val mono ${
                    isNonZeroVersion(result.minAllowVersionFormatted)
                      ? "text-warn"
                      : ""
                  }`}
                >
                  {result.minAllowVersionFormatted}{" "}
                  <small className="text-muted">
                    ({result.minAllowVersionHex})
                  </small>
                </span>
              </div>
              <div className="meta-cell">
                <span className="meta-cell__label">Project ID</span>
                <span className="meta-cell__val mono">{result.projectId}</span>
              </div>
              <div className="meta-cell">
                <span className="meta-cell__label">Hardware ID</span>
                <span className="meta-cell__val mono">{result.hardwareId}</span>
              </div>
              <div className="meta-cell">
                <span className="meta-cell__label">兼容硬件版本</span>
                <span className="meta-cell__val mono">
                  {result.hwVerMin} .. {result.hwVerMax}
                </span>
              </div>
              <div className="meta-cell">
                <span className="meta-cell__label">载荷大小 (Payload)</span>
                <span className="meta-cell__val mono">
                  {formatBytes(result.payloadLength)}
                </span>
              </div>
              <div className="meta-cell">
                <span className="meta-cell__label">文件总大小</span>
                <span className="meta-cell__val mono">
                  {formatBytes(result.totalSize)}
                </span>
              </div>
            </div>

            <div className="copy-pills-grid" style={{ marginTop: 14 }}>
              <CopyPill label="Header CRC32" value={result.headerCrc32} />
              <CopyPill label="Payload CRC32" value={result.payloadCrc32} />
              <CopyPill fullWidth label="文件 SHA-256" value={result.fileSha256} />
            </div>

            {/* Unpack .bin action bar */}
            <div className="unpack-bar">
              <button
                type="button"
                className="btn btn--secondary"
                disabled={unpacking}
                onClick={() => void handleUnpack()}
              >
                <IconDownload size={15} />
                {unpacking ? "正在解包..." : "解包提取 .bin"}
              </button>
              <label className="checkbox-row">
                <input
                  type="checkbox"
                  checked={unpackOverwrite}
                  onChange={(e) => setUnpackOverwrite(e.target.checked)}
                />
                <span>允许覆盖已有输出文件</span>
              </label>
            </div>

            {unpackError && (
              <div className="alert alert--error" style={{ marginTop: 12 }}>
                {unpackError}
              </div>
            )}

            {unpackResult && (
              <div className="unpack-result">
                <div className="unpack-result__head">
                  <span>
                    已提取载荷：
                    <strong className="mono">
                      {formatBytes(unpackResult.payloadLength)}
                    </strong>
                  </span>
                  <button
                    type="button"
                    className="btn btn--secondary btn--xs"
                    onClick={() => void api.revealInFolder(unpackResult.outBinPath)}
                  >
                    <IconFolderOpen size={13} />
                    在文件夹中显示
                  </button>
                </div>
                <div className="copy-pills-grid" style={{ marginTop: 8 }}>
                  <CopyPill
                    fullWidth
                    compact
                    label="载荷 SHA-256"
                    value={unpackResult.payloadSha256}
                  />
                  <CopyPill
                    fullWidth
                    compact
                    label="输出路径"
                    value={unpackResult.outBinPath}
                  />
                </div>
              </div>
            )}
          </section>
        </>
      )}
    </div>
  );
}
