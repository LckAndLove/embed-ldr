import { useEffect, useState } from "react";
import { api, pickSingleFile } from "../api/tauri";
import type { SavedProfile, StackHint } from "../types/ipc";
import {
  basename,
  createClientId,
  formatError,
  isStandardTarget,
} from "../utils/format";
import { IconPlus, IconX } from "./Icons";

export interface ProfileModalProps {
  open: boolean;
  profiles: SavedProfile[];
  initialEditId: string | null;
  onClose: () => void;
  onSaved: (profile: SavedProfile) => void;
  onDeleted: (id: string) => void;
}

const DEFAULT_DRAFT: SavedProfile = {
  id: "",
  label: "",
  stackHint: "ssc",
  maxSizeBytes: 262144,
  trustedPublicKeyPath: null,
  config: {
    projectName: "SERVO_DRV",
    projectId: "0x10010001",
    hardwareId: "0x00000001",
    hwVerMin: 1,
    hwVerMax: 1,
    target: "MCU",
    fwVersion: "1.0.0.0",
    minAllowVersion: "0",
    foePacketSize: 0,
  },
};

export function ProfileModal({
  open,
  profiles,
  initialEditId,
  onClose,
  onSaved,
  onDeleted,
}: ProfileModalProps) {
  const [editingId, setEditingId] = useState<string | null>(initialEditId);
  const [draft, setDraft] = useState<SavedProfile>(DEFAULT_DRAFT);
  const [customTargetMode, setCustomTargetMode] = useState(false);
  const [maxSizeText, setMaxSizeText] = useState("");
  const [saving, setSaving] = useState(false);
  const [deletingId, setDeletingId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    setError(null);
    const targetProfile = initialEditId
      ? profiles.find((p) => p.id === initialEditId) ?? null
      : null;

    if (targetProfile) {
      loadProfileIntoDraft(targetProfile);
    } else {
      startNewDraft();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, initialEditId]);

  if (!open) return null;

  function loadProfileIntoDraft(profile: SavedProfile) {
    setEditingId(profile.id);
    setDraft({
      ...profile,
      config: { ...profile.config },
    });
    setCustomTargetMode(!isStandardTarget(profile.config.target));
    setMaxSizeText(profile.maxSizeBytes != null ? String(profile.maxSizeBytes) : "");
    setError(null);
  }

  function startNewDraft() {
    setEditingId(null);
    setDraft({
      ...DEFAULT_DRAFT,
      id: createClientId("profile"),
      config: { ...DEFAULT_DRAFT.config },
    });
    setCustomTargetMode(false);
    setMaxSizeText("");
    setError(null);
  }

  function updateStackHint(hint: StackHint) {
    setDraft((prev) => ({
      ...prev,
      stackHint: hint,
      config: {
        ...prev.config,
        foePacketSize:
          hint === "ssc"
            ? 0
            : hint === "soes" && prev.config.foePacketSize === 0
              ? 128
              : prev.config.foePacketSize,
      },
    }));
  }

  async function handlePickPublicKey() {
    const picked = await pickSingleFile({
      title: "选择产线验签受信 32B 公钥文件",
      filters: [{ name: "公钥文件", extensions: ["bin", "pub", "key", "hex", "txt"] }],
    });
    if (picked) {
      setDraft((prev) => ({ ...prev, trustedPublicKeyPath: picked }));
    }
  }

  async function handleSave() {
    const label = draft.label.trim();
    if (!label) {
      setError("请填写模板名称");
      return;
    }
    if (!draft.config.projectName.trim()) {
      setError("请填写项目简称（用于生成 FoE 文件名）");
      return;
    }
    let parsedMaxSize: number | null = null;
    if (maxSizeText.trim()) {
      const n = Number(maxSizeText.trim());
      if (!Number.isInteger(n) || n <= 0) {
        setError("最大固件体积上限必须为正整数（字节）");
        return;
      }
      parsedMaxSize = n;
    }

    const payload: SavedProfile = {
      ...draft,
      id: editingId ?? (draft.id || createClientId("profile")),
      label,
      maxSizeBytes: parsedMaxSize,
      config: {
        ...draft.config,
        projectName: draft.config.projectName.trim(),
        projectId: draft.config.projectId.trim(),
        hardwareId: draft.config.hardwareId.trim(),
        target: draft.config.target.trim().toUpperCase(),
        fwVersion: draft.config.fwVersion.trim() || "1.0.0.0",
        minAllowVersion: draft.config.minAllowVersion.trim() || "0.0.0.0",
      },
    };

    setSaving(true);
    setError(null);
    try {
      const saved = await api.saveProfile(payload);
      onSaved(saved);
      onClose();
    } catch (err) {
      setError(formatError(err));
    } finally {
      setSaving(false);
    }
  }

  async function handleDelete(id: string) {
    setDeletingId(id);
    setError(null);
    try {
      await api.deleteProfile(id);
      onDeleted(id);
      if (editingId === id) {
        const remaining = profiles.filter((p) => p.id !== id);
        if (remaining[0]) {
          loadProfileIntoDraft(remaining[0]);
        } else {
          startNewDraft();
        }
      }
    } catch (err) {
      setError(formatError(err));
    } finally {
      setDeletingId(null);
    }
  }

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal-panel"
        role="dialog"
        aria-modal="true"
        aria-label="机型模板管理"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-header">
          <div>
            <h2 className="modal-title">机型模板管理</h2>
            <p className="modal-subtitle">
              保存机型标识、目标与协议栈参数；绝不保存签名私钥。
            </p>
          </div>
          <button
            type="button"
            className="icon-btn"
            onClick={onClose}
            aria-label="关闭窗口"
          >
            <IconX size={16} />
          </button>
        </div>

        <div className="modal-body-split">
          {/* Left: saved profiles list with two-way hover × deletion */}
          <aside className="profile-list-pane">
            <div className="profile-list-pane__head">
              <span className="section-micro-label">已保存模板 ({profiles.length})</span>
              <button
                type="button"
                className="btn btn--ghost btn--xs"
                onClick={startNewDraft}
              >
                <IconPlus size={13} />
                新建
              </button>
            </div>
            <div className="profile-list">
              {profiles.map((p) => {
                const isSelected = editingId === p.id;
                return (
                  <div
                    key={p.id}
                    className={`profile-list-item ${isSelected ? "is-selected" : ""}`}
                    onClick={() => loadProfileIntoDraft(p)}
                  >
                    <div className="profile-list-item__info">
                      <div className="profile-list-item__name">{p.label}</div>
                      <div className="profile-list-item__meta mono">
                        {p.config.projectName} · {p.config.target}
                      </div>
                    </div>
                    <button
                      type="button"
                      className="row-delete-btn"
                      title={`删除模板「${p.label}」`}
                      aria-label={`删除模板 ${p.label}`}
                      disabled={deletingId === p.id}
                      onClick={(e) => {
                        e.stopPropagation();
                        void handleDelete(p.id);
                      }}
                    >
                      <IconX size={13} />
                    </button>
                  </div>
                );
              })}
              {profiles.length === 0 && (
                <div className="empty-hint-small">暂无已保存模板，请在右侧新建</div>
              )}
            </div>
          </aside>

          {/* Right: profile form */}
          <div className="profile-form-pane">
            <div className="form-grid-2">
              <label className="field field--full">
                <span className="field__label">模板名称</span>
                <input
                  type="text"
                  className="input"
                  placeholder="例如：NAC-Servo 主控板 MCU"
                  value={draft.label}
                  onChange={(e) =>
                    setDraft((prev) => ({ ...prev, label: e.target.value }))
                  }
                />
              </label>

              <label className="field">
                <span className="field__label">项目简称（文件名首段）</span>
                <input
                  type="text"
                  className="input mono"
                  placeholder="MY_PROJ"
                  value={draft.config.projectName}
                  onChange={(e) =>
                    setDraft((prev) => ({
                      ...prev,
                      config: { ...prev.config, projectName: e.target.value },
                    }))
                  }
                />
              </label>

              <div className="field">
                <span className="field__label">协议栈预设</span>
                <div className="segmented">
                  {(
                    [
                      ["ssc", "SSC"],
                      ["soes", "SOES"],
                      ["other", "其他"],
                    ] as const
                  ).map(([val, label]) => (
                    <button
                      key={val}
                      type="button"
                      className={`segmented__btn ${draft.stackHint === val ? "is-active" : ""}`}
                      onClick={() => updateStackHint(val)}
                    >
                      {label}
                    </button>
                  ))}
                </div>
              </div>

              <label className="field">
                <span className="field__label">Project ID</span>
                <input
                  type="text"
                  className="input mono"
                  placeholder="0x10010001"
                  value={draft.config.projectId}
                  onChange={(e) =>
                    setDraft((prev) => ({
                      ...prev,
                      config: { ...prev.config, projectId: e.target.value },
                    }))
                  }
                />
              </label>

              <label className="field">
                <span className="field__label">Hardware ID</span>
                <input
                  type="text"
                  className="input mono"
                  placeholder="1 或 0x0001"
                  value={draft.config.hardwareId}
                  onChange={(e) =>
                    setDraft((prev) => ({
                      ...prev,
                      config: { ...prev.config, hardwareId: e.target.value },
                    }))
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
                  value={draft.config.hwVerMin}
                  onChange={(e) =>
                    setDraft((prev) => ({
                      ...prev,
                      config: {
                        ...prev.config,
                        hwVerMin: Math.max(0, Math.min(65535, Number(e.target.value) || 0)),
                      },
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
                  value={draft.config.hwVerMax}
                  onChange={(e) =>
                    setDraft((prev) => ({
                      ...prev,
                      config: {
                        ...prev.config,
                        hwVerMax: Math.max(0, Math.min(65535, Number(e.target.value) || 0)),
                      },
                    }))
                  }
                />
              </label>

              <div className="field field--full">
                <span className="field__label">默认升级目标</span>
                <div className="target-selector-row">
                  {(["MCU", "FPGA", "SII", "EEPROM"] as const).map((t) => (
                    <button
                      key={t}
                      type="button"
                      className={`chip-btn ${!customTargetMode && draft.config.target.toUpperCase() === t ? "is-active" : ""}`}
                      onClick={() => {
                        setCustomTargetMode(false);
                        setDraft((prev) => ({
                          ...prev,
                          config: { ...prev.config, target: t },
                        }));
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
                      if (isStandardTarget(draft.config.target)) {
                        setDraft((prev) => ({
                          ...prev,
                          config: { ...prev.config, target: "T0005" },
                        }));
                      }
                    }}
                  >
                    自定义
                  </button>
                  {customTargetMode && (
                    <input
                      type="text"
                      className="input input--sm mono"
                      style={{ width: 112 }}
                      placeholder="T0005"
                      value={draft.config.target}
                      onChange={(e) =>
                        setDraft((prev) => ({
                          ...prev,
                          config: { ...prev.config, target: e.target.value.toUpperCase() },
                        }))
                      }
                    />
                  )}
                </div>
              </div>

              <label className="field">
                <span className="field__label">默认版本号</span>
                <input
                  type="text"
                  className="input mono"
                  placeholder="1.0.0.0"
                  value={draft.config.fwVersion}
                  onChange={(e) =>
                    setDraft((prev) => ({
                      ...prev,
                      config: { ...prev.config, fwVersion: e.target.value },
                    }))
                  }
                />
              </label>

              <label className="field">
                <span className="field__label">FoE 单包载荷 (字节，0=关闭)</span>
                <input
                  type="number"
                  min={0}
                  className="input mono"
                  value={draft.config.foePacketSize}
                  onChange={(e) =>
                    setDraft((prev) => ({
                      ...prev,
                      config: {
                        ...prev.config,
                        foePacketSize: Math.max(0, Number(e.target.value) || 0),
                      },
                    }))
                  }
                />
              </label>

              <label className="field">
                <span className="field__label">固件体积上限（字节，可选）</span>
                <input
                  type="text"
                  className="input mono"
                  placeholder="例如 262144（留空不限制）"
                  value={maxSizeText}
                  onChange={(e) => setMaxSizeText(e.target.value)}
                />
              </label>

              <label className="field">
                <span className="field__label">默认防回滚下限 (0=关闭)</span>
                <input
                  type="text"
                  className="input mono"
                  placeholder="0.0.0.0"
                  value={draft.config.minAllowVersion}
                  onChange={(e) =>
                    setDraft((prev) => ({
                      ...prev,
                      config: { ...prev.config, minAllowVersion: e.target.value },
                    }))
                  }
                />
              </label>

              <div className="field field--full">
                <span className="field__label">
                  产线受信公钥（32B 公钥文件，用于查验放行，非私钥）
                </span>
                <div className="path-picker-row">
                  <div
                    className="path-display mono"
                    title={draft.trustedPublicKeyPath ?? ""}
                  >
                    {draft.trustedPublicKeyPath
                      ? basename(draft.trustedPublicKeyPath)
                      : "未绑定（查验时可手动指定或免验签）"}
                  </div>
                  <button
                    type="button"
                    className="btn btn--secondary btn--sm"
                    onClick={() => void handlePickPublicKey()}
                  >
                    选择公钥
                  </button>
                  {draft.trustedPublicKeyPath && (
                    <button
                      type="button"
                      className="icon-btn icon-btn--danger"
                      title="清除受信公钥"
                      onClick={() =>
                        setDraft((prev) => ({
                          ...prev,
                          trustedPublicKeyPath: null,
                        }))
                      }
                    >
                      <IconX size={14} />
                    </button>
                  )}
                </div>
              </div>
            </div>

            {error && <div className="alert alert--error">{error}</div>}
          </div>
        </div>

        <div className="modal-footer">
          <button type="button" className="btn btn--ghost" onClick={onClose}>
            取消
          </button>
          <button
            type="button"
            className="btn btn--primary"
            disabled={saving}
            onClick={() => void handleSave()}
          >
            {saving ? "保存中..." : editingId ? "保存修改" : "保存为新模板"}
          </button>
        </div>
      </div>
    </div>
  );
}
