# 构建产物与临时文件位置规范

## 1. 适用范围

Rust 增量编译、SQLite 测试库和浏览器缓存可能占用大量空间。开发、测试和基准运行均把产物放在项目目录内，便于检查容量和清理。

## 2. 硬性规则

1. 构建产物只写 `$LUX_ROOT/target`（Rust）和 `$LUX_ROOT/web/dist`、`$LUX_ROOT/web/node_modules`（Web）。
2. 临时目录只写 `$LUX_ROOT/.tmp`，临时文件必须在同一次命令结束时清理。
3. 禁止把 `/tmp`、`/private/tmp`、`/var/tmp`、`/var/folders/...`、`~/Library/Caches`、`~/.cache`
   当作项目工作目录、构建输出目录、基准测试目录或截图目录。
4. 禁止把仓库、仓库副本、`target/`、`node_modules/` 拷到内置盘上编译或对比。
5. 禁止用 `mktemp -d` 默认的 `/tmp` 承载构建；新脚本统一用
   `mktemp -d "${LUX_ROOT}/.tmp/<用途>.XXXXXX"`（现有脚本的 `${TMPDIR:-/tmp}` 在按第 3 节
   导出 `TMPDIR` 后同样落在项目目录）。
6. 任何需要大空间的实验（A/B 构建、release 基准、PostgreSQL 数据目录、播放兼容性样本）都放在
   `$LUX_ROOT/.tmp` 或 `$LUX_ROOT/output` 下，结束即删。
7. 提交前确认 `git status` 干净：`.tmp/`、`target/`、`output/`、`dist/` 已在 `.gitignore` 中，
   规范文档本身不引入被跟踪的产物。

## 3. 标准环境变量

每次打开新 shell（或 CI 步骤）先加载项目自带的环境脚本：

```bash
source scripts/lux-env.sh
```

等价的显式写法：

```bash
export LUX_ROOT="$(git rev-parse --show-toplevel)"
export CARGO_TARGET_DIR="$LUX_ROOT/target"
export TMPDIR="$LUX_ROOT/.tmp"
export TMP="$TMPDIR"
export TEMP="$TMPDIR"
export SQLITE_TMPDIR="$TMPDIR"
export XDG_CACHE_HOME="$LUX_ROOT/.cache"
export PNPM_HOME="$LUX_ROOT/.pnpm"
export PLAYWRIGHT_BROWSERS_PATH="$LUX_ROOT/.playwright-browsers"
mkdir -p "$TMPDIR" "$XDG_CACHE_HOME" "$PNPM_HOME" "$PLAYWRIGHT_BROWSERS_PATH"
```

| 变量 | 作用 | 默认位置的后果 |
| --- | --- | --- |
| `CARGO_TARGET_DIR` | Rust 构建/测试产物 | 默认就是项目 `target/`，显式导出防止被 IDE 或别的 shell 改到别处 |
| `TMPDIR` | 所有遵守 POSIX 的工具的临时目录（cargo 中间文件、测试 fixture、`mktemp`、Chromium 用户目录） | macOS 默认在 `/var/folders/...`，即内置盘 |
| `SQLITE_TMPDIR` | SQLite 排序/日志临时文件 | 未设置时回退 `TMPDIR`，再回退 `/var/tmp` |
| `XDG_CACHE_HOME` | 遵循 XDG 的 CLI 缓存（如部分 Node/Python 工具） | `~/.cache`，内置盘 |
| `PLAYWRIGHT_BROWSERS_PATH` | Playwright 浏览器本体与下载缓存 | `~/Library/Caches/ms-playwright`，内置盘 |
| `PNPM_HOME` / 仓库内 `.pnpm-store` | pnpm 内容寻址存储 | 全局 `~/Library/pnpm`，内置盘 |

macOS 系统默认的 `TMPDIR` 带尾斜杠（`/var/folders/.../T/`）；本项目脚本按目录使用、不带尾斜杠，
两种写法等价，不要为了"保持系统格式"回退到内置盘路径。

### 3.1 路径过长

如果 Unix 套接字等工具报 `path too long`，请缩短项目内临时目录名，保持临时文件在 `$LUX_ROOT/.tmp` 内。

## 4. 目录布局

| 路径 | 内容 | 可删除 |
| --- | --- | --- |
| `target/` | Rust 构建、测试二进制、增量缓存 | 可，`cargo clean` 或 `rm -rf target` |
| `web/node_modules/`、`web/dist/` | Web 依赖与生产构建 | 可，重装/重建即可 |
| `.tmp/` | 临时 fixture、基准工作目录、截图、日志、数据库副本 | 可，`rm -rf .tmp/*` |
| `.cache/` | 工具缓存（XDG） | 可 |
| `.pnpm/` | pnpm 全局 home（`PNPM_HOME`） | 可 |
| `.pnpm-store/` | pnpm 内容存储 | 可，`pnpm store prune` |
| `.playwright-cli/`、`.vite/`、`.tscli/` | 本地工具输出 | 可 |
| `.playwright-browsers/` | Playwright 浏览器二进制 | 可，需要时重新下载 |
| `output/` | 手册、发布打包等本地产物 | 可 |

以上目录均已列入 `.gitignore`，不得提交。

## 5. 各工具的落盘位置

### 5.1 Rust / Cargo

```bash
source scripts/lux-env.sh
cargo build --locked
cargo test --locked --lib <module>
cargo clippy --locked --all-targets --all-features -- -D warnings
```

- 如需独立运行 A/B 对比，目标目录应使用
  `$LUX_ROOT/.tmp/ab-<用途>`，结束删除。
- `cargo test` 的 fixture 通过 `std::env::temp_dir()` 取 `TMPDIR`，加载脚本后自动落在项目内。

### 5.2 pnpm / Vite / Vitest

```bash
pnpm --dir web install --frozen-lockfile
pnpm --dir web test
pnpm --dir web build
```

`node_modules`、Vite 缓存、`web/dist` 都在项目内；pnpm 全局存储通过 `PNPM_HOME` 与仓库内
`.pnpm-store` 固定，不要用 `pnpm store path` 指到内置盘。

### 5.3 Playwright

```bash
export PLAYWRIGHT_BROWSERS_PATH="$LUX_ROOT/.playwright-browsers"
pnpm --dir web exec playwright test
```

截图、trace、报告通过 `--output "$LUX_ROOT/.tmp/playwright"` 或配置项落在项目内。浏览器下载
（约 500 MiB）只在首次需要时发生，迁移旧缓存用
`mv ~/Library/Caches/ms-playwright "$LUX_ROOT/.playwright-browsers"`，然后删掉旧路径。

### 5.4 基准与压测

`docs/PERFORMANCE.md` 里的历史命令大量使用 `/tmp/...`。新记录一律改用
`$LUX_ROOT/.tmp/perf-<日期>-<主题>`；已经存在的历史记录保持原样，不追溯改写，但不得当作新基准
的模板照抄。仓库自带脚本（`scripts/run-performance.sh`、`scripts/probe-smoke.sh`、
`scripts/mount-loss-smoke.sh`、`scripts/disk-write-fault-smoke.sh` 等）走 `${TMPDIR:-/tmp}`，加载
`scripts/lux-env.sh` 后即符合规范；修改这些脚本时顺手把默认值换成 `${LUX_ROOT}/.tmp` 更好。

### 5.5 Docker

Docker Desktop 的构建缓存位于虚拟磁盘，`TMPDIR` 无法改变它。大规模构建前先将磁盘映像移到容量充足的外置盘，或在构建前后清理本项目专用的构建器缓存。不要清理其他项目的缓存。构建上下文和导出镜像应放在项目目录内。

## 6. 验证

在仓库根目录执行，比较构建前后的磁盘余量及系统临时目录占用。

```bash
source scripts/lux-env.sh
echo "$CARGO_TARGET_DIR"
python3 -c 'import tempfile; print(tempfile.gettempdir())'
df -h / "$LUX_ROOT"
du -sh "$TMPDIR"
if [ -d /private/tmp ]; then du -sh /private/tmp; else du -sh /tmp; fi
```

预期构建目录为 `$LUX_ROOT/target`，临时目录为 `$LUX_ROOT/.tmp`。系统临时目录不应出现本次任务的构建产物。

## 7. 清理与故障排查

使用 `du -sh target .tmp .cache web/dist web/node_modules` 定位占用。检查是否还有其他构建或测试在运行，只删除自己创建、已经不再使用的临时目录。

## 8. 与既有文档的关系

- `AGENTS.md`：把本文列为 agent 的强制规则，摘要见"Build output location"一节。
- `docs/LUX-DEVELOPMENT.md` 第 9.1 节：开发命令前置的环境约定。
- `docs/PERFORMANCE.md`：性能记录中的 `/tmp` 命令属于历史证据，新基准按本文执行。
- `scripts/lux-env.sh`：本文第 3 节环境变量的可执行版本，`source` 后即满足全部规则。
