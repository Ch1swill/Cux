// @vitest-environment jsdom

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { MemoryRouter } from "react-router-dom";
import { afterEach, describe, expect, it } from "vitest";
import { adminNav } from "../src/features/admin/AdminLayout";
import { AdminChangelogPage, changelogReleases } from "../src/features/admin/AdminChangelogPage";

globalThis.IS_REACT_ACT_ENVIRONMENT = true;

describe("AdminChangelogPage", () => {
  let container: HTMLDivElement | undefined;
  let root: Root | undefined;

  afterEach(() => {
    if (root) act(() => root?.unmount());
    container?.remove();
  });

  it("places settings at the end of the admin navigation", () => {
    expect(adminNav.at(-1)).toMatchObject({ to: "/admin/settings", label: "设置" });
  });

  it("shows CUX changes without the upstream Lux release history", () => {
    container = document.createElement("div");
    document.body.append(container);
    root = createRoot(container);

    act(() => {
      root?.render(
        <MemoryRouter>
          <AdminChangelogPage />
        </MemoryRouter>,
      );
    });

    expect(container.querySelector(".lux-admin-page-heading h1")?.textContent).toBe("关于 CUX");
    expect(container.querySelectorAll(".lux-changelog-release")).toHaveLength(changelogReleases.length);
    expect(container.textContent).toContain("CUX");
    expect(container.textContent).toContain("中文简介与集名补全");
    expect(container.textContent).not.toContain("0.0.1~1.0.0");
    expect(container.textContent).not.toContain("Hexgate");
  });
});

describe("AdminLayout changelog route", () => {
  it("keeps the changelog out of the primary navigation", () => {
    expect(adminNav.map((item) => item.label)).not.toContain("更新日志");
  });
});
