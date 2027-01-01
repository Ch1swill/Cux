import type { ChangelogRelease } from "../types";

export const changelogReleases10: ChangelogRelease[] = [
  {
    version: "1.0.3",
    date: "2027-01-01",
    sections: [
      {
        kind: "changed",
        items: [
          "统一控制台七个页面的标题、说明和内容间距，移除「任务总览」小标题。服务器设置卡片与其他页面等宽。",
        ],
      },
      {
        kind: "fixed",
        items: [
          "更新日志只显示 CUX 的改动，当前版本号取自前端构建版本。",
        ],
      },
    ],
  },
  {
    version: "1.0.2",
    date: "2027-01-01",
    sections: [
      {
        kind: "added",
        items: [
          "新增「中文简介与集名补全」任务，可按计划补全缺失的简介和占位集名。默认关闭，可在插件库启用。",
        ],
      },
      {
        kind: "changed",
        items: [
          "手机底栏保留首页、媒体库、收藏和设置，搜索范围限于自己的媒体库。",
          "账号由管理员创建并分配权限，移除公开注册、邀请和审批入口。",
          "保留本地媒体和 STRM 直放、续播及片头片尾跳过，停用云盘管理、订阅、求片和转存。",
        ],
      },
      {
        kind: "fixed",
        items: [
          "侧栏和浏览器标签页使用同一份 CUX 图标，更新后浏览器能及时刷新旧图标。",
        ],
      },
    ],
  },
];
