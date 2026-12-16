# 登录来源与本地整合包拖放

## 已接通的桌面端功能

- 全局网页拖放解析 `authlib-injector:yggdrasil-server:` 文本，并让账号页的添加账号弹窗进入第三方登录和预填 HTTPS 认证地址。预设和已存来源按 API 地址匹配，新地址可用于单次登录，也可在弹窗里显式保存。
- 下载页的整合包分区提供「导入本地整合包」。Linux 主窗口接收触发导入的原生文件拖放。Windows 和 macOS 的「导入本地整合包」打开独立的原生拖放窗口，主窗口使用 WebView 的 HTML 拖放接收网页文本。
- 拖入压缩包或仅含一个候选压缩包的目录会调用 `preview_pack`。目录按当前层查找 `.mrpack` 和 `.zip`。压缩包内容按 Modrinth 清单校验。确认安装位置与名称后通过 `confirm_pack` 创建任务，后端下载包内容并登记实例。

## 实现入口

| 文件 | 作用 |
| --- | --- |
| `src/shell/Shell.tsx`、`src/utils/yggdrasilDrop.ts` | 接收拖放和解析认证地址 |
| `src/pages/AccountPage.tsx` | 将拖入的地址用于当前账号添加会话 |
| `src/shell/PackImport.tsx`、`src/api/window.ts` | 整合包预览与确认、原生拖放和导入窗口 |
| `src-tauri/src/commands/modrinth_pack.rs` | 使用单文件或单候选文件目录生成安装计划 |

## 已验证

- TypeScript 与 Vite 的正式和演示前端构建通过。DTO、SDK 方法表、后端契约和前端审计通过。
- Rust 格式检查和严格 Clippy 通过。
- 使用 MUA、LittleSkin 的拖拽文本和非法输入样例验证纯解析函数。
- 发布构建生成 Linux x86-64 二进制 `src-tauri/target/release/mcuglauncher`。已同步到现有 Hyprland 启动项，使用 `cmp` 核对一致。

## 待实机验证

- 浏览器拖入账号弹窗时的三个登录页签切换、来源确认及实际登录。
- Linux 主窗口和 Windows、macOS 导入窗口的系统文件拖放、下载任务完成和新实例登记。
