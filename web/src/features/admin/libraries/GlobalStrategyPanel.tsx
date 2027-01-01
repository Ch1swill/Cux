import { HardDrive, Image, Languages, RefreshCw, Save, Sparkles } from "lucide-react";
import { useEffect, useState } from "react";
import { LuxSelect, LuxTextField } from "../../../components/ui";
import type { AdminPlugin, MediaImageVariantCacheSettings, MediaStrategySettings, MetadataRefreshMode } from "../../../lib/api/types";
import { ArtworkSettings, artworkEstimate } from "./ArtworkSettings";
import { ScraperSelect } from "./ScraperListEditor";

export function GlobalStrategyPanel({
  strategy,
  plugins,
  saved,
  saving,
  refreshing,
  error,
  onChange,
  onSave,
  onRefresh,
  onBack,
}: {
  strategy: MediaStrategySettings;
  plugins: AdminPlugin[];
  saved: boolean;
  saving: boolean;
  refreshing: boolean;
  error?: string;
  onChange: (strategy: MediaStrategySettings) => void;
  onSave: (strategy: MediaStrategySettings) => void;
  onRefresh: (mode: MetadataRefreshMode) => void;
  onBack: () => void;
}) {
  const updateImages = (key: keyof MediaStrategySettings["images"], value: boolean | number | string) => {
    onChange({ ...strategy, images: { ...strategy.images, [key]: value } });
  };
  const updateSubtitles = (key: keyof MediaStrategySettings["subtitles"], value: boolean | string[]) => {
    onChange({ ...strategy, subtitles: { ...strategy.subtitles, [key]: value } });
  };
  const variantCache: MediaImageVariantCacheSettings = strategy.images.variantCache ?? {
    enabled: false,
    maxFiles: 20000,
    maxBytes: 2 * 1024 * 1024 * 1024,
    concurrency: 2,
  };
  const variantMaxBytesMb = Math.round(variantCache.maxBytes / (1024 * 1024));
  const [maxFilesDraft, setMaxFilesDraft] = useState(String(variantCache.maxFiles));
  const [maxBytesMbDraft, setMaxBytesMbDraft] = useState(String(variantMaxBytesMb));
  const [concurrencyDraft, setConcurrencyDraft] = useState(String(variantCache.concurrency));
  const [subtitleLanguagesDraft, setSubtitleLanguagesDraft] = useState(strategy.subtitles.languages.join(", "));
  const [editingField, setEditingField] = useState<string | null>(null);

  useEffect(() => {
    if (editingField !== "maxFiles") setMaxFilesDraft(String(variantCache.maxFiles));
  }, [editingField, variantCache.maxFiles]);
  useEffect(() => {
    if (editingField !== "maxBytes") setMaxBytesMbDraft(String(variantMaxBytesMb));
  }, [editingField, variantMaxBytesMb]);
  useEffect(() => {
    if (editingField !== "concurrency") setConcurrencyDraft(String(variantCache.concurrency));
  }, [editingField, variantCache.concurrency]);
  useEffect(() => {
    if (editingField !== "subtitles") setSubtitleLanguagesDraft(strategy.subtitles.languages.join(", "));
  }, [editingField, strategy.subtitles.languages]);

  const updateVariantCache = (patch: Partial<MediaImageVariantCacheSettings>) => {
    onChange({ ...strategy, images: { ...strategy.images, variantCache: { ...variantCache, ...patch } } });
  };
  const clampInt = (raw: string, min: number, max: number, fallback: number) => {
    const parsed = Number.parseInt(raw, 10);
    return Number.isFinite(parsed) ? Math.min(max, Math.max(min, parsed)) : fallback;
  };
  const handleSave = () => {
    const nextMaxFiles = clampInt(maxFilesDraft, 100, 1_000_000, variantCache.maxFiles);
    const nextMaxBytesMb = clampInt(maxBytesMbDraft, 64, 65_536, variantMaxBytesMb);
    const nextConcurrency = clampInt(concurrencyDraft, 1, 4, variantCache.concurrency);
    const parsedLanguages = subtitleLanguagesDraft.split(",").map((value) => value.trim()).filter(Boolean).slice(0, 8);
    const nextLanguages = parsedLanguages.length > 0 ? parsedLanguages : (strategy.subtitles.languages.length > 0 ? strategy.subtitles.languages : ["zh-CN"]);
    const nextStrategy: MediaStrategySettings = {
      ...strategy,
      images: {
        ...strategy.images,
        variantCache: {
          ...variantCache,
          maxFiles: nextMaxFiles,
          maxBytes: nextMaxBytesMb * 1024 * 1024,
          concurrency: nextConcurrency,
        },
      },
      subtitles: {
        ...strategy.subtitles,
        languages: nextLanguages,
      },
    };
    setMaxFilesDraft(String(nextMaxFiles));
    setMaxBytesMbDraft(String(nextMaxBytesMb));
    setConcurrencyDraft(String(nextConcurrency));
    setSubtitleLanguagesDraft(nextLanguages.join(", "));
    onChange(nextStrategy);
    onSave(nextStrategy);
  };
  const estimate = estimateStrategyStorage(strategy);
  const repair = strategy.episodeRepair ?? { tmdbConcurrency: 2, frameConcurrency: 1, frameCooldownSeconds: 3 };
  const updateRepair = (patch: Partial<typeof repair>) =>
    onChange({ ...strategy, episodeRepair: { ...repair, ...patch } });
  const concurrencyOptions: Array<[string, string]> = [1, 2, 3, 4].map(n => [String(n), String(n)]);

  return (
    <section className="lux-library-strategy-panel">
      <header className="lux-library-strategy-heading">
        <div>
          <h2>全局策略</h2>
          <p>给所有未单独覆盖的媒体库提供默认规则，单库可以在编辑窗口里改成自己的策略。</p>
        </div>
        <button className="lux-library-toolbar-button" type="button" onClick={onBack}>返回媒体库</button>
      </header>

      <div className="lux-library-strategy-callout">
        <Sparkles size={17} aria-hidden="true" />
        <span><strong>继承优先</strong> 新增媒体库会自动使用这里的默认值，已有媒体库的自定义覆盖不会被改写。</span>
      </div>

      <div className="lux-library-strategy-grid">
        <section className="lux-library-strategy-card lux-library-strategy-card-wide">
          <div className="lux-library-strategy-card-heading"><div><h3>元数据默认值</h3></div><Languages size={19} aria-hidden="true" /></div>
          <div className="lux-library-strategy-form-grid">
            <StrategySelect label="元数据语言" value={strategy.metadataLanguage} options={[["zh-CN", "简体中文"], ["en-US", "English"]]} onChange={(value) => onChange({ ...strategy, metadataLanguage: value })} />
            <StrategySelect label="图片语言" value={strategy.imageLanguage} options={[["zh-CN", "简体中文"], ["en", "English"], ["", "无语言偏好"]]} onChange={(value) => onChange({ ...strategy, imageLanguage: value })} />
            <StrategySelect label="认证地区" value={strategy.region} options={[["CN", "中国大陆"], ["US", "美国"], ["JP", "日本"]]} onChange={(value) => onChange({ ...strategy, region: value })} />
            <StrategySelect label="元数据刮削模式" value={strategy.metadataRefreshMode ?? "FILL_MISSING"} options={[["FILL_MISSING", "仅补全"], ["FULL_REFRESH", "完整刮削"]]} onChange={(value) => onChange({ ...strategy, metadataRefreshMode: value as MetadataRefreshMode })} />
            <ScraperSelect id="global-strategy-scraper" value={strategy.scraperId ?? ""} plugins={plugins} onChange={(value) => onChange({ ...strategy, scraperId: value || null })} />
          </div>
          <p className="lux-library-strategy-help">仅补全只写入缺失内容；完整刮削会替换已有图片，但锁定的 NFO 字段不会被替换。</p>
          <StrategyToggle label="额外保存元数据到 metadata" description="同时保存一份 NFO 和图片配置卷镜像" checked={strategy.images.writeToMetadata} onChange={(checked) => updateImages("writeToMetadata", checked)} />
        </section>

        <section className="lux-library-strategy-card lux-library-strategy-card-wide">
          <div className="lux-library-strategy-card-heading"><div><h3>图片刮削设置</h3></div><Image size={19} aria-hidden="true" /></div>
          <ArtworkSettings images={strategy.images} onChange={images => onChange({ ...strategy, images })}>
          <div className="lux-library-strategy-image-variants">
            <StrategyToggle
              label="按显示尺寸提供图片（实验性）"
              description="为海报、缩略图、艺术图按需生成 360 / 720 / 1280 像素变体，写入 /config 缓存。全局开启后对所有用户生效。原图不会被修改；关闭时完全使用原图。"
              checked={variantCache.enabled}
              onChange={(enabled) => updateVariantCache({ enabled })}
            />
            <div className="lux-library-strategy-form-grid lux-library-strategy-variant-limits">
              <label>缓存文件上限<LuxTextField
                type="number"
                min="100"
                max="1000000"
                step="100"
                value={maxFilesDraft}
                disabled={!variantCache.enabled}
                onFocus={() => setEditingField("maxFiles")}
                onChange={(event) => {
                  const raw = event.target.value;
                  setMaxFilesDraft(raw);
                  const parsed = Number.parseInt(raw, 10);
                  if (Number.isFinite(parsed) && parsed >= 100 && parsed <= 1_000_000) {
                    updateVariantCache({ maxFiles: parsed });
                  }
                }}
                onBlur={() => {
                  setEditingField(null);
                  const clamped = clampInt(maxFilesDraft, 100, 1_000_000, variantCache.maxFiles);
                  setMaxFilesDraft(String(clamped));
                  if (clamped !== variantCache.maxFiles) updateVariantCache({ maxFiles: clamped });
                }}
              /><small>100 – 1,000,000 个文件</small></label>
              <label>缓存容量上限 (MB)<LuxTextField
                type="number"
                min="64"
                max="65536"
                step="64"
                value={maxBytesMbDraft}
                disabled={!variantCache.enabled}
                onFocus={() => setEditingField("maxBytes")}
                onChange={(event) => {
                  const raw = event.target.value;
                  setMaxBytesMbDraft(raw);
                  const parsed = Number.parseInt(raw, 10);
                  if (Number.isFinite(parsed) && parsed >= 64 && parsed <= 65_536) {
                    updateVariantCache({ maxBytes: parsed * 1024 * 1024 });
                  }
                }}
                onBlur={() => {
                  setEditingField(null);
                  const clamped = clampInt(maxBytesMbDraft, 64, 65_536, variantMaxBytesMb);
                  setMaxBytesMbDraft(String(clamped));
                  if (clamped * 1024 * 1024 !== variantCache.maxBytes) updateVariantCache({ maxBytes: clamped * 1024 * 1024 });
                }}
              /><small>64 MB – 64 GB</small></label>
              <label>生成并发<LuxTextField
                type="number"
                min="1"
                max="4"
                step="1"
                value={concurrencyDraft}
                disabled={!variantCache.enabled}
                onFocus={() => setEditingField("concurrency")}
                onChange={(event) => {
                  const raw = event.target.value;
                  setConcurrencyDraft(raw);
                  const parsed = Number.parseInt(raw, 10);
                  if (Number.isFinite(parsed) && parsed >= 1 && parsed <= 4) {
                    updateVariantCache({ concurrency: parsed });
                  }
                }}
                onBlur={() => {
                  setEditingField(null);
                  const clamped = clampInt(concurrencyDraft, 1, 4, variantCache.concurrency);
                  setConcurrencyDraft(String(clamped));
                  if (clamped !== variantCache.concurrency) updateVariantCache({ concurrency: clamped });
                }}
              /><small>1 – 4，默认 2</small></label>
            </div>
          </div>
          </ArtworkSettings>
        </section>

        <section className="lux-library-strategy-card lux-library-strategy-card-wide">
          <div className="lux-library-strategy-card-heading"><div><h3>单集自动补全</h3></div><RefreshCw size={19} aria-hidden="true" /></div>
          <div className="lux-library-strategy-form-grid">
            <StrategySelect label="TMDb 查询并发" value={String(repair.tmdbConcurrency)} options={concurrencyOptions}
              onChange={value => updateRepair({ tmdbConcurrency: Number(value) })} />
            <StrategySelect label="截图并发" value={String(repair.frameConcurrency)} options={concurrencyOptions}
              onChange={value => updateRepair({ frameConcurrency: Number(value) })} />
            <label className="lux-episode-frame">截图冷却时间<output>{repair.frameCooldownSeconds} 秒</output>
              <input aria-label="截图冷却时间" type="range" min={0} max={60} step={1}
                value={repair.frameCooldownSeconds} aria-valuetext={repair.frameCooldownSeconds + " 秒"}
                onChange={event => updateRepair({ frameCooldownSeconds: Number(event.target.value) })} />
            </label>
          </div>
          <p className="lux-library-strategy-help">所有启用 TMDb 自动刮削的库共用这些上限。保存后下一批生效，无需启动全局刮削。每个截图任务完成后独立冷却，设为 0 秒可连续截图。提高并发会增加网盘流量和 CPU 占用。</p>
        </section>

        <section className="lux-library-strategy-card">
          <div className="lux-library-strategy-card-heading"><div><h3>字幕默认值</h3></div><Languages size={19} aria-hidden="true" /></div>
          <div className="lux-library-strategy-toggle-list">
            <StrategyToggle label="自动下载字幕" checked={strategy.subtitles.autoDownload} onChange={(checked) => updateSubtitles("autoDownload", checked)} />
            <StrategyToggle label="仅下载强制字幕" checked={strategy.subtitles.forcedOnly} onChange={(checked) => updateSubtitles("forcedOnly", checked)} />
            <StrategyToggle label="包含听障字幕" checked={strategy.subtitles.hearingImpaired} onChange={(checked) => updateSubtitles("hearingImpaired", checked)} />
          </div>
          <label className="lux-library-strategy-language-input">默认语言<LuxTextField
            value={subtitleLanguagesDraft}
            onFocus={() => setEditingField("subtitles")}
            onChange={(event) => {
              const raw = event.target.value;
              setSubtitleLanguagesDraft(raw);
              const parsed = raw.split(",").map((value) => value.trim()).filter(Boolean).slice(0, 8);
              if (parsed.length > 0) updateSubtitles("languages", parsed);
            }}
            onBlur={() => {
              setEditingField(null);
              const parsed = subtitleLanguagesDraft.split(",").map((value) => value.trim()).filter(Boolean).slice(0, 8);
              const next = parsed.length > 0 ? parsed : ["zh-CN"];
              setSubtitleLanguagesDraft(next.join(", "));
              updateSubtitles("languages", next);
            }}
            placeholder="zh-CN, en"
          /><small>使用逗号分隔，最多 8 种语言。</small></label>
        </section>

        <section className="lux-library-strategy-card">
          <div className="lux-library-strategy-card-heading"><div><h3>存储预估</h3></div><HardDrive size={19} aria-hidden="true" /></div>
          <div className="lux-library-strategy-estimate"><strong>{estimate.storage}</strong><span>每 10,000 个条目</span><small>按每项最多 {estimate.imagesPerItem} 张估算，实际大小取决于来源和格式。</small></div>
          <label className="lux-library-strategy-scope">应用范围<LuxSelect value={strategy.applyScope} options={[{ value: "NEW_CONTENT", label: "仅新内容" }, { value: "SELECTED_CONTENT", label: "刷新选中内容" }, { value: "ALL_CONTENT", label: "后台刷新全部内容" }]} onChange={(applyScope) => onChange({ ...strategy, applyScope })} aria-label="策略应用范围" /><small>{scopeDescription(strategy.applyScope)}</small></label>
        </section>
      </div>

      <footer className="lux-library-strategy-footer">
        <span>{saved ? "全局策略已保存" : "保存后，新内容会按此策略处理。"}{error ? ` ${error}` : ""}</span>
        <div className="lux-library-strategy-footer-actions">
          <button className="lux-library-toolbar-button" type="button" onClick={() => onRefresh((strategy.metadataRefreshMode ?? "FILL_MISSING") as MetadataRefreshMode)} disabled={refreshing}><RefreshCw size={15} /> {refreshing ? "提交中…" : "开始全局刮削"}</button>
          <button className="lux-library-toolbar-button is-primary" type="button" onClick={handleSave} disabled={saving}><Save size={15} /> {saving ? "保存中…" : "保存全局策略"}</button>
        </div>
      </footer>
    </section>
  );
}

export function StrategyToggle({ label, description, checked, onChange }: { label: string; description?: string; checked: boolean; onChange: (checked: boolean) => void }) {
  return <label className="lux-library-strategy-toggle"><input type="checkbox" checked={checked} onChange={(event) => onChange(event.target.checked)} /><span><strong>{label}</strong>{description ? <small>{description}</small> : null}</span><i aria-hidden="true" /></label>;
}

export function StrategySelect({ label, value, options, onChange }: { label: string; value: string; options: Array<[string, string]>; onChange: (value: string) => void }) {
  return <label className="lux-library-strategy-select">{label}<LuxSelect value={value} options={options.map(([optionValue, optionLabel]) => ({ value: optionValue, label: optionLabel }))} onChange={onChange} aria-label={label} /></label>;
}

function estimateStrategyStorage(strategy: MediaStrategySettings) {
  const imagesPerItem = artworkEstimate(strategy.images);
  return { imagesPerItem, storage: (imagesPerItem * 1.8).toFixed(1) + " GB" };
}

function scopeDescription(scope: string) {
  if (scope === "ALL_CONTENT") return "后续刷新全部内容时进入后台任务队列。";
  if (scope === "SELECTED_CONTENT") return "后续手动刷新时只处理选中的条目。";
  return "只影响之后入库的新内容，不主动刷新现有内容。";
}
