<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="web/public/logo-white.svg">
    <img src="web/public/logo-black.svg" alt="CUX" width="88">
  </picture>
  <h1>CUX</h1>
  <p>基于 <a href="https://github.com/Qoo-330ml/Lux">Lux</a> 的个人自用精简版媒体服务器</p>
</div>

感谢 Lux 的原作者 [Qoo-330ml](https://github.com/Qoo-330ml) 和所有为 Lux 贡献过代码、文档与测试的朋友。CUX 的媒体库、播放器和 Emby 兼容接口都来自你们的工作。

我平时主要用它管理家里的电影和剧集，在不同设备上接着看。为了让家人打开就能找到想看的片子，我按自己的使用习惯精简了功能，重新整理了首页、手机导航和管理后台。

CUX 由我个人维护，更新跟着自用需求走。想体验完整功能，推荐直接使用 [Lux 原项目](https://github.com/Qoo-330ml/Lux)。

## 和 Lux 相比改了什么

| 场景 | CUX 的做法 |
| --- | --- |
| 找片 | 手机底栏保留首页、媒体库、收藏和设置。搜索只查自己的媒体库。 |
| 播放 | 保留本地媒体和已有 `.strm` 的直放、续播和已有章节。关闭转码设置，播放设备需要支持片源格式。 |
| 管理账号 | 管理员手动创建账号并分配权限，去掉公开注册、邀请、审批和邮箱验证。 |
| 管理片源 | 保留本地 NFO 和图片读取，停用内置云盘管理、资源订阅、求片和转存。 |

后端程序名 `luxd`、配置项前缀 `LUX_` 和 Emby 设备发现名称沿用上游，所以在日志和客户端里仍可能看到 Lux。

[中文简介与集名补全](docs/CUX-LOCAL.md#中文简介与集名补全)默认关闭。管理员可在插件库启用，按计划补全缺失的简介和占位集名。翻译服务可选。

## 本地运行

以下步骤适用于 x86_64 Linux 或 WSL。先安装 Bash、npm、Rust stable（1.94 或更高版本）、C/C++ 编译工具、`pkg-config` 和 `flock`，然后在仓库根目录运行以下命令。

```bash
./scripts/cux-dev.sh setup  # 首次安装依赖并构建
./scripts/cux-dev.sh        # 启动本地开发服务
```

打开 [本地网页](http://127.0.0.1:15173/)，首次使用可选择内置 SQLite，测试连接并保存，然后创建管理员账号、添加媒体库。按 `Ctrl+C` 停止服务，数据保留在 `data/cux-dev/`。

更多开发和测试说明见[本地开发与功能范围](docs/CUX-LOCAL.md)。

## Docker 部署

在仓库根目录用 Docker Buildx 从源码构建 CUX，运行层使用 Debian 12 Distroless，再启动 [Compose](compose.yaml)。默认使用本地镜像 `ch1swill/cux:local`，不推送到镜像仓库。

```bash
docker buildx bake -f docker-bake.hcl --load --set app.tags=ch1swill/cux:local app
docker compose up -d
```

首次启动请在可信网络打开 [初始化页面](http://127.0.0.1:8097/)。已有实例请先核对挂载目录，详见[部署与升级](docs/DEPLOYMENT.md)。

## 许可与版权

版权所有 © 2026 Lux 项目贡献者及其许可人。

CUX 及我对 Lux 所做的修改继续遵循 [Lux 非商业源码公开许可证（LUX-NCSAL 1.0）](LICENSE)。这是源码公开、限非商业使用的许可证，不属于 OSI 认可的开源许可证。

按原协议，除临时审查等豁免情形外，使用前须公开覆盖项目的完整源码，并在项目存续期间持续提供免费下载。源码和发布物须保留原许可证、版权声明和修改说明。商业使用须另行取得版权所有者的书面许可。完整条款以 [LICENSE](LICENSE) 为准。

第三方组件沿用各自的许可证，详见[第三方声明](docs/THIRD-PARTY-NOTICES.md)和[得意黑字体许可证](assets/fonts/SmileySans-LICENSE.txt)。
