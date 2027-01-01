import { version } from "../../../../package.json";
import { AdminPageHeading } from "../../../components/layout/AdminPageHeading";
import { ChangelogReleaseCard } from "./ChangelogReleaseCard";
import { changelogReleases } from "./releases";

export function AdminChangelogPage() {
  return (
    <div className="lux-admin-page lux-changelog-page">
      <AdminPageHeading
        title="关于 CUX"
        description={`当前版本 CUX v${version}，共记录 ${changelogReleases.length} 个版本。`}
      />
      <h2>更新日志</h2>
      <div className="lux-changelog-timeline">
        {changelogReleases.map((release) => (
          <ChangelogReleaseCard key={release.version} release={release} />
        ))}
      </div>
      <p className="lux-changelog-note">日期以 CUX 仓库的提交记录为准。</p>
    </div>
  );
}
