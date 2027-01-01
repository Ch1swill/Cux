import { AuthFrame } from "./AuthFrame";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { useNavigate } from "react-router-dom";
import { api } from "../../lib/api/client";
import { queryKeys } from "../../lib/api/query-keys";
import { AdminSetupForm } from "./AdminSetupForm";
import { DatabaseSetupPanel } from "./DatabaseSetupPanel";
import { LuxButton } from "../../components/ui";

// Cadence of the readiness probes while the process restarts, the fallback
// deadline for the case where the port never actually closes (restart skipped,
// or a reverse proxy that keeps answering), and the deadline after a disconnect
// during which the restarted process is expected to be back. See
// docs/SETUP-RESTART-DESIGN.md §5.3.
const RESTART_POLL_INTERVAL_MS = 1000;
const RESTART_PROBE_DEADLINE_MS = 10_000;
const RESTART_RECOVERY_DEADLINE_MS = 60_000;
// setup/status has no request timeout of its own; a hung proxy connection would
// keep one probe in flight forever, so each probe aborts on its own.
const RESTART_PROBE_TIMEOUT_MS = 3000;

export function SetupPage() {
  const [setupRestarting, setSetupRestarting] = useState(false);
  const database = useQuery({
    queryKey: queryKeys.setupDatabase,
    queryFn: () => api.setupDatabaseStatus(),
    retry: false,
  });
  if (setupRestarting) {
    return <SetupRestartGuide />;
  }
  if (database.isPending) {
    return <main className="lux-state-screen" aria-busy="true"><div className="lux-spinner" aria-hidden="true" /><p>正在检查数据库配置</p></main>;
  }
  if (database.error) {
    return (
      <main className="lux-state-screen" role="alert">
        <h1>无法读取数据库配置</h1>
        <p>{database.error.message}</p>
        <LuxButton tone="primary" type="button" onClick={() => void database.refetch()}>重试</LuxButton>
      </main>
    );
  }
  if (!database.data.configured) {
    return <AuthFrame step={1}><DatabaseSetupPanel /></AuthFrame>;
  }
  return <AuthFrame step={2}><AdminSetupForm onRestarting={() => setSetupRestarting(true)} /></AuthFrame>;
}

// Shown after setup completed while the process restarts. `setup/status`
// answers `initialized:true` as soon as the administrator row exists — which is
// already the case *before* the restart — so a single successful probe proves
// nothing: wait for a failed probe (the port is closed) and only accept the next
// successful one as "the restarted process is serving".
function SetupRestartGuide() {
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const [overdue, setOverdue] = useState(false);

  useEffect(() => {
    let cancelled = false;
    let sawDisconnect = false;
    let overdueShown = false;
    const startedAt = Date.now();
    let pollTimer: ReturnType<typeof setTimeout> | undefined;
    let fallbackTimer: ReturnType<typeof setTimeout> | undefined;
    let recoveryTimer: ReturnType<typeof setTimeout> | undefined;

    const clearTimers = () => {
      if (pollTimer) clearTimeout(pollTimer);
      if (fallbackTimer) clearTimeout(fallbackTimer);
      if (recoveryTimer) clearTimeout(recoveryTimer);
    };

    const finish = () => {
      if (cancelled) return;
      cancelled = true;
      clearTimers();
      // Setup is already a committed fact on the server, so flipping the cached
      // status lets App.tsx leave the setup route; the stale session probe is
      // dropped exactly like the non-restarting path does.
      queryClient.setQueryData(queryKeys.setup, { initialized: true });
      queryClient.removeQueries({ queryKey: queryKeys.me });
      navigate("/login", { replace: true });
    };

    // A failing exec exits the process instead of coming back
    // (docs/SETUP-RESTART-DESIGN.md §4.3), so a disconnect alone must not spin
    // forever: after a minute say so and offer a reload, but keep polling so a
    // late recovery still lands on the login page.
    const markOverdue = () => {
      if (cancelled || overdueShown) return;
      overdueShown = true;
      setOverdue(true);
    };

    // Every deadline is measured on the wall clock, never by counting settled
    // probes: a hung fetch would otherwise stop the clock and pin the page.
    const waitedMs = () => Date.now() - startedAt;

    const probe = async () => {
      if (cancelled) return;
      const controller = new AbortController();
      const abortTimer = setTimeout(() => controller.abort(), RESTART_PROBE_TIMEOUT_MS);
      let up = false;
      try {
        const status = await api.setupStatus({ signal: controller.signal });
        // A reverse proxy may answer 200 with its own maintenance page, which
        // decodes to an object without `initialized`. Only a genuine Lux status
        // proves the restarted process is serving.
        up = status?.initialized === true;
      } catch {
        // A network error, a 502/504 from the reverse proxy, or our own abort of
        // a hung connection all mean the server is unreachable right now — that
        // is the disconnect we wait for.
        up = false;
      } finally {
        clearTimeout(abortTimer);
      }
      if (cancelled) return;
      if (up) {
        if (sawDisconnect) {
          finish();
          return;
        }
      } else {
        sawDisconnect = true;
        if (waitedMs() >= RESTART_RECOVERY_DEADLINE_MS) markOverdue();
      }
      pollTimer = setTimeout(() => { void probe(); }, RESTART_POLL_INTERVAL_MS);
    };

    pollTimer = setTimeout(() => { void probe(); }, RESTART_POLL_INTERVAL_MS);
    // Independent of the probe chain so they still fire while a probe is stuck.
    fallbackTimer = setTimeout(() => {
      if (!sawDisconnect) finish();
    }, RESTART_PROBE_DEADLINE_MS);
    recoveryTimer = setTimeout(() => {
      if (sawDisconnect) markOverdue();
    }, RESTART_RECOVERY_DEADLINE_MS);
    return () => {
      cancelled = true;
      clearTimers();
    };
  }, [navigate, queryClient]);

  if (overdue) {
    return (
      <main className="lux-state-screen" role="alert">
        <h1>Cux 重启耗时超出预期</h1>
        <p>初始化已完成，但服务在 60 秒内没有恢复。请检查 Cux 服务日志确认进程是否成功重启，或稍后刷新页面。</p>
        <LuxButton tone="primary" type="button" onClick={() => window.location.reload()}>刷新页面</LuxButton>
      </main>
    );
  }
  return <RestartingScreen description="初始化已完成，Cux 正在重启以应用新配置。请不要关闭此页面，服务恢复后会自动进入登录页。" />;
}

function RestartingScreen({ description }: { description: string }) {
  return <main className="lux-state-screen" role="status" aria-busy="true"><div className="lux-spinner" aria-hidden="true" /><h1>正在重启 Cux</h1><p>{description}</p></main>;
}
