import { Film, Play, Search, Star, Tv, X } from "lucide-react";
import { useEffect } from "react";
import { useNavigate } from "react-router-dom";
import type { DiscoverChartItem } from "../../lib/api/types";

const PLATFORM_LABELS: Record<string, string> = {
  douban: "豆瓣",
  iqiyi: "爱奇艺",
  tencent: "腾讯视频",
  youku: "优酷",
  bilibili: "B站",
  mgtv: "芒果TV",
};

type DiscoverDetailModalProps = {
  item: DiscoverChartItem | null;
  onClose: () => void;
};

export function DiscoverDetailModal({
  item,
  onClose,
}: DiscoverDetailModalProps) {
  const navigate = useNavigate();
  useEffect(() => {
    if (!item) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [item, onClose]);

  if (!item) return null;

  const bannerSrc = item.backdropUrl || item.posterUrl;
  const kindLabel = item.kind === "movie" ? "电影" : "剧集";
  const KindIcon = item.kind === "movie" ? Film : Tv;

  return (
    <div
      className="lux-discover-modal-backdrop"
      role="presentation"
      onClick={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div
        className="lux-discover-modal"
        role="dialog"
        aria-modal="true"
        aria-labelledby="lux-discover-modal-title"
      >
        <div className="lux-discover-modal-banner">
          {bannerSrc ? <img src={bannerSrc} alt="" /> : null}
          <div className="lux-discover-modal-banner-scrim" />
          <button
            type="button"
            className="lux-discover-modal-close"
            aria-label="关闭详情"
            onClick={onClose}
          >
            <X size={17} />
          </button>
        </div>

        <div className="lux-discover-modal-body">
          <div className="lux-discover-modal-header">
            <div className="lux-discover-modal-poster">
              {item.posterUrl ? (
                <img src={item.posterUrl} alt={item.title} />
              ) : (
                <div className="lux-discover-card-placeholder">
                  <KindIcon size={22} />
                </div>
              )}
            </div>

            <div className="lux-discover-modal-titles">
              <h2 id="lux-discover-modal-title" className="lux-discover-modal-title">
                {item.title}
              </h2>
              {item.originalTitle ? (
                <div className="lux-discover-modal-orig">{item.originalTitle}</div>
              ) : null}
              <div className="lux-discover-modal-chips">
                <span className="lux-discover-modal-chip">
                  <KindIcon size={12} />
                  {kindLabel}
                </span>
                {item.year ? <span className="lux-discover-modal-chip">{item.year}</span> : null}
                {item.rating != null ? (
                  <span className="lux-discover-modal-chip is-rating">
                    <Star size={12} fill="currentColor" />
                    {item.rating.toFixed(1)}
                  </span>
                ) : null}
                {item.heatLabel ? (
                  <span className="lux-discover-modal-chip">{item.heatLabel}</span>
                ) : null}
                {item.genres.map((genre) => (
                  <span key={genre} className="lux-discover-modal-chip">
                    {genre}
                  </span>
                ))}
                {item.platforms.map((platform) => (
                  <span key={platform} className="lux-discover-modal-chip">
                    {PLATFORM_LABELS[platform] ?? platform}
                  </span>
                ))}
              </div>
            </div>
          </div>

          {item.overview ? (
            <p className="lux-discover-modal-overview">{item.overview}</p>
          ) : (
            <p className="lux-discover-modal-overview">
              暂无剧情简介，可点击下方按钮在媒体库搜索。
            </p>
          )}

          <div className="lux-discover-modal-actions">
            {item.localItemId ? (
              <button
                type="button"
                className="lux-discover-hero-btn lux-discover-hero-btn--primary"
                onClick={() => {
                  onClose();
                  navigate(`/items/${encodeURIComponent(item.localItemId!)}`);
                }}
              >
                <Play size={15} fill="currentColor" />
                <span>在媒体库中查看</span>
              </button>
            ) : null}

            <button
              type="button"
              className="lux-discover-hero-btn lux-discover-hero-btn--glass"
              onClick={() => {
                onClose();
                navigate(`/search?q=${encodeURIComponent(item.title)}`);
              }}
            >
              <Search size={15} />
              <span>在 Cux 中搜索</span>
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
