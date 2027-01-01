import { useState } from "react";
import { Link } from "react-router-dom";
import { useMutation, useQuery } from "@tanstack/react-query";
import { LuxButton, LuxSelectField } from "../../components/ui";
import { api } from "../../lib/api/client";
import { GLOBAL_COLLECTION_LIBRARY_ID, type AdminLibrary } from "../../lib/api/types";
import "./integrity.css";

const issues = [
  ["still", "缺少剧照"], ["poster", "缺少海报"], ["overview", "缺少简介"],
  ["title", "占位集名"], ["avatar", "缺少演员头像"], ["media", "缺少媒体信息"],
  ["subtitle", "缺少字幕"], ["failed", "刮削失败"],
] as const;

export function IntegrityPanel({ libraries }: { libraries: AdminLibrary[] }) {
  const [issue, setIssue] = useState("still");
  const [page, setPage] = useState(1);
  const [libraryId, setLibraryId] = useState("");
  const [queued, setQueued] = useState<Set<string>>(() => new Set());
  const query = useQuery({
    queryKey: ["admin", "integrity", issue, libraryId, page],
    queryFn: ({ signal }) => api.integrity(issue, page, libraryId, signal),
    staleTime: 15000,
  });
  const data = query.data;
  const activeLibraries = libraries.filter(l => l.isEnabled && l.id !== GLOBAL_COLLECTION_LIBRARY_ID);
  const autoLibraries = activeLibraries.filter(l => l.realtimeMetadataAutoMatchEnabled && (l.scraperId || l.scrapers?.length));
  const repair = useMutation({
    mutationFn: async ({ id, sourceId }: { id: string; sourceId?: string }) => {
      if (sourceId) await api.probeMissing(id, sourceId);
      else await api.fillIntegrityItem(id);
    },
    onSuccess: (_, item) => setQueued(previous => new Set(previous).add(item.sourceId || item.id)),
  });
  const coverage = data?.totalSources ? Math.round(1000 * data.indexedSources / data.totalSources) / 10 : null;
  return (
    <section className="cux-integrity" aria-label="媒体完整性">
      <header>
        <div>
          <h2>STRM 媒体信息 {coverage != null ? coverage + "%" : "—"}</h2>
          {data ? <p>有视频轨道 {data.indexedSources} / {data.totalSources} · 新入库自动提取{data.autoNew ? "已开" : "未开"} · 定时范围 {data.selectedLibraries} 个库</p> : null}
        </div>
        <LuxSelectField aria-label="检查媒体库" value={libraryId} onChange={event => {
          setPage(1); setLibraryId(event.currentTarget.value); repair.reset();
        }}>
          <option value="">全部启用库</option>
          {activeLibraries.map(l => <option key={l.id} value={l.id}>{l.name}</option>)}
        </LuxSelectField>
        <LuxButton tone="secondary" disabled={query.isFetching} onClick={() => {setQueued(new Set()); void query.refetch();}}>重新检查</LuxButton>
      </header>
      <p>已为 {autoLibraries.length} 个库开启自动刮削。后台每 24 小时最多补 12 条缺图或缺简介的旧记录，7 天内跳过已尝试的条目。{" "}
        <Link to="/admin/libraries">按库设置</Link></p>
      <div role="group" aria-label="筛选缺失项">
        {issues.map(([key,label]) => <LuxButton key={key} size="compact" tone={key === issue ? "primary" : "secondary"}
          aria-pressed={issue === key} onClick={() => {setIssue(key); setPage(1); repair.reset();}}>{label}</LuxButton>)}
      </div>
      <p>{issue === "subtitle" ? "仅列出已识别视频轨道、没有内嵌或外挂字幕记录的片源。进入详情可管理字幕。"
        : issue === "media" ? "优先读取同名的 -mediainfo.json 文件。缺少有效视频轨道时才在后台提取。"
        : issue === "title" ? "占位集名可在插件库开启「中文简介与集名补全」定时处理。"
        : "补全使用媒体库的刮削器，只补缺失字段，保留已锁定的资料。"}
        {" "}<Link to="/admin/plugins">管理插件</Link></p>
      {query.isPending ? <p role="status">正在检查…</p> : null}
      {query.isError ? <p role="alert">完整性检查失败，请重新检查。</p> : null}
      {repair.isError ? <p role="alert">任务未提交，请检查插件配置或稍后重试。</p> : null}
      {data?.items.map(item => {
        const key = item.sourceId || item.id;
        const href = "/items/" + encodeURIComponent(item.id) + (item.sourceId ? "?sourceId=" + encodeURIComponent(item.sourceId) : "");
        return <article key={key}>
          <Link to={href}>
            <strong>{item.series ? item.series + " · " : ""}{item.episodeNumber != null ? (item.seasonNumber != null ? "S" + item.seasonNumber : "") + "E" + item.episodeNumber + " " : ""}{item.title}</strong>
            <small>{item.library}{item.sourceId ? " · 片源 " + item.sourceId.slice(-8) : ""}</small>
          </Link>
          {issue === "subtitle" || issue === "title" ?
            <Link to={href}>查看详情</Link> :
            <LuxButton size="compact" tone="secondary" disabled={repair.isPending || queued.has(key)}
              onClick={() => repair.mutate({ id: item.id, sourceId: item.sourceId })}>
              {queued.has(key) ? "已提交" : item.sourceId ? "补提取" : "仅补缺失"}
            </LuxButton>}
        </article>;
      })}
      {data && !data.items.length ? <p role="status">{data.hasNext ? "本页没有匹配项，下一页还有待检查的条目。" : "本页没有匹配的缺失项。"}</p> : null}
      <footer>
        <span>第 {page} 页{data && (issue === "avatar" || issue === "title") ? " · 本页已检查 " + data.checked + " 项" : ""}</span>
        <LuxButton size="compact" tone="secondary" disabled={page === 1} onClick={() => setPage(page-1)}>上一页</LuxButton>
        <LuxButton size="compact" tone="secondary" disabled={!data?.hasNext} onClick={() => setPage(page+1)}>下一页</LuxButton>
      </footer>
    </section>
  );
}
