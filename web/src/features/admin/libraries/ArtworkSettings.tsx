import { ChevronDown, RotateCcw } from "lucide-react";
import { useState, type ReactNode } from "react";
import { LuxSelectField } from "../../../components/ui";
import type {
  MediaArtworkTypeKey, MediaImageLevelKey, MediaImageStrategySettings,
} from "../../../lib/api/types";
import {
  ImageLevelPolicyEditor, resolvedEnabled, updateArtworkPolicy, updateLevelEpisodePolicy,
} from "../ImageLevelPolicyEditor";
import { flatCountOptions } from "../image-policy-presets";
import "./artwork-settings.css";

type Images = MediaImageStrategySettings;
type Level = MediaImageLevelKey;
type Kind = MediaArtworkTypeKey;
const levels = { movie: "电影", series: "电视剧", season: "季", episode: "单集" } as const;
const columns = Object.keys(levels) as Level[];
const rows: [Kind, string, string, Level[]][] = [
  ["poster", "海报", "海报墙上的竖版封面", ["movie", "series", "season"]],
  ["backdrop", "背景图", "详情页的宽幅背景", ["movie", "series", "season"]],
  ["logo", "徽标", "透明背景的片名标识", ["movie", "series", "season"]],
  ["thumbnail", "横版缩略图", "横向卡片的封面", ["movie", "series", "season"]],
  ["backdrop", "单集剧照", "每集列表中的预览图", ["episode"]],
  ["banner", "横幅图", "带片名的长条封面", ["movie", "series", "season"]],
  ["artwork", "艺术图", "透明背景的人物或场景插画", ["movie", "series", "season"]],
  ["disc", "光盘封面", "圆形盘面图案", ["movie", "series"]],
  ["wallpaper", "壁纸", "客户端使用的全屏图片", ["movie", "series", "season"]],
];

export function resetArtwork(images: Images): Images {
  const poster = { sources: ["SCRAPER" as const] };
  return {
    ...images,
    poster: true, backdrop: true, logo: true, thumbnail: true, maxBackdropCount: 1,
    artwork: false, banner: false, disc: false, wallpaper: false,
    thumbnailScrapingMode: "SCRAPER_FIRST", episodeFramePercent: 10,
    levels: {
      movie: { artworks: { poster } },
      series: { artworks: { poster, banner: { enabled: true } } },
      season: { artworks: { poster, backdrop: { enabled: false }, logo: { enabled: false }, thumbnail: { enabled: false } } },
      episode: {
        episodeImagePolicy: "SCRAPER_STILL",
        artworks: { backdrop: { maxCount: 1 }, poster: { enabled: false }, logo: { enabled: false }, thumbnail: { enabled: false } },
      },
    },
  };
}

function episodePolicy(images: Images) {
  const episode = images.levels?.episode;
  const mode = episode?.thumbnailScrapingMode ?? images.thumbnailScrapingMode;
  return episode?.episodeImagePolicy ?? (mode === "NONE" ? "NONE" : mode === "SCREENSHOT_FIRST" ? "LOCAL_SCREENSHOT" : "SCRAPER_STILL");
}

function count(images: Images, level: Level, kind: Kind) {
  if (!resolvedEnabled(images, level, kind)) return 0;
  if (level === "episode" && kind === "backdrop" && episodePolicy(images) === "NONE") return 0;
  const multi = kind === "backdrop" || kind === "artwork" || kind === "wallpaper";
  const limit = images.levels?.[level]?.artworks?.[kind]?.maxCount ?? (multi ? images.maxBackdropCount : 1);
  return Math.min(multi ? 4 : 1, limit);
}

export function artworkEstimate(images: Images) {
  const kinds = new Set(rows.map(([kind]) => kind));
  return Math.max(...columns.map((level) =>
    [...kinds].reduce((sum, kind) => sum + count(images, level, kind), 0),
  ));
}

export function toggleArtwork(images: Images, level: Level, kind: Kind, enabled: boolean) {
  const current = images.levels?.[level];
  const oldMode = current?.thumbnailScrapingMode ?? images.thumbnailScrapingMode;
  let next = images;
  if (enabled && (kind === "poster" || kind === "thumbnail") && oldMode === "NONE") {
    // Unlock only this row in a library that previously used the shared off switch.
    next = { ...images, levels: { ...images.levels, [level]: { ...current, thumbnailScrapingMode: "SCRAPER_FIRST" } } };
    next = updateArtworkPolicy(next, level, kind === "poster" ? "thumbnail" : "poster", { enabled: false });
  }
  if (level === "episode" && kind === "backdrop" && enabled && episodePolicy(images) === "NONE") {
    next = updateLevelEpisodePolicy(next, level, "SCRAPER_STILL");
  }
  next = updateArtworkPolicy(next, level, kind, { enabled });
  return enabled && !count(next, level, kind)
    ? updateArtworkPolicy(next, level, kind, { maxCount: 1 })
    : next;
}

const sourceOptions = [
  { value: "SCRAPER", label: "仅在线刮削" },
  { value: "BOTH", label: "在线优先，缺失时截图" },
  { value: "SCREENSHOT", label: "仅截图（需截图来源）" },
];
const preferences = [
  ["poster", "海报来源"], ["thumbnail", "横版缩略图来源"], ["backdrop", "单集剧照来源"],
] as const;
type SourceKind = typeof preferences[number][0];

function sourceValue(images: Images, kind: SourceKind) {
  const level = images.levels?.[kind === "backdrop" ? "episode" : "movie"];
  const sources = level?.artworks?.[kind]?.sources;
  if (kind === "backdrop" && episodePolicy(images) === "LOCAL_SCREENSHOT") return "SCREENSHOT";
  if (sources?.length === 1) return sources[0];
  if (kind !== "backdrop" && (level?.thumbnailScrapingMode ?? images.thumbnailScrapingMode) === "SCREENSHOT_FIRST") return "LEGACY";
  return "BOTH";
}

export function changeSource(images: Images, kind: SourceKind, value: string) {
  const level = kind === "backdrop" ? "episode" : "movie";
  let next = images;
  if (level === "episode") {
    next = updateLevelEpisodePolicy(images, level, value === "SCREENSHOT" ? "LOCAL_SCREENSHOT" : "SCRAPER_STILL");
  } else if (value === "BOTH" && (images.levels?.movie?.thumbnailScrapingMode ?? images.thumbnailScrapingMode) === "SCREENSHOT_FIRST") {
    next = { ...images, levels: { ...images.levels, movie: { ...images.levels?.movie, thumbnailScrapingMode: "SCRAPER_FIRST" } } };
  }
  return updateArtworkPolicy(next, level, kind, {
    sources: value === "BOTH" ? ["SCRAPER", "SCREENSHOT"] : value === "SCRAPER" ? ["SCRAPER"] : ["SCREENSHOT"],
  });
}

export function ArtworkSettings({ images, onChange, children }: {
  images: Images;
  onChange: (images: Images) => void;
  children?: ReactNode;
}) {
  const [showRules, setShowRules] = useState(false);
  const extraTypes = rows.filter(([kind, , , applicable]) =>
    !applicable.includes("episode") && kind !== "backdrop" && count(images, "episode", kind) > 0,
  );
  return <div className="lux-artwork">
    <div className="lux-artwork-intro">
      <p>勾选入库时要获取的图片。仅补全时会保留已有图片。</p>
      <button type="button" className="lux-library-toolbar-button" onClick={() => onChange(resetArtwork(images))}>
        <RotateCcw size={14} aria-hidden="true" />恢复默认图片策略
      </button>
    </div>
    <table className="lux-artwork-matrix" aria-label="各类媒体的图片刮削设置">
      <thead><tr><th scope="col">图片类型</th>{columns.map(level =>
        <th scope="col" key={level}>{levels[level]}</th>)}</tr></thead>
      <tbody>{rows.map(([kind, label, hint, applicable]) =>
        <tr key={label}>
          <th scope="row">{label}<small>{hint}</small></th>
          {columns.map(level => <td key={level}>
            {applicable.includes(level) ? <label>
              <input type="checkbox" aria-label={level === "episode" && kind === "backdrop" ? label : levels[level] + label}
                checked={count(images, level, kind) > 0}
                onChange={event => onChange(toggleArtwork(images, level, kind, event.target.checked))} />
            </label> : <span aria-label="不适用">—</span>}
          </td>)}
        </tr>)}</tbody>
    </table>
    {extraTypes.length > 0 && <p className="lux-artwork-extra">
      当前配置还为单集开启了{extraTypes.map(([, label]) => label).join("、")}。可在高级设置中调整，或恢复默认图片策略。
    </p>}
    <h4>图片来源偏好</h4>
    <div className="lux-artwork-sources">
      {preferences.map(([kind, label]) => {
        const value = sourceValue(images, kind);
        return <label key={kind}>{label}
          <LuxSelectField aria-label={label} value={value}
            options={value === "LEGACY" ? [...sourceOptions, { value, label: "截图优先（原设置）" }] : sourceOptions}
            onChange={event => onChange(changeSource(images, kind, event.target.value))} />
        </label>;
      })}
      <label>每项最大背景图数量
        <LuxSelectField aria-label="每项最大背景图数量" value={String(images.maxBackdropCount)}
          options={flatCountOptions(images.maxBackdropCount)}
          onChange={event => onChange({ ...images, maxBackdropCount: Number(event.target.value) })} />
      </label>
    </div>
    {count(images, "episode", "backdrop") > 0 && sourceValue(images, "backdrop") !== "SCRAPER" && (
      <label className="lux-episode-frame">
        单集截图位置 <output>{images.episodeFramePercent ?? 10}%</output>
        <input aria-label="单集截图位置" type="range" min={1} max={99} step={1}
          value={images.episodeFramePercent ?? 10}
          onChange={event => onChange({ ...images, episodeFramePercent: Number(event.target.value) })} />
        <small>按单集时长取帧。远程 STRM 截图会消耗网盘流量，每次最多读取 32 MiB。调整后仅影响后续截图。</small>
      </label>
    )}
    <p>海报和横版缩略图的来源偏好适用于电影。单集选择在线优先时，后台会继续查找正式剧照。</p>
    <details className="lux-artwork-advanced" onToggle={event => setShowRules(event.currentTarget.open)}>
      <summary><ChevronDown size={16} aria-hidden="true" />高级设置<small>{children ? "图片缓存、覆盖策略和刮削器" : "覆盖策略和刮削器"}</small></summary>
      {children}
      {showRules && <ImageLevelPolicyEditor
        images={images}
        onChange={onChange}
        inheritLabel="继承"
        emptySummary="无单独设置"
        onToggle={(level, kind, enabled) => onChange(toggleArtwork(images, level, kind, enabled))}
      />}
    </details>
  </div>;
}
