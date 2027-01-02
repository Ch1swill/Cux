# Cux 本地开发与功能范围

CUX 基于 [Lux](https://github.com/Qoo-330ml/Lux) 开发。前端使用 CUX 品牌，后端程序名、Emby 发现名称、协议、数据库结构与旧版配置键沿用 Lux。开发时使用独立测试库。

## 开发环境

在 x86_64 Linux 或 WSL 的仓库根目录操作。首次运行 `./scripts/cux-dev.sh setup` 安装依赖并构建，之后可直接启动。

```bash
./scripts/cux-dev.sh
```

打开 [前端开发页](http://127.0.0.1:15173/)，首次使用时确认初始化内置 SQLite，然后创建本地管理员。可跳过媒体库，或仅使用本地测试目录。前台运行时按 Ctrl+C 同时关闭前后端。改 React 代码时 Vite 会热更新，改 Rust 后重新运行启动命令。

只改前端时可执行 `./scripts/cux-dev.sh serve` 直接使用上次构建的后端，避开 Rust 测试期间的编译锁。

| 用途 | 位置 |
|---|---|
| 热更新和 WebSocket | `127.0.0.1:15173`，将 `/api` 和 `/health` 转发至本地后端 |
| 后端、Emby 兼容接口、已构建的 Web | `127.0.0.1:18097`，可访问 [存活检查](http://127.0.0.1:18097/health/live) |
| 独立数据、日志和配置 | `data/cux-dev/`，重启后保留。UDP 发现仅绑定本机随机端口，关闭额外的 Hexgate 播放监听 |
| 工具与缓存 | `.pnpm/devtools`、`.cargo-home`、`.cache`、`target`、`.tmp`，均由 Git 忽略 |

新检出需要 Bash、npm、Rust stable（仓库声明最低 1.94）、C/C++ 编译工具、pkg-config、flock。脚本使用项目内 Node 22.24.0 与 pnpm 11.9.0，按锁文件安装和构建。主界面引用 `hex-web/src` 和 `hex-web/public`，无需单独启动第二个前端。

运行检查时，`exec` 会先加载 `scripts/lux-env.sh` 并选择项目工具链。

```bash
./scripts/cux-dev.sh exec pnpm --dir web build
./scripts/cux-dev.sh exec pnpm --dir web test
# 若只验证开发服务器和导航，可改跑以下两项
./scripts/cux-dev.sh exec node --test web/tests/{dev-fs,dev-ws-proxy,app-code-splitting}.test.mjs
./scripts/cux-dev.sh exec pnpm --dir web exec vitest run tests/{lux-shell.test.tsx,lux-shell-prefetch.test.tsx,admin-navigation-prefetch.test.ts,hex-unified-routing.test.ts,setup-page.test.tsx}
./scripts/cux-dev.sh exec cargo test --locked --test strm strm_playback::
./scripts/cux-dev.sh exec cargo test --locked --test emby -- emby_counts:: emby_admin_media::item_image_upload emby_incremental_refresh:: emby_series_season_strm_paths::
```

## 界面与品牌

- [入口页](../web/src/features/auth/AuthFrame.tsx) 用于初次设置和登录，默认展示[湖景](../web/public/cux-lake.svg)，保留自定义登录背景。
- [浏览器标题](../web/src/lib/brand.ts) 保留自定义服务器名。系统原始默认名称仅在网页显示为 Cux Server。
- [颜色与间距](../web/src/styles/01-tokens.css)、[导航和首页](../web/src/styles/07-cux.css)、[控制台](../web/src/features/admin/styles/08-cux-console.css) 分开管理。原有 silver 设置值对应新的湖青色。
- [标志](../logo.svg) 同时用于 Rust 内嵌路径和 Vite 静态资源。替换后同步更新 web/public 下的主题变体、浏览器图标和 PWA 图标，并重新编译后端。

## 家庭版功能范围

| 模块 | 本地 Cux 的行为 |
|---|---|
| 导航 | 手机底栏统一为首页、媒体库、收藏、设置。管理员点设置进入控制台。桌面保留发现榜单，搜索只查本地媒体库 |
| 云盘、订阅引擎和资源订阅 | 移除管理页、订阅按钮、求片、转存和资源插件入口。旧管理页跳回首页。停用云盘调度、远端联动删除和企业微信双向操作菜单，保留普通通知 |
| 用户与权限 | 管理员手动创建账号。保留单人停用、用户组、并发 IP 和访问策略。移除用户到期设置、批量封禁、公开注册、邀请、审批、邮箱验证和邮件设置，停止发信任务 |
| 播放 | 保留直放、已有 STRM、直链缓存和播放审计。移除原片下载、弹幕匹配、片头片尾检测和无效转码设置。已有历史章节和审计记录保留 |
| 接口 | 保留原生媒体库、用户权限、API 令牌、Emby 兼容协议和外部 Emby 事件。停用的专用接口返回 404 |

启动入口在 [main.rs](../src/main.rs)，运行时的接口范围由 [cux.rs](../src/api/cux.rs) 控制。前端入口见 [App.tsx](../web/src/app/App.tsx)、[侧栏和手机底栏](../web/src/components/layout/LuxShell.tsx) 和 [管理导航](../web/src/features/admin/admin-nav-items.ts)。更新上游后，检查是否有新增的入口、预加载、API 路径或后台任务。

[内嵌服务](../src/api/state.rs) 只启动[播放维护任务](../crates/hexgate-server/src/scheduler.rs)，负责播放监控和过期会话清理。它不启动完整调度器、文件监听、独立的兼容播放端口或订阅队列。保留底层共享代码、协议字段和历史表，以兼容已有数据和上游更新。单独运行上游 Hexgate 或直接使用上游库路由，不会应用 Cux 的接口限制。

补充检查命令

```bash
./scripts/cux-dev.sh exec cargo test --locked --lib api::cux::
./scripts/cux-dev.sh exec cargo test --locked -p hexgate-server --lib playback_maintenance_has_one_worker
./scripts/cux-dev.sh exec pnpm --dir web exec vitest run tests/cux-retired-routes.test.tsx tests/admin-users-delete.test.tsx
```

## 首页和控制台

首页分开显示有进度的影片和待看的下一集。最近更新的剧、最近添加的电影跨库排序，各取前 20 项。「我的媒体库」保留按库浏览，空合集会隐藏。可在账号设置中关闭当前设备的轮播。

控制台保留仪表盘、播放、用户、任务、设置五个固定标签。媒体库和插件库由侧栏进入。插件扩展入口放在插件库中。通知和关于位于设置下，关于页显示仓库自带的 CUX 更新记录。原来的通知和更新日志地址会跳转。

## 媒体完整性

在「任务 → 媒体完整性」按库检查海报、剧照、简介、占位集名、演员头像、STRM 媒体信息、字幕和最近一次刮削失败。每页最多检查 40 条，演员头像和占位集名在当前页内筛选。结果依据索引和本地人物资料。缺少视频轨道时先补媒体信息，避免把未识别的字幕当作缺失。点击片源会打开对应版本。

- 选择「仅补缺失」把当前条目加入后台任务，保留已有资料和字段锁。选择剧集或季不会展开到下属单集。字幕通过详情管理，单集资料也会按下方的自动追补规则处理。
- 电影、剧集、季以及未配置 TMDb 的单集沿用原有的完整性检查。服务启动约 10 分钟后开始检查历史缺图或缺简介的条目，随后每隔 24 小时运行一轮。仅处理已启用、配置刮削器并开启「新增/变化资源自动刮削」的库。每轮全服最多提交 12 条，跳过入库不足一小时、正在处理或近 7 天尝试过的条目。重启会重置计时，最近尝试记录保存在数据库中。关闭对应库的自动刮削可停止该库后续自动补全。
- 内置 STRM 插件默认对增量入库开启自动提取，独立于自动刮削。未选库时，新增片源覆盖所有启用库，定时和历史批量任务不处理任何库。选库后这三类任务仅覆盖所选库。播放按需提取保持独立。媒体库编辑页可设置探测并发上限，实际并发还受插件、资源和全局配额约束。
- 完整率按已索引内嵌视频轨道的 STRM 片源占比计算。只有时长或外挂字幕仍需补提取。增量和按需提取跳过已有视频轨道，优先使用同目录的 `<文件名>-mediainfo.json`。同一绝对路径或链接的近期成功结果最多复用 15 分钟，内存上限 128 项。定时批量任务默认跳过已有资料，显式配置覆盖时可重提取。

## 单集剧照、集名和简介追补

管理端的「图片来源偏好」提供「单集剧照来源」与「单集截图位置」。选择「在线优先，缺失时截图」后，可以设置片长的 1%–99%，默认 10%。例如 47 分钟的单集默认在 4 分 42 秒取帧。优先截取设定位置。目标超出已读取的范围或解码失败时，先试当前关键帧附近，再试相邻关键帧。所有尝试共用 32 MiB 读取上限，最多启动 3 次解码，共用 30 秒解码时间。更改位置只影响之后生成的截图。选择「仅在线刮削」可关闭视频读取。

- 启用媒体库、配置 TMDb 并开启「新增/变化资源自动刮削」后，后台按索引分页检查新旧单集。每页 256 条，每批最多处理 8 条，优先最近入库、下一集和有进度的单集。首次检查前留出入库时间，不扫描视频目录。关闭库的自动刮削会暂停后续任务。
- 「媒体库 → 高级 → 全局策略 → 单集自动补全」可设置 TMDb 查询并发（默认 2）、截图并发（默认 1），均为全服共用的 1–4 路。每路截图完成后冷却 0–60 秒，默认 3 秒，截图会释放查询名额。保存后下一批生效。启动时恢复到期任务，连续处理，空闲时每 30 秒检查一次。无需手动全局刮削。提高并发会增加网盘和 CPU 负载。
- 使用剧集 TMDb ID、季号和集号，补空白或占位集名与空白中文简介。保留非空简介、真实标题、字段锁、手工图片和本地剧照。写入前重新核对 NFO。独立运行，无需开启翻译插件，不调用付费翻译。
- 默认优先在线剧照。无图时可用 FFmpeg 截一帧，缓存到配置目录，不写成媒体旁的用户图片。无可用单集图片时，网页版借用剧集背景或海报。集名、简介、剧照分别判断，补齐即停止。
- 后台按单集播出日计算 6 个自然月，缺少有效日期时依次使用对应季的首播日、该集入库日，不使用整部剧的首播日或年份。日期按 UTC 计算，满 6 个月当天仍可查询 TMDb，遇到短月取月末。不同季互不影响。
- 期限内继续向 TMDb 追补集名、简介和剧照，取得正式剧照后替换截图。超过期限的单集保留已有图片（包括截图），不再定期追补。缺图且未查过的老集默认只查一轮 TMDb，同时尝试补集名和简介。优先保存正式剧照，确认没有剧照后记录结果，允许截图时再用 FFmpeg 补图。截图失败后 7 天只重试截图，重启后也不再重复查询 TMDb。网络错误或限流不算确认无图。手动刮削不受此期限限制。
- 期限内正常缺失按首次检查后 6 小时、1 天、3 天、7 天、14 天、21 天、28 天检查，此后每 30 天一次。检查时间保存在 SQLite 中，按批次执行。网络失败会退避，限流和鉴权异常会暂停任务。一次截图失败后至少 7 天才会再次读视频。
- 支持带可用索引的 MKV 和 MP4，包括本地视频、STRM 指向的挂载文件和支持 HTTP Range 的公网 HTTP(S) 目标。每次最多读取 32 MiB 视频数据，挂载服务可能自行预读。禁止访问私网 HTTP 和带用户凭据的 URL。索引不可用、时间或读取预算耗尽、所有候选画面均无法解码时跳过截图。详见 [ADR-061](decisions/061-episode-artwork-repair.md)。
- Dockerfile 固定 [StrmAssistant FFmpeg 9.0.2](https://github.com/sjtuross/StrmAssistant.Releases/tree/a6d7acde0f4654b6a5832f08aa02fbdd28ff226c/static-ffmpeg) 的 Linux x64 和 arm64 包并校验 SHA-256。仅单集后台任务使用该程序和 Mesa 软件 Vulkan。开发环境可通过 CUX_FRAME_FFMPEG 指定同版程序的绝对路径。使用 libplacebo 应用 Dolby Vision 元数据并映射到 BT.709，依赖片源元数据和解码支持。

## 网页外部播放

网页按浏览器记住上次选用的播放器，仅保存播放器标识。Infuse 和 IINA 接收起播秒数，可切换从头播放。IINA 另接收内嵌音频和字幕轨号，外挂字幕不转交。其他播放器只接收直链。网页唤起不会自动回报进度，通过 Emby 登录的客户端继续使用原有进度上报接口。

## 中文简介与集名补全

如需补电影、替换英文简介或配置翻译，在管理员控制台打开「插件库 → 已安装管理」，启用内置的「中文简介与集名补全」。默认关闭，无需安装。开启后按服务器计划执行，默认每天 03:00 运行。可在卡片的「配置」中修改 Cron 和每次处理数量，默认 100 条，上限 500 条。卡片的「日志」显示本次进程内的更新比例、集名和简介数量、冲突及错误数。

- 任务检查已启用媒体库内有可用片源的电影和单集，分批处理空白或识别为英文的简介，以及「第 1 集」「Episode 1」「EP1」等占位集名。已有正常标题、中文简介和锁定字段会保留。
- 先按媒体库配置的刮削器顺序查找中文资料。电影使用电影外部 ID，单集使用所属剧集的外部 ID、季号和集号。没有匹配 ID 的刮削器会跳过。缺少中文集名时可以采用有效的外文集名。
- OpenAI 翻译可选。配置 API Key 后，找不到中文简介时才会将现有或查询到的英文简介交给指定模型翻译，沿用服务器代理，可能产生费用。未配置密钥时不调用翻译服务。不要把密钥写入脚本或仓库。
- 仅对有变更的条目写回本地 NFO 和数据库，不触发全库扫描。NFO 目录须可写，原视频可以保持只读。检测到条目或本地文本已被修改时跳过，后续轮次会再检查。关闭开关会停止调度，已写入的内容保留。

## 播放和联动的回归清单

下表依据已有迁移记录和源码，作为后续改动的验收依据。只用隔离测试库模拟刷新、上传与播放。勿将生产密钥、STRM 链接或数据库复制进仓库。

| 保留项 | 在测试库里验证 |
|---|---|
| 只读媒体库 | 已有 STRM、NFO 和图片可读。多版本聚合、续播、已看状态正常。禁止向只读目录写回 |
| Symedia | 独立令牌可查询库与统计，按库 ID 上传、回读主封面，增量刷新可用 |
| MoviePilot | 独立令牌能分页同步电影、剧集、季和单集，路径、TMDB 编号及多版本关系保持一致 |
| emby_nfo | 能读取 `/ScheduledTasks`。`POST /Library/Refresh` 的 202 代表已入队，按任务 ID 启动的 204 也应正确处理 |
| Emby 客户端 | 根路径和 `/emby` 均支持鉴权、PlaybackInfo、进度上报和续播。用测试媒体核对跳转目标和最终 Range 206 |
| Redia | 单独验证反代后的重定向、定位播放和进度。直连成功不能证明反代链路正常 |

已有 STRM 的播放仍依赖[播放信息](../src/api/playback/emby_info.rs)、[直链处理](../src/api/media/streaming.rs) 和[进度上报](../src/api/playback/emby_sessions.rs)。外部工具可继续维护本地 STRM。内置云盘账号管理和 STRM 生成已停用，特殊的内部链接仍需按实际片源另行验收。

## 与上游同步

```bash
git fetch upstream main
git log --oneline HEAD..upstream/main
git diff --stat HEAD...upstream/main
```

先检查上游改动，再在独立分支合并和测试。同步后复核 [Compose](../compose.yaml) 的本地镜像标签、CI 工作流和[上游许可证](../LICENSE)。[部署说明](DEPLOYMENT.md)介绍了如何构建本地镜像。

## 提交前检查

不要提交 `.env`、插件配置、媒体链接、数据库、日志或抓包文件。安装 Gitleaks 8.24.3 后，在仓库根目录运行以下命令检查暂存区快照。GitHub 也会在推送和拉取请求时扫描当前版本。

```bash
source scripts/lux-env.sh
./scripts/check-secrets.sh
```
