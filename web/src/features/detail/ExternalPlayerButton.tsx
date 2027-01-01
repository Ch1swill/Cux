import { Check, ChevronDown, Copy, ExternalLink, Play } from "lucide-react";
import { createPortal } from "react-dom";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api } from "../../lib/api/client";
import type { MediaSource } from "../../lib/api/types";
import { LuxButton } from "../../components/ui";
import { usePopoverPosition } from "../media/usePopoverPosition";
import { positionMediaActionMenu } from "../media/MediaActionMenu";
import {
  buildExternalPlayerTargets,
  requiresSignedExternalPlayUrl,
  resolveExternalStreamUrl,
  toAbsoluteExternalPlayUrl,
} from "./external-player";

type ExternalPlayerButtonProps = {
  itemId?: string;
  source?: Pick<MediaSource, "id" | "externalUrl" | "streams">;
  audio?: string;
  subtitle?: string;
  label?: string;
  resumeTicks?: number;
  disabled?: boolean;
  onUnavailable?: () => void;
  onNotice?: (message: string) => void;
};

export function ExternalPlayerButton({
  itemId,
  source,
  audio,
  subtitle,
  label = "外部播放",
  resumeTicks = 0,
  disabled = false,
  onUnavailable,
  onNotice,
}: ExternalPlayerButtonProps) {
  const seconds = Number.isFinite(resumeTicks) ? Math.max(0, Math.floor(resumeTicks / 10_000_000)) : 0;
  const [fromStart, setFromStart] = useState(false);
  const [preferred, setPreferred] = useState(() => {
    try { return window.localStorage.getItem("cux.externalPlayer"); } catch { return null; }
  });
  const [open, setOpen] = useState(false);
  const [copied, setCopied] = useState(false);
  const [failedKey, setFailedKey] = useState<string>();
  const [signedState, setSignedState] = useState<{
    key: string;
    url: string;
    expiresAt: number;
  } | null>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);

  const sourceKey = `${itemId ?? ""}:${source?.id ?? ""}:${source?.externalUrl ?? ""}`;
  const needsSignedUrl = useMemo(() => requiresSignedExternalPlayUrl(source), [source]);

  useEffect(() => {
    if (!open || !itemId || !needsSignedUrl) return;
    if (signedState?.key === sourceKey && signedState.expiresAt > Date.now() / 1000) return;
    let cancelled = false;
    api
      .createExternalPlayUrl(itemId, source?.id)
      .then((res) => {
        if (cancelled) return;
        if (!res.url || !(res.expiresAt > Date.now() / 1000)) {
          setFailedKey(sourceKey);
          return;
        }
        setSignedState({
          key: sourceKey,
          url: toAbsoluteExternalPlayUrl(res.url),
          expiresAt: res.expiresAt,
        });
      })
      .catch(() => {
        if (!cancelled) setFailedKey(sourceKey);
      });
    return () => {
      cancelled = true;
    };
  }, [open, itemId, needsSignedUrl, source?.id, sourceKey, signedState]);

  const fallbackStreamUrl = useMemo(
    () => (itemId ? resolveExternalStreamUrl(itemId, source) : undefined),
    [itemId, source],
  );
  const streamUrl = !needsSignedUrl || failedKey === sourceKey
    ? fallbackStreamUrl
    : signedState?.key === sourceKey && signedState.expiresAt > Date.now() / 1000
      ? signedState.url
      : undefined;
  const targets = useMemo(
    () => streamUrl ? buildExternalPlayerTargets(streamUrl, fromStart ? 0 : seconds || undefined, { streams: source?.streams, audio, subtitle })
      .sort((a, b) => Number(b.id === preferred) - Number(a.id === preferred)) : [],
    [streamUrl, fromStart, seconds, preferred, source?.streams, audio, subtitle],
  );

  const closeMenu = useCallback((restoreFocus = false) => {
    setOpen(false);
    if (restoreFocus && triggerRef.current?.isConnected) {
      triggerRef.current.focus();
    }
  }, []);

  const { menuRef, position } = usePopoverPosition({
    open,
    repositionKey: streamUrl ?? "closed",
    onClose: (reason) => closeMenu(reason === "escape"),
    isInside: (target) => Boolean(triggerRef.current?.contains(target)),
    fallbackMenuSize: { width: 248, height: 320 },
    getPosition: (menu, viewport) => {
      const trigger = triggerRef.current?.getBoundingClientRect();
      return trigger
        ? positionMediaActionMenu(trigger, menu, viewport)
        : { left: 16, top: 16 };
    },
  });

  async function handleCopyUrl() {
    if (!streamUrl) return;
    try {
      if (navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(streamUrl);
      } else {
        throw new Error("clipboard unavailable");
      }
      setCopied(true);
      onNotice?.("已复制播放直链。");
      window.setTimeout(() => setCopied(false), 1800);
    } catch {
      onNotice?.("复制失败，请检查浏览器剪贴板权限。");
    }
    closeMenu(true);
  }

  return (
    <>
      <LuxButton
        ref={triggerRef}
        tone="primary"
        size="large"
        type="button"
        data-action="external-play"
        aria-haspopup={itemId ? "menu" : undefined}
        aria-expanded={itemId ? open : undefined}
        disabled={disabled}
        onClick={() => {
          if (!itemId) {
            onUnavailable?.();
            return;
          }
          setFailedKey(undefined);
          if (signedState && signedState.expiresAt - Date.now() / 1000 <= 120) setSignedState(null);
          setFromStart(false);
          setOpen((current) => !current);
        }}
      >
        <Play size={17} fill="currentColor" aria-hidden="true" />
        <span>{seconds ? "继续播放" : label}</span>
        {itemId ? <ChevronDown size={15} aria-hidden="true" /> : null}
      </LuxButton>
      {open ? createPortal(
        <div
          ref={menuRef}
          className="lux-media-action-menu lux-external-player-menu"
          role="menu"
          aria-label="选择外部播放器或复制直链"
          style={{ left: position.left, top: position.top, position: "fixed" }}
        >
          <div className="lux-media-action-menu-heading">
            <span aria-hidden="true"><ExternalLink size={16} /></span>
            <div>
              <strong>外部播放器</strong>
              <small>上次选择的播放器会排在首位</small>
            </div>
          </div>
          {!streamUrl ? <p role="status">正在生成播放链接…</p> : <>
          {seconds > 0 ? (
            <button type="button" className="lux-media-action" role="menuitemcheckbox"
              aria-checked={fromStart} onClick={() => setFromStart(value => !value)}>
              <span>{fromStart ? "从头播放" : "从 " + clockTime(seconds) + " 继续"} · 切换</span>
            </button>
          ) : null}
          {targets.map((player) => (
            <a
              key={player.id}
              className="lux-media-action"
              data-external-player={player.id}
              role="menuitem"
              href={player.href}
              onClick={() => {
                setPreferred(player.id);
                try { window.localStorage.setItem("cux.externalPlayer", player.id); } catch { /* private browsing */ }
                closeMenu(false);
              }}
            >
              <ExternalLink size={16} aria-hidden="true" />
              <span>{player.label}{player.id === preferred ? " · 默认" : ""}</span>
              <small>{[
                seconds > 0 && (player.id === "infuse" || player.id === "iina") ? (fromStart ? "从头" : clockTime(seconds)) : "",
                player.id === "iina" && player.href.includes("&mpv_aid=") ? "音轨" : "",
                player.id === "iina" && player.href.includes("&mpv_sid=") ? "内嵌字幕" : "",
              ].filter(Boolean).join(" · ") || "仅直链"}</small>
            </a>
          ))}
          <button
            className="lux-media-action"
            data-action="copy-stream-url"
            type="button"
            role="menuitem"
            onClick={() => void handleCopyUrl()}
          >
            {copied ? <Check size={16} aria-hidden="true" /> : <Copy size={16} aria-hidden="true" />}
            <span>{copied ? "已复制直链" : "复制直链"}</span>
          </button>
          </>}
        </div>,
        document.body,
      ) : null}
    </>
  );
}

function clockTime(seconds: number) {
  const h = Math.floor(seconds / 3600);
  return [h || null, Math.floor(seconds / 60) % 60, seconds % 60]
    .filter(value => value !== null).map(n => String(n).padStart(2, "0")).join(":");
}
