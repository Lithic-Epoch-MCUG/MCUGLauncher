# MCUG Launcher Design System (`DESIGN.md`)

这份文档定义 MCUG Launcher 新一代前端的视觉语言、外壳布局、几何层级与控件规范。所有重构与新增界面均以此为准，设计令牌统一维护在 `src/styles/tokens.css`。

---

## 1. 核心设计原则

1. **少阴影、重几何（Geometry over Shadow）**
   - 界面层次优先通过**纯色阶对比、1px 清晰实线边框、规整圆角嵌套与留白节奏**来建立，不依赖大面积毛玻璃或浓重投影。
   - 常规布局容器、内容卡片、按钮、输入框、左侧导航轨**默认无阴影**（`box-shadow: none`）。
   - 仅真正脱离文档流的浮层（模态弹窗、下拉菜单、悬停气泡）允许使用极轻的单层阴影，只用于交代 Z 轴遮挡关系。
2. **克制的中性底色（`#F8F8F8` 基准）**
   - 全局基础画布与导航轨统一使用 `#F8F8F8`（`--app-bg`），可交互卡片与表层容器使用 `#FFFFFF`（`--app-card`），边框使用 `#E6E8EC` / `#DDE4EB`。
   - 严禁在页面 CSS 中硬编码新的十六进制色值，所有颜色必须通过语义化 CSS Token 消费，以便未来无缝切换浅色/深色/主题插件。
3. **干脆利落的交互反馈**
   - 按钮和可点击控件兼具 **Modrinth App 的几何秩序** 与 **PCL2 的明快反馈**：边界清晰、悬停即时响应、按下有明确的色阶或微缩放（`scale(0.98)`）回弹。

---

## 2. 外壳布局骨架（Modrinth App 结构）

彻底取消“壁纸背景 + 悬浮大圆角卡片”的套壳方式，采用铺满窗口的几何分区结构：

```text
.shell (100% 窗口，底色 #F8F8F8)
├─ .shell-topbar          // 全宽顶部轻栏（44px，#F8F8F8，右侧承载运行态/下载状态入口）
└─ .shell-body            // 纵向占满剩余高度
   ├─ .shell-rail         // 左侧 64px 竖向导航轨（#F8F8F8，纯圆形图标按钮）
   └─ .page-host          // 右侧主内容区（左上 16px 圆角 + 1px 边框与顶栏/左轨衔接）
```

- **左侧圆形图标导航栏**：
  - 按钮尺寸 `44×44px`，纯圆（`border-radius: 999px`），仅展示 `20×20` 图标，不常驻文字。
  - 默认透明底；悬停或选中时切换为纯白圆底（`#FFFFFF`）+ `1px` 细边框（`#E6E8EC`），选中态图标与边框可辅以主题色点缀，避免厚重投影。
  - 导航名称统一放在右侧浅色带尖角悬停气泡（`data-tip` + `data-tip-side="right"` + `data-tip-variant="light"`）中展示。

---

## 3. 设计令牌与几何尺度

### 3.1 颜色色阶

| 令牌 | 色值 | 用途 |
| --- | --- | --- |
| `--app-bg` / `--app-side` | `#F8F8F8` | 全局主画布、顶栏、左侧导航轨 |
| `--app-card` | `#FFFFFF` | 卡片、列表项、输入框、浮层纯白表层 |
| `--app-line` | `#E6E8EC` | 常规 1px 分隔线、容器边框 |
| `--app-line-2` | `#D3DAE0` | 控件强边框、输入框默认描边 |
| `--app-ink` / `--app-ink-2` / `--app-ink-3` | `#1E252B` / `#545D66` / `#616A72` | 标题、正文、辅助说明文字 |
| `--app-accent` / `--app-accent-dark` / `--app-accent-deep` | `#3B82F6` / `#2563EB` / `#1D4ED8` | 主题主色、悬停/按下态、强调文字 |
| `--app-accent-wash` / `--app-accent-tint` / `--app-accent-soft` | `#EFF6FF` / `#DBEAFE` / `#BFDBFE` | 浅主题底色、选中高亮、聚焦描边 |
| `--app-red` / `--app-red-bg` | `#BF443B` / `#FBEDEB` | 危险/错误语义色 |

### 3.2 纯几何圆角与间距

- **间距栅格**：以 `4px` 为基准单位（`4 / 8 / 12 / 16 / 20px`）。
- **曲率连续圆角**：全局默认启用 `corner-shape: var(--corner-shape, squircle);`（CSS 超椭圆曲率连续圆角，不支持的环境自动回退到标准 `border-radius`）；仅纯圆形图标按钮、开关滑块与状态圆点显式保留 `corner-shape: round;`。
- **圆角阶梯**（适配 `squircle` 视觉饱满度）：
  - `10px`：小标签（Badge / Chip）、紧凑操作按钮
  - `12–13px`：标准按钮、输入框、下拉选项、导航子项
  - `18px`：内容卡片、实例条目、筛选分组块、下拉浮层
  - `24px`：主内容区左上衔接圆角、模态弹窗与面板容器
  - `999px`：左侧圆形导航按钮、开关、胶囊标签

### 3.3 阴影克制策略

| 场景 | 阴影规范 |
| --- | --- |
| 卡片 / 列表项 / 侧栏分组 / 按钮 / 输入框 | **无阴影**，使用 `1px solid var(--app-line)` 划分边界 |
| 下拉菜单 / Popover / 浅色悬停气泡 | 仅允许轻描边 + 极轻定位投影（`0 4px 12px rgb(15 23 42 / 8%)`） |
| 模态弹窗（Modal Dialog） | 居中遮罩 + 单层柔和投影（`0 12px 32px rgb(15 23 42 / 14%)`） |

---

## 4. 按钮规范（Modrinth App × PCL2 融合）

所有按钮默认高度 `34px`（紧凑按钮 `28px`，图标按钮 `32×32` 或 `34×34`），圆角 `8px`（纯图标圆形按钮 `999px`），字号 `13px`，字重 `500–600`，**不使用渐变与常规投影**。

| 按钮类型 | 默认态 | 悬停态（Hover） | 按下态（Active） | 适用场景 |
| --- | --- | --- | --- | --- |
| **主按钮（Primary）** | 实色填充 `--app-accent`，纯白文字，无描边 | 实色加深 `--app-accent-dark` | `--app-accent-deep` + `scale(0.98)` | 启动游戏、确认下载、保存等单一主动作（参照 Modrinth 实色主按钮） |
| **常规/描边按钮（Default）** | 纯白底 `#FFFFFF` + `1px solid var(--app-line-2)` + `--app-ink` 文字 | 边框转 `--app-accent` + 底色染 `--app-accent-wash` + 文字转 `--app-accent-deep` | 底色加深至 `--app-accent-tint` + `scale(0.98)` | 常规操作、取消、管理、浏览等（参照 PCL2 明快的描边变色反馈） |
| **柔和按钮（Soft）** | 底色 `--app-accent-wash`，文字 `--app-accent-deep`，`1px solid transparent` | 底色 `--app-accent-tint`，边框 `--app-accent-soft` | `scale(0.98)` | 次级高亮动作、快捷筛选芯片 |
| **幽灵/图标按钮（Ghost / Icon）** | 透明底，`--app-ink-2` 图标/文字 | 浮现清晰几何底色块（`rgb(15 23 42 / 5%)` 或 `#FFFFFF` + 1px 细边），文字转 `--app-ink` | `rgb(15 23 42 / 9%)` + `scale(0.97)` | 工具栏图标、重命名、关闭、列表行内操作 |
| **危险按钮（Danger）** | 白底或 `--app-red-bg` + `1px solid #E8C4C0` + `--app-red` 文字 | 实色填充 `--app-red` + 白字（或加深红底） | `scale(0.98)` | 删除、卸载、清空等不可逆操作 |

- **禁用态（Disabled）**：统一 `opacity: 0.48; cursor: not-allowed;`，屏蔽悬停变色与按下缩放。
- **按钮组合**：相邻按钮间距固定 `8px`；同一操作区至多出现 1 个 Primary 按钮。

---

## 5. 表面、表单与图标

- **卡片与列表项（`.card` / 列表条目）**：纯白底 `#FFFFFF` + `1px solid var(--app-line)` + `12px` 圆角；可点击条目悬停时改为**边框高亮（`--app-accent-soft`）或浅底色变化**，不做夸张的上下漂移和重阴影。
- **输入框与选择器**：纯白底 `#FFFFFF` + `1px solid var(--app-line-2)` + `8px` 圆角；聚焦时边框切为 `--app-accent`，辅以 `2px` 浅色外环（`0 0 0 2px var(--app-accent-tint)`），清晰且不刺眼。
- **单色图标**：统一使用 `SvgIcon` 加载 `src/assets/icons/` 下的独立 SVG（必须包含 `xmlns="http://www.w3.org/2000/svg"`），通过 `currentColor` 着色；内容分类与加载器图标直接对齐 Modrinth 官方几何线性 SVG。
- **动效节奏**：状态切换与展开/收回控制在 `100–200ms`，异步切页必须**先淡出完成、再替换内容、最后淡入**，避免中途跳帧。
