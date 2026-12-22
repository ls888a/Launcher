# Launcher（Rust + GPUI 移植版）

C# / WinForms 版 `Launcher.exe`（v1.0.9）的 Rust 重写版，界面走 GPUI + 自绘「液态玻璃」。
C# 版本保持原样、继续可用，两者互不影响。

当前状态：**v0.8.0**——C# 版的能力已经全部搬过来，外观走苹果 / QQ 音乐那种「透明白玻璃」：
重度霜化的背景色块 + 半透明渐变 tint + 单层柔和描边 + 顶边高光，窗口默认 690×580 并记住改过的尺寸和位置。

## 运行

```
cargo run --release
```

- 可执行文件：`target\release\launcher-gpui.exe`（约 14 MB，静态链接，无需运行时）
- 图标来源：exe 同级目录下的 `Apps\`（与 C# 版同格式的快捷方式 / exe / lnk 目录）。
  开发期用 junction 指过去：`mklink /J target\release\Apps F:\工具\Launcher\Apps`
- 系统要求：Windows 10 1809+ / Windows 11（用到 DWM 圆角）

## 已实现

| 项 | 说明 |
| --- | --- |
| 面板窗口 | 默认 690×580（首次启动居中出现），拖动 / 拉伸后自动记住大小和位置（防抖 700ms 落盘，最大化时不记），下次启动照旧；无系统标题栏、30px 单层大圆角（`DWMWCP_DONOTROUND` + `DWMWA_BORDER_COLOR=NONE`，不会出现「方角套圆角」）、常驻置顶（设置里可关，关掉后真的能被别的窗口盖住） |
| 拖动窗口 | 按住标题栏空白处拖动（发 `WM_NCLBUTTONDOWN`/`HTCAPTION` 给系统接管，GPUI 0.3 没实现 `start_window_move`） |
| 液态玻璃（亮色） | 抓取面板背后屏幕 → 重度霜化（降采样 1/10 + 3 轮盒式模糊 + 加饱和 1.7，只糊不洗白，背景只剩一片颜色）→ 作为底层；面板本身是**近乎纯透明的玻璃**（竖向渐变 tint 只有 23%～32%），上面压顶部冷光、底部厚度阴影、蓝/紫极淡漂移光球、18s 斜向白色流光、左上镜面反光；白色放在图标上——每个图标坐在一块半透明白玻璃片（60% 白 + 白描边 + 轻投影）里，名字浮在透明玻璃上；边缘是柔和 1px 描边 + 顶边高光 + 左右柔化收边（没有硬白线、没有内缩投影） |
| 最大化 / 还原 | 自绘按钮走 `IsZoomed` 判断再 `SW_MAXIMIZE`/`SW_RESTORE`，点第二下能还原（gpui 自带的 `zoom_window` 只会最大化，回不来） |
| 应用列表 | 真实扫描 `Apps\`，Shell 提取 32px 图标（BGRA 直通 GPUI） |
| 自动分类 | 12 组：聊天 / AI / 编程 / 下载 / 通讯 / 网络 / 系统 / 办公 / 设计 / 影音 / 工具 / 其他（关键词表见 `src/apps.rs` 的 `guess()`） |
| 搜索 | 平时只显示放大镜按钮，点开才展开成输入框；输入即过滤（按名称/路径），计数变成「命中/总数」，Esc 或 ✕ 收起 |
| 视图切换 | `视图：类别 / 字母 / 网格 / 列表` 四档下拉，各自真实生效：类别按 12 组分区、字母按首字母分区、网格平铺小格子、列表一行一条（右侧显示所属分类） |
| 设置菜单 | `⋯` 打开，条目顺序与 C# 原版一致：检查更新（显示当前版本）/ 打开方式（单击、双击）/ 启动后（自动最小化面板、面板保持不动）/ 图标大小（32、48、64）/ 启动位置（8 档）/ 主题（浅色、深色、跟随系统）/ 贴边自动收起 / 开机启动 / 在任务栏通知区域显示 / 系统页排在第一页 / 保持置顶 / 打开 Apps 文件夹 / 重新扫描 / 退出，全部真实生效并写回 `panel.cfg` |
| 外观 | 三档：液态玻璃（亮）/ 深色 / 跟随系统（读 `AppsUseLightTheme`），写 `panel.cfg` 的 `theme=`；换主题会重抓霜化底图、重设窗口边框 |
| 启动位置 / 图标大小 | 8 档启动位置（写 `startpos=`）、4 档图标尺寸（写 `iconsize=`），都和 C# 版同名同义 |
| 右键菜单 | 图标右键：打开 / 打开所在位置 / 复制路径 / 归类到（12 类，写 `group|名称|分类`，与 C# 版键一致）；系统页条目只读，只给打开和定位 |
| 贴边自动收起 | 面板贴着屏幕边（默认底边）时，鼠标离开 220ms 就把窗口滑出屏幕、只留 3px 发光细线；鼠标蹭到细线滑回来展开。150ms 缓动，细线周围 2px 算保持区，来回蹭不会抖 |
| 单/双击打开 | 写 `open=single` / `open=double`，双击模式下单击只选中不启动（按 `MouseDownEvent.click_count` 判断） |
| 启动后 | 写 `minlaunch=1` 时，启动应用后自动把面板收起到边上，与 C# 的「自动最小化面板」一致 |
| 系统页排第一页 | 写 `sysfirst=1`，标题栏两个页签位置互换，系统页变成第一页 |
| 关闭 = 收起 | 标题栏 ✕ 不退出，收成细线；真退出在托盘菜单和设置菜单里 |
| 托盘 | Shell_NotifyIcon + 右键菜单（显示面板 / 贴边自动收起 / 开机启动 / 保持置顶 / 在通知区域显示图标 / 退出），双击托盘图标唤出面板，勾选状态即时写回 `panel.cfg` |
| 守护进程 | 独立线程 + 独立进程守着主进程；用 WMI `Win32_Process.Create` 拉起，父进程是 `WmiPrvSE.exe`，不在本进程树里，任务管理器「结束任务」杀掉后被自动重新拉起（正常退出走退出旗标，不会复活） |
| 开机自启 | 写 `HKCU\…\Run`，带 `--silent` 按 `startpos` 落位后直接贴边收起，不弹脸 |
| 启动位置 | 8 档：顶部 / 底部 / 左上 / 右上 / 左下 / 右下 / 居中 / 记住上次位置（写 `panel.cfg` 的 `startpos`） |
| 联网更新 | 启动后台查 GitHub Release，标题栏最小化按钮左边显示胶囊：「检查中 / 已是最新 / 有新版 vX.Y.Z（点击下载）/ 检查失败」，点一下跳发行页；只认 `rust-v*` 标签，不会把 C# 版的 `v1.0.x` 当成新版 |
| 单实例 | 命名互斥体 `Local\LauncherGpuiSingle`，重复启动只激活已有面板（与 C# 版的互斥体分开，两版可并存） |
| 不进任务栏 | 窗口加 `WS_EX_TOOLWINDOW`、清掉 `WS_EX_APPWINDOW`，任务栏上不留按钮，只在通知区域有托盘图标 |
| 菜单不穿透 | 菜单展开时铺一层透明遮罩（`occlude`）接住点击，菜单项在鼠标抬起时才响应；这样点菜单不会漏到下面的图标格子上误启动应用 |
| 系统页中文 | 调 PowerShell 时先设 `[Console]::OutputEncoding = UTF8`，`Get-StartApps` 的中文名不再变乱码；带路径的伪 AUMID（.bat/.exe）会被过滤掉 |
| UWP 图标 | `shell:AppsFolder\<AUMID>` + `IShellItemImageFactory::GetImage` 取真实图标，取不到才退回首字色块 |
| 不出黑窗 | exe 是 GUI 子系统；所有外部命令（PowerShell / WMI 拉起守护）都带 `CREATE_NO_WINDOW`，开机不会闪 CMD |
| 拖不出屏 | `SetWindowSubclass` 拦 `WM_MOVING`，把窗口矩形夹在工作区内（贴边可以停，但移不出去） |
| 托盘菜单 | 按 `NOTIFYICON_VERSION_4` 的协议收 `WM_CONTEXTMENU`/`NIN_SELECT`，菜单弹在鼠标位置而不是屏幕左上角 |
| 下拉不闪 | 菜单项走 `mouse_up`、整窗铺遮罩挡穿透；遮罩对「打开菜单那一下自带的 mouse_up」有 220ms 免疫，不会再闪一下就没 |
| 我的 / 系统 分页 | 「系统」页 = 24 个常用 Windows 入口（设置、控制面板、任务管理器、服务、注册表…）+ 扫 `开始菜单\程序` 得到的所有 .lnk，再用 `Get-StartApps` 补 UWP 应用（AUMID 启动），字母/网格/列表三档视图通用 |
| 交互 | 悬停高亮、点击 `ShellExecuteW` 启动、刷新按钮重新扫描、面板淡入动画 |

**已知限制（搜索）**：GPUI 0.3 的 Windows 后端没有实现 IME，输入法打不出中文，所以搜索只能筛英文/数字/符号名
（如 `git`、`code`、`qq`）；中文应用名靠视图和分类找。要支持中文搜索得等 GPUI 补 IME，
或者自己接一层 `WM_IME_COMPOSITION`。

## 关于内存占用

Rust 版常驻大约 60–90 MB 私有内存，C# 版看起来只有 1–5 MB —— 差距不在「有没有泄漏」，而在渲染方式：

- C# 版是 GDI 画图：面板收起后工作集被系统回收，任务管理器「内存」列就显示 1 MB 出头；它的私有提交量其实也有 40 MB 左右。
- Rust 版走 GPUI + D3D 渲染管线：交换链、GPU 上下文、字形图集、图标纹理是常驻的，最低就在 60 MB 上下，收到边上也不会掉到个位数。

已经做过的小幅优化：release 开 `strip` + `codegen-units=1`（exe 15.6 MB → 13.4 MB）、霜化底图只保留一半分辨率。
要再往下压只能换掉整个渲染层（比如回到 GDI 自绘），那等于重写，不建议。
## 代码结构

```
src/main.rs       UI 全部：配色 → 系统入口表 → Launcher 状态 → backdrop 玻璃层
                 → 标题栏/工具条/分区/图标格 → 我的页/系统页 → Render → main()
src/apps.rs       Apps 目录扫描 + 关键词自动分类
src/icons.rs      SHGetFileInfoW 取图标 → GetDIBits → RenderImage（保持 BGRA）
src/win.rs        Win32：圆角、暗色标题栏、置顶、找自己窗口、DPI、工作区/光标/移窗、开机自启
src/backdrop.rs   屏幕抓取（GDI BitBlt）+ 霜化 + 冷调 → RenderImage
src/config.rs     panel.cfg 读写（保留未知行，旧版 7 分类自动升级到 12 分类）
src/edge.rs       贴边收起状态机（窗口滑出屏幕只留 3px + 缓动 + 保持区）
src/tray.rs       托盘图标 + 隐藏消息窗口 + 右键菜单
src/guard.rs      单实例互斥体 + 守护进程（WMI 拉起 + 等主进程退出 + 退出旗标）
src/update.rs     GitHub Release 检查（只认 rust-v* 标签）
src/startmenu.rs  开始菜单 .lnk 扫描 + Get-StartApps 补 UWP AUMID
```

## GPUI 0.3.0 踩坑记录

- 入口是 `gpui_platform::application().run(|cx: &mut App| …)`，`Application::new()` 已不存在。
- `cx.open_window(...)` 返回 `Task<Result<WindowHandle<T>>>`，只能 `.detach()`。
- `with_animation(id, anim, |el, t| …)` 闭包**只有两个参数**。
- `linear_gradient` 两端必须用 `linear_color_stop(color, pct)`，`Hsla` 不能直接 `Into`。
- `ImageSource::Render` 吃的是 **BGRA** 像素；按 RGBA 喂会蓝红互换（表现成整块偏橙）。
- `WindowBackgroundAppearance::Blurred` 在 Windows 后端会让整窗全黑；`MicaBackdrop` 近乎不透明；
  **`Transparent` 才可用**，玻璃效果靠自绘底图实现。
- 窗口要 `window.resize(size(...))` 再确认一次，个别情况下后端会把高 880 的窗口压到 700。
- 绘图 API：`window.minimize_window()` / `zoom_window()`；没有 `minimize()`，也没有 always-on-top API，
  置顶要用 `SetWindowPos(HWND_TOPMOST)` 自己来。

## 阶段四（还没做）

1. 中文搜索：GPUI 0.3 Windows 后端没实现 IME，得自己接 `WM_IME_COMPOSITION`，或者等上游补
2. 右键菜单「添加到我的页面」、手动改分类、拖拽排序
3. 霜化底图在展开/拖动后重新抓取（现在是窗口显示前抓一次，之后会过期）
4. 主题切换（深色 / 浅色 / 跟随系统）

## 构建依赖

Rust stable（本机 1.100.1，`x86_64-pc-windows-msvc`）+ VS 2022 C++ 生成工具 + Windows SDK。
`cargo` 不在 PATH 时先 `$env:PATH="$env:USERPROFILE\.cargo\bin;$env:PATH"`。
