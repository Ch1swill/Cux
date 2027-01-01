import EmbyHub from "@/pages/EmbyHub";
import { HexStage } from "./HexStage";
import { AdminPageHeading } from "../../components/layout/AdminPageHeading";

export function AdminPlaybackPage() {
  return (
    <div className="lux-admin-page">
      <AdminPageHeading title="播放与直链" description="302 直链缓存、片头片尾标记与播放审计。" />

      <HexStage variant="grouped">
        <EmbyHub unifiedLux />
      </HexStage>
    </div>
  );
}
