// @vitest-environment jsdom

import { act } from "react";
import {
  ArtworkSettings, artworkEstimate, changeSource, resetArtwork, toggleArtwork,
} from "../src/features/admin/libraries/ArtworkSettings";
import { resolvedEnabled } from "../src/features/admin/ImageLevelPolicyEditor";
import { chooseLuxOptionByValue, luxCombobox, luxOptions } from "./lux-select-helpers";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it } from "vitest";
import {
  ImageLevelPolicyEditor,
  updateArtworkPolicy,
  updateLevelEpisodePolicy,
} from "../src/features/admin/ImageLevelPolicyEditor";
import {
  countPresets,
  flatCountOptions,
  presetsWithCurrent,
} from "../src/features/admin/image-policy-presets";
import type { MediaImageStrategySettings } from "../src/lib/api/types";

(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT =
  true;

const base: MediaImageStrategySettings = {
  poster: true,
  backdrop: true,
  artwork: false,
  banner: false,
  logo: true,
  thumbnail: true,
  thumbnailScrapingMode: "SCRAPER_FIRST",
  disc: false,
  wallpaper: false,
  writeToMetadata: false,
  maxBackdropCount: 4,
};

describe("image level policy helpers", () => {
  it("writes a season-only override without mutating the input", () => {
    const next = updateArtworkPolicy(base, "season", "poster", {
      enabled: false,
      overwrite: "KEEP",
      maxCount: 1,
      sources: ["SCRAPER"],
      scraperRoles: ["PRIMARY"],
    });

    expect(next.levels?.season?.artworks?.poster).toEqual({
      enabled: false,
      overwrite: "KEEP",
      maxCount: 1,
      sources: ["SCRAPER"],
      scraperRoles: ["PRIMARY"],
    });
    expect(next.levels?.movie).toBeUndefined();
    expect(base.levels).toBeUndefined();
  });

  it("drops the level again once every value is cleared", () => {
    const withOverride = updateArtworkPolicy(base, "movie", "backdrop", { enabled: false });
    expect(withOverride.levels?.movie?.artworks?.backdrop).toEqual({ enabled: false });

    const cleared = updateArtworkPolicy(withOverride, "movie", "backdrop", {
      enabled: undefined,
    });
    expect(cleared.levels).toBeUndefined();
  });

  it("keeps the three-way episode policy and prunes empty levels", () => {
    const withPolicy = updateLevelEpisodePolicy(base, "episode", "LOCAL_SCREENSHOT");
    expect(withPolicy.levels?.episode?.episodeImagePolicy).toBe("LOCAL_SCREENSHOT");

    const cleared = updateLevelEpisodePolicy(withPolicy, "episode", "");
    expect(cleared.levels).toBeUndefined();
  });
});

describe("image level policy editor", () => {
  let container: HTMLDivElement | null = null;
  let root: Root | null = null;

  afterEach(() => {
    if (root) act(() => root!.unmount());
    container?.remove();
    root = null;
    container = null;
  });

  function render(node: React.ReactNode) {
    container = document.createElement("div");
    document.body.append(container);
    root = createRoot(container);
    act(() => root!.render(node));
  }

  it("restores the default matrix and keeps cache and write-back settings", () => {
    const legacy = { ...base, writeToMetadata: true, variantCache: { enabled: true, maxFiles: 1000, maxBytes: 100000000, concurrency: 1 } };
    let next = legacy as MediaImageStrategySettings;
    render(<ArtworkSettings images={legacy} onChange={images => { next = images; }} />);
    act(() => container!.querySelector<HTMLButtonElement>(".lux-artwork-intro button")!.click());
    expect(next.variantCache).toEqual(legacy.variantCache);
    expect(next.writeToMetadata).toBe(true);
    expect(next.maxBackdropCount).toBe(1);
    expect(artworkEstimate(next)).toBe(5);
    act(() => root!.render(<ArtworkSettings images={next} onChange={() => {}} />));
    expect([...container!.querySelectorAll(".lux-artwork-matrix input:checked")].map(input => input.getAttribute("aria-label"))).toEqual([
      "电影海报", "电视剧海报", "季海报", "电影背景图", "电视剧背景图", "电影徽标", "电视剧徽标",
      "电影横版缩略图", "电视剧横版缩略图", "单集剧照", "电视剧横幅图",
    ]);
    expect(luxCombobox(container!, "海报来源")?.textContent).toContain("仅在线刮削");
    expect(luxCombobox(container!, "单集剧照来源")?.textContent).toContain("在线优先");
  });

  it("unlocks a single legacy NONE cell without turning on the other images", () => {
    const legacy = { ...base, thumbnailScrapingMode: "NONE" };
    const movie = toggleArtwork(legacy, "movie", "poster", true);
    expect(resolvedEnabled(movie, "movie", "poster")).toBe(true);
    expect(resolvedEnabled(movie, "movie", "thumbnail")).toBe(false);
    expect(resolvedEnabled(movie, "series", "poster")).toBe(false);
    expect(legacy.levels).toBeUndefined();
  });

  it("keeps episode stills independent of movie sources and the backdrop count", () => {
    const defaults = { ...resetArtwork(base), maxBackdropCount: 0 };
    const next = changeSource(defaults, "backdrop", "SCREENSHOT");
    expect(next.levels?.episode?.episodeImagePolicy).toBe("LOCAL_SCREENSHOT");
    expect(next.levels?.episode?.artworks?.backdrop).toEqual({ sources: ["SCREENSHOT"], maxCount: 1 });
    expect(next.levels?.movie).toEqual(defaults.levels?.movie);
    render(<ArtworkSettings images={next} onChange={() => {}} />);
    expect(container!.querySelector<HTMLInputElement>('input[aria-label="单集剧照"]')?.checked).toBe(true);
    expect(container!.querySelector<HTMLInputElement>('input[aria-label="电影背景图"]')?.checked).toBe(false);
  });

  it("configures the frame position for episode screenshots only", () => {
    let next = resetArtwork(base);
    render(<ArtworkSettings images={next} onChange={value => { next = value; }} />);
    const slider = container!.querySelector<HTMLInputElement>('input[aria-label="单集截图位置"]')!;
    expect(slider.value).toBe("10");
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(slider, "37");
      slider.dispatchEvent(new Event("input", { bubbles: true }));
    });
    expect(next.episodeFramePercent).toBe(37);
    act(() => root!.render(<ArtworkSettings images={changeSource(next, "backdrop", "SCRAPER")} onChange={() => {}} />));
    expect(container!.querySelector('input[aria-label="单集截图位置"]')).toBeNull();
  });

  it("opens the advanced editor with the current image choices", () => {
    render(<ArtworkSettings images={resetArtwork(base)} onChange={() => {}} />);
    const details = container!.querySelector<HTMLDetailsElement>(".lux-artwork-advanced")!;
    expect(details.open).toBe(false);
    act(() => {
      details.open = true;
      details.dispatchEvent(new Event("toggle"));
    });
    expect(details.querySelector<HTMLInputElement>('input[aria-label="剧集横幅图开关"]')?.checked).toBe(true);
    expect(details.querySelector<HTMLInputElement>('input[aria-label="电影横幅图开关"]')?.checked).toBe(false);
  });

  it("emits a season poster override when the matrix control changes", () => {
    let latest: MediaImageStrategySettings = base;
    render(
      <ImageLevelPolicyEditor
        images={base}
        onChange={(next) => {
          latest = next;
        }}
      />,
    );

    const seasonSwitch = container!.querySelector(
      'input[role="switch"][aria-label="季度海报开关"]',
    ) as HTMLInputElement;
    expect(seasonSwitch).toBeTruthy();
    expect(seasonSwitch.checked).toBe(true);
    act(() => {
      seasonSwitch.click();
    });

    expect(latest.levels?.season?.artworks?.poster?.enabled).toBe(false);
    expect(latest.levels?.series).toBeUndefined();
  });

  it("shows the episode image choice only on the episode row", () => {
    render(<ImageLevelPolicyEditor images={base} onChange={() => {}} />);

    const groups = Array.from(container!.querySelectorAll("details"));
    const labels = groups.map((group) => group.querySelector("summary")?.textContent ?? "");
    expect(labels.some((label) => label.includes("单集"))).toBe(true);
    expect(luxCombobox(container!, "单集图片来源")).toBeTruthy();
    expect(luxCombobox(container!, "电影图片来源")).toBeNull();
  });
});
describe("image policy preset tiers", () => {
  it("offers wheel-friendly count tiers instead of free typing", () => {
    expect(presetsWithCurrent(countPresets, undefined).map((option) => option.value)).toEqual([
      "",
      "0",
      "1",
      "2",
      "3",
      "4",
    ]);
  });

  it("keeps an existing non-tier value selectable", () => {
    const options = presetsWithCurrent(countPresets, 7);
    expect(options.map((option) => option.value)).toContain("7");
    expect(options.at(-1)).toEqual({ value: "7", label: "当前 7" });
  });

  it("drops the inherit option for flat settings", () => {
    expect(flatCountOptions(4).map((option) => option.value)).toEqual(["0", "1", "2", "3", "4"]);
  });
});

describe("image level policy editor preset controls", () => {
  let container: HTMLDivElement | null = null;
  let root: Root | null = null;

  afterEach(() => {
    if (root) act(() => root!.unmount());
    container?.remove();
    root = null;
    container = null;
  });

  function render(node: React.ReactNode) {
    container = document.createElement("div");
    document.body.append(container);
    root = createRoot(container);
    act(() => root!.render(node));
  }

  it("writes the selected count tier", async () => {
    let latest: MediaImageStrategySettings = base;
    render(
      <ImageLevelPolicyEditor
        images={base}
        onChange={(next) => {
          latest = next;
        }}
      />,
    );

    expect(luxCombobox(container!, "季度海报张数")?.tagName).toBe("BUTTON");
    await chooseLuxOptionByValue(container!, "季度海报张数", "2");

    expect(latest.levels?.season?.artworks?.poster?.maxCount).toBe(2);
  });

  it("no longer renders a minimum width control", () => {
    render(<ImageLevelPolicyEditor images={base} onChange={() => {}} />);

    expect(luxCombobox(container!, "单集背景图最小宽度")).toBeNull();
    expect(luxCombobox(container!, "电影海报最小宽度")).toBeNull();
    expect(container!.textContent).not.toContain("最小宽度");

    // Every header must still own exactly one cell, so removing the width column cannot
    // leave an empty track behind in any level table.
    const tables = container!.querySelectorAll(".lux-level-policy-table");
    expect(tables).toHaveLength(4);
    for (const table of tables) {
      const headers = [...table.querySelectorAll("thead th")].map(
        (header) => header.textContent,
      );
      expect(headers).toEqual(["图片类型", "开关", "来源", "覆盖", "张数", "刮削器角色"]);
      const rows = [...table.querySelectorAll("tbody tr")];
      expect(rows.length).toBeGreaterThan(0);
      for (const row of rows) {
        expect(row.querySelectorAll("td")).toHaveLength(headers.length - 1);
      }
    }
  });
});
describe("inherit label follows the settings level", () => {
  let container: HTMLDivElement | null = null;
  let root: Root | null = null;

  afterEach(() => {
    if (root) act(() => root!.unmount());
    container?.remove();
    root = null;
    container = null;
  });

  function render(node: React.ReactNode) {
    container = document.createElement("div");
    document.body.append(container);
    root = createRoot(container);
    act(() => root!.render(node));
  }

  it("uses 默认 when the global strategy has no parent layer", async () => {
    render(
      <ImageLevelPolicyEditor
        images={base}
        inheritLabel="默认"
        emptySummary="全部默认"
        onChange={() => {}}
      />,
    );

    const enabled = container!.querySelector(
      'input[role="switch"][aria-label="电影海报开关"]',
    ) as HTMLInputElement;
    expect(enabled.checked).toBe(true);
    expect(
      enabled.parentElement?.querySelector(".lux-level-policy-inherit")?.textContent,
    ).toBe("默认");

    const count = await luxOptions(container!, "电影海报张数");
    expect(count[0]?.label).toBe("默认");

    expect(container!.textContent).toContain("全部默认");
    expect(container!.textContent).not.toContain("全部继承");
  });

  it("keeps 继承 for a library override panel", () => {
    render(<ImageLevelPolicyEditor images={base} onChange={() => {}} />);

    const enabled = container!.querySelector(
      'input[role="switch"][aria-label="电影海报开关"]',
    ) as HTMLInputElement;
    expect(
      enabled.parentElement?.querySelector(".lux-level-policy-inherit")?.textContent,
    ).toBe("继承");
    expect(container!.textContent).toContain("全部继承");
  });
});
describe("level switch is a plain on/off toggle", () => {
  let container: HTMLDivElement | null = null;
  let root: Root | null = null;

  afterEach(() => {
    if (root) act(() => root!.unmount());
    container?.remove();
    root = null;
    container = null;
  });

  function render(node: React.ReactNode) {
    container = document.createElement("div");
    document.body.append(container);
    root = createRoot(container);
    act(() => root!.render(node));
  }

  it("follows the flat switch until it is toggled", () => {
    render(<ImageLevelPolicyEditor images={{ ...base, poster: false }} onChange={() => {}} />);
    const poster = container!.querySelector(
      'input[role="switch"][aria-label="电影海报开关"]',
    ) as HTMLInputElement;
    expect(poster.checked).toBe(false);
  });

  it("clears the explicit value back to the inherited state", () => {
    let latest: MediaImageStrategySettings = base;
    const withOverride = updateArtworkPolicy(base, "series", "poster", { enabled: false });
    render(
      <ImageLevelPolicyEditor
        images={withOverride}
        onChange={(next) => {
          latest = next;
        }}
      />,
    );

    const reset = container!.querySelector(
      'button[aria-label="剧集海报恢复继承"]',
    ) as HTMLButtonElement;
    expect(reset).toBeTruthy();
    act(() => {
      reset.click();
    });

    expect(latest.levels).toBeUndefined();
  });

  it("marks explicitly set cells without a hint", () => {
    const withOverride = updateArtworkPolicy(base, "movie", "logo", { enabled: true });
    render(<ImageLevelPolicyEditor images={withOverride} onChange={() => {}} />);
    const logo = container!.querySelector(
      'input[role="switch"][aria-label="电影徽标开关"]',
    ) as HTMLInputElement;
    expect(logo.checked).toBe(true);
    expect(logo.parentElement?.querySelector(".lux-level-policy-inherit")).toBeNull();
  });
});
