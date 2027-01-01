import {
  Activity,
  Database,
  FileClock,
  PackageOpen,
  Radio,
  Settings2,
  Users,
} from "lucide-react";

export const adminNav = [
  { to: "/admin", label: "仪表盘", icon: Activity, end: true },
  { to: "/admin/libraries", label: "媒体库", icon: Database },
  { to: "/admin/playback", label: "播放", icon: Radio },
  { to: "/admin/plugins", label: "插件库", icon: PackageOpen },
  { to: "/admin/users", label: "用户", icon: Users },
  { to: "/admin/jobs", label: "任务", icon: FileClock },
  { to: "/admin/settings", label: "设置", icon: Settings2 },
];
