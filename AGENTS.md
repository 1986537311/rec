# AGENTS.md — Skyward 恢复系统分支（DBRGS09/rec）开发与上游同步指南

> 面向后续接手的 AI 编程助手和人工维护者。先读完本文件再改代码。
> 最后更新：2026-12-17（Asia/Shanghai）。

## 1. 仓库身份与当前状态

| 项目 | 值 |
|---|---|
| 仓库 | https://github.com/DBRGS09/rec （**Public**，GitHub Free 下 Actions 免费） |
| 上游 | https://github.com/asoluya/rec （remote 名 `upstream`） |
| 许可证 | AGPL-3.0-or-later（沿用上游 LICENSE，公开仓库符合许可证方向） |
| 语言/构建 | Rust workspace，edition 2024，workspace version `0.6.1` |
| 当前主线 | `main`，最终功能提交 `6b1a755`（"perf(ui): skip per-pixel corner cover on interior slide rows"）；仓库整理提交后由 HEAD 触发最终 CI |
| 上游基线 | `090132c`（"Fix clippy warnings in ui.rs after v0.6.1 wipe sync"），当前 local `upstream/main` 与 merge-base 相同，本仓库领先 107 个提交、落后 0 个 |
| 最终构建 | Release tag `build-6b1a755`（prerelease，7 个机型 zip），CI run `49866393156` 全绿 |
| 最终产物本地副本 | `D:\DeepSeek-Work\out\6b1a755\`，K90 Pro Max 包 `skyward-6b1a755-REDMI K90 Pro Max-myron-OS4.0.8.0.XPMCNXM.zip` |

用户已确认以 `6b1a755` 为最终版。除非用户重新要求继续优化或同步上游，不要改写历史或删除这些提交。

## 2. 目录与重要文件

- `crates/skyward-ui/src/`：UI 核心
  - `canvas.rs`：软件 Canvas、NEON 像素混合（`overlay_span_neon`、`dim_span_neon`、`overlay_span`、`dim_span`）、`slide` / `slide_over` / `overlay_rows`。注意 `impl Canvas` 前的 `#[allow(clippy::too_many_arguments)]` 不能移走；NEON 分支用尾表达式避免 `needless_return`；`unsafe_op_in_unsafe_fn` 有 allow。
  - `sprite.rs`：Sprite / Blurs；新增 `draw_clipped`、`Blurs::bounds`（标题从下往上揭示和脏行标记用）。
  - `appearance.rs`：壁纸外观 `Appearance`（directory / overlay / card_opacity / blur）与 `Editing` 草稿事务。
  - `app/mod.rs`：App 字段与 `deadline`、`take_dirty`、`take_compose_profile`、`appearance_preview()`、`preview_dragging()`、`invalidate_screen_base`、标题揭示常量 `TITLE_ENTER_MS = 240`。
  - `app/draw.rs`：`compose`、`compose_detail`、`paint_fixed_wallpaper`、`update_wallpaper_blur`、`preview_blur`、`paint_page`、`paint_title_overlay`、`compose_morph`、标题揭示与壁纸脏行恢复。
  - `app/input.rs` / `prefs.rs` / `act.rs` / `nav.rs`：触摸、滑块、动作、返回。
  - `pages.rs`：全部页面布局；`SEARCH_KEYBOARD` thread_local 缓存固定搜索键盘。
  - `widgets.rs`：卡片、滑块、圆角控件；`widgets::slider_card`、`widgets::slider`。
  - `wallpaper.rs`：壁纸解码、缩放、`reduced(max_edge)`、`thumbnail(edge)`、`blurred(radius)`、`paint_page`、`paint_background`。
  - 15 份 locale TOML：`build.rs` 会检查全部 15 个语言文件键一致。新增界面文案优先用 `l.among("简中","繁中","English")`，避免逐个改 15 份 locale。
- `crates/skyward-config/src/lib.rs`：`Touch`、`XiaomiDoubleTap` 配置；`devices/*.toml` 是每台机型唯一配置来源。
- `crates/skyward/src/`：设备运行时：`ui.rs`（KMS 合成循环、帧统计写入 kmsg、双击唤醒日志）、`touch.rs`（小米 touch ioctl 原生双击）、`input.rs`（`Event::Wake`、`KEY_WAKEUP`）。
- `crates/skyward-net/src/github.rs`：更新检查与新产物名匹配（`skyward-<version>-<Model>-<codename>-<stock>.zip`）。
- `.github/workflows/build.yml`：CI。顶部 `DEVICES: myron nezha pudding pandora popsicle byron songyuan`（7 台已构建机型）。
- 旧 `HANDOVER.md` 已过时并移除（可在 git 历史查看），以本文件为准。

## 3. 本地环境与限制（重要）

- 仓库路径 `E:\rec`（Windows）；Git `core.autocrlf=true`：脚本读写请先 `replace(/\r\n/g,'\n')` 归一化再编辑，写回后 git 自行处理。新文件需显式 `git add`。
- 本机 **没有可用的 MSVC 链接器**，无法本地完整 `cargo build` 最终链接。改动后至少用：
  `rustfmt --edition 2024 --emit stdout <file>` 校验语法/格式，然后依赖 GitHub Actions 做 clippy（`-D warnings`）、单元测试、Android 交叉编译和 7 机型 recovery 打包。
- 代理：`http://127.0.0.1:7897`。推送示例：
  `git -c http.proxy=http://127.0.0.1:7897 push origin main`
- 不要在本文件或仓库里写入任何 token / 密码。GitHub 凭据通过 `git credential fill`（输入 `protocol=https\nhost=github.com\n\n`）临时读取即可；访问下载直链时不要把 Authorization 头转发给 Azure 签名 URL。
- 工作区保持干净；本地杂项/临时目录不要提交。

## 4. CI、产物与下载

- 每次 `git push origin main` 触发 `.github/workflows/build.yml`：
  1. `Lint and test`：host clippy `-D warnings`、workspace 测试、Android clippy / 构建。
  2. `Build the recovery service and the packer`（tools）：编译 aarch64 skyward、system-init、skyward-pack。
  3. `List the devices`：读取 `DEVICES` 列表。
  4. `Recovery for <device>` 矩阵（7 台，`max-parallel: 3`，`fail-fast: false`）：下载对应 stock recovery 校验 SHA-256，生成 100MiB recovery 镜像并 zip。
  5. 分支构建（非 tag）：用 `gh release upload` 把 zip 上传到本提交的 prerelease：
     tag 为 `build-<sha7>`，页面 `https://github.com/DBRGS09/rec/releases/tag/build-<sha7>`。
     **不再使用 Actions artifact 上传分支包**（此前私有仓库 500MB artifact 配额被 7×74MB 撑爆；仓库已转 Public，且 Release 附件不计 artifact 配额）。
  6. tag 构建（`v*`）：tag 名必须等于 `v<Cargo workspace version>`，否则 `tag` job 失败不发布；通过后发布正式 Release。
- 产物命名：
  `skyward-<sha7 或 tag>-<机型名>-<代号>-<stock 版本>.zip`，zip 内是 100MiB `.img`，img 名同样包含机型。
  GitHub Release 页面资产名会把空格替换成 `.`（如 `REDMI.K90.Pro.Max-myron`），下载保存时本地可还原空格。
- 下载方式（本地常用）：GitHub API 取 `/releases/tags/build-<sha7>` → assets 的 `browser_download_url` → `curl.exe -x http://127.0.0.1:7897 -L --range` 分 4 段下载再合并校验大小。成品目录约定 `D:\DeepSeek-Work\out\<sha7>\`（已存 26dd027、430c605、6c10ae9、9c83ef1、72d1a8a、8455ba2、f13e725、2cf7e8d、acadf8a、8a545ab、ffcc348、b110c74、9b5202e、dc0953c、e2a1f5f、98ce3bf、9c7eac2、89a0bb2、560a439 等历次构建，最新 `6b1a755`）。
- 提交信息风格：`type(scope): 英文说明`（feat/fix/perf/test/ci/style/refactor）。改动集中后推送，避免长时间无 CI 结果。

## 5. 本分支已实现功能（相对上游 v0.6.1 基线）

### UI / 交互
- 壁纸外观设置（`Screen::WallpaperAppearance`）：目录、遮罩叠加度、卡片不透明度、模糊程度；支持图库缩略图/预览、默认壁纸与内置默认图。
- 固定壁纸与壁纸脏行恢复：`App` 记录 `wallpaper_rows / wallpaper_cur / wallpaper_force / wallpaper_base`，滚动/覆盖时只恢复上一帧被覆盖的行。
- 外观页预览隔离：草稿只在壁纸外观页生效；不点保存返回其他页面不生效；再进入显示已保存值；取消丢弃草稿；保存后全局生效（`appearance_preview()` + `preview_dragging()`）。
- 外观页性能：
  - 拖动模糊/遮罩/卡片透明度滑块时只局部重画滑块轨道（恢复卡片表面色，避免长方形边框），约 16ms 节流预览底图重建；
  - 拖动模糊时源图缩到约 420px 长边、低分辨率预览，按 2 级模糊步进；松手/静止恢复完整分辨率（`preview_full_blur` 按半径缓存最多 3 份，`preview_blur_cache` 最多 8 份，`preview_small` 复用缩图）；
  - 预览底图 1/3 分辨率生成再铺满全屏，水平 3 倍展开特化。
- 标题入场动画：所有带标题页面 + 关于手机页 hero（`Skyward` 大字、版本、作者、`by 桂烁`）固定位置从下往上揭开，无渐显/模糊，240ms 缓出；主页 `Skyward` 保持静态无动画；切页滑动期间覆盖绘制并与滚动淡出同步。
- 下拉回弹标题残影修复：按实际标题 Sprite 位置 + 模糊边距标记脏行。
- 关于手机页返回错位修复：覆盖标题绘制补上滚动淡出系数；返回按钮圆底座拉回顶部恢复（hero 壁纸模式脏行从 0dp 开始标记）。
- 搜索：固定键盘（`SEARCH_KEYBOARD` 缓存）、结果可滚动、morph 期间保留壁纸、索引新页面、标题 morph 后不重播揭示。
- 应用管理：应用列表/卸载异步 worker + APK 标签并行扫描。
- 外观设置页滑块/卡片间距、对话框圆角、暗色卡片透明等待修复。
- 离线小工具页已按上游方向移除（如上游恢复，需重新同步冲突）。

### 运行时 / 网络
- 双击唤醒：原生小米 touch 通用数据 ABI ioctl（`COMMON` / `SELECT` / `DOUBLE_TAP=14`，1032 字节 `CommonData`，`/dev/xiaomi-touch`），`KEY_WAKEUP` → `Event::Wake`，暗屏坐标双击 300ms 窗口回退；七台构建机型的 `devices/*.toml` 都开启 `[touch]` 双击与 `[touch.xiaomi_double_tap]`；日志写入 kmsg（原生可用/打开结果/初始模式、启用日志、KEY_WAKEUP、坐标唤醒、设置失败等）。
- 备份/刷写配置同步：七台机型 `devices/*.toml` 均包含 Nezha 的备份 EFS 列表（`modemst1 modemst2 fsg fsc persist`）和 wipe 额外日志路径（`/data/miuilog`、`/data/vendor/{diag,bsplog,log,ramdump,ramdump_ssr,ssrdump,tombstones,wlan_logs}`）。
- 官方 recovery ROM 列表/按地区分组/跳过重定向 base64 解析/镜像站设置与测速自动选最快；下载器 24 线程分段 Range 可恢复，失败停止兄弟分段并清理残段；null md5/可选字段容错。
- 日志导出/截图等原有功能保留。

### 性能相关
- ARM64 NEON：`overlay_span_neon`（透明/实心/统一半透明/混合 16 像素分类与混合）、`dim_span_neon`；非 ARM 走标量。
- 合成性能日志：`skyward/src/ui.rs` 每秒向 kmsg 写 `frame <Screen>: <fps> fps, 120 Hz Rgba, N frames in ms | compose avg/max | present avg/max | copy avg/max | flip-wait avg/max | stages wall rows paint slide morph other ms`，另有各覆盖效果/标题/壁纸/覆盖/动画细节日志。用户导出的日志位于 `E:\1\logs\<时间戳>\recovery.log`（如 `20261217-020825`）。
- `compose_prof` 通过 `take_compose_profile()` 暴露；`surface.rs` 负责 KMS 输出与 scanout copy 计时。
- 最终实测（K90 Pro Max / myron，120Hz）：普通页面稳态 `100～121 fps`、compose `6.1～6.6 ms`、`wall 0.6～0.8 ms`、`paint 4～5 ms`；切页 `slide` 仍约 `4.0～4.5 ms`，冷启动/首帧偶发 `20～55 ms` 峰值（个别帧 110ms 已改善）。这些峰值是已知剩余限制。

## 6. 上游更新同步 / 合并方法（重点）

当前本仓库历史：`upstream/main`（`090132c`）是 `main` 的祖先，之上叠加 107 个本地提交。上游以后可能继续推送 v0.6.x/v0.7 等。**不要把上游直接 force push，也不要重写已推送历史**，按下面流程操作：

```bash
# 1) 拉取上游（本机需代理时）
cd E:\rec
git -c http.proxy=http://127.0.0.1:7897 fetch upstream --tags

# 2) 看上游新增了什么（相对合并基点）
git log --oneline $(git merge-base HEAD upstream/main)..upstream/main
git diff --stat $(git merge-base HEAD upstream/main)..upstream/main

# 3) 建议新开分支同步，保证 main 随时可用
git checkout -b sync/upstream-2026xxxx main
git merge upstream/main      # 或者先 merge --no-ff，保留本地 107 个提交的 SHA；不建议 rebase 这么多提交
# 4) 解决冲突（见下方热点），rustfmt 校验受影响文件
# 5) 测试：git push origin sync/upstream-2026xxxx（或直接推到 main 触发 CI），等 7 台 recovery + Lint/Test 全绿
# 6) 真机验证（至少 myron）后合并回 main
git checkout main && git merge --ff-only sync/upstream-2026xxxx
git -c http.proxy=http://127.0.0.1:7897 push origin main --tags
```

若上游只是小版本同步、冲突可控，也可以直接 `git merge upstream/main` 到 `main` 再推；关键原则是 **先 CI 全绿 + 真机验证** 再作为新的最终版。

### 上游合并冲突热点（按经验高概率）
1. `.github/workflows/build.yml`
   - 上游会改设备列表、pack 命名、artifact/release 步骤。
   - 必须保留：`DEVICES: myron nezha pudding pandora popsicle byron songyuan`；pack 命名带 MODEL；分支构建上传到 `build-<sha7>` prerelease 的逻辑；tag 发布仍走 artifact + Publish release；不要把 `upload-artifact` 分支路径改回去（Free 账户 500MB artifact 配额会被 7 个 74MB 包打满）。
2. `devices/*.toml`
   - 上报的 stock URL/SHA-256 以上游为准或经用户确认；**保留**每台机型已有的 `[touch] double_tap=true` / `[touch.xiaomi_double_tap]`、备份 EFS 列表与 wipe 日志扩展。新增机型可参照 Nezha / myron 配置补全。
3. `crates/skyward-ui/src/pages.rs`、`draw.rs`、`canvas.rs`、`widgets.rs`、`appearance.rs`、`sprite.rs`
   - 包含壁纸外观、标题揭示、固定键盘搜索、NEON 路径等大量重叠改动；以上游新版逻辑为主时逐段对照，保留用户可见功能和性能改动。
   - Canvas：`overlay_rows`、`slide_over` 内部圆角快路径、NEON 辅助函数与 clippy allow 位置。
   - 页面测试中写死了时间/尺寸（如 `TITLE_ENTER_MS`、`SNUG` 屏幕布局、`compose(3000 + TITLE_ENTER_MS)` 等），上游改布局可能需要同步更新测试常量。
4. `crates/skyward-ui/src/app/`（mod/draw/input/prefs/act/nav/state/manager）
   - 字段与行为耦合较多：`appearance_edit`、标题状态 `title_screen/title_reveal/title_in/title_overlaid`、脏行/壁纸缓存、`preview_small/preview_blur_cache/preview_full_blur`、`compose_prof`。
   - 合并后运行全部测试与 clippy；UI 测试经常检查像素/命中区域。
5. `crates/skyward/src/touch.rs`、`input.rs`、`ui.rs`、`crates/skyward-config/src/lib.rs`
   - 双击唤醒 ABI 代码和 `Touch` 配置字段要保留；上游若改输入事件循环，把 `Event::Wake` / `KEY_WAKEUP` 路径重新接好。
6. `crates/skyward-net/src/github.rs`
   - 新产物名 `skyward-<ver>-<Model>-<codename>-<stock>` 的匹配逻辑（按 codename token 匹配）要保留兼容旧名。
7. locale 文件
   - 上游新增语言或键时，用 `l.among(hans, hant, en)` 的新增文案可以继续用；若上游要求 15 份 locale 全键一致，运行 `build.rs`/CI 会直接报错，补齐对应 key。
8. `README.md` / `Cargo.lock` / 版本号
   - `Cargo.lock` 合并后让 cargo 生成并提交；发布 tag 必须等于 `v<workspace version>`，升级版本时同步改 Cargo.toml 并打 tag。

### 合并后必做检查清单
- [ ] `git status` 无未提交改动，`rustfmt --edition 2024 --check`（或 `cargo fmt --check`，以 CI 为准）通过。
- [ ] push 到 main，CI `Lint and test` + `tools` + 7 台 `Recovery for ...` 全部 success。
- [ ] 检查新 `build-<sha7>` Release 是否 7 个 zip 齐全，名字为 `skyward-<sha7>-<Model>-<codename>-<stock>`。
- [ ] 下载到 `D:\DeepSeek-Work\out\<sha7>\` 校验大小。
- [ ] 至少用 K90 Pro Max（myron）刷入测试：启动、壁纸外观页（静止清晰、拖动顺、未保存不生效）、标题从下往上揭开与主页静态、下拉无残影、关于手机返回无错位/返回按钮底座正常、双击唤醒、搜索、应用管理、官方 ROM 下载列表。
- [ ] 让用户导出 `E:\1\logs\` 日志核对 fps/compose/stages 是否回退。
- [ ] 更新本文件第 1 节“当前状态”和新增功能说明后再交付。

## 7. 性能分析速查

日志行格式（kmsg `recovery.log` 内）：
`frame <Screen>: <fps> fps, 120 Hz Rgba, <N> frames in <ms> | compose avg <ms> max <ms> | present avg/max | copy avg/max | flip-wait avg/max | stages wall <ms> rows <ms> paint <ms> slide <ms> morph <ms> other <ms>`

- `wall`：固定壁纸/壁纸底图阶段（`paint_fixed_wallpaper`、壁纸模糊/恢复）。
- `rows`：页面内容层渲染/增量绘制（`render`、行画布）。
- `paint`：页面层叠到输出（`paint_page`，壁纸模式下主要走 `overlay_rows` 混合）。
- `slide`：切页滑动（`slide_over` / `slide`）。
- `morph`：搜索框 morph。
- 稳态目标：每帧 compose 应低于 `8.3 ms`（120Hz）；一旦 `paint`/`slide` 各 4～5ms 叠加再遇首帧构建就掉帧。
- 已优化的方向：壁纸缓存、NEON 分类/混合、标题脏行、滑块局部重画、预览模糊缓存与节流。
- 尚未完成（若用户后续要求继续）：切页像素块分类缓存/预合成、首次进页面预暖（把首帧 rows/paint 拆帧）、搜索增量更新、稳态 paint 进一步压缩；外观页拖动仍有偶发 wall 峰值。先保证视觉与测试不回归再动。

## 8. 刷机与用户协作方式

- 用户设备：REDMI K90 Pro Max（`myron`），1200×2608，120Hz；系统 OS4.0.27.0.XEOCNXM，recovery 基于 OS4.0.8.0.XPMCNXM stock。
- 交付说明：中文，直接给 Release 链接、本地目录、目标机型 zip 名，并列出本版改动与测试点；用户会导出日志到 `E:\1\logs\` 供分析。
- 不要替用户猜测量测数据；以 logs 中真实 fps/compose/stage 为准，并诚实说明未生效或未完成的优化。
