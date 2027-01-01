// @vitest-environment jsdom

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import { api } from "../src/lib/api/client";
import { ExternalPlayerButton } from "../src/features/detail/ExternalPlayerButton";
import { buildExternalPlayerTargets, resolveExternalStreamUrl } from "../src/features/detail/external-player";

(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

describe("external player launch", () => {
  let container: HTMLDivElement | undefined;
  let root: Root | undefined;

  afterEach(() => {
    if (root) act(() => root?.unmount());
    container?.remove();
    window.localStorage.removeItem("cux.externalPlayer");
    vi.restoreAllMocks();
  });

  it("prefers external STRM URLs and falls back to Lux stream URL", () => {
    expect(
      resolveExternalStreamUrl(
        "item-1",
        { id: "src-1", externalUrl: "https://media.example.com/d/pickcode/abc" },
        "http://lux.local:8097",
      ),
    ).toBe("https://media.example.com/d/pickcode/abc");

    expect(
      resolveExternalStreamUrl(
        "item-1",
        { id: "src-1", externalUrl: "/d/pickcode/abc" },
        "http://lux.local:8097",
      ),
    ).toBe("http://lux.local:8097/d/pickcode/abc");

    expect(
      resolveExternalStreamUrl("item-1", { id: "src-1" }, "http://lux.local:8097"),
    ).toBe("http://lux.local:8097/api/v1/items/item-1/stream?sourceId=src-1");
  });

  it("builds Infuse, IINA, MPV, PotPlayer, and VLC launch schemes", () => {
    const url = "https://media.example.com/d/pickcode/abc";
    const targets = buildExternalPlayerTargets(url);
    expect(targets.map((entry) => entry.id)).toEqual(["infuse", "iina", "mpv", "potplayer", "vlc"]);
    expect(targets[0]?.href).toBe(`infuse://x-callback-url/play?url=${encodeURIComponent(url)}`);
    expect(targets[1]?.href).toBe(`iina://weblink?url=${encodeURIComponent(url)}`);
    expect(targets[2]?.href).toBe(`mpv://${url}`);
    expect(targets[3]?.href).toBe(`potplayer://${url}`);
    expect(targets[4]?.href).toBe(`vlc://${url}`);
  });

  it("passes progress only on supported schemes and remembers the last choice without storing the URL", async () => {
    const url = "https://example.invalid/a?one=1&two=2";
    const targets = buildExternalPlayerTargets(url, 71.9);
    expect(targets[0].href).toBe("infuse://x-callback-url/play?url=" + encodeURIComponent(url) + "&position=71");
    expect(targets[1].href).toContain("&mpv_start=71");
    expect(targets.slice(2)).toEqual(buildExternalPlayerTargets(url).slice(2));
    expect(buildExternalPlayerTargets(url, -1)).toEqual(buildExternalPlayerTargets(url));
    container = document.createElement("div");
    document.body.append(container);
    root = createRoot(container);
    await act(async () => root?.render(<ExternalPlayerButton itemId="a" source={{ id:"a", externalUrl:url }} resumeTicks={710000000}/>));
    const trigger = container.querySelector("button")!;
    await act(async () => trigger.click());
    const toggle = document.querySelector<HTMLButtonElement>('[role="menuitemcheckbox"]')!;
    expect(toggle.textContent).toContain("01:11");
    await act(async () => toggle.click());
    const link = document.querySelector<HTMLAnchorElement>('[data-external-player="iina"]')!;
    expect(link.href).toContain("&mpv_start=0");
    link.addEventListener("click", e => e.preventDefault(), { once: true });
    await act(async () => link.click());
    expect(window.localStorage.getItem("cux.externalPlayer")).toBe("iina");
    await act(async () => trigger.click());
    expect(document.querySelector("[data-external-player]")?.getAttribute("href")).toContain("&mpv_start=71");
  });

  it("waits for a signed local source before offering external launch", async () => {
    let resolve!: (value: { url: string; expiresAt: number }) => void;
    const signing = vi.spyOn(api, "createExternalPlayUrl").mockReturnValue(new Promise(done => { resolve = done; }));
    container = document.createElement("div");
    document.body.append(container);
    root = createRoot(container);
    await act(async () => root?.render(<ExternalPlayerButton itemId="item" source={{ id:"local" }}/>));
    await act(async () => container?.querySelector("button")?.click());
    expect(signing).toHaveBeenCalledWith("item", "local");
    expect(document.querySelector("[data-external-player]")).toBeNull();
    await act(async () => resolve({ url: "/signed/stream", expiresAt: Date.now() / 1000 + 3600 }));
    const link = document.querySelector<HTMLAnchorElement>("[data-external-player=infuse]")!;
    expect(new URL(link.href).searchParams.get("url")).toBe(window.location.origin + "/signed/stream");
  });

  it("renders external player menu and copies stream link", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText },
      configurable: true,
    });
    const onNotice = vi.fn();

    container = document.createElement("div");
    document.body.append(container);
    root = createRoot(container);

    await act(async () => {
      root?.render(
        <ExternalPlayerButton
          itemId="movie-42"
          source={{ id: "src-42", externalUrl: "https://media.example.com/d/pickcode/xyz" }}
          onNotice={onNotice}
        />,
      );
    });

    const trigger = container.querySelector<HTMLButtonElement>("button[data-action='external-play']");
    expect(trigger?.textContent).toContain("外部播放");

    await act(async () => trigger?.click());
    expect(document.body.querySelectorAll(".lux-external-player-menu [data-external-player]")).toHaveLength(5);

    const copyBtn = document.body.querySelector<HTMLButtonElement>("button[data-action='copy-stream-url']");
    await act(async () => copyBtn?.click());
    expect(writeText).toHaveBeenCalledWith("https://media.example.com/d/pickcode/xyz");
    expect(onNotice).toHaveBeenCalledWith("已复制播放直链。");
  });
});
