import { useMutation, useQueryClient } from "@tanstack/react-query";
import { LuxButton } from "../../components/ui";
import { api } from "../../lib/api/client";
import { queryKeys } from "../../lib/api/query-keys";

export function DatabaseSetupPanel() {
  const queryClient = useQueryClient();
  const select = useMutation({
    mutationFn: () => api.selectDatabase({ backend: "SQLITE" }),
    onSuccess: ({ backend }) => {
      queryClient.setQueryData(queryKeys.setupDatabase, {
        configured: true,
        backend,
        currentBackend: backend,
        restartRequired: false,
      });
    },
  });

  return (
    <section className="lux-auth-card lux-setup-card">
      <h1>初始化数据库</h1>
      <p>Cux 会将账号、媒体索引和观看记录保存在配置目录的内置 SQLite 数据库中。</p>
      <div className="lux-setup-database-actions">
        <LuxButton tone="primary" type="button" onClick={() => select.mutate()} disabled={select.isPending}>
          {select.isPending ? "正在初始化…" : "继续创建管理员"}
        </LuxButton>
      </div>
      {select.error ? <p className="lux-error-copy" role="alert">{select.error.message}</p> : null}
    </section>
  );
}
