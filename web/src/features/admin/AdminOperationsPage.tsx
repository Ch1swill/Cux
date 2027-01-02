import { IntegrityPanel } from "./IntegrityPanel";
import { keepPreviousData, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { AlertTriangle, CheckCircle2, ChevronRight, ClipboardList, RefreshCw } from "lucide-react";
import { lazy, Suspense, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { useSearchParams } from "react-router-dom";
import { AdminPageHeading } from "../../components/layout/AdminPageHeading";
import { api } from "../../lib/api/client";
import { queryKeys, queryRefreshIntervals } from "../../lib/api/query-keys";
import { RegisteredPlansWorkbench } from "./RegisteredPlansWorkbench";
import { useAdminRealtimeConnectionState } from "./useAdminEvents";
import { AuditLogsList } from "./operations/AuditLogsSection";
import type { ActiveLogChannelId, AuditLogLevel } from "@/pages/logs/LogFilterHeader";

const AdminHexLogsPanel = lazy(() =>
  import("../hex/AdminHexLogsPanel").then(({ AdminHexLogsPanel }) => ({ default: AdminHexLogsPanel })),
);
import {
  auditLevel,
  compareOperationsJobs,
  defaultLogDateRange,
  formatAuditEvent,
  formatTargetType,
  isActiveJob,
  isEmptyDefaultLibraryPlan,
  isMetadataOnlyJobStatus,
  jobTypeForMetadataJob,
  metadataStatusFilter,
  taskLabel,
  type OperationsJob,
  type OperationsTab,
} from "./operations/formatters";
import { RunsSection } from "./operations/JobRow";
import { Pagination, RegisteredTasksSection } from "./operations/RegisteredTasksSection";

export function AdminOperationsPage() {
  const queryClient = useQueryClient();
  const adminRealtimeState = useAdminRealtimeConnectionState();
  const jobsFallbackInterval = adminRealtimeState === "connected"
    ? queryRefreshIntervals.adminJobsConnected
    : queryRefreshIntervals.adminJobs;
  const realtimeJobsFallbackInterval = adminRealtimeState === "connected"
    ? false
    : queryRefreshIntervals.adminJobs;
  const [searchParams, setSearchParams] = useSearchParams();
  const tab = resolveOperationsTab(searchParams.get("tab"));
  const initialLogChannel = resolveLogChannel(searchParams.get("channel"));
  const setTab = (next: OperationsTab) => {
    const nextParams = new URLSearchParams(searchParams);
    if (next === "registered") nextParams.delete("tab");
    else nextParams.set("tab", next);
    setSearchParams(nextParams, { replace: true });
  };
  const [runFilter, setRunFilter] = useState("");
  const [attentionPage, setAttentionPage] = useState(1);
  const changeRunFilter = (filter: string) => {
    setAttentionPage(1);
    setRunFilter(filter);
  };
  const showAttention = runFilter === "NEEDS_ATTENTION";
  const status = showAttention ? "" : runFilter;
  const tabsRef = useRef<HTMLElement>(null);

  useEffect(() => {
    const raf = window.requestAnimationFrame(() => {
      const container = tabsRef.current;
      if (!container || container.scrollWidth <= container.clientWidth + 2) return;
      const activeEl = container.querySelector<HTMLElement>('[aria-selected="true"]');
      if (!activeEl) return;
      const cRect = container.getBoundingClientRect();
      const aRect = activeEl.getBoundingClientRect();
      const targetLeft =
        container.scrollLeft + (aRect.left - cRect.left) - (container.clientWidth - aRect.width) / 2;
      const clamped = Math.max(0, Math.min(container.scrollWidth - container.clientWidth, targetLeft));
      if (typeof container.scrollTo === "function") {
        container.scrollTo({ left: clamped, behavior: "auto" });
      } else {
        container.scrollLeft = clamped;
      }
    });
    return () => window.cancelAnimationFrame(raf);
  }, [tab]);
  const [logLevel, setLogLevel] = useState<AuditLogLevel>("");
  const [logSearch, setLogSearch] = useState("");
  const [logExportFrom, setLogExportFrom] = useState(() => defaultLogDateRange().from);
  const [logExportTo, setLogExportTo] = useState(() => defaultLogDateRange().to);
  const [logExporting, setLogExporting] = useState(false);
  const [logExportError, setLogExportError] = useState("");
  const [logExportSuccess, setLogExportSuccess] = useState(false);
  const [taskPage, setTaskPage] = useState(1);
  const [taskPlanPage, setTaskPlanPage] = useState(1);
  const [taskPlanSearch, setTaskPlanSearch] = useState("");
  const tasks = useQuery({
    queryKey: queryKeys.adminScheduledTasks(taskPage),
    queryFn: () => api.adminScheduledTasks(taskPage),
  });
  const taskPlans = useQuery({
    queryKey: queryKeys.adminScheduledTaskPlans(taskPlanPage, "", taskPlanSearch),
    queryFn: () => api.adminScheduledTaskPlans(taskPlanPage, undefined, taskPlanSearch),
    placeholderData: keepPreviousData,
    retry: false,
  });
  const baseTaskPlans = useQuery({
    queryKey: queryKeys.adminScheduledTaskPlans(1, "", ""),
    queryFn: () => api.adminScheduledTaskPlans(1, undefined, ""),
    enabled: Boolean(taskPlans.data),
    retry: false,
  });
  const libraries = useQuery({
    queryKey: queryKeys.adminLibraries,
    queryFn: () => api.adminLibraries(),
  });
  const attention = useQuery({
    queryKey: queryKeys.adminJobAttention(attentionPage),
    queryFn: ({ signal }) => api.adminJobAttention(attentionPage, signal),
    enabled: tab === "runs" || tab === "registered",
    refetchInterval: jobsFallbackInterval,
    retry: false,
  });
  useEffect(() => {
    const data = attention.data;
    if (data && attentionPage > 1 && !data.items.length) {
      setAttentionPage(Math.max(1, Math.ceil(data.total / data.pageSize)));
    }
  }, [attention.data, attentionPage]);
  const hasStatusFilter = status !== "";
  // The pending aggregation only feeds the "低匹配 N 项" link on the runtime records rows, so it is
  // requested only while that tab is on screen; the badge counts need no pending number.
  const includePendingMetadataJobs = tab === "runs";
  const allJobs = useQuery({
    queryKey: queryKeys.adminJobs(""),
    queryFn: () => api.adminJobs(undefined),
    refetchInterval: realtimeJobsFallbackInterval,
  });
  const allMetadataJobs = useQuery({
    queryKey: queryKeys.adminMetadataJobs("", includePendingMetadataJobs && !hasStatusFilter),
    queryFn: () =>
      api.adminMetadataReidentifyJobs(undefined, {
        includePending: includePendingMetadataJobs && !hasStatusFilter,
      }),
    // Switching to the runtime records keeps the rows already on screen while the pending
    // counts arrive, instead of replacing them with a full loading state.
    placeholderData: includePendingMetadataJobs && !hasStatusFilter ? keepPreviousData : undefined,
    refetchInterval: realtimeJobsFallbackInterval,
  });
  const allStrmJobs = useQuery({
    queryKey: queryKeys.adminStrmProbeJobs(""),
    queryFn: () => api.adminStrmProbeJobs(undefined),
    refetchInterval: jobsFallbackInterval,
  });
  const allLibraryCoverJobs = useQuery({
    queryKey: queryKeys.adminLibraryCoverJobs(""),
    queryFn: () => api.adminLibraryCoverJobs(undefined),
    refetchInterval: jobsFallbackInterval,
  });
  const filteredJobs = useQuery({
    queryKey: hasStatusFilter ? queryKeys.adminJobs(status) : ["admin", "jobs", "filtered-idle"],
    queryFn: () => status === "COMPLETED_WITH_ISSUES"
      ? api.adminJobs(undefined, { hasPostprocessingIssues: true })
      : api.adminJobs(status || undefined),
    enabled: hasStatusFilter && status !== "DEFERRED",
    refetchInterval: hasStatusFilter ? realtimeJobsFallbackInterval : false,
  });
  const filteredMetadataJobs = useQuery({
    queryKey: hasStatusFilter
      ? queryKeys.adminMetadataJobs(status, includePendingMetadataJobs)
      : ["admin", "metadata-jobs", "filtered-idle"],
    queryFn: () =>
      api.adminMetadataReidentifyJobs(metadataStatusFilter(status), {
        includePending: includePendingMetadataJobs,
      }),
    placeholderData: hasStatusFilter && includePendingMetadataJobs ? keepPreviousData : undefined,
    enabled: hasStatusFilter,
    refetchInterval: hasStatusFilter ? realtimeJobsFallbackInterval : false,
  });
  const filteredStrmJobs = useQuery({
    queryKey: hasStatusFilter ? queryKeys.adminStrmProbeJobs(status) : ["admin", "strm-probe-jobs", "filtered-idle"],
    queryFn: () => api.adminStrmProbeJobs(status || undefined),
    enabled: hasStatusFilter && !isMetadataOnlyJobStatus(status),
    refetchInterval: hasStatusFilter ? jobsFallbackInterval : false,
  });
  const filteredLibraryCoverJobs = useQuery({
    queryKey: hasStatusFilter ? queryKeys.adminLibraryCoverJobs(status) : ["admin", "library-cover-jobs", "filtered-idle"],
    queryFn: () => api.adminLibraryCoverJobs(status || undefined),
    enabled: hasStatusFilter && !isMetadataOnlyJobStatus(status),
    refetchInterval: hasStatusFilter ? jobsFallbackInterval : false,
  });
  const logs = useQuery({ queryKey: queryKeys.adminLogs, enabled: tab === "logs", queryFn: () => api.adminLogs() });
  const cancel = useMutation({
    mutationFn: (jobId: string) => api.cancelAdminJob(jobId),
    onSuccess: () => void queryClient.invalidateQueries({ queryKey: queryKeys.adminJobsRoot }),
  });
  const cancelMetadata = useMutation({
    mutationFn: (jobId: string) => api.cancelMetadataReidentify(jobId),
    onSuccess: () => void queryClient.invalidateQueries({ queryKey: queryKeys.adminMetadataJobsRoot }),
  });
  const cancelStrm = useMutation({
    mutationFn: (jobId: string) => api.cancelStrmProbeJob(jobId),
    onSuccess: () => void queryClient.invalidateQueries({ queryKey: queryKeys.adminStrmProbeJobsRoot }),
  });
  const retry = useMutation({
    mutationFn: (jobId: string) => api.retryAdminJob(jobId),
    onSuccess: async (_result, jobId) => {
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: queryKeys.adminJobsRoot }),
        queryClient.invalidateQueries({ queryKey: queryKeys.adminJobEventsRoot(jobId) }),
      ]);
      queryClient.removeQueries({ queryKey: queryKeys.adminJobEventsRoot(jobId) });
    },
  });
  const retryMetadata = useMutation({
    mutationFn: (jobId: string) => api.retryMetadataReidentify(jobId),
    onSuccess: () => void queryClient.invalidateQueries({ queryKey: queryKeys.adminMetadataJobsRoot }),
  });
  const retryStrm = useMutation({
    mutationFn: (jobId: string) => api.retryStrmProbeJob(jobId),
    onSuccess: () => void queryClient.invalidateQueries({ queryKey: queryKeys.adminStrmProbeJobsRoot }),
  });

  const allJobItems: OperationsJob[] = combineOperationsJobs({
    scan: allJobs.data?.jobs,
    metadata: allMetadataJobs.data?.jobs,
    strm: allStrmJobs.data?.jobs,
    cover: allLibraryCoverJobs.data?.jobs,
  });
  const visibleJobItems: OperationsJob[] = hasStatusFilter
    ? combineOperationsJobs({
        scan: status !== "DEFERRED" ? filteredJobs.data?.jobs : undefined,
        metadata: filteredMetadataJobs.data?.jobs,
        strm: !isMetadataOnlyJobStatus(status) ? filteredStrmJobs.data?.jobs : undefined,
        cover: !isMetadataOnlyJobStatus(status) ? filteredLibraryCoverJobs.data?.jobs : undefined,
      })
    : allJobItems;
  const registeredTasks = (tasks.data?.scheduledTasks ?? []).filter(task => !retiredTask(task.taskType));
  const hiddenTaskCount = (tasks.data?.scheduledTasks?.length ?? 0) - registeredTasks.length;
  const registeredTaskTotal = Math.max(registeredTasks.length, (tasks.data?.total ?? 0) - hiddenTaskCount);
  const allRegisteredPlans = taskPlans.data?.plans ?? [];
  const registeredPlans = allRegisteredPlans.filter((plan) => !retiredTask(plan.taskType) && !isEmptyDefaultLibraryPlan(plan));
  const hiddenPlanCount = allRegisteredPlans.length - registeredPlans.length;
  const registeredPlanTotal = taskPlans.data?.total == null
    ? registeredPlans.length
    : Math.max(registeredPlans.length, taskPlans.data.total - hiddenPlanCount);
  const libraryNames = useMemo(
    () => new Map((libraries.data?.libraries ?? []).map((library) => [library.id, library.name])),
    [libraries.data?.libraries],
  );
  const logItems = useMemo(() => {
    const query = logSearch.trim().toLowerCase();
    return (logs.data?.events ?? []).filter((log) => {
      const matchesLevel = !logLevel || logLevel === auditLevel(log);
      if (!matchesLevel) return false;
      if (!query) return true;
      const targetLibraryName = log.targetType === "library" && log.targetId
        ? libraryNames.get(log.targetId) ?? ""
        : "";
      const metadataLibraryName = typeof log.metadata?.libraryId === "string"
        ? libraryNames.get(log.metadata.libraryId) ?? log.metadata.libraryId
        : "";
      const itemTitle = typeof log.metadata?.itemTitle === "string" ? log.metadata.itemTitle : "";
      const deviceName = typeof log.metadata?.deviceName === "string" ? log.metadata.deviceName : "";
      const searchable = [
        log.eventType,
        formatAuditEvent(log.eventType),
        log.actorUsername || "系统",
        log.targetType ?? "",
        log.targetType ? formatTargetType(log.targetType) : "",
        log.targetId ?? "",
        targetLibraryName,
        metadataLibraryName,
        itemTitle,
        deviceName,
      ].join(" ").toLowerCase();
      return searchable.includes(query);
    });
  }, [libraryNames, logLevel, logSearch, logs.data?.events]);

  const usingPlans = Boolean(taskPlans.data);
  if (tab === "registered" && !usingPlans && taskPlans.isLoading && tasks.isLoading) return <AdminOperationsState label="正在读取注册任务…" />;
  if (tab === "registered" && !usingPlans && !taskPlans.isLoading && tasks.error && !tasks.data) return <AdminOperationsState label={tasks.error.message || "注册任务加载失败"} error />;
  if (tab === "registered" && !usingPlans && tasks.isLoading) return <AdminOperationsState label="正在读取注册任务…" />;

  const runningCount = allJobItems.filter(isActiveJob).length;
  const enabledCount = usingPlans
    ? registeredPlans.filter((plan) => plan.isEnabled && Boolean(plan.schedule)).length
    : registeredTasks.filter((task) => task.isEnabled && Boolean(task.schedule)).length;
  const libraryKinds = new Map((libraries.data?.libraries ?? []).map((library) => [library.id, library.kind]));
  const runtimeLoading = (showAttention && attention.isLoading) || (hasStatusFilter
    ? (filteredJobs.isLoading || filteredMetadataJobs.isLoading || filteredStrmJobs.isLoading || filteredLibraryCoverJobs.isLoading)
    : (allJobs.isLoading || allMetadataJobs.isLoading || allStrmJobs.isLoading || allLibraryCoverJobs.isLoading));
  const runtimeError = (hasStatusFilter
    ? (filteredJobs.error || filteredMetadataJobs.error || filteredStrmJobs.error || filteredLibraryCoverJobs.error)
    : null)
    || attention.error || allJobs.error || allMetadataJobs.error || allStrmJobs.error || allLibraryCoverJobs.error;
  const jobActionError = cancel.error || cancelMetadata.error || cancelStrm.error || retry.error || retryMetadata.error || retryStrm.error;
  const logsLoading = logs.isLoading;
  async function exportLogs() {
    setLogExportError("");
    setLogExportSuccess(false);
    if (!logExportFrom || !logExportTo || logExportFrom > logExportTo) {
      setLogExportError("请选择有效的 UTC 起止日期。");
      return;
    }
    setLogExporting(true);
    try {
      const blob = await api.exportAdminLogs(logExportFrom, logExportTo);
      const url = URL.createObjectURL(blob);
      const link = document.createElement("a");
      link.href = url;
      link.download = logExportFrom === logExportTo
        ? `lux.${logExportFrom}.log`
        : `lux-logs-${logExportFrom.replaceAll("-", "")}-${logExportTo.replaceAll("-", "")}.zip`;
      document.body.append(link);
      link.click();
      link.remove();
      window.setTimeout(() => URL.revokeObjectURL(url), 0);
      setLogExportSuccess(true);
    } catch (error) {
      setLogExportError(error instanceof Error ? error.message : "日志导出失败，请重试。");
    } finally {
      setLogExporting(false);
    }
  }
  return (
    <div className="lux-admin-page lux-admin-operations-page">
      <AdminPageHeading title="任务与日志" description="管理定时任务，查看运行记录和系统日志。" />
      {libraries.isLoading ? <p className="lux-admin-muted" role="status">注册任务已加载，正在读取媒体库名称…</p> : null}
      {libraries.error ? <p className="lux-error-copy" role="alert">媒体库名称加载失败：{libraries.error.message}</p> : null}
      {runtimeError && tab !== "integrity" && tab !== "logs" ? <p className="lux-error-copy" role="alert">部分运行记录加载失败：{runtimeError.message}</p> : null}
      {logs.error && tab === "logs" ? <p className="lux-error-copy" role="alert">系统日志加载失败：{logs.error.message}</p> : null}

      {tab !== "logs" && tab !== "integrity" ? (
        <section className="lux-operations-summary" aria-label="任务概览">
          <OperationsStat label="已注册任务" value={usingPlans ? registeredPlanTotal : registeredTaskTotal} detail="系统与插件提供" icon={<ClipboardList size={18} />} />
          <OperationsStat label="已启用" value={enabledCount} detail="已配置执行计划" icon={<CheckCircle2 size={18} />} />
          <OperationsStat label="正在运行" value={runningCount} detail="实时运行记录" icon={<RefreshCw size={18} />} />
          <OperationsStat
            label="需留意"
            value={attention.data?.total}
            detail="未解决 · 重复项已合并"
            icon={<AlertTriangle size={18} />}
            tone={attention.data?.total ? "warn" : "default"}
            onClick={() => {
              changeRunFilter("NEEDS_ATTENTION");
              setTab("runs");
            }}
          />
        </section>
      ) : null}

      <nav ref={tabsRef} className="lux-operations-tabs" aria-label="任务与日志分区" role="tablist">
        <OperationsTabButton active={tab === "registered"} onClick={() => setTab("registered")} label="已注册任务" count={usingPlans ? registeredPlanTotal : registeredTaskTotal} />
        <OperationsTabButton active={tab === "runs"} onClick={() => setTab("runs")} label="运行记录" count={allJobItems.length} />
        <OperationsTabButton active={tab === "integrity"} onClick={() => setTab("integrity")} label="媒体完整性" />
        <OperationsTabButton active={tab === "logs"} onClick={() => setTab("logs")} label="日志" />
      </nav>

      {tab === "registered" ? (
        usingPlans ? <RegisteredPlansWorkbench
          plans={registeredPlans}
          allPlans={allRegisteredPlans}
          baselinePlans={baseTaskPlans.data?.plans ?? allRegisteredPlans}
          libraries={libraries.data?.libraries ?? []}
          page={taskPlanPage}
          pageSize={taskPlans.data?.pageSize ?? 50}
          total={registeredPlanTotal}
          search={taskPlanSearch}
          onSearchChange={(value) => { setTaskPlanSearch(value); setTaskPlanPage(1); }}
          onPageChange={setTaskPlanPage}
          onRefresh={() => {
            void queryClient.invalidateQueries({ queryKey: queryKeys.adminScheduledTaskPlansRoot });
            void queryClient.invalidateQueries({ queryKey: queryKeys.adminScheduledTasksRoot });
          }}
          onOpenRunsTab={() => setTab("runs")}
          taskLabel={taskLabel}
          pagination={<Pagination page={taskPlanPage} pageSize={taskPlans.data?.pageSize ?? 50} total={registeredPlanTotal} onPageChange={setTaskPlanPage} />}
        /> : <RegisteredTasksSection
          tasks={registeredTasks}
          page={taskPage}
          pageSize={tasks.data?.pageSize ?? 100}
          total={tasks.data?.total ?? 0}
          onPageChange={setTaskPage}
          onRefresh={() => void tasks.refetch()}
        />
      ) : null}
      {tab === "integrity" ? <IntegrityPanel libraries={libraries.data?.libraries ?? []} /> : null}
      {tab === "runs" ? (
        runtimeLoading ? <AdminOperationsState label="正在读取运行记录…" /> : <>
        {jobActionError ? <p className="lux-error-copy" role="alert">任务操作失败：{jobActionError.message}</p> : null}
        <RunsSection
          jobs={visibleJobItems}
          libraryNames={libraryNames}
          libraryKinds={libraryKinds}
          status={runFilter}
          onStatusChange={changeRunFilter}
          attention={showAttention ? attention.data?.items : undefined}
          onCancel={(job) => job.kind === "cover" ? undefined : job.kind === "metadata" ? cancelMetadata.mutate(job.id) : job.kind === "strm" ? cancelStrm.mutate(job.id) : cancel.mutate(job.id)}
          onRetry={(job) => job.kind === "cover" ? undefined : job.kind === "metadata" ? retryMetadata.mutate(job.id) : job.kind === "strm" ? retryStrm.mutate(job.id) : retry.mutate(job.id)}
          busy={cancel.isPending || cancelMetadata.isPending || cancelStrm.isPending || retry.isPending || retryMetadata.isPending || retryStrm.isPending}
        />
        {showAttention && attention.data && attention.data.total > attention.data.pageSize ? (
          <Pagination page={attentionPage} pageSize={attention.data.pageSize} total={attention.data.total} onPageChange={setAttentionPage} />
        ) : null}
        </>
      ) : null}
      {tab === "logs" ? (
        <Suspense fallback={<AdminOperationsState label="正在读取日志…" />}>
          <AdminHexLogsPanel
            initialChannel={initialLogChannel}
            auditChannel={{
              total: logItems.length,
              search: logSearch,
              level: logLevel,
              onSearchChange: setLogSearch,
              onLevelChange: setLogLevel,
              renderBody: () =>
                logsLoading
                  ? <AdminOperationsState label="正在读取管理审计日志…" />
                  : <AuditLogsList logs={logItems} libraryNames={libraryNames} />,
            }}
            hostLogExport={{
              from: logExportFrom,
              to: logExportTo,
              exporting: logExporting,
              error: logExportError,
              success: logExportSuccess,
              onFromChange: setLogExportFrom,
              onToChange: setLogExportTo,
              onExport: () => void exportLogs(),
            }}
          />
        </Suspense>
      ) : null}
    </div>
  );
}

function retiredTask(type: string) {
  return type === "CHAPTER_DETECTION" || type === "DANMAKU_MATCH";
}

function resolveOperationsTab(raw: string | null): OperationsTab {
  if (raw === "integrity") return "integrity";
  if (raw === "runs") return "runs";
  if (raw === "logs" || raw === "hex-logs") return "logs";
  return "registered";
}

function resolveLogChannel(raw: string | null): ActiveLogChannelId {
  switch (raw) {
    case "emby":
    case "system":
    case "audit":
      return raw;
    default:
      return "all";
  }
}

function OperationsStat({ label, value, detail, icon, tone = "default", onClick }: {
  label: string;
  value: number | undefined;
  detail: string;
  icon: ReactNode;
  tone?: "default" | "warn";
  onClick?: () => void;
}) {
  const className = `lux-operations-stat${tone === "warn" ? " is-warn" : ""}`;
  const content = (
    <>
      <span className="lux-operations-stat-icon">{icon}</span>
      <span>
        <small>{label}</small>
        <strong>{value?.toLocaleString("zh-CN") ?? "—"}</strong>
        <span className="lux-operations-stat-detail">{detail}</span>
      </span>
    </>
  );
  return onClick ? (
    <button type="button" className={className} onClick={onClick}>
      {content}
      <ChevronRight size={16} aria-hidden="true" />
    </button>
  ) : <div className={className}>{content}</div>;
}

function OperationsTabButton({ active, label, count, onClick }: { active: boolean; label: string; count?: number; onClick: () => void }) {
  return <button className={`lux-operations-tab${active ? " is-active" : ""}`} type="button" role="tab" aria-selected={active} onClick={onClick}><span>{label}</span>{count !== undefined ? <small>{count}</small> : null}</button>;
}

function combineOperationsJobs({
  scan,
  metadata,
  strm,
  cover,
}: {
  scan?: Array<Extract<OperationsJob, { kind: "scan" }> extends infer T ? Omit<T, "kind" | "jobType"> & { jobType: string } : never>;
  metadata?: Array<Omit<Extract<OperationsJob, { kind: "metadata" }>, "kind" | "jobType">>;
  strm?: Array<Omit<Extract<OperationsJob, { kind: "strm" }>, "kind" | "jobType">>;
  cover?: Array<Omit<Extract<OperationsJob, { kind: "cover" }>, "kind" | "jobType">>;
}): OperationsJob[] {
  return [
    ...(scan ?? []).map((job): OperationsJob => ({ ...job, kind: "scan", jobType: job.jobType })),
    ...(metadata ?? []).map((job): OperationsJob => ({
      ...job,
      kind: "metadata",
      jobType: jobTypeForMetadataJob(job),
    })),
    ...(strm ?? []).map((job): OperationsJob => ({
      ...job,
      kind: "strm",
      jobType: "STRM_MEDIA_INFO",
    })),
    ...(cover ?? []).map((job): OperationsJob => ({
      ...job,
      kind: "cover",
      jobType: "AUTO_LIBRARY_COVER",
    })),
  ].sort(compareOperationsJobs);
}

function AdminOperationsState({ label, error = false }: { label: string; error?: boolean }) {
  return <section className="lux-admin-page-state" role={error ? "alert" : "status"} aria-busy={!error}>
    {!error ? <div className="lux-spinner" aria-hidden="true" /> : null}
    <h1>{error ? "任务数据加载失败" : "正在加载任务"}</h1>
    <p>{label}</p>
  </section>;
}
