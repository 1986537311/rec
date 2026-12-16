# 旧交接稿（已过时，请以仓库根目录 AGENTS.md 为准）

> 本文件为早期 v0.6.1 基线阶段的手写记录，设备/构建/功能信息已经过时。最新状态、CI、最终提交 `6b1a755`、功能清单和上游合并方法见 `AGENTS.md`。

---

# rec 项目交接文档

最后更新：2026-12-15（Asia/Shanghai）
仓库位置：`E:\rec`（原 `D:\DeepSeek-Work\rec`，已同步复制）

---

## 1. 仓库与远端

| 项 | 值 |
|---|---|
| 我们的仓库 | https://github.com/DBRGS09/rec （private） |
| 当前 main | `68ba35c`（test(ui): fit the home page's taller rows on the snug screen） |
| 上游 fork 源 | https://github.com/asoluya/rec （remote `upstream`） |
| 只读镜像 | https://github.com/DBRGS09/skyward （kirklin/skyward 镜像，**不要在这里改**；remote `skyward` 指向本地对比仓） |
| 基线版本 | Cargo workspace version 0.6.1 |
| 许可证 | 上游为 AGPL-3.0-or-later（rec 沿用上游 LICENSE） |

注意：`DBRGS09/skyward` 是纯镜像（v0.6.1 上游 99785c2），所有开发只在 **rec** 上做。

## 2. CI 与构建

- workflow：`.github/workflows/build.yml`（push 触发 + workflow_dispatch）
- 设备清单（唯一来源，workflow 顶部 env）：
  `DEVICES: myron nezha pudding pandora popsicle byron songyuan`
- 规则：
  - 不填 `device` 输入 → 构建全部 7 台
  - `device=<代号>` → 只构建那一台
  - recovery 矩阵 `max-parallel: 3`，`fail-fast: false`
  - 每个设备下载自己的 stock OTA 包（`skyward-pack stock`，按需 range 读），校验 recovery SHA-256 后打包
  - artifact 命名：`skyward-<sha7>-<device>-<stockversion>.zip`（zip 内含 100MiB 的 .img）
  - tag `v$version` 会触发 release job（需版本号 = tag 才能过校验）
- 最近一次绿灯：**run #12 @ 68ba35c**（clippy host、cargo test、clippy android、7 台 recovery 全 success）
- 构建产物 artifact 保留 7 天；本地已下载的批次见 §5

## 3. 当前 7 台设备基线（devices/*.toml [stock]）

| 代号 | 机型 | 版本 | recovery SHA-256 |
|---|---|---|---|
| myron | REDMI K90 Pro Max | OS4.0.8.0.XPMCNXM | 71ca8991…65017（早期）→ 现 toml 用 4.0.8 对应值，实测可启动 |
| nezha | Xiaomi 17 Ultra | OS4.0.9.0.XPACNXM | 6a9a7c01c9d159e446d8e5f720aed822bc62c046c032a09a1ff7d3c6b93c0226 |
| pudding | Xiaomi 17 | OS4.0.8.0.XPCCNXM | 1eb366304dffbff2fe15beba0cbff7e0e9c9ef84e4acd855da2c652a44dd4643 |
| pandora | Xiaomi 17 Pro | OS4.0.10.0.XBLCNXM | ac93e4ffa3f06b97e72e78aa6c6dba039854e5ca6769f2bbd51007d3ef8b7ef6 |
| popsicle | Xiaomi 17 Pro Max | OS4.0.10.0.XPBCNXM | c02015cb9e45e0b17de3c70ff7c5040c8d6d3769845bc2ca3643fe5bb0583560 |
| byron | Xiaomi 17 Max | OS4.0.5.0.XAFCNXM | 3b04950176dc460d0f24f99bbe9dbba497f28b14002e99b95b427842e61bd3ae（来自 Yamada0001/skyward-17MaxOS4 的实测分支） |
| songyuan | REDMI K100 Pro Max | OS4.0.9.0.XGNCNXM | e3afbd5b61590bcab7c95e2d8745bd157ae134004e7f0f82685712226600208f |

- myron 已真机刷机验证过 4.0.8 基线在 4.0.27.0 系统上可用（解密/触控正常）
- byron 由第三方分支作者实测过 OS4.0.5.0「正常开机」
- 其余 5 台：CI 构建/结构校验通过，**待真机反馈**
- 基线来源索引：XiaomiFirmwareUpdater miui-updates-tracker 的 `data/latest.yml`（local: D:\DeepSeek-Work\tmp\latest.yml）
- 包 URL 使用 `bkt-sgp-miui-ota-update-alisgp.oss-ap-southeast-1.aliyuncs.com`（original toml 风格）或 cdnorg 均可

## 4. 已合入的功能（相对上游 v0.6.1 / 相对 7509708）

1. **install 日志自动跟随滚动**（merge 8736b1d / 9f4bad7）
   - `app::state.follow_end`：脚本打印时贴底；手指拖动后按是否停在底部决定是否继续跟随
2. **Root 入口搬到主页**（4842f9c）
   - 主页「系统」区顺序：清除数据 → **Root** → 高级 → 设置 → 重启
   - 高级页不再有 Root 行（`pages.rs` advanced() 已删）
3. **WiFi auto_connect 开关 + 忘记全部网络**（9006619 + 测试修复 042043e）
   - `skyward-net/src/saved.rs`：`Saved.auto_connect`（JSON 缺省 true 兼容旧文件）、`pick()` 过滤、`set_auto_connect()`、`clear()
   - UI：已保存网络详情页多一行「自动连接」开关（`Action::ToggleAutoConnect`）
   - WLAN 页底部多一行红字「忘记全部已保存的网络」（`Action::ForgetAllNetworks`，逐条发 `Effect::ForgetWlan`）
   - 15 份 locale 增加 `auto_connect` / `forget_all`
4. 测试修复：
   - `saved.rs` JSON 期望加 auto_connect 字段
   - `testing.rs` 测试常量 `SNUG` 3000 → 3200（主页多 Root 行后放不下）

## 5. 本地产物与备份

| 内容 | 路径 |
|---|---|
| 7 台成品包（基线 7509708，不含 Root/WiFi 改动） | `D:\DeepSeek-Work\out\seven\`（zip+img+verify.json） |
| 单台 myron 早期修好的包（9f4bad7） | `D:\DeepSeek-Work\out\follow-fix\` |
| myron 整机分区备份（刷机前） | `D:\DeepSeek-Work\backup\myron-20261215\`（boot/init_boot/recovery/vbmeta/dtbo × a/b） |
| 4.0.8 myron 官改包及其原厂 recovery | `D:\DeepSeek-Work\skyward-myron\`、第 5 节 |
| 官方 4.0.8/4.0.4 Skyward 包 | `D:\DeepSeek-Work\skyward-myron\skyward-v0.6.1-myron-OS4.0.4.0.XPMCNXM.zip` |
| 设备上的日志（用户导出） | `E:\1\logs\20261215-020146`、`E:\1\logs\20261215-022941` |
| 用户电脑上 K90PM 官改系统解包目录 | `D:\261208_K90PM_OS4.0.27.0ISOT_b0a6`（含 flashtool/adb.exe/fastboot.exe/recovery.img/super.img.zst） |

未下载：68ba35c 这一版 7 个 artifact 只在 GitHub Actions（`skyward-68ba35c-*-`），7 天后过期，需要时重新下载或重跑 CI。

## 6. 未完成的三项（按优先级）

### A. 离线小工具页（秒表 / 倒计时）— 最小，先做
参考源：`skyward-1609` fork 的 `crates/skyward-ui/src/offline_tools.rs`（143 行，纯状态机；注意它那边**没接线**，仅作素材）
接入点：
- `app/mod.rs`：`Screen` 枚举加 `Tools`
- `app/split.rs`：`sidebar_section()` match 加 `Screen::Tools => Some(Screen::Home)`（穷尽 match）
- `pages.rs`：`render()` match 加 `Screen::Tools => tools(cx)`；编写 `pub fn tools(cx)`；主页 tools 区加入口
- `app/state.rs`：计时状态字段
- `app/mod.rs`：`tick(now: u64)` 里刷新 now 缓存并置 dirty；`deadline(&self, now: u64)` 里运行中计时返回 `Some(now + 1000)`
- `locales/*.toml` ×15（en 为 REFERENCE，其余必须有同 key 同占位符）

### B. 壁纸
- 需要新增 JPEG 解码依赖（rec Cargo 里目前没有 jpeg_decoder）；CI 用 `--locked` → 必须同步 `Cargo.lock`（可用本地 cargo 更新）
- /metadata/skyward/wallpaper.png 存储；从 /sdcard/Skyward/wallpaper 读源图；主题背景绘制接入
- 参考：`skyward-1609` 的 `skyward-ui/src/wallpaper.rs`（346 行）+ `skyward/src/wallpaper_store.rs`

### C. 个人备份到 USB
- 参考：`skyward-1609` 的 `skyward-files/src/personal_backup.rs` + `skyward/src/personal_backup_*.rs` + `file_backup.rs`
- 需文件管理器多选 + USB 挂载检测 + 复制/只读切换 + UI 确认
- 只能真机验；工作量大（~500 行）

## 7. 参考的第三方分支

- `https://github.com/Yamada0001/skyward-17MaxOS4`（byron OS4.0.5.0 适配，实测正常开机；commit 802602e）
- `https://github.com/1609828473/skyward`（fork，version 0.2.9-dada.dev.1；新功能：内置浏览器 WPE、AOD、壁纸、saved_networks 带 auto_connect、remember 锁屏、双击唤醒、RTP 触感、个人备份、app-records、SPR（仅小米15）、离线小工具源码等）
  - 解包就在 `D:\DeepSeek-Work\skyward-1609`
  - 相邻分析：哪些能移植/依赖/机型专属见本文件 §6 与对话记录
  - **注意**：该分支基线很旧（0.2.9），不能整仓 merge，只能挑功能移植

## 8. 踩过的坑（重要）

1. **github.com:443 时断时续**：git push 常报 Connection was reset；此时用 GitHub API 推送
   - 流程：GET ref → GET commit → POST blobs（**大文件 body 用 temp 文件 + curl --data-binary @file，避免 ENAMETOOLONG**）→ POST tree(base_tree) → POST commit → PATCH ref
   - API 推送的提交可能带 CRLF（blob 直接来自工作区），后续 git 规范化会出现大 diff；可在网络恢复后 fetch + reset --hard origin/main 对齐
2. **git smart HTTP 用 Bearer 不认**：要 Basic：`Base64("x-access-token:" + PAT)`，用 `-c http.extraheader=Authorization: Basic ...`（环境变量 GIT_CONFIG_COUNT/KEY_0/VALUE_0 方式）
3. **浅克隆（--depth 1）不能 push 到空仓库**：报 "did not receive expected object"；`git fetch --unshallow` 后正常
4. **locale 文件换行符**：写 locale 必须保持 LF（纯 `\n`），混入 CR/CRLF 会让 `skyward-ui/build.rs` TOML 解析 panic
5. **build.rs 对 15 种语言强制同 key 同占位符**（REFERENCE=en），新增文案必须 15 份一起加
6. **cargo --locked**：改 Cargo.toml 依赖必须同步 Cargo.lock
7. **CI 并发组**：新 push 会取消旧 run（concurrency），属正常
8. **测试屏幕高度常量**：`app/testing.rs` 的 `SNUG=3200` 依赖主页行数；首页加行要同步加高
9. **本地 cargo**：`D:\DeepSeek-Work\tools\rust` 有 rustup/cargo 1.100.1，但 MSVC 链接缺库（_fltused/ucrt 符号），本地 `cargo check` 还跑不通；构建靠 CI
10. **adb/fastboot**：用官改包自带 `D:\261208_K90PM_OS4.0.27.0ISOT_b0a6\flashtool\{adb,fastboot}.exe`（PATH 里没有 adb）
11. **设备 myron**：解锁 BL，A/B 槽，当前 slot `_a`，跑过 4.0.27.0.XEOCNXM；Skyward 在脚本刷完官改后会自动写回 recovery_a/b（"this recovery written back to [A, B]"）
12. **Skyward 卡刷支持 TWRP 式脚本**：自带 7za/zstd/unzip/avbctl/resetprop 原生命令 + 保留 stock ramdisk 的 toybox（dd/getevent/grep 等），实测 261208 官改包可刷通

## 9. 凭据注意

- 本轮使用过的 GitHub PAT 曾在对话里出现过，**不要写进仓库/文档**；在 GitHub 设置里轮换掉更稳
- GitHub Studio 插件凭据在 `~/.dsh/github-connect/credential.dpapi`（DPAPI 加密）

## 10. 未跟踪文件

`crates/skyward-ui/src/app/tools.rs`（untracked，来源不明，可能是离线小工具草稿）；接手时先 `git status` 看一遍再决定保留或删除。
