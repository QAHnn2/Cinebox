# Cinebox

> 本地优先的影视资料库管理桌面软件 —— 把散落在硬盘和 NAS 上的电影，整理成一座好看、好用、完全属于自己的私人片库。

Cinebox 使用 **Tauri 2 + React 19 + TypeScript** 构建桌面端，核心服务与媒体处理由 **Rust** 实现，数据存储使用 **SQLite（WAL）**。所有影片文件都只在原位置读取，不会被移动或修改；元数据、封面、收藏与播放进度全部保存在本地数据目录中。

> 本项目为私有仓库，目前处于持续迭代阶段。

## 功能特性

### 媒体库与扫描

- 扫描本地文件夹、移动硬盘及网络路径，自动解析文件名中的片名、年份、分辨率、编码等信息
- 支持读取影片旁边的 NFO 与本地图片（海报、背景图、剧照）
- 自动识别系列与重复影片，提供去重工具与深度重命名
- 大库优化：分页/虚拟列表、增量扫描、后台图片与视频信息处理

### 元数据刮削

- 内置刮削器：**TMDB、IMDb、JavBus、JavDB、Jav321、AVWIKI、FC2**
- 支持单部交互选择与批量/整库自动匹配，可调整优先级、代理、请求间隔与超时
- 支持从 Chrome 读取指定域名的 Cookie，便于需要登录或年龄验证的站点
- **NSFW 开关**（设置 → 内容偏好）：默认关闭，此时成人向刮削器会隐藏且不参与刮削；开启后恢复展示
- 刮削失败时可用视频随机截图生成竖版海报

### 整理与浏览

- 海报墙、详情页、演员页、系列与片单、智能合集、标签、收藏、评分、最近播放
- 搜索与高级筛选（类型、年代、国家/地区、评分、画质、状态等）
- 高光时刻：记录播放时间点与截图，在详情页以卡片展示并支持跳转
- 自定义卡片样式（声明式卡片模板引擎）

### 播放

- 内置播放器（VLC 内核）：支持高光录制、全屏、自动隐藏操作栏
- 支持系统默认播放器、指定外部播放器或每次询问
- 详情页精彩瞬间随机预览

### 网络共享

- 支持 **SMB** 与 **WebDAV**，通过 Windows 原生重定向器挂载为固定盘符
- 支持开机自动挂载、断线重连、保存到 Windows 凭据管理器
- 可直接将远程共享添加为媒体库，并默认关闭本地文件夹监听

### 数据安全

- SQLite 数据库，WAL 模式，版本化迁移
- 启动时每日自动备份，默认保留最近 7 份
- 设置 → 数据与关于可手动一键备份
- 备份文件位于数据目录下的 `backups/`，使用 `VACUUM INTO` 生成一致性快照

### 特色与工具

- **CRT 电台**：老式电视场景随机播放影片，带扫描线、雪花换台效果和环境光
- **3D 艺术**：折叠 DVD 盒、光盘与相册的 3D 浏览
- **BitLocker 自动解锁**工具（密码保存在 Windows 凭据管理器）
- 重复文件清理、批量编辑、撤销操作、任务中心

## 技术架构

```text
apps/
  desktop/                 Tauri 桌面应用
    src/                   React 前端（页面、组件、状态、API）
    src-tauri/             Rust 桌面外壳（窗口、协议、命令桥接）
  devserver/               本地 HTTP 开发服务，便于纯浏览器调试
crates/
  cinebox-core/            应用服务层：统一 RPC、后台任务、播放、网络共享、BitLocker
  cinebox-db/              SQLite 数据访问、迁移、查询、完整搜索
  cinebox-scanner/         目录扫描、文件名解析、NFO 读取
  cinebox-media/           缩略图、BlurHash、主色、封面裁剪
  cinebox-scrape/          刮削中间层与各站点适配器
packages/
  ui/                      设计令牌与基础 UI 组件（含 Storybook）
  card-engine/             声明式卡片模板引擎
tools/
  gen-testdata/            测试媒体库生成器
docs/                      产品、交互、架构、数据模型与路线图文档
```

## 环境要求

| 依赖                | 说明                                                                  |
| ------------------- | --------------------------------------------------------------------- |
| Windows 10/11       | 主要目标平台，需要 WebView2                                           |
| Node.js             | 项目通过 `.npmrc` 的 `use-node-version` 固定 Node 24，由 pnpm 自动管理 |
| pnpm 9              | `corepack enable`                                                     |
| Rust stable         | `rustup`，目标 `x86_64-pc-windows-msvc`                               |
| VS 2022 Build Tools | 需要勾选“使用 C++ 的桌面开发”                                        |
| VLC（可选）         | 64 位 VLC，用于内置播放器                                             |
| ffmpeg（可选）      | 用于读取视频信息、生成截图海报                                        |

## 快速开始

```powershell
# 克隆仓库
git clone https://github.com/QAHnn2/Cinebox.git
cd Cinebox

# 安装依赖（首次会自动下载项目固定的 Node 版本）
pnpm install

# 启动桌面应用（Vite 热更新 + Tauri）
pnpm dev
```

首次启动后，在左侧栏点击 **添加媒体库**，选择存放影片的文件夹即可开始扫描。

### 只调试前端

```powershell
# 终端 1：启动后端开发服务（http://127.0.0.1:7341）
cargo run -p cinebox-devserver

# 终端 2：启动前端（http://localhost:1420）
pnpm dev:web
```

### 打包

```powershell
pnpm build
```

## 常用命令

```powershell
pnpm install                              # 安装依赖
pnpm dev                                  # 启动桌面应用
pnpm dev:web                              # 仅启动前端（需配合 devserver）
pnpm typecheck                            # 全量 TypeScript 类型检查
pnpm lint                                 # Biome 代码检查
pnpm format                               # 格式化代码
cargo test                                # Rust 单元测试
cargo build -p cinebox-desktop            # 编译桌面端 debug 版本
pnpm storybook                            # 组件工作台（http://localhost:6006）
pnpm testdata                             # 生成测试媒体库
pnpm testdata --only bulk --bulk 10000    # 生成性能测试库
```

## 数据目录

数据目录按以下优先级确定：

1. 环境变量 `CINEBOX_DATA_DIR`
2. 用户在「设置 → 数据与关于」中选择的目录
3. 系统默认目录：`%APPDATA%\app.cinebox.desktop`

典型目录结构：

```text
<数据目录>/
  library.db               SQLite 主数据库
  artwork/                 托管的封面、海报、剧照等图片
  cache/                   缩略图与预览缓存
  backups/                 数据库自动/手动备份
  chrome-cookie-extension/ 从 Chrome 读取 Cookie 的扩展文件
```

> 备份只包含数据库；`artwork/`、`cache/` 与原始视频文件不包含在数据库备份中。网络共享密码保存在 Windows 凭据管理器中。

## 测试数据

运行 `pnpm testdata` 会在 `testdata/` 下生成可随时删除重建的测试媒体库，包括经典电影样例、文件名边界用例和批量性能测试库。`testdata/`、`samples/`、截图、数据库、日志等本地数据文件均已在 `.gitignore` 中排除，不会提交到仓库。

## 文档

- [docs/README.md](docs/README.md)：设计文档索引
- [01-产品需求.md](docs/01-产品需求.md)：产品定位与功能清单
- [02-交互与视觉设计.md](docs/02-交互与视觉设计.md)：布局、设计令牌与交互规范
- [03-技术选型与架构.md](docs/03-技术选型与架构.md)：技术栈与整体架构
- [04-数据模型.md](docs/04-数据模型.md)：数据库表结构与查询设计
- [05-路线图与测试数据.md](docs/05-路线图与测试数据.md)：里程碑与测试数据方案

## 说明

- Cinebox 只读取影片文件，不会修改原文件；删除影片前会明确提示影响范围。
- 刮削站点可能因网络、镜像或登录状态变化而失败，可在「设置 → 刮削器」中配置代理、Cookie 与请求间隔。
- 本项目仅用于个人媒体管理；请遵守所在地法律法规及内容来源的服务条款。