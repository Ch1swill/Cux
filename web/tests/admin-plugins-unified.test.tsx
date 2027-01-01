// @vitest-environment jsdom

import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { MemoryRouter, Route, Routes, useLocation } from "react-router-dom";
import { AdminPluginsPage } from "../src/features/admin/AdminPluginsPage";
import { api } from "../src/lib/api/client";
import type { AdminPlugin } from "../src/lib/api/types";

(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

function LocationProbe() {
  const loc = useLocation();
  return createElement("div", { "data-testid": "route-probe" }, `${loc.pathname}${loc.search}`);
}

const sampleLuxPlugin: AdminPlugin = {
  id: "org.lux.tmdb",
  name: "TMDb 元数据插件",
  description: "补全影视元数据与海报。",
  category: "SCRAPER",
  version: "0.1.14",
  runtime: "process",
  compatibleEditions: ["lux", "lux-hexgate"],
  compatible: true,
  capabilities: ["metadata.search"],
  status: "READY",
  running: true,
  lastError: null,
  installed: true,
  enabled: true,
  configured: true,
  available: true,
  configurable: true,
  configFields: [],
};

describe("Cux plugin library", () => {
  let container: HTMLDivElement;
  let root: Root;

  beforeEach(() => {
    vi.spyOn(api, "adminPlugins").mockResolvedValue({ plugins: [sampleLuxPlugin], total: 1 });
    vi.spyOn(api, "adminInstalledPlugins").mockResolvedValue({ plugins: [sampleLuxPlugin], total: 1 });
    vi.spyOn(api, "adminPluginStore").mockResolvedValue({
      urls: ["https://github.com/Qoo-330ml/Lux-plugins"],
      url: "https://github.com/Qoo-330ml/Lux-plugins",
      defaultUrl: "https://github.com/Qoo-330ml/Lux-plugins",
    });
    vi.spyOn(api, "adminHexPluginPackages");
  });

  afterEach(async () => {
    await act(async () => {
      root?.unmount();
    });
    container?.remove();
    vi.restoreAllMocks();
  });

  async function renderPage() {
    container = document.createElement("div");
    document.body.appendChild(container);
    root = createRoot(container);
    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
    });

    await act(async () => {
      root.render(
        createElement(
          QueryClientProvider,
          { client: queryClient },
          createElement(
            MemoryRouter,
            { initialEntries: ["/admin/plugins"] },
            createElement(
              Routes,
              null,
              createElement(Route, { path: "/admin/plugins", element: createElement(AdminPluginsPage) }),
              createElement(Route, { path: "*", element: createElement(LocationProbe) }),
            ),
          ),
        ),
      );
    });
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
  }

  it("keeps the media store and installed list independent of cloud plugins", async () => {
    await renderPage();

    expect(container.textContent).not.toContain("媒体插件");
    expect(container.textContent).not.toContain("云盘与源扩展");

    expect(api.adminHexPluginPackages).not.toHaveBeenCalled();
    const viewTabs = Array.from(container.querySelectorAll<HTMLButtonElement>(".lux-admin-plugin-tabs button"));
    expect(viewTabs[0]?.textContent).toContain("插件商店");
    expect(viewTabs[0]?.textContent).toContain("1");
    expect(viewTabs[1]?.textContent).toContain("已安装管理");
    expect(viewTabs[1]?.textContent).toContain("1");
    expect(container.textContent).not.toMatch(/网盘存储|资源源|下载器/);
    await act(async () => viewTabs[1]?.click());
    expect(viewTabs[1]?.getAttribute("aria-pressed")).toBe("true");
    expect(api.adminHexPluginPackages).not.toHaveBeenCalled();

  });
});
