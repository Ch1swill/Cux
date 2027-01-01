import type { MediaSource } from "../../lib/api/types";

export type ExternalPlayerId = "infuse" | "iina" | "mpv" | "potplayer" | "vlc";

export type ExternalPlayerTarget = {
  id: ExternalPlayerId;
  label: string;
  description: string;
  href: string;
};

export function requiresSignedExternalPlayUrl(
  source?: Pick<MediaSource, "id" | "externalUrl">,
): boolean {
  const external = source?.externalUrl?.trim();
  if (!external) {
    return true;
  }
  return !/^https?:\/\//i.test(external);
}

export function toAbsoluteExternalPlayUrl(
  url: string,
  origin = typeof window !== "undefined" ? window.location.origin : "",
): string {
  const trimmed = url.trim();
  if (/^https?:\/\//i.test(trimmed)) {
    return trimmed;
  }
  if (trimmed.startsWith("/") && origin) {
    return `${origin.replace(/\/$/, "")}${trimmed}`;
  }
  return trimmed;
}

export function resolveExternalStreamUrl(
  itemId: string,
  source?: Pick<MediaSource, "id" | "externalUrl">,
  origin = typeof window !== "undefined" ? window.location.origin : "",
): string {
  const external = source?.externalUrl?.trim();
  if (external) {
    if (/^https?:\/\//i.test(external)) {
      return external;
    }
    if (external.startsWith("/") && origin) {
      return `${origin.replace(/\/$/, "")}${external}`;
    }
  }

  const base = origin ? origin.replace(/\/$/, "") : "";
  const query = source?.id ? `?sourceId=${encodeURIComponent(source.id)}` : "";
  return `${base}/api/v1/items/${encodeURIComponent(itemId)}/stream${query}`;
}

export type ExternalTracks = {
  streams?: MediaSource["streams"];
  audio?: string;
  subtitle?: string;
};

// mpv numbers embedded tracks separately by type, starting at one. Never pass
// arbitrary strings, server-side stream indexes or authenticated subtitle URLs.
function iinaTracks({ streams = [], audio, subtitle }: ExternalTracks): string {
  function track(type: string, selection?: string) {
    const index = streams.filter(s => !s.isExternal && s.type?.toUpperCase() === type)
      .sort((a,b) => a.index - b.index)
      .findIndex(s => String(s.index) === selection);
    return index + 1;
  }
  const aid = track("AUDIO", audio);
  const sid = track("SUBTITLE", subtitle);
  return (aid ? "&mpv_aid=" + aid : "") + (sid ? "&mpv_sid=" + sid : "");
}

export function buildExternalPlayerTargets(streamUrl: string, seconds?: number, tracks: ExternalTracks = {}): ExternalPlayerTarget[] {
  const encoded = encodeURIComponent(streamUrl);
  const position = seconds != null && Number.isFinite(seconds) && seconds >= 0 ? Math.floor(seconds) : undefined;
  return [
    {
      id: "infuse",
      label: "Infuse",
      description: "Apple / iOS / macOS / tvOS",
      href: `infuse://x-callback-url/play?url=${encoded}${position === undefined ? "" : "&position=" + position}`,
    },
    {
      id: "iina",
      label: "IINA",
      description: "macOS",
      href: `iina://weblink?url=${encoded}${position === undefined ? "" : "&mpv_start=" + position}${iinaTracks(tracks)}`,
    },
    {
      id: "mpv",
      label: "MPV",
      description: "跨平台开源播放器",
      href: `mpv://${streamUrl}`,
    },
    {
      id: "potplayer",
      label: "PotPlayer",
      description: "Windows",
      href: `potplayer://${streamUrl}`,
    },
    {
      id: "vlc",
      label: "VLC",
      description: "跨平台播放器",
      href: `vlc://${streamUrl}`,
    },
  ];
}
