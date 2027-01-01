// @vitest-environment jsdom

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { StrictMode, act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { BrowserRouter } from "react-router-dom";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "../src/app/App";
import { ApiError, api } from "../src/lib/api/client";

globalThis.IS_REACT_ACT_ENVIRONMENT = true;

describe("Cux public routes", () => {
  let container: HTMLDivElement;
  let root: Root;
  let queryClient: QueryClient;

  beforeEach(() => {
    vi.spyOn(api, "setupStatus").mockResolvedValue({ initialized: true });
    vi.spyOn(api, "me").mockRejectedValue(new ApiError("需要登录", { status: 401 }));
    vi.spyOn(api, "loginBackground").mockResolvedValue({ source: "STATIC", images: [] });
    vi.spyOn(api, "publicRegistrationSettings").mockResolvedValue({ registrationMode: "INVITATION_ONLY" });
    queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    container = document.createElement("div");
    document.body.append(container);
    root = createRoot(container);
  });

  afterEach(() => {
    act(() => root.unmount());
    queryClient.clear();
    container.remove();
    window.history.replaceState({}, "", "/");
    vi.restoreAllMocks();
  });

  async function render(path: string) {
    window.history.replaceState({}, "", path);
    await act(async () => {
      root.render(
        <StrictMode>
          <QueryClientProvider client={queryClient}>
            <BrowserRouter><App /></BrowserRouter>
          </QueryClientProvider>
        </StrictMode>,
      );
    });
    await act(async () => new Promise((resolve) => setTimeout(resolve, 0)));
    for (let attempt = 0; attempt < 100 && !container.querySelector("#username"); attempt += 1) {
      await act(async () => new Promise((resolve) => setTimeout(resolve, 5)));
    }
    await act(async () => new Promise((resolve) => setTimeout(resolve, 0)));
  }

  it.each(["/register", "/register/invitation", "/register/verify-email", "/invite/old", "/hex/invite/old"])(
    "shows login without fetching registration settings for %s",
    async (path) => {
      await render(path);
      expect(container.querySelector("#username")).toBeTruthy();
      expect(container.textContent).not.toMatch(/注册|邀请|邮件验证/);
      expect(api.publicRegistrationSettings).not.toHaveBeenCalled();
    },
  );
});
