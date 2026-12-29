<p align="center">
  <img src="assets/logo.png" alt="nvm-rust logo" width="180">
</p>

# nvm-rust

nvm-rust 是一个用 Rust 编写、高性能且功能丰富的 Node.js 版本管理器 —— [nvm](https://github.com/nvm-sh/nvm) 的 Rust 原生重写。以单一静态二进制交付，亚毫秒级启动，中英双语界面，并具备 15 项 nvm 和 fnm 都没有的独有功能：GPG 签名校验、断点续传、源码编译、离线安装，以及内置 yarn/pnpm/corepack 集成。为现代工作流而生。

## 快速开始

**macOS / Linux：**

```bash
# 1. 安装 nvm-rust
curl -fsSL https://raw.githubusercontent.com/mose-x/nvm-rust/main/install.sh | bash
source ~/.zshrc   # 或 ~/.bashrc

# 2. 安装 Node.js
nvm install 22

# 3. 切换并验证
nvm use 22
node --version

# 4. 卸载（需要确认）
nvm uninstall --all
```

**Windows（PowerShell）：**

```powershell
irm https://raw.githubusercontent.com/mose-x/nvm-rust/main/install.ps1 | iex
nvm install 22
nvm use 22
```

## 特性

- 安装、卸载、切换多个 Node.js 版本
- 支持模糊版本号（`20` → 最新的 `v20.x.x`）
- 内置特殊别名：`node`、`stable`、`unstable`、`lts`、`lts/<代号>`、`system`、`default`
- LTS 代号别名：`lts/argon`、`lts/boron`、`lts/carbon`、`lts/dubnium`、`lts/erbium`、`lts/fermium`、`lts/gallium`、`lts/hydrogen`、`lts/iron`、`lts/jodhpur`
- **io.js 支持** — 安装和管理历史 io.js 版本（`nvm install iojs`）
- 支持 `.nvmrc` 和 `.node-version` 自动切换
- 用户自定义别名
- 镜像源配置（npmmirror、官方、自定义 URL）
- 下载文件 SHA256 校验
- 多架构支持：`x64`、`arm64`（Apple Silicon、ARM Linux）
- 跨平台：Linux、macOS、Windows
- 读取 `NVM_DIR` 环境变量
- Shell 集成：通过 `nvm.sh` 让 `nvm use` 在当前 Shell 立即生效
- 版本间全局 npm 包迁移（`reinstall-packages`）
- 升级指定版本的 npm 到最新（`install-npm`）
- **缓存管理** — `nvm cache dir / list / clear`
- **离线安装** — `nvm install --offline`（仅从缓存安装）
- **源码编译** — `nvm install -s`（从源码包编译安装）
- **复合安装选项** — `--latest-npm` 和 `--reinstall-packages-from=<ver>`
- **LTS 卸载** — `nvm uninstall --lts`
- **自卸载** — `nvm uninstall --self`（仅删 nvm，保留 Node）/ `nvm uninstall --all`（全部删除）
- **pnpm 走 corepack** — `nvm install-pnpm` 通过 corepack 安装（避免 pnpm 10+ @pnpm/exe 报错）
- **国际化** — `nvm language <en|cn>`（英文 / 中文，通过 `locales/*.toml` 可插拔扩展）
- **代理管理** — `nvm proxy on/off`（使用系统代理环境变量）
- **Shell 补全** — `nvm completion <bash|zsh|fish|powershell>`
- **Corepack 支持** — `nvm corepack <enable|disable|status>`
- **递归 .nvmrc 查找** — 自动切换时向上搜索父目录
- **package.json engines.node** — 从 `package.json` 读取 Node.js 版本要求，递归向上搜索至项目根目录
- **多 Shell 支持** — bash、zsh、Fish、PowerShell，带自动切换

## 与 fnm、nvm-sh 的对比

| 功能 | nvm-rust（本项目） | fnm | nvm-sh |
|------|------|------|------|
| **实现语言** | Rust | Rust | Bash |
| **启动开销** | 低（原生二进制） | 低（原生二进制） | 高（shell 解析） |
| **单一二进制无运行时依赖** | ✅ | ✅ | ❌（需 bash） |
| **Linux x86_64 (glibc)** | ✅ | ✅ | ✅（shell） |
| **Linux aarch64 (glibc)** | ✅ | ✅ | ✅（shell） |
| **Linux x86_64 (musl/Alpine 静态)** | ✅ | ✅ | ❌（需 bash+coreutils） |
| **macOS x86_64 / aarch64** | ✅ | ✅ | ✅ |
| **Windows 原生** | ✅ | ✅ | ❌（用 nvm-windows） |
| **bash 集成** | ✅ | ✅ | ✅ |
| **zsh 集成** | ✅ | ✅ | ✅ |
| **fish 集成** | ✅ | ✅ | ✅ |
| **PowerShell 集成** | ✅ | ✅ | ❌ |
| **安装指定版本 `install 20`** | ✅ | ✅ | ✅ |
| **安装 LTS `install --lts`** | ✅ | ✅ | ✅ |
| **安装最新版 `install --latest`** | ✅ | ✅ | ✅ |
| **仅未安装时装 LTS `--lts-newer`** | ✅ | ❌ | ❌ |
| **版本号简写 `20` → 最新 20.x** | ✅ | ✅ | ✅ |
| **`lts/*`、`lts/iron` 代号解析** | ✅ | ✅ | ✅ |
| **从源码编译 `--source`** | ✅ | ❌ | ❌ |
| **离线安装 `--offline`（用缓存）** | ✅ | ❌ | ❌ |
| **io.js 安装** | ✅ | ❌ | ✅ |
| **卸载 `uninstall` / `--lts` / `--latest`** | ✅ | ✅ | ✅（仅指定版本） |
| **清理旧版本 `prune`** | ✅ | ❌ | ✅（v0.42+） |
| **安装并切换 `install --use`** | ✅ | ✅ | ❌ |
| **版本下限 `--min` / `NVM_MIN`** | ✅ | ❌ | ✅（v0.42+） |
| **版本类别 `--only`（alpha/lts/non-lts）** | ✅ | ❌ | ✅（v0.41+） |
| **进度条下载** | ✅（indicatif） | ✅ | ✅（curl/wget） |
| **断点续传** | ✅（HTTP Range + .part） | ❌ | ❌ |
| **镜像源切换 `mirror`** | ✅（taobao/official/自定义） | ❌（靠 env） | ✅（`NVM_NODEJS_ORG_MIRROR`） |
| **本地缓存复用** | ✅ | ✅ | ❌ |
| **缓存 dir/list/clear** | ✅ | ❌ | ❌ |
| **SHA-256 校验** | ✅ | ✅ | ✅ |
| **GPG 签名验证 `SHASUMS256.txt.sig`** | ✅（按需导入公钥） | ❌ | ✅ |
| **跳过验证 `--no-gpg-verify`** | ✅ | — | ❌ |
| **离线自动跳过校验** | ✅ | — | ❌ |
| **装完升级 npm `--latest-npm`** | ✅ | ❌ | ❌ |
| **装完装 yarn `--latest-yarn`** | ✅ | ❌ | ❌ |
| **装完装 pnpm `--latest-pnpm`** | ✅ | ❌ | ❌ |
| **独立命令 `install-npm/yarn/pnpm`** | ✅ | ❌ | ❌ |
| **全局包迁移 `reinstall-packages`** | ✅ | ❌ | ✅ |
| **跨版本迁移 `migrate`（从 nvm-sh/nvm-windows）** | ✅ | ❌ | ❌ |
| **corepack 启用/禁用/状态** | ✅ | ❌ | ❌ |
| **`use <ver>` 切换** | ✅ | ✅ | ✅ |
| **`use` 读 `.nvmrc`/`.node-version`/`package.json#engines`** | ✅ | ✅（`.nvmrc`/`.node-version`） | ✅（`.nvmrc`） |
| **`use --install-if-missing`** | ✅ | ✅ | ✅（`nvm install` 自动） |
| **`use --save` 持久化为默认** | ✅ | ❌ | ✅（`nvm alias default`） |
| **`use --use-on-cd` 装 cd 钩子** | ✅ | ❌（靠 shell 集成） | ❌ |
| **`run <ver> <script>`** | ✅ | ❌ | ✅ |
| **`exec <ver> <cmd>`** | ✅ | ❌ | ✅ |
| **`which [ver]`** | ✅ | ✅ | ✅ |
| **`current` 当前版本** | ✅ | ✅ | ✅ |
| **`deactivate` 还原 PATH** | ✅ | ❌ | ✅ |
| **`unload` 移除 shell 配置** | ✅ | ❌ | ✅ |
| **`alias <name> <ver>`** | ✅ | ✅（`default`/别名） | ✅ |
| **`unalias`** | ✅ | ✅ | ✅ |
| **内置 `node`/`stable`/`unstable`** | ✅ | ❌ | ✅ |
| **内置 `lts`/`lts/<codename>`** | ✅ | ✅ | ✅ |
| **内置 `system`/`default`** | ✅ | ✅ | ✅ |
| **`auto` 按 `.nvmrc` 自动切换** | ✅ | ✅（`--use-on-cd`） | ✅（shell 函数） |
| **`auto --silent` 静默** | ✅ | ❌ | ❌ |
| **`remote`/`ls-remote` 列远程版本** | ✅ | ✅ | ✅ |
| **`--lts` 仅 LTS** | ✅ | ✅ | ✅ |
| **`--lts-old` 仅 LTS ≤18** | ✅ | ❌ | ❌ |
| **`--filter <pattern>` 过滤** | ✅ | ❌ | ❌ |
| **`--sort desc/asc`** | ✅ | ❌ | ✅（默认降序） |
| **`--page <n>` 分页** | ✅ | ❌ | ❌ |
| **美观表格输出（边框/对齐/CJK 宽度）** | ✅ | ❌ | ❌ |
| **`proxy on/off/status` 命令** | ✅ | ❌ | ❌ |
| **自动检测系统代理** | ✅ | ❌ | ❌ |
| **连通性测试（google/baidu）** | ✅ | ❌ | ❌ |
| **自定义 HTTP client** | ✅（reqwest） | ✅ | ❌（curl/wget） |
| **中英文双语 `language en/cn`** | ✅（可插拔，放 `locales/*.toml` 即扩展） | ❌ | ❌ |
| **彩色输出** | ✅（colored） | ✅ | ❌ |
| **i18n 帮助文本** | ✅ | ❌ | ❌ |
| **Shell 补全生成 `completion`** | ✅（bash/zsh/fish/powershell） | ✅ | ❌ |
| **统一 `dir` 路径展示** | ✅ | ❌ | ✅（`NVM_DIR`） |
| **GitHub Actions 多平台自动构建** | ✅（6 target） | ✅ | ❌（手动/脚本） |
| **Release 自动生成 + sha256sums** | ✅ | ✅ | ❌ |
| **Homebrew formula** | ✅ | ✅ | ❌（tap 安装脚本） |
| **并发安全** | ✅ | ✅ | ⚠️（shell 依赖） |
| **大版本列表渲染速度** | 快 | 快 | 慢 |
| **nvm-sh 生态成熟度** | — | — | ✅（社区最广、文档最多） |

## 安装

### 一键安装（macOS / Linux）

```bash
curl -fsSL https://raw.githubusercontent.com/mose-x/nvm-rust/main/install.sh | bash
```

**国内镜像加速（脚本本体也走镜像）：**

```bash
curl -fsSL https://ghproxy.com/https://raw.githubusercontent.com/mose-x/nvm-rust/main/install.sh | GITHUB_MIRROR=ghproxy bash
```

### Windows（PowerShell）

```powershell
irm https://raw.githubusercontent.com/mose-x/nvm-rust/main/install.ps1 | iex
```

**国内镜像加速（脚本本体也走镜像）：**

```powershell
$env:GITHUB_MIRROR = 'ghproxy'
irm https://ghproxy.com/https://raw.githubusercontent.com/mose-x/nvm-rust/main/install.ps1 | iex
```

### Homebrew（macOS / Linux）

```bash
brew trust mose-x/tap
brew tap mose-x/tap
brew install mose-x/tap/nvm-rust
```

安装的是最新 release 的预编译二进制。formula 放在
[mose-x/homebrew-tap](https://github.com/mose-x/homebrew-tap)，那边的定时任务每天
按已发布的 release 资源重写版本号并重算全部 `sha256`，不会像放在本仓库里的副本那样
慢慢落后于 release。

Homebrew 7 对第三方 tap 设有信任门槛，所以 `brew trust mose-x/tap` 要放在最前面。
它是幂等的，而且不要求 tap 已经存在，因此这个顺序在从没见过该 tap 的机器上同样成立。
tap 未信任时，短名（`brew install nvm-rust`）会被直接拒绝；上面的全限定名则宽松一些：
当前的 Homebrew 7（7.0.21 实测）会当场信任该 formula —— 打印
`Trusted formula mose-x/tap/nvm-rust` 后继续安装，交互终端下会先询问确认。不过事先
信任整个 tap 还能顺带覆盖短名、cask 和升级，所以仍推荐把它作为第一步。信任可以用
`brew untrust mose-x/tap` 撤销。

信任状态按用户记录在 `~/.homebrew/trust.json`（设置了 `$XDG_CONFIG_HOME` 时是
`$XDG_CONFIG_HOME/homebrew/trust.json`），不在 tap 目录里，所以 `brew untap`/`brew tap`
和 `brew update` 都不会清掉它 —— 但重装 Homebrew、换机器或换用户账号都要再执行一次。
`brew trust` 命令本身需要 Homebrew 5.1.15 及以上；更老的版本既不强制信任也没有这个
命令。执行之前 `brew tap-info mose-x/tap` 会显示 `Untrusted`，这是预期且无害的。请用
它而不是 `HOMEBREW_NO_REQUIRE_TAP_TRUST` —— 后者已被上游标记为废弃并将移除。

### 从源码编译

```bash
git clone https://github.com/mose-x/nvm-rust.git
cd nvm-rust
cargo build --release
sudo cp target/release/nvm /usr/local/bin/
```

### 手动下载

从 [Releases 页面](https://github.com/mose-x/nvm-rust/releases) 下载最新的二进制文件并加入 PATH。

下载包的分步安装说明（解压、离线执行 `./install.sh`、Gatekeeper、升级、卸载）：
见 [INSTALL.ZH_CN.md](INSTALL.ZH_CN.md)。

支持的平台（资源命名：`nvm-<version>-<os>-<arch>.<ext>`）：
- Linux: `linux-x64`, `linux-arm64`, `linux-musl-x64`（Alpine）
- macOS: `macos-x64`（Intel）, `macos-arm64`（Apple Silicon）
- Windows: `windows-x64`, `windows-arm64`

> **macOS 注意**：发布产物未做代码签名与公证，浏览器下载会被打上
> `com.apple.quarantine` 扩展属性，Gatekeeper 会拦截首次运行。解压后执行一次即可：
>
> ```bash
> xattr -dr com.apple.quarantine /path/to/nvm
> ```
>
> 一键安装（`curl | bash`）与解压后运行 `./install.sh` 都会自动清除该属性；
> `nvm install` 下载的 Node.js 走普通 HTTPS，不会带上该属性，已安装的 Node 版本不受影响。

### 安装选项

| 场景 | 命令 |
|------|------|
| 指定版本（跳过 API 查询） | `curl -fsSL ... \| NVM_VERSION=v2.1.2 bash` |
| 代理环境 | `export https_proxy=http://127.0.0.1:7890` 后执行 |
| 中国镜像加速下载 | `curl -fsSL ... \| GITHUB_MIRROR=ghproxy bash` |
| 离线安装（从 Release 归档） | 下载、解压、运行 `./install.sh` |

### 安装排错

| 错误 | 原因 | 解决方案 |
|------|------|---------|
| `Failed to get latest version` | GitHub API 限频（60次/小时） | `NVM_VERSION=v2.1.2 ... \| bash` |
| 下载慢/超时 | 到 GitHub 网络慢 | `GITHUB_MIRROR=ghproxy` 或 `export https_proxy=...` |
| `curl: command not found` | 未安装 curl | 用 `wget` 或 `brew install curl` |
| 一键安装退出码 0 但没装上 | `curl … \| bash` 中 curl 失败（如 ghproxy.com TLS 抖动）时 bash 读到空输入也退出 0 | 先单独验证 curl：`curl -fsSL <url> -o install.sh && bash install.sh`；镜像不稳时去掉 `GITHUB_MIRROR` 重试 |
| macOS 提示「无法打开，因为它来自身份不明的开发者」 | 浏览器下载带 `com.apple.quarantine`，且发布产物未签名 | `xattr -dr com.apple.quarantine $(command -v nvm)`，或改用 `curl -fsSL ... \| bash` 重装 |

## Shell 集成

安装后，根据你的 Shell 选择对应的脚本：

### Bash / Zsh

```bash
source ~/.nvm.rust/shell/nvm.sh
```

### Fish Shell

```fish
source ~/.nvm.rust/shell/nvm.fish
```

或添加到 `~/.config/fish/config.fish`:

```fish
set -gx PATH ~/.nvm.rust/bin $PATH
source ~/.nvm.rust/shell/nvm.fish
```

### PowerShell

添加到 PowerShell 配置文件 (`$PROFILE`):

```powershell
Import-Module "$env:USERPROFILE\.nvm.rust\shell\nvm.psm1"
```

### 自动切换

当存在 `.nvmrc` 文件时，nvm-rust 会在进入该目录时自动切换到指定的 Node.js 版本。

## 基础用法

```bash
nvm install 20        # 安装 Node.js 20
nvm use 20           # 切换到 Node.js 20
nvm ls               # 列出已安装版本
nvm ls --lts         # 列出 LTS 版本
nvm auto             # 根据 .nvmrc 自动切换
```

### Shell 集成（可选）

```bash
source /path/to/nvm.sh
```

这样 `nvm use` 会立即修改当前 Shell 的 `PATH`，并通过 `cd` hook 在进入目录时根据 `.nvmrc` / `.node-version` 自动切换版本。

## 使用

### 安装 Node.js 版本

```bash
nvm install 20                    # 最新的 v20.x.x
nvm install 20.11.0               # 精确版本
nvm install v18.19.0              # 带 v 前缀
nvm install --lts                 # 最新的 LTS
nvm install --latest              # 最新的发布版
nvm install lts/iron              # 指定 LTS 系列
nvm install node                  # 别名，等同于 "latest"
nvm install stable
nvm install unstable
```

### 使用已安装的版本

```bash
nvm use 20
nvm use v18.19.0
nvm use lts/iron
nvm use lts                       # 任意已安装的 LTS
nvm use system                    # 切换到系统自带的 node
```

如果已 source `nvm.sh`，当前 Shell 立即生效。

### 列出版本

```bash
nvm list            # 本地
nvm ls              # 本地（同 list）
nvm remote          # 远程可下载版本
nvm remote --lts    # 只显示 LTS
nvm current         # 当前使用版本
```

### 卸载

```bash
nvm uninstall 18           # 卸载指定版本
nvm remove 18              # uninstall 的别名
nvm uninstall --lts        # 卸载最新 LTS 版本
nvm uninstall --latest     # 卸载最新已安装版本
nvm uninstall --self       # 仅卸载 nvm（保留 Node 版本和配置）
nvm uninstall --all        # 卸载 nvm + 所有 Node 版本 + 配置
nvm uninstall --all --yes  # 跳过确认（脚本 / CI）
```

`--self` 和 `--all` 需要确认（y/N），除非加 `--yes`。

### 清理旧版本（prune）

```bash
nvm prune                  # 每条主版本线只保留最新
nvm prune --minor          # 改为每条次版本线保留最新
nvm prune --dry-run        # 预览将移除哪些版本
nvm prune --force          # 跳过确认提示
```

当前激活的版本、以及任何别名（含 `default`）指向的版本都不会被移除。
预发布版本只有在其正式版也已安装时才会被清理；alpha 版本跳过。
装有全局 npm 包的版本在删除前会给出警告。

通过安装脚本卸载：

```bash
./install.sh --uninstall           # 同 --all
./install.sh --uninstall --self    # 同 --self
```

### NVM 目录

```bash
nvm dir              # 显示 NVM 安装路径和 .nvm.rust 路径
```

### 别名

```bash
nvm alias work 18           # 创建别名
nvm alias work              # 查看别名
nvm alias                   # 列出所有别名
nvm unalias work            # 删除别名
```

### 镜像源

```bash
nvm mirror                       # 查看当前
nvm mirror taobao                # 使用 npmmirror
nvm mirror official              # 切回 nodejs.org
nvm mirror https://example.com   # 自定义 URL
```

### 项目版本文件

在项目中创建 `.nvmrc` 或 `.node-version`：

```
20.11.0
```

然后执行 `nvm auto`（或在已 source `nvm.sh` 时 `cd` 进项目目录）会自动切换到对应版本。

### 使用指定版本运行

```bash
nvm run 20 app.js
nvm exec 20 npm install
```

### 迁移全局包

```bash
nvm use 20
nvm reinstall-packages 18         # 把 18 的全局包安装到 20
```

### 升级 npm

```bash
nvm install-npm            # 升级当前版本的 npm
nvm install-npm 20
```

### 升级 nvm 自身

`nvm upgrade` 直接从 GitHub Release 拉取最新版本，原地替换 nvm 二进制。
无需重新执行 `install.sh` —— 新二进制会替换旧二进制（默认路径
`~/.nvm.rust/bin/nvm`），上一个版本会备份为 `nvm.bak`，出问题可一键回滚。

```bash
nvm upgrade                # 下载并安装最新发布版本
nvm upgrade --check        # 仅检查是否有新版本，不实际升级
nvm upgrade --force        # 即使已是最新也强制重装
nvm upgrade --rollback     # 从 nvm.bak 恢复上一个二进制
```

每次下载都会用发布附带的 `sha256sums.txt` 校验 SHA256，校验失败会
在动你二进制之前中止升级。

**国内镜像。** 如果 `github.com` 慢或无法访问，从 Gitee 或任意 GitHub
文件镜像下载：

```bash
nvm upgrade --from-gitee                          # 走 Gitee 镜像（API + 下载）
nvm upgrade --from-mirror https://ghproxy.com/   # 给 GitHub 下载 URL 加前缀
```

`--from-gitee` 会同时把发布信息 API 和资源下载都切到 `gitee.com`
。`--from-mirror` 只重写下载
URL；版本检查仍然直接打 `api.github.com`，所以适用于任意 raw 文件镜像。

**API 限频。** GitHub 未鉴权 API 限制为每 IP 每小时 60 次。如果碰到
限频，导出 `GITHUB_TOKEN`，`nvm upgrade` 会作为 bearer token 发送
（提升到 5000/小时）：

```bash
export GITHUB_TOKEN=ghp_xxx
nvm upgrade
```

**升级之后。** 重启 shell（或新开一个）以使用新二进制。当前 shell
在重启前仍会使用内存中的旧二进制。

### io.js

像管理 Node.js 一样安装和管理历史 io.js 版本：

```bash
nvm install iojs                  # 安装最新 io.js
nvm install iojs-3.3.1            # 指定版本
nvm install io.js-v2.5.0          # 带点前缀
nvm use iojs-v3.3.1               # 切换到 io.js
nvm ls                            # io.js 显示为 "io.js" 类型标签
```

### 缓存管理

下载的安装包会自动缓存。

```bash
nvm cache dir                     # 显示缓存目录
nvm cache list                    # 列出缓存文件及大小
nvm cache clear                   # 清理所有缓存文件
```

### 离线安装

不联网，仅从缓存安装：

```bash
nvm install 20 --offline          # 仅使用缓存包
```

如果版本不在缓存中，会报错并给出提示。

### 源码编译

从源码编译安装（适用于没有预编译包的 ARM 等平台）：

```bash
nvm install 20 -s                 # 从源码编译
nvm install 20 --source
```

需要 Python 3、C++ 编译器（GCC/Clang）和 `make`。

### 复合安装操作

安装后立即升级 npm 或迁移包：

```bash
nvm install 22 --latest-npm       # 安装后升级 npm
nvm install 22 --reinstall-packages-from=20  # 从 20 迁移全局包
nvm install 22 --latest-npm --reinstall-packages-from=20  # 同时执行
```

### 语言 / 国际化（i18n）

切换显示语言。nvm-rust 内置英文和中文，并支持**零源码改动**添加新语言。

```bash
nvm language                      # 显示当前语言
nvm language cn                   # 切换到中文
nvm lang en                       # 切换到英文（别名）
nvm language zh                   # 中文别名
nvm lang en-us                    # 英文别名
```

设置会持久化到 `~/.nvm.rust/config.json`。

#### 添加新语言（约定优于配置）

往 `locales/` 目录里放一个 `xx.toml` 文件然后重新编译即可，**就这样**。
`build.rs` 会在编译期扫描 `locales/*.toml` 并自动注册新语言。不需要改
`i18n.rs`、`Cargo.toml` 或 `build.rs`。

1. **创建 locale 文件。** 把 `locales/en.toml` 复制为 `locales/xx.toml`
   （`xx` 是语言代码，比如 `jp`、`ca`、`de`），然后把所有 value 翻译过去。
   键集合必须和 `en.toml` 完全一致 —— `cargo test` 会强制检查。

2. **在文件末尾加 `[_meta]` 表**（可选但强烈建议）：

   ```toml
   [_meta]
   display_name = "日本語"            # 在 `nvm language` 列表里显示的名字
   aliases      = ["ja", "jpn"]       # `nvm language <别名>` 也能识别
   ```

   - `display_name` —— `nvm language` 输出里显示的人类可读名称
   - `aliases` —— 能解析到该语言的替代代码/名称

   如果不加 `_meta`，`display_name` 默认就是文件名 stem，也不会注册任何别名。

3. **重新编译** —— `cargo build`。新语言立即可用：

   ```
   $ nvm language
     ▶ Current language: English
     → Usage: nvm language <en|cn|jp>

   $ nvm language jp
     ✓ Language set to: 日本語
   ```

#### 兜底行为

- 非英文 locale 里缺失的键会先 fallback 到英文值，再 fallback 到原始键名 ——
  所以部分翻译的 locale 永远不会显示乱码或残缺字符串。
- `en.toml` 是强制 baseline；缺了它 `build.rs` 会直接编译失败。
- 某个 locale 的 TOML 格式错误时，运行时会打印警告并跳过该语言，而不是
  让整个二进制崩溃。

#### 实现原理

- `build.rs` 在编译期解析每个 `locales/*.toml`，提取 `[_meta]` 表，生成
  `OUT_DIR/locales_generated.rs`，内含四个 `&'static` 数组：
  `LANG_CODES`、`LANG_DISPLAY_NAMES`、`LANG_ALIASES`、`LANG_STRINGS`
  （后者通过 `include_str!` 把每个 TOML 嵌进二进制）。
- `src/i18n.rs` 用 `include!` 引入这个生成文件，对外暴露 `Lang`、
  `from_str`、`T`、`format_t`、`available_lang_codes`。
- locale 文件在首次使用时解析成 `HashMap<String, String>`（lazy_static）；
  `[_meta]` 表会被过滤掉，绝不会作为可翻译字符串出现。

### 代理

管理代理设置（使用系统代理环境变量如 `HTTPS_PROXY`、`HTTP_PROXY`）：

```bash
nvm proxy                         # 显示代理状态
nvm proxy on                      # 启用代理（测试连通性）
nvm proxy off                     # 禁用代理
```

执行 `nvm proxy on` 时，会测试 baidu.com 和 google.com 的连通性并显示结果。

### Shell 补全

生成 Shell 补全脚本，提升 CLI 使用体验：

```bash
nvm completion bash        # 生成 bash 补全
nvm completion zsh        # 生成 zsh 补全
nvm completion fish       # 生成 fish 补全
nvm completion powershell  # 生成 PowerShell 补全
```

### Corepack

为指定版本启用或禁用 Corepack（支持 pnpm, yarn）：

```bash
nvm corepack status           # 显示 corepack 状态
nvm corepack enable           # 为当前版本启用
nvm corepack enable 20        # 为指定版本启用
nvm corepack disable          # 禁用当前版本
```

### 自动切换与 package.json

`nvm auto` 命令现在支持从 `package.json` 读取 Node.js 版本：

```json
{
  "engines": {
    "node": ">=18"
  }
}
```

如果存在 `package.json` 且包含 `engines.node`，`nvm auto` 会使用该版本。

同时支持递归查找 `.nvmrc`、`.node-version` 和 `package.json`——从当前目录向上搜索到根目录。若某一层 `package.json` 不含 `engines.node`，查找不会终止，子包仍能命中项目根目录的版本约束。

## 配置

| 变量       | 默认值              | 说明              |
|----------|------------------|-----------------|
| `NVM_DIR` | `~/.nvm.rust`     | nvm 存放版本的目录      |

`NVM_DIR` 下的配置文件：

- `config.json` — 镜像源、默认版本
- `alias.json`  — 用户自定义别名
- `current`     — 当前激活的版本

## 命令参考

| 命令 | 说明 |
|------|------|
| `nvm install [ver] [--lts] [--latest]` | 安装 Node.js 版本 |
| `nvm install [ver] --offline` | 仅从缓存安装 |
| `nvm install [ver] -s / --source` | 从源码编译安装 |
| `nvm install [ver] --latest-npm` | 安装后升级 npm 到最新 |
| `nvm install [ver] --reinstall-packages-from=<ver>` | 安装后迁移全局包 |
| `nvm install [ver] --use` | 安装完成后自动切换到该版本 |
| `nvm install [ver] --min=<ver>` | 拒绝低于最小值的版本（环境变量 `NVM_MIN`） |
| `nvm uninstall <ver>` | 卸载已安装的版本 |
| `nvm uninstall --lts` | 卸载最新 LTS 版本 |
| `nvm uninstall --latest` | 卸载最新已安装版本 |
| `nvm uninstall --self` | 仅卸载 nvm（保留 Node 版本和配置） |
| `nvm uninstall --all` | 卸载 nvm + 所有 Node 版本 + 配置 |
| `nvm uninstall --yes` / `-y` | 跳过确认提示 |
| `nvm remove <ver>` | uninstall 的别名 |
| `nvm prune [--dry-run] [--force] [--minor]` | 清理旧版本，每条线保留最新 |
| `nvm dir` | 显示 NVM 安装路径和 .nvm.rust 路径 |
| `nvm use <ver>` | 切换到指定版本 |
| `nvm use <ver> --install-if-missing` | 切换，未安装时自动安装 |
| `nvm list` / `ls` | 列出本地版本 |
| `nvm remote` / `ls-remote` [--lts] | 列出远程版本 |
| `nvm remote --filter <pattern>` | 过滤远程版本 |
| `nvm remote --only <cats>` | 类别：alpha,lts,non-lts（默认除 alpha 外全部） |
| `nvm remote --min <ver>` | 隐藏低于最小值的版本 |
| `nvm remote --sort asc\|desc` | 排序方式（默认：倒序） |
| `nvm current` | 显示当前版本 |
| `nvm which [ver]` | 显示可执行文件路径 |
| `nvm run <ver> [args...]` | 用指定版本运行脚本 |
| `nvm exec <ver> <cmd...>` | 用指定版本执行命令 |
| `nvm alias [name] [ver]` | 管理别名 |
| `nvm unalias <name>` | 删除别名 |
| `nvm mirror [url]` | 管理下载镜像源 |
| `nvm cache dir` | 显示缓存目录 |
| `nvm cache list` | 列出缓存文件 |
| `nvm cache clear` | 清理缓存文件 |
| `nvm language / lang [en\|cn\|...]` | 显示或设置显示语言（通过 `locales/*.toml` 可插拔） |
| `nvm proxy [on\|off]` | 管理代理设置 |
| `nvm completion <shell>` | 生成 Shell 补全脚本 |
| `nvm corepack <enable\|disable\|status>` | Corepack 管理 |
| `nvm auto` | 根据 .nvmrc/.node-version/package.json 自动切换 |
| `nvm deactivate` | 恢复 PATH（撤销 `nvm use`） |
| `nvm unload` | 从 Shell 配置中移除 nvm |
| `nvm install-npm [ver]` | 升级 npm 到最新 |
| `nvm reinstall-packages <ver>` | 迁移全局包 |
| `nvm upgrade [--check\|--force\|--rollback]` | 从 GitHub Release 自更新 nvm |
| `nvm update` | `nvm upgrade` 的别名 |
| `nvm upgrade --from-gitee` | 走 Gitee 镜像自更新 |
| `nvm upgrade --from-mirror <url>` | 走自定义 GitHub 文件镜像自更新 |
| `nvm version` | 显示当前 node/npm |
| `nvm version-remote` | 显示最近的远程版本 |
| `nvm -v` / `nvm -V` / `nvm --version` | 显示 nvm 版本 |

## 支持的平台

- Linux x64 / arm64（glibc）、x64 musl（Alpine）
- macOS x64（Intel） / arm64（Apple Silicon）
- Windows x64 / arm64

## 许可证

MIT
