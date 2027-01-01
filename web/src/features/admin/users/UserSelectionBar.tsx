import { useState, type RefObject } from "react";
import { LuxButton, LuxSelectField, LuxTextField } from "../../../components/ui";
import type { AdminUserPermissionPreset } from "../../../lib/api/types";

export type BatchMembershipActionInput =
  | { kind: "ip_threshold"; threshold: number };

type UserSelectionBarProps = {
  selectedCount: number;
  batchPanelHeadingRef: RefObject<HTMLHeadingElement | null>;
  preferenceCopyButtonRef?: RefObject<HTMLButtonElement | null>;
  permissionCopyButtonRef: RefObject<HTMLButtonElement | null>;
  batchActionPending: boolean;
  anyCopyDialogOpen: boolean;
  applyingPreset: boolean;
  updatingMembership: boolean;
  presetsPending: boolean;
  presetsErrorMessage?: string;
  presets: readonly AdminUserPermissionPreset[];
  batchPresetId: string;
  batchError: string;
  batchMembershipError: string;
  onChangeBatchPresetId: (presetId: string) => void;
  onConfirmBatchMembership: (action: BatchMembershipActionInput) => void;
  onOpenCopyPreference: () => void;
  onOpenCopyPermission: () => void;
  onConfirmBatchPreset: () => void;
  onClearSelection: () => void;
};

export function UserSelectionBar({
  selectedCount,
  batchPanelHeadingRef,
  preferenceCopyButtonRef,
  permissionCopyButtonRef,
  batchActionPending,
  anyCopyDialogOpen,
  applyingPreset,
  updatingMembership,
  presetsPending,
  presetsErrorMessage,
  presets,
  batchPresetId,
  batchError,
  batchMembershipError,
  onChangeBatchPresetId,
  onConfirmBatchMembership,
  onOpenCopyPreference,
  onOpenCopyPermission,
  onConfirmBatchPreset,
  onClearSelection,
}: UserSelectionBarProps) {
  const [ipInput, setIpInput] = useState("");
  const [localError, setLocalError] = useState("");

  const controlsDisabled = batchActionPending || anyCopyDialogOpen;
  const presetValid = Boolean(batchPresetId) && presets.some((preset) => preset.id === batchPresetId);

  function submitIpThreshold() {
    const raw = ipInput.trim();
    const threshold = raw === "" ? 0 : Number(raw);
    if (!Number.isInteger(threshold) || threshold < 0 || threshold === 1) {
      setLocalError("并发 IP 阈值至少为 2；留空表示恢复系统默认阈值。");
      return;
    }
    setLocalError("");
    onConfirmBatchMembership({ kind: "ip_threshold", threshold });
  }

  return (
    <section className="lux-users-selection" role="region" aria-label="批量操作" aria-labelledby="lux-users-batch-title">
      <strong id="lux-users-batch-title" ref={batchPanelHeadingRef} tabIndex={-1}>当前页已选 {selectedCount} 人</strong>
      <span className="lux-users-selection-hint">仅对当前页勾选的用户操作，换页或筛选后清空</span>
      <div className="lux-users-selection-divider" aria-hidden="true" />
      <LuxButton tone="secondary" size="compact" ref={preferenceCopyButtonRef} type="button" aria-label="复制偏好" onClick={onOpenCopyPreference} disabled={controlsDisabled}>
        复制偏好
      </LuxButton>
      <LuxButton tone="secondary" size="compact" ref={permissionCopyButtonRef} type="button" aria-label="复制权限" onClick={onOpenCopyPermission} disabled={controlsDisabled}>
        复制权限
      </LuxButton>
      <label>角色预设
        <LuxSelectField
          aria-label="批量角色预设"
          value={batchPresetId}
          onChange={(event) => onChangeBatchPresetId(event.target.value)}
          disabled={presetsPending || controlsDisabled}
        >
          <option value="">选择角色预设</option>
          {presets.map((preset) => <option key={preset.id} value={preset.id}>{preset.name}</option>)}
        </LuxSelectField>
      </label>
      <LuxButton tone="primary" size="compact" type="button" aria-label="批量应用角色预设" onClick={onConfirmBatchPreset} disabled={!presetValid || controlsDisabled}>
        {applyingPreset ? "应用中…" : "应用预设"}
      </LuxButton>
      <span className="lux-users-selection-spacer" />
      <LuxButton tone="secondary" size="compact" type="button" onClick={onClearSelection} disabled={controlsDisabled}>清除选择</LuxButton>

      <div className="lux-users-selection-membership" aria-label="批量并发 IP 阈值">
        <span className="lux-users-selection-group-label">并发 IP</span>
        <div className="lux-users-selection-inline">
          <LuxTextField
            type="number"
            min={2}
            step={1}
            aria-label="批量设置 IP 阈值"
            placeholder="IP 阈值（留空默认）"
            value={ipInput}
            disabled={controlsDisabled}
            onChange={(event) => setIpInput(event.target.value)}
          />
          <LuxButton tone="secondary" size="compact" type="button" aria-label="应用批量 IP 阈值" disabled={controlsDisabled} onClick={submitIpThreshold}>
            {updatingMembership ? "保存中…" : "设 IP"}
          </LuxButton>
        </div>
      </div>

      {presetsErrorMessage ? <p className="lux-error-copy" role="alert" style={{ flexBasis: "100%" }}>角色预设加载失败：{presetsErrorMessage}</p> : null}
      {batchError ? <p className="lux-error-copy" role="alert" style={{ flexBasis: "100%" }}>批量应用失败：{batchError}</p> : null}
      {localError ? <p className="lux-error-copy" role="alert" style={{ flexBasis: "100%" }}>{localError}</p> : null}
      {batchMembershipError ? <p className="lux-error-copy" role="alert" style={{ flexBasis: "100%" }}>批量 IP 更新失败：{batchMembershipError}</p> : null}
    </section>
  );
}
