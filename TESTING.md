# 测试流程

本项目分五层验证：单元测试 → 类型/构建检查 → 内存回归 → 手工冒烟 → CI 发布。除手工冒烟外都可以脚本化执行。

## 1. 日常开发回路（每次改动）

```bash
pnpm test          # 前端单元测试（src/lib + 纯逻辑，Node 环境，秒级）
pnpm test:watch    # 开发时持续运行
```

前端测试只覆盖 `src/lib/**/*.test.ts` 里的纯逻辑（过滤语法、剪贴板分类、图片缓存、i18n 等），不渲染组件。改 UI 组件不需要写 node 环境测试，走手工冒烟。

## 2. 提交前完整检查

```bash
pnpm test                              # 前端单测
pnpm build                             # tsc 类型检查 + Vite 构建（必须过）
pnpm test:rust                         # Rust 单元测试（78 个）
cargo check --manifest-path src-tauri/Cargo.toml   # 改 Rust 时为快速反馈
```

改了官网再补：

```bash
pnpm exec tsc -p website/tsconfig.json --noEmit
pnpm website:build
```

## 3. 内存回归（核心指标，每次涉及内存的改动）

EasyCPTrans 常驻托盘，绝大多数时间处于隐藏状态，真正的大头在 WebView2 子进程里。用脚本按进程树测量（主进程 + browser/renderer/GPU/utility 子进程），不要只看任务管理器里的一行。

```bash
# 空闲态：启动 → 稳定 15s → 关面板触发回收 → 测量
pnpm memory:report

# 负载态：15 条文本 + 2 张 1920x1080 截图（自动 OCR），再隐藏后测量
powershell -ExecutionPolicy Bypass -File scripts/memory-report.ps1 -Launch -TextCopies 15 -ImageCopies 2 -HideAfterSettle

# 输出 JSON 便于对比
powershell -ExecutionPolicy Bypass -File scripts/memory-report.ps1 -Launch -HideAfterSettle -JsonOut scripts/baselines/idle.json
```

基准（v0.5.0，release 构建，2354 条历史的机器，2026-12-10）：

| 场景 | 可见态总 WS | 隐藏态总 WS | 隐藏态总私有 |
| --- | --- | --- | --- |
| 空闲 | ~481 MB | ~354 MB | ~279 MB |
| 负载（15 文本 + 2 截图 OCR） | ~664 MB | ~458 MB | ~439 MB |

注意：

- “可见态”包含面板打开时的渲染开销，会随历史条数与图片数量波动，比较时用同一台机器、同一个数据库。
- 隐藏态里 `easycptrans.exe` 经 `EmptyWorkingSet` 后应回落到几 MB；如果没回落，说明 trim 没执行（检查窗口是否真的隐藏）。
- 负载后隐藏态的私有内存（~439 MB）不随 `EmptyWorkingSet` 下降，这部分是真实的堆占用，是优化的主要对象。
- 释放内存的机制（`memory.rs`）与各条优化线详见 `Technology.md` 的「内存占用与优化」一节。新增显示/隐藏入口必须走 `memory::hide_window` / `memory::show_window`。

脚本默认测 `src-tauri/target/release/easycptrans.exe`，不存在时回退 debug 构建。跑之前先构建：

```bash
pnpm tauri build --debug --no-bundle   # 或
pnpm build && cargo build --manifest-path src-tauri/Cargo.toml --release --features tauri/custom-protocol
```

直接用 `cargo build --release` 而不带 `--features tauri/custom-protocol` 会得到一个仍然连 `localhost:1420` 的“空壳”二进制，测量结果不可信。

## 4. 手工冒烟清单（改交互/UI 后）

开发模式：`pnpm tauri dev`（需要 Vite 运行；直接双击 debug exe 不会有界面）。

1. 复制文本 → 面板出现新卡片；重复复制同一内容 → 不产生重复条目，`use_count` 增加。
2. 复制图片 → 卡片出缩略图；自动 OCR 后搜索图片内的文字能搜到。
3. 全局快捷键 `Ctrl+Shift+V` 开关面板；`Ctrl+Shift+1~0` 快捷粘贴前 10 条。
4. 选中卡片：回车粘贴、Delete 删除、P、M 置顶/隐私、T 标签、O OCR、Z 放大（图片）。
5. 队列粘贴（`Ctrl+Alt+Q`）与堆叠（`Ctrl+Alt+↑/↓`）各走一轮。
6. 标签页多选 AND 过滤；搜索框语法（`tag:`、`type:`、`after:`、`size:` 等）抽查几条。
7. 右键菜单：置顶/隐私/标签/删除/OCR/复制。
8. 关闭面板后检查 `[EasyCPTrans] Released memory while the panel is hidden` 日志出现。
9. 设置页保存后重开面板配置生效；窗口位置/大小重启后恢复。

## 5. CI 与发布（自动化部分）

- 推送到 `main`：`.github/workflows/build.yml` 在 Windows 上跑 `pnpm test`、`cargo test --lib`、`pnpm tauri build`，产物作为 artifact 上传。
- 推送 `v*` 标签：同一流水线验证三处版本号一致后发布 GitHub Release（安装包 + 自动生成的发布说明）。
- 官网：`website/**` 或 `src/**` 有推送时 `.github/workflows/deploy-website.yml` 构建并部署 GitHub Pages。

发布前自检：

```bash
# 三处版本号必须一致
node -p "require('./package.json').version"
node -p "require('./src-tauri/tauri.conf.json').version"
grep -m1 '^version' src-tauri/Cargo.toml

pnpm test && pnpm test:rust && pnpm build && pnpm tauri build
```
