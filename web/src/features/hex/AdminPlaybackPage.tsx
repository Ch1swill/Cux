import EmbyHub from "@/pages/EmbyHub";
import { HexStage } from "./HexStage";
import { AdminPageHeading } from "../../components/layout/AdminPageHeading";

export function AdminPlaybackPage() {
  return (
    <div className="lux-admin-page">
      <AdminPageHeading title="播放与直链" description="查看直链缓存与播放记录。" />

      <HexStage variant="grouped">
        <EmbyHub />
      </HexStage>
    </div>
  );
}
