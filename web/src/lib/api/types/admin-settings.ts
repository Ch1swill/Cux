import type { LoginBackgroundSource } from "./auth";
import type { AdminUserLibraryAccessMode, MetadataRefreshMode } from "./common";

export type AdminSettings = {
  serverName?: string;
  publicBaseUrl?: string | null;
  resumePlayedPercent: number;
  resumeMinTicks: number;
  forceAdminLibraryOrder?: boolean;
  userDeletionGraceDays?: number;
  userActivityRetentionDays?: number;
  trustPrivateProxies?: boolean;
  trustedProxyCidrs?: string[];
  newUserPermissions?: NewUserPermissions;
  loginBackgroundSource: LoginBackgroundSource;
  loginBackgroundSourceStatus?: string;
  mediaStrategy: MediaStrategySettings;
  networkProxy?: AdminNetworkProxySettings;
};

export type AdminNetworkProxySettings = {
  configured: boolean;
  url: string | null;
  hasCredentials: boolean;
  source: "settings" | "environment" | "none" | string;
  restartRequired: boolean;
};

export type NetworkProxyDiagnostics = {
  proxySource: "settings" | "environment" | "none" | "input" | string;
  probes: NetworkProxyProbe[];
  egressIp: string | null;
  egressCountry: string | null;
};

export type NetworkProxyProbe = {
  id: string;
  label: string;
  latencyMs: number | null;
  status: number | null;
  reachable: boolean;
  error: string | null;
};

export type AdminSettingsPatch = Partial<AdminSettings> & {
  networkProxyUrl?: string | null;
};

export type NewUserPermissions = {
  libraryAccessMode: AdminUserLibraryAccessMode;
  libraryIds: string[];
  canDownload: boolean;
  canPlay: boolean;
  maxSimultaneousPlaybacks: number;
  allowRemux: boolean;
  allowAudioTranscode: boolean;
  allowVideoTranscode: boolean;
};

export type MediaStrategySettings = {
  episodeRepair?: {
    tmdbConcurrency: number;
    frameConcurrency: number;
    frameCooldownSeconds: number;
  };
  metadataLanguage: string;
  imageLanguage: string;
  region: string;
  scraperId?: string | null;
  metadataRefreshMode?: MetadataRefreshMode;
  showMetadataPending?: boolean;
  applyScope: "NEW_CONTENT" | "SELECTED_CONTENT" | "ALL_CONTENT" | string;
  images: MediaImageStrategySettings;
  subtitles: MediaSubtitleStrategySettings;
};

export type MediaImageVariantCacheSettings = {
  enabled: boolean;
  maxFiles: number;
  maxBytes: number;
  concurrency: number;
};

export type MediaImageLevelKey = "movie" | "series" | "season" | "episode";

export type MediaArtworkTypeKey =
  | "poster"
  | "backdrop"
  | "artwork"
  | "logo"
  | "thumbnail"
  | "banner"
  | "disc"
  | "wallpaper";

export type MediaArtworkSource = "SCRAPER" | "SCREENSHOT";

export type MediaArtworkOverwrite = "INHERIT" | "KEEP" | "FILL" | "OVERWRITE";

export type MediaScraperRole = "PRIMARY" | "BACKUP" | "SUPPLEMENT";

export type MediaArtworkPolicySettings = {
  enabled?: boolean;
  sources?: MediaArtworkSource[];
  scraperRoles?: MediaScraperRole[];
  overwrite?: MediaArtworkOverwrite;
  maxCount?: number;
};

export type MediaImageLevelSettings = {
  thumbnailScrapingMode?: "NONE" | "SCREENSHOT_FIRST" | "SCRAPER_FIRST";
  episodeImagePolicy?: "SCRAPER_STILL" | "LOCAL_SCREENSHOT" | "NONE";
  artworks?: Partial<Record<MediaArtworkTypeKey, MediaArtworkPolicySettings>>;
};

export type MediaImageStrategySettings = {
  poster: boolean;
  backdrop?: boolean;
  artwork: boolean;
  banner: boolean;
  logo: boolean;
  thumbnail: boolean;
  thumbnailScrapingMode: "NONE" | "SCREENSHOT_FIRST" | "SCRAPER_FIRST" | string;
  disc: boolean;
  wallpaper: boolean;
  writeToMetadata: boolean;
  maxBackdropCount: number;
  episodeFramePercent?: number;
  variantCache?: MediaImageVariantCacheSettings;
  levels?: Partial<Record<MediaImageLevelKey, MediaImageLevelSettings>>;
};

export type MediaSubtitleStrategySettings = {
  autoDownload: boolean;
  languages: string[];
  forcedOnly: boolean;
  hearingImpaired: boolean;
};
