# Yggdrasil 登录角色确认

## 已实现

- MUA、LittleSkin 和自定义 Yggdrasil 来源使用同一个登录流程。服务端验证成功后统一返回 `awaitingProfile`，用户需要确认账号角色，单角色也显示。
- `selectable_profiles` 接收各登录渠道解析得到的统一 `Profile` 数据，输出可确认的角色列表并验证角色 UUID 和名称。Yggdrasil 登录首先接入这项改动。
- 令牌已绑定角色时只展示该角色。确认时直接保存已有凭据。尚未绑定时展示可用角色，确认后以 `refresh` 绑定，并核对服务端返回的 UUID 后再保存。认证成功但未返回任何角色时提示去皮肤站创建角色。
- 官方账号页原有角色列表已支持单项确认。继续使用现有 `awaitingProfile`、`select_login_profile` 和会话轮询。

## 入口

| 文件 | 作用 |
| --- | --- |
| `src-tauri/src/commands/external_login.rs` | 对接 Yggdrasil 认证、确认、绑定和保存 |
| `src-tauri/src/commands/login_sources.rs` | 登录来源 IPC 测试按平台构造本地 WebView 地址 |
| `src-tauri/src/core/external_auth/session.rs` | 角色列表规范化、确认状态与自动化测试 |
| `src-tauri/src/core/java_runtime.rs` | 将 Windows 注册表解析限定在 Windows 与测试构建，修复 Linux 严格 Clippy 的未使用函数错误 |
| `src/pages/AccountPage.tsx` | 显示会话给出的角色列表 |
| `src/config/loginSources.ts` | MUA 与 LittleSkin 的传统 Yggdrasil 来源预设 |

## 自动化验证

- 角色会话测试覆盖单角色等待确认、多角色选择、已绑定角色优先、拒绝会话外的角色 ID，以及空列表和无效角色。
- 正式版和演示版前端构建、DTO 校验、SDK 方法表、后端参数契约、构建工具测试、前端审计、Rust 格式检查和严格 Clippy 均通过。
- Linux 的 `cargo test --offline --all-targets` 通过，172 项 Rust 测试通过。
- `node scripts/build.mjs --no-bundle` 生成 Linux x86-64 发布版 `src-tauri/target/release/mcuglauncher`。已同步到 Hyprland 现有启动项使用的 `src-tauri/target/hyprland/mcuglauncher`，`cmp` 校验一致。

## 待实机验证

- 待用真实 MUA 和 LittleSkin 账号验证网页登录之外的启动器登录闭环，包括点击确认、启动器重启后恢复账号和进入 Minecraft 服务器。
- OAuth 服务商的角色与游戏令牌适配仍待接通。
