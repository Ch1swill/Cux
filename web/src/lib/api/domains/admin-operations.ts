import type {
  AdminAuditEvent,
  AdminJob,
  AdminJobAttention,
  AdminJobEventPage,
  AdminTaskActivity,
  AdminScheduledTask,
  AdminScheduledTaskPage,
  AdminScheduledTaskPlanPage,
  AdminScheduledTaskPlan,
  AdminMetadataReidentifyJob,
  AdminStrmProbeJob,
  AdminLibraryCoverJob,
  AdminSettings,
  AdminSettingsPatch,
  NetworkProxyDiagnostics,
  AdminMetadataCandidate,
  AdminMetadataBatchConfirmation,
  AdminItemMergeRecord,
  AdminItemMergeResult,
  AdminItemUnmergeResult,
} from "../types";
import { AdminUsersApiClient } from "./admin-users";

export class AdminOperationsApiClient extends AdminUsersApiClient {
  integrity(issue: string, page: number, libraryId: string, signal?: AbortSignal) {
    const params = new URLSearchParams({ issue, page: String(page) });
    if (libraryId) params.set("libraryId", libraryId);
    return this.request<{
      items: Array<{ id: string; title: string; library: string; itemType: string; series?: string; seasonNumber?: number; episodeNumber?: number; sourceId?: string }>;
      hasNext: boolean; checked: number; totalSources: number; indexedSources: number; autoNew: boolean; selectedLibraries: number;
    }>(`/api/v1/admin/integrity?${params}`, { signal });
  }

  fillIntegrityItem(itemId: string) {
    return this.request<{ queued: boolean }>(
      `/api/v1/admin/integrity/${encodeURIComponent(itemId)}`, { method: "POST" });
  }

  probeMissing(itemId: string, sourceId: string) {
    return this.request<{ queued: boolean }>(
      `/api/v1/admin/integrity/${encodeURIComponent(itemId)}/${encodeURIComponent(sourceId)}`, { method: "POST" });
  }

  adminJobAttention(page: number, signal?: AbortSignal) {
    return this.request<{ items: AdminJobAttention[]; page: number; pageSize: number; total: number }>(
      `/api/v1/admin/job-attention?page=${page}&pageSize=50`, { signal },
    );
  }

  adminJobs(status?: string, filter?: { hasPostprocessingIssues?: boolean }) {
    const params = new URLSearchParams({ page: "1", pageSize: "50" });
    if (status) params.set("status", status);
    if (filter?.hasPostprocessingIssues !== undefined) {
      params.set("hasPostprocessingIssues", String(filter.hasPostprocessingIssues));
    }
    return this.request<{ jobs?: AdminJob[] }>(`/api/v1/admin/jobs?${params}`);
  }

  adminJobEvents(jobId: string, level = "ERROR", options?: { pageSize?: number }) {
    const params = new URLSearchParams({ page: "1", pageSize: String(options?.pageSize ?? 1), level });
    return this.request<AdminJobEventPage>(
      `/api/v1/admin/jobs/${encodeURIComponent(jobId)}/events?${params}`,
    );
  }

  adminTaskActivity() {
    return this.request<{ activities?: AdminTaskActivity[] }>(
      "/api/v1/admin/task-activity",
    );
  }

  runAdminScheduledTask(input: {
    ownerType: "GLOBAL" | "LIBRARY";
    ownerId: string;
    taskType: string;
  }) {
    return this.request<{ status: string; taskType: string; run?: Record<string, unknown> }>(
      "/api/v1/admin/scheduled-tasks/run",
      { method: "POST", body: JSON.stringify(input) },
    );
  }

  adminScheduledTasks(page = 1) {
    return this.request<AdminScheduledTaskPage>(
      `/api/v1/admin/scheduled-tasks?page=${page}&pageSize=100`,
    );
  }

  adminScheduledTaskPlans(page = 1, taskType?: string, search?: string) {
    const params = new URLSearchParams({ page: String(page), pageSize: "50" });
    if (taskType) params.set("taskType", taskType);
    if (search) params.set("search", search);
    return this.request<AdminScheduledTaskPlanPage>(
      `/api/v1/admin/scheduled-task-plans?${params}`,
    );
  }

  createAdminScheduledTaskPlan(input: {
    taskType: string;
    name: string;
    schedule?: string | null;
    isEnabled?: boolean;
    libraryIds: string[];
    resourceLimit?: Record<string, unknown>;
  }) {
    return this.request<{ plan: AdminScheduledTaskPlan }>(
      "/api/v1/admin/scheduled-task-plans",
      { method: "POST", body: JSON.stringify(input) },
    );
  }

  updateAdminScheduledTaskPlan(
    planId: string,
    input: {
      name?: string;
      schedule?: string | null;
      isEnabled?: boolean;
      libraryIds?: string[];
      resourceLimit?: Record<string, unknown>;
    },
  ) {
    return this.request<{ plan: AdminScheduledTaskPlan }>(
      `/api/v1/admin/scheduled-task-plans/${encodeURIComponent(planId)}`,
      { method: "PATCH", body: JSON.stringify(input) },
    );
  }

  deleteAdminScheduledTaskPlan(planId: string) {
    return this.request<void>(
      `/api/v1/admin/scheduled-task-plans/${encodeURIComponent(planId)}`,
      { method: "DELETE" },
    );
  }

  runAdminScheduledTaskPlan(planId: string) {
    return this.request<{
      status: string;
      planId: string;
      taskType: string;
      runs?: Array<{ libraryId: string; run?: Record<string, unknown> }>;
      skippedLibraryIds?: string[];
    }>(
      `/api/v1/admin/scheduled-task-plans/${encodeURIComponent(planId)}/run`,
      { method: "POST" },
    );
  }

  updateAdminScheduledTask(input: {
    ownerType: "GLOBAL" | "LIBRARY";
    ownerId: string;
    taskType: string;
    schedule: string | null;
    isEnabled?: boolean;
  }) {
    return this.request<{ scheduledTask: AdminScheduledTask }>(
      "/api/v1/admin/scheduled-tasks",
      { method: "PUT", body: JSON.stringify(input) },
    );
  }

  runAutoLibraryCover(libraryId: string) {
    return this.request<{ status: string; taskType: string }>(
      `/api/v1/admin/libraries/${encodeURIComponent(libraryId)}/cover/auto`,
      { method: "POST" },
    );
  }

  /**
   * Lists metadata jobs.
   *
   * `includePending` opts into the server-side pending candidate aggregation: the default page
   * leaves `pendingCount` null instead of joining job items with candidates (S6 of
   * `docs/PERFORMANCE-DB-AUDIT-HLS-SCRAPE-METADATA.md`).
   */
  adminMetadataReidentifyJobs(status?: string, options?: { includePending?: boolean }) {
    const params = new URLSearchParams({ page: "1", pageSize: "50" });
    if (status) params.set("status", status);
    if (options?.includePending) params.set("includePending", "1");
    return this.request<{ jobs?: AdminMetadataReidentifyJob[] }>(
      `/api/v1/admin/metadata/reidentify?${params}`,
    );
  }

  adminStrmProbeJobs(status?: string) {
    const params = new URLSearchParams({ page: "1", pageSize: "50" });
    if (status) params.set("status", status);
    return this.request<{ jobs?: AdminStrmProbeJob[] }>(
      `/api/v1/admin/strm-probe-jobs?${params}`,
    );
  }

  adminLibraryCoverJobs(status?: string) {
    const params = new URLSearchParams({ page: "1", pageSize: "50" });
    if (status) params.set("status", status);
    return this.request<{ jobs?: AdminLibraryCoverJob[] }>(
      `/api/v1/admin/library-cover-jobs?${params}`,
    );
  }

  cancelStrmProbeJob(jobId: string) {
    return this.request<void>(
      `/api/v1/admin/strm-probe-jobs/${encodeURIComponent(jobId)}/cancel`,
      { method: "POST" },
    );
  }

  retryStrmProbeJob(jobId: string) {
    return this.request<{ job: AdminStrmProbeJob }>(
      `/api/v1/admin/strm-probe-jobs/${encodeURIComponent(jobId)}/retry`,
      { method: "POST" },
    );
  }

  adminMetadataReidentifyJob(jobId: string) {
    return this.request<{ job: AdminMetadataReidentifyJob }>(
      `/api/v1/admin/metadata/reidentify/${encodeURIComponent(jobId)}`,
    );
  }

  retryMetadataReidentify(jobId: string) {
    return this.request<{ job: AdminMetadataReidentifyJob }>(
      `/api/v1/admin/metadata/reidentify/${encodeURIComponent(jobId)}`,
      { method: "POST" },
    );
  }

  cancelMetadataReidentify(jobId: string) {
    return this.request<void>(
      `/api/v1/admin/metadata/reidentify/${encodeURIComponent(jobId)}/cancel`,
      { method: "POST" },
    );
  }

  cancelAdminJob(jobId: string) {
    return this.request<void>(`/api/v1/admin/jobs/${encodeURIComponent(jobId)}/cancel`, {
      method: "POST",
    });
  }

  retryAdminJob(jobId: string) {
    return this.request<{ job: AdminJob }>(`/api/v1/admin/jobs/${encodeURIComponent(jobId)}/retry`, {
      method: "POST",
    });
  }

  adminLogs() {
    return this.request<{ events?: AdminAuditEvent[] }>(
      "/api/v1/admin/logs?page=1&pageSize=50",
    );
  }

  exportAdminLogs(from: string, to: string) {
    const params = new URLSearchParams({ from, to });
    return this.requestBlob(
      `/api/v1/admin/logs/export?${params}`,
      from === to ? "application/x-ndjson" : "application/zip",
    );
  }

  adminSettings() {
    return this.request<AdminSettings>("/api/v1/admin/settings");
  }

  updateAdminSettings(input: AdminSettingsPatch) {
    return this.request<AdminSettings>("/api/v1/admin/settings", {
      method: "PATCH",
      body: JSON.stringify(input),
    });
  }

  adminHexConfig() {
    return this.request<{
      data: Record<string, unknown> & {
        system?: { webhook_api_key?: string; [key: string]: unknown };
        organizer?: { tmdb_api_key?: string; [key: string]: unknown };
      };
      revision?: string;
    }>("/api/hex/config");
  }

  updateAdminHexConfig(payload: { data: Record<string, unknown>; revision?: string }) {
    return this.request<{ reload_error?: string }>("/api/hex/config", {
      method: "PUT",
      body: JSON.stringify(payload),
    });
  }

  confirmAdminMetadata(itemIds: string[]) {
    return this.request<AdminMetadataBatchConfirmation>("/api/v1/admin/metadata/confirm", {
      method: "POST",
      body: JSON.stringify({ itemIds }),
    });
  }

  mergeAdminItems(input: { itemIds: string[]; primaryItemId: string }) {
    return this.request<AdminItemMergeResult>("/api/v1/admin/items/merge", {
      method: "POST",
      body: JSON.stringify(input),
    });
  }

  adminItemMerges(itemId: string) {
    return this.request<{ records?: AdminItemMergeRecord[] }>(
      `/api/v1/admin/items/${encodeURIComponent(itemId)}/merges?offset=0&limit=50`,
    );
  }

  unmergeAdminItems(input: { primaryItemId: string; mergedItemId: string }) {
    return this.request<AdminItemUnmergeResult>("/api/v1/admin/items/unmerge", {
      method: "POST",
      body: JSON.stringify(input),
    });
  }

  testAdminNetworkProxy(networkProxyUrl?: string) {
    return this.request<NetworkProxyDiagnostics>(
      "/api/v1/admin/settings/network-proxy/test",
      {
        method: "POST",
        body: JSON.stringify(networkProxyUrl ? { networkProxyUrl } : {}),
      },
    );
  }

  adminItemCandidates(itemId: string) {
    return this.request<{ items?: AdminMetadataCandidate[]; total?: number }>(
      `/api/v1/admin/items/${encodeURIComponent(itemId)}/identify/candidates?page=1&pageSize=50`,
    );
  }

  searchAdminItemCandidates(itemId: string, query: string, year?: number) {
    return this.request<{ items?: AdminMetadataCandidate[]; total?: number }>(
      `/api/v1/admin/items/${encodeURIComponent(itemId)}/identify/candidates`,
      { method: "POST", body: JSON.stringify({ query, year }) },
    );
  }

  selectAdminMetadata(itemId: string, candidateId: string, mode: "fillMissing" | "refreshUnlocked") {
    return this.request<{ itemId: string; candidateId: string; status: string }>(
      `/api/v1/admin/items/${encodeURIComponent(itemId)}/identify/candidates/${encodeURIComponent(candidateId)}/select`,
      { method: "POST", body: JSON.stringify({ mode }) },
    );
  }
}
