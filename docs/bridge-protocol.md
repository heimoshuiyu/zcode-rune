# ZCode Rune Phase 1 — Bridge NDJSON 协议与 Local Host 接入契约

状态：Wave 1 契约（实现前定稿）
ZCode 基线：`/workspace/ZCode` @ `82a618d43999f50b22115cfba5d602ec2c6b9e8b`（v4.2.0，工作区 clean）
分析方式：只读源码检查；未修改 `/workspace/ZCode` 与 `/workspace/rune`。
目标实现位置：`/workspace/zcode-rune/bridge/`（本文只定义契约与设计，不包含实现代码）。

---

## 1. 结论：Local Host 的可行路线

### 1.1 方案对比（全部基于 82a618d4 源码）

| 方案 | 结论 | 依据 / 原因 |
|---|---|---|
| 直接复用 `packages/desktop/src/host/index.ts`（Electron utilityProcess 入口）跑纯 Node | **不采用** | 入口顶层即解构 `const { parentPort } = process`（`packages/desktop/src/host/index.ts:290`），随后 `credentialCipherBridge`、`hostNetworkCapture` 立即使用 `parentPort`（:291-295），:3280 直接 `parentPort.on("message", ...)`。它依赖 Electron `MessagePortMain`（`host/electronPort.ts:1-30` 仅把 Electron 端口适配为 RPC `MessagePortLike`）与 Main 进程的 38+ 种 HostMessageTypes / 58+ 种 HostResponseTypes 私有消息（例如 `InitLocal` :4159、`CredentialCipherRequest` :4471、浏览器/插件/扩展桥）。纯 Node 没有 `process.parentPort`，shim 必须实现整套 Main 协议与系统密钥桥，成本高且脆弱；且 Phase 1 不需要 Desktop 独有服务。 |
| 直接调用 `@zcode/services/node` 的 `createLocalServices()`（**选定**） | **采用：最小薄桥** | `createLocalServices`（`packages/services/src/node.ts:1261`）是纯 Node 装配函数，不 import Electron；`parentPort` 是可选项（仅 BroadcastService 跨窗口中转，`broadcastService.ts:69-74` 传 null/缺省即降级为进程内）。它一次性装配 Project/Task/Agent/Model/File/Git/Terminal/Provider 等服务，且 `zcodeAgentService` 内部已经接好 `prepareSessionCreation`、`resolveSessionDirectories`、`prepareProjectExecution`（node.ts:2407-2460、2826-2860）。桥只需：起服务 → 取 `IZCodeAgentService` 的**可信 connection scope** → 把 v4 实时协议映射为小 NDJSON 契约。 |
| 使用 `packages/server`（entry-http / entry-stdio） | **不采用** | `entry-stdio`（`packages/server/src/entry-stdio.ts`）与 `stdio.ts` 走的是 `@zcode/rpc` 的二进制/VQL SocketProtocol（发 `zcode-hello` 文本行握手后切二进制帧，`stdio.ts:45-97`），不是 NDJSON；entry-http 的 `/ws` 同样暴露 `@zcode/rpc` ChannelServer（`http.ts:91-134`），Rust 侧要实现整套 VQL/tag/base64/13 字节帧编解码与 ChannelClient 才能用，违背"薄桥"。且 `createServerHostServices` 以 `standalone-server` authority 启动（node.ts:3694），语义与桌面本地 Local Host 不同。 |
| 直接 spawn `zcode.cjs app-server --stdio` | **不采用** | app-server 是 Agent 后端 runtime（`packages/shared/src/zcode-agent-runtime.ts:31` `spawnArgs:["app-server","--stdio"]`），由 `ZCodeAgentProcessManager` 在 services 内部按 workspace 管理（`zcodeAgentService.ts`）。直连会绕过 project/task-index SQLite、模型 Registry、凭据、文件/Git 服务，且其 stdout 是 ZCode Protocol / 内部事件（zcode-deps-prep 实测启动即输出 NDJSON `storageState` 并触发 27 个迁移），不是本契约的 Bridge NDJSON；还需自己实现其私有协议与进程生命周期。桥内部仍然通过 services 间接启动它。 |

### 1.2 选定架构：`@zcode/services/node` + 单个可信 V4 connection scope

```
Rune (Rust/Tauri or any UI)
   ⇅ NDJSON over stdin/stdout (this document)
Node 26 bridge  /workspace/zcode-rune/bridge
   ├─ createLocalServices()  (in-process ServiceCollection, no Electron / no RPC socket)
   ├─ createZCodeAgentConnectionScope(rawAgent, {connectionId, clientMode:"desktop-continuous", role:"trusted-host-relay"})
   ├─ services.get(IProjectService / IZCodeAgentService(scope.service) / IZCodeTaskService /
   │              IModelSelectionService / IFileService / IGitService / IBroadcastService)
   ├─ onDynamicConversationFrame(workspace) -> TopicWireFrameAssembler -> logical frames -> session.snapshot/delta
   └─ services internally spawn zcode-cli app-server --stdio per workspace
```

关键源码依据：
- `ServiceCollection.register/get/getOptional`：`packages/services/src/collection.ts:16-34`。
- `createZCodeAgentConnectionScope`：`packages/services/src/zcode-agent/zcodeAgentConnectionScope.ts:265-330`。**必须用 scope.service 而不是 raw service**：scope 注入 trusted carrier（connectionId/clientMode）并做订阅 ownership 过滤；`conversationRowsRangeV4` 等方法无 trusted carrier 会抛 `fault.conversation.rowsRangeConnectionUntrusted`（`zcodeAgentService.ts:7500`），`queryConversationCommandsV4` 同样要求 trusted（:7328）。`role:"trusted-host-relay"` 时 scope 视为已完成 hello 握手（`zcodeAgentConnectionScope.ts:284-286`）。
- v4 下行帧以 wire candidate 形式从 `onDynamicConversationFrame(workspace)` 发出（`zcodeAgent.ts:1107`；`zcodeAgentConnectionScope.ts:916-920`），逻辑帧包在 wire complete/fragment 壳里（`shared/src/zcode-protocol-v4/wire.ts:10-50`）。桥用 `TopicWireFrameAssembler<ConversationTopicFrame>`（`wire-assembler.ts:144+`，schema `conversationTopicFrameSchema` transport.ts:208）重组，再转成本协议事件。
- 订阅 RPC 的响应只含 ACK（`transport.ts:486-498` 注释：initial snapshot/resume 由 post-response notification 在 response line 之后发出）；桥必须保持相同顺序，并像 UI 的 `ackActivationBarrier` 一样缓存 ACK 前的 wire frames。

### 1.3 Live 启动序列（实现契约）

```ts
// 仅在非 --demo 路径动态 import，--demo 不加载 ZCode 模块，因此不依赖 node_modules/账号/API key
import {
  createLocalServices,
  createSettingService,
  disposeServiceResourcesAndWait,
  getAppConfigDir,
  getCredentialsFilePath,
  migrateApplicationStorage,
  materializeZCodeBuiltinProviderConfig,
  IZCodeAgentService, IProjectService, IZCodeTaskService, IModelSelectionService,
  IFileService, IGitService, IBroadcastService, IProviderSettingsService,
  createZCodeAgentConnectionScope,
} from "@zcode/services/node";
// createServerCredentialCipher 从 @zcode/shared/credential-security 导出（entry-stdio.ts 即如此导入）
import { createServerCredentialCipher } from "@zcode/shared/credential-security";

// 1) 内置 Provider 配置：仓库源文件 config/provider/zcode-builtin.test.json (dev) 或 zcode-builtin.json (prod)
//    通过 materializeZCodeBuiltinProviderConfig({environmentConfigRoot: getAppConfigDir(), content}) 物化，
//    或直接把已验证的 release JSON 路径作为 zcodeBuiltinProviderConfigFilePath 传入。
// 2) 存储迁移（entry-stdio.ts:76 同款顺序）
await migrateApplicationStorage(await createSettingService().get());
// 3) 无桌面 keyring 依赖的服务端凭据 cipher（shared/credential-security/systemCredentialCipher.ts:685）
//    需要 ZCODE_CREDENTIAL_SECRET / ZCODE_CREDENTIAL_SECRET_FILE，或 config 目录下 32–4096B 私有 credential-secret。
const credentialCipherProvider = await createServerCredentialCipher({
  filePath: getCredentialsFilePath(),
  env: process.env,
});
// 4) 关键：注入 bridge 自己的 Agent 启动 resolver，不依赖 process.cwd()
const services = createLocalServices({
  credentialCipherProvider,
  zcodeBuiltinProviderConfigFilePath,
  // 也可设 ZCODE_AGENT_SERVER_COMMAND + ZCODE_AGENT_SERVER_ARGS_JSON 交给默认 resolver（见 1.4）
  zcodeAgentCommandResolver: (context) => ({
    command: getZcodeCliRunner(),           // 例：ZCode 的 node_modules/.bin/tsx 或 process.execPath
    args: [...getZcodeCliPrefixArgs(), "app-server", "--stdio"],
    cwd: context.workspacePath,
  }),
  // 不传 parentPort：BroadcastService 走进程内降级，直接订阅 services.get(IBroadcastService).onMessage
});
// 5) 单一可信 v4 连接 scope
const rawAgent = services.get(IZCodeAgentService);
const scope = createZCodeAgentConnectionScope(rawAgent, {
  connectionId: `rune-bridge-${crypto.randomUUID()}`,
  clientMode: "desktop-continuous",
  role: "trusted-host-relay",
});
const agent = scope.service;
// 6) 其余服务直接从 services.get(...) 取：IProjectService / IZCodeTaskService /
//    IModelSelectionService / IFileService / IGitService / IBroadcastService
```

退出：stdin EOF / SIGINT / SIGTERM 时停止所有 replay timer → `await scope.dispose()` → `await disposeServiceResourcesAndWait(services)` → exit 0。

### 1.4 Agent runtime 启动命令（已核实）

- 默认 resolver：`resolveDefaultZCodeAgentCommand`（`packages/services/src/zcode-agent/zcodeAgentProcessManager.ts:442`）优先读取环境变量 `ZCODE_AGENT_SERVER_COMMAND` 与 `ZCODE_AGENT_SERVER_ARGS_JSON`（:442-451）。
- 否则 `resolveBundledWorkspaceZCodeAgentCommand`（:357）从 **process.cwd() 向上** 查找 `apps/zcode-cli/packages/cli/dist/zcode.cjs` 或 `apps/zcode-cli/packages/cli/src/main.ts` + `node_modules/.bin/tsx`；`findUpward`（:311-322）只看 cwd，因此桥若在 `/workspace/zcode-rune` 启动且 cwd 不是 ZCode 仓库，默认 resolver 会落空。**桥必须显式注入 `zcodeAgentCommandResolver`（或启动前设置上述 env）**。
- 支持形态（对 `ZCODE_AGENT_RUNTIME`，`shared/src/zcode-agent-runtime.ts:26-40`）：
  1. 源码：`tsx <ZCode>/apps/zcode-cli/packages/cli/src/main.ts app-server --stdio`；
  2. 构建产物：`node <ZCode>/apps/zcode-cli/packages/cli/dist/zcode.cjs app-server --stdio`；
  3. 原生/部署 binary：`GLM_BINARY_PATH` 或 `ZCODE_AGENT_SERVER_COMMAND` 直接指定。
- 当前机器状态（据 `docs/env-prep.md`，zcode-deps-prep 完成）：
  - Node `v26.14.0`；ZCode `pnpm install` 已完成（exit 0，`node_modules` 1.8G；ssh2 可选 crypto 原生绑定失败但不影响）；
  - CLI 构建产物 **已存在**：`/workspace/ZCode/apps/zcode-cli/packages/cli/dist/zcode.cjs`（16,066,201 B，`node ... --version` → `0.18.4`；注意是 cli package 版本，不是根包 4.2.0）；
  - 桌面 Host 构建产物 `packages/desktop/out/host/index.js` 也已生成，但 zcode-deps-prep 实测 bare `node out/host/index.js` 直接报 `TypeError: Cannot read properties of undefined (reading 'on')`（即 `parentPort.on`，`src/host/index.ts:290`），印证 §1.1 不可复用；
  - 因此 live bridge 的 resolver 应显式指向 `dist/zcode.cjs`：
    `command: process.execPath, args: ["/workspace/ZCode/apps/zcode-cli/packages/cli/dist/zcode.cjs", "app-server", "--stdio"], cwd: context.workspacePath`（或设置 `ZCODE_AGENT_SERVER_COMMAND=process.execPath` + `ZCODE_AGENT_SERVER_ARGS_JSON='["/workspace/ZCode/apps/zcode-cli/packages/cli/dist/zcode.cjs","app-server","--stdio"]'`）；
  - `--demo` 仍必须不加载任何 `@zcode/*` / 不读取这些产物，保持零依赖离线可运行。

### 1.5 运行环境注意事项（Live）

- **数据目录**：默认 `~/.zcode`（`getZCodeDataRootDir()` = `getDataBaseDir()/.zcode`，paths.ts:90）。zcode-deps-prep 实测直接运行 `zcode.cjs app-server` 会在 `$HOME/.zcode` 初始化 db/log/provider runtime 并执行 27 个迁移；测试 live bridge 必须同时隔离 **`HOME`** 与 **`ZCODE_DATA_BASE_DIR`** 到 `/tmp/zcode-rune/...` 临时目录（他们已清理探针留下的 `~/.zcode`）；不要让开发测试污染真实 `~/.zcode`。注意 ZCode CLI 是否只认 `ZCODE_DATA_BASE_DIR` 未单独实测，因此 HOME + ZCODE_DATA_BASE_DIR 一起隔离最稳。
- **凭据**：`createServerCredentialCipher` 在无 `ZCODE_CREDENTIAL_SECRET(_FILE)` 且无 keyring 文件的纯 headless 环境会抛 `CREDENTIAL_SECURE_STORAGE_UNAVAILABLE`（systemCredentialCipher.ts:685-704）。live bridge 需要准备 `credential-secret` 或环境变量；无账号/API key 时仍可启动控制面与本地项目/会话列表，但无法真实调用模型。
- **原生依赖**：`node:sqlite` 为 Node 内置（ZCode 用 `node:sqlite`，Node 26 可用）；`node-pty` 仅在终端服务真正使用时动态 import（terminalService.ts:17,33）；`@napi-rs/keyring` 由 `credentialCipherProvider` 路径规避。
- **鉴权边界**：live 桥只服务本机，不监听网络端口；不实现 ZCode Desktop 的 Main/窗口/扩展/浏览器/远控能力。安全上，files/git 桥应把路径限制在已打开项目 roots 或 session workspace 之内（见 §5.8/5.9），防止任意路径读取。

---

## 2. 传输与消息信封（Bridge NDJSON v1）

### 2.1 帧规则

- 传输：子进程 `stdin`（请求）/ `stdout`（响应与事件），UTF-8，**每行恰好一个 JSON 值 + `\n`**，不得多行 pretty-print，不得向 stdout 写日志/ANSI。日志、ZCode console 输出一律重定向到 stderr（仿 `packages/server/src/entry-stdio.ts:20-28`）。
- 请求行建议上限 1 MiB；bridge 不设人为的事件行上限（v4 单逻辑帧上限 16 MiB，`core.ts:73-90`）。
- bridge 对每个事件/响应一次写完一行并 flush；stdout 背压时（`write()` 返回 false）暂停 demo replay / 队列发送，等待 `drain`，不丢事件。
- 并发：请求可并发处理，响应可按任意顺序返回，用 `id` 关联；同一 `id` 同时只允许一个 in-flight 请求。事件可与请求响应任意交错，但同一 session 的 `session.snapshot` 必须先于该 subscriptionId 的所有 `session.delta`；同一事件数组内的 delta 必须按数组顺序应用。
- 连接生命周期：bridge 启动完成（服务就绪）后先发一条 `bridge.ready` 事件；之前到达的请求排队，不返回 not_ready。启动致命失败发 `bridge.error`（fatal=true）后非零退出。单连接单客户端模型；stdin 关闭即清理退出。

### 2.2 请求 / 响应 / 错误 / 事件

请求（Client → Bridge）：
```json
{"id":1,"method":"projects.list","params":{"includeDeleted":false}}
```
- `id`：JSON 安全整数（uint53，推荐从 1 递增）。
- `method`：字符串，见 §5。
- `params`：对象；无参数方法可省略或传 `{}`。

成功响应（Bridge → Client）：
```json
{"id":1,"result":{"projects":[]}}
```

错误响应（Bridge → Client）：
```json
{"id":1,"error":{"code":"zcode.command_rejected","message":"createSession rejected","details":{"ack":{"commandId":"0190...","status":"rejected","reasonCode":"fault.model.notConfigured","revisionAtDecision":0}},"retryable":false}}
```
- 若整行不是合法 JSON 或无有效 id，使用 `"id":null`（仅此情况 id 为 null）。
- 成功响应只有 `result`，错误响应只有 `error`，二者不共存。

事件（Bridge → Client，**无 id、无 method**）：
```json
{"event":"session.status","params":{"sessionId":"sess_01","workspacePath":"/workspace/zcode-rune","subscriptionId":"sub_1","revision":7,"phase":"running","sessionEnded":false,"canStop":true,"stopState":"stoppable","stopTargetKind":"assistant","activeWorkCount":1,"hasBackgroundWork":false,"title":"New chat","titleSource":"default","provider":"zai","model":"glm-4.7","thought":"high","mode":"build","lastError":null,"pendingInteraction":null}}
```

### 2.3 错误码表

| code | 触发 | details |
|---|---|---|
| `bridge.invalid_json` | 请求行不是合法 JSON | `{line?:number, cause?:string}` |
| `bridge.invalid_request` | 缺 id/method、id 非整数、重复 in-flight id | `{reason:string}` |
| `bridge.invalid_params` | params 校验失败 | `{issues: Array<{path:string, message:string}>}` |
| `bridge.method_not_found` | 未知 method（含 live 模式调用 demo.*） | `{method:string}` |
| `bridge.not_ready` | 保留（正常不返回，请求会排队） | `null` |
| `bridge.internal_error` | 桥自身未预期异常 | `{stack?:string}` |
| `zcode.session_not_found` | 本地索引中不存在该 session | `{sessionId, workspacePath?}` |
| `zcode.project_not_found` | projectId 不存在 | `{projectId}` |
| `zcode.session_not_subscribed` | `models.select` 带 sessionId 但桥未持有该会话的 active 订阅（无法取得 baseRevision） | `{sessionId}` |
| `zcode.path_outside_workspace` | files.* 路径不在允许 roots/session workspace 内 | `{path, allowedRoots}` |
| `zcode.command_rejected` | v4 CommandAck 状态为 rejected/stale/failed/noop 且操作必须成功才返回 result（如 sessions.create/models.select） | `{ack: CommandAck}` |
| `zcode.runtime_unavailable` | Agent 子进程无法启动/不可用（含 `ZCODE_AGENT_RUNTIME_UNAVAILABLE`） | `{workspaceKey?:string, cause?:string}` |
| `zcode.upstream_error` | 其他 ZCode service 抛错（Zod、Git、FS 等） | `{cause?:string, code?:string}` |

Rust/TS 错误类型：
```ts
export interface BridgeError {
  code: string;
  message: string;
  details?: unknown;
  retryable?: boolean;
}
```
```rust
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BridgeError {
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retryable: Option<bool>,
}
```

---

## 3. 规范共享类型（Bridge 自有，camelCase）

```ts
export type BridgeMode = "live" | "demo";
export type SessionPhase = "draft" | "prewarming" | "running" | "completedSuccess" | "completedInterrupted" | "error";
export type MembershipRole = string;

export interface ModelSelection {
  providerId: string;
  modelId: string;
  options?: { reasoningLevel?: string };
}

export interface ProjectRootInfo { rootPath: string; position: number; isPrimary: boolean; }
export interface ProjectSummary {
  id: string;
  name: string;
  nameOverridden: boolean;
  hostId: string;                       // 本地固定 "local"
  roots: ProjectRootInfo[];
  primaryRoot: string | null;
  primaryRootStatus?: "available" | "missing" | "unavailable";
  pinned: boolean;
  deleted: boolean;
  position: number;
  createdAt: number;                    // unix ms
  updatedAt: number;
  sessionCount: number;                 // 非删除 task 数（不含 archived? 含 archived，见说明）
  lastActivityAt: number | null;
}

export interface SessionSummary {
  sessionId: string;
  projectId: string | null;
  hostId: string;                       // "local"
  workspacePath: string;
  workspaceIdentity?: string;
  cwd?: string;                         // worktree task 的 cwd（与 workspacePath 不同时出现）
  worktreeRoot?: string;
  title: string;
  titleOverridden: boolean;
  createdAt: number;
  updatedAt: number;
  archived: boolean;
  pinned: boolean;
  unreadAt?: number;
  provider?: string;
  model?: string;
  thoughtLevel?: string;
  status?: "running" | "completed" | "error"; // ZCodeTaskPersistStatus
  phase?: SessionPhase;                 // 已知的 live phase（demo 总是提供）
  lastError?: { code?: string; message: string; traceId?: string } | null;
}
```

字段映射（live）：
- `ProjectSummary` ← `VirtualProject`（`services/src/project/contract.ts:6-23`；`ProjectRoot` :1-5）+ `primaryRootStatus`；`sessionCount/lastActivityAt` 由 `projectService.readTree({includeTasks:true})` 的 `tree.tasks` 按 `projectId` 聚合（`ProjectTask = ZCodeTaskMeta & {projectId,hostId,pinned,archived}`，`project-storage/contract.ts:29-43`）。`sessionCount` 统计 `includeDeleted=false` 下的全部任务（含 archived）；`lastActivityAt` 取任务 `updatedAt` 最大值或 null。
- `SessionSummary` ← `ProjectTask/ZCodeTaskMeta`（`shared/src/zcode-task-types-core.ts:276-373`）：`sessionId=taskId`，`titleOverridden = titleOverridden===true`，`status=meta.status`，`lastError` 取 `{code,message,traceId}`，`phase` 仅有 active 订阅或 demo 时填充。

---

## 4. 事件契约（Bridge → Client）

### 4.1 `bridge.ready`

参数对象 `BridgeInfo`：
```ts
export interface BridgeCapabilities {
  streaming: boolean;
  permissions: boolean;
  files: boolean;
  git: boolean;
  demo: boolean;
}
export interface BridgeInfo {
  protocolVersion: 1;
  bridgeVersion: string;   // semver，例如 "0.1.0"
  mode: BridgeMode;
  zcodeVersion: string;    // live: ZCODE_VERSION "4.2.0"；demo: "demo-4.2.0"
  zcodeCommit?: string;    // live: "82a618d4"
  pid: number;
  startedAt: number;       // unix ms
  capabilities: BridgeCapabilities;
}
```
```json
{"event":"bridge.ready","params":{"protocolVersion":1,"bridgeVersion":"0.1.0","mode":"live","zcodeVersion":"4.2.0","zcodeCommit":"82a618d4","pid":41230,"startedAt":1797657361308,"capabilities":{"streaming":true,"permissions":true,"files":true,"git":true,"demo":false}}}
```
`bridge.ready` 只发一次（demo 模式 `mode:"demo", capabilities.demo:true`）。

### 4.2 `bridge.error`

用于非请求作用域的异步/后台错误（例如 agent 进程崩溃、wire 帧组装 fail-closed、demo fixture 加载失败）。请求作用域错误必须走 §2.2 的 error 响应。
```ts
export interface BridgeErrorEvent {
  code: string;                 // 建议前缀 zcode.runtime_ / bridge.internal_ / proto.
  message: string;
  requestId?: number | null;
  fatal: boolean;               // true 表示 bridge 即将退出
  details?: unknown;
}
```
```json
{"event":"bridge.error","params":{"code":"zcode.runtime_exited","message":"zcode agent process exited unexpectedly (code 1)","requestId":null,"fatal":false,"details":{"workspacePath":"/workspace/zcode-rune","exitCode":1}}}
```

### 4.3 `session.snapshot`

当 `session.subscribe` 以 snapshot 模式建立订阅（或 runtime 重启后桥自动重订）时发送。payload 内嵌 **原样 ZCode v4 `ConversationSnapshot` JSON**（schema：`shared/src/zcode-protocol-v4/snapshot.ts:559-609`，所有字段 camelCase，不重命名）。
```ts
export interface SessionSnapshotEvent {
  sessionId: string;
  workspacePath: string;
  workspaceIdentity?: string;
  subscriptionId: string;
  topic: string;                // "conversation/<sessionId>"
  logEpoch: string;
  fromSeq: number;              // snapshot 帧恒为 0
  toSeq: number;
  sentAt: number;
  snapshot: ConversationSnapshot; // 见 §6.1
}
```
```json
{"event":"session.snapshot","params":{"sessionId":"sess_01","workspacePath":"/workspace/zcode-rune","subscriptionId":"sub_7f3a","topic":"conversation/sess_01","logEpoch":"epoch_ab12","fromSeq":0,"toSeq":12,"sentAt":1797657361308,"snapshot":{"protocolVersion":1,"sessionId":"sess_01","logEpoch":"epoch_ab12","seq":12,"revision":5,"control":{"phase":"running","sessionEnded":false,"canStop":true,"stopState":"stoppable","stopTargetKind":"assistant","activeWorks":[{"kind":"primaryTurn","startedAt":1797657360000}],"lastError":null,"apiRetry":null},"availability":{"fork":{"allowed":false,"reasonCode":"session.busy"},"compact":{"allowed":true},"switchModelConfig":{"allowed":true},"setFollowupMode":{"allowed":true},"queueEdit":{"allowed":true},"sendQueuedNow":{"allowed":true},"pauseGoal":{"allowed":false,"reasonCode":"goal.none"},"resumeGoal":{"allowed":false,"reasonCode":"goal.none"}},"inputRouting":{"mode":"enqueue"},"meta":{"title":"实现 Local Host 桥","titleSource":"generated"},"config":{"modelSelection":{"providerId":"zai","modelId":"glm-4.7","options":{"reasoningLevel":"high"}},"provider":"zai","model":"glm-4.7","thought":"high","thoughtLevels":["low","medium","high"],"followupMode":"queue","mode":"build","planEnabled":false},"modelTransition":null,"usage":{"contextWindow":{"usedTokens":1840,"maxTokens":200000,"autoCompactThresholdTokens":160000},"cumulative":{"inputTokens":1200,"outputTokens":640,"cacheReadTokens":0,"cacheWriteTokens":0}},"queue":{"items":[],"autoDrain":true},"pendingInteractions":[{"interactionId":"int_01","kind":"permission","anchorRowId":4,"createdAt":1797657361200,"payload":{"kind":"permission","toolCallId":"call_bash_1","toolName":"bash","summary":"Run pnpm test","detail":{"command":"pnpm test"},"freeText":true,"options":[{"optionId":"allow","label":"Allow once","kind":"allowOnce"},{"optionId":"allowAlways","label":"Always allow","kind":"allowAlways"},{"optionId":"deny","label":"Deny","kind":"deny"}]}}],"pendingCommands":[],"backgroundWorks":[],"goal":null,"plan":null,"latestFileChanges":null,"workspaceHookAdmission":null,"rows":{"window":[{"rowId":1,"turnId":"turn_1","createdAt":1797657360000,"createdAtSeq":1,"kind":"turnHeader","origin":"userInput","executionKind":"agent","state":"running","startedAt":1797657360000},{"rowId":2,"turnId":"turn_1","createdAt":1797657360010,"createdAtSeq":2,"kind":"userInput","origin":"realUser","inputKind":"sendText","text":"帮我检查这个仓库并跑测试","sourceCommandId":"cmd_1"},{"rowId":3,"turnId":"turn_1","createdAt":1797657360400,"createdAtSeq":3,"kind":"reasoning","text":"先列目录，再运行测试。","state":"complete","durationMs":390},{"rowId":4,"turnId":"turn_1","createdAt":1797657360900,"createdAtSeq":4,"kind":"toolCall","assistantResponseId":"resp_1","toolCallId":"call_bash_1","toolName":"bash","status":"pendingApproval","inputText":"{\"command\":\"pnpm test\"}","input":{"command":"pnpm test"},"approvalInteractionId":"int_01"}],"totalCount":4,"firstRowId":1}}}}
```
（示例为单行 JSON；上面 events 实际发送时必须压成一行。）

### 4.4 `session.delta`

一帧 logical v4 frame 的 `payload.kind === "deltas"` 对应一条 `session.delta`；payload.deltas 是 v4 `ConversationDelta[]`（schema `delta.ts:113-190`），原样透传、顺序不变。`fromSeq > 0` 的 snapshot resume 帧也折叠为 `session.snapshot`（若桥支持 base.resume 则按帧 payload kind 映射：snapshot→session.snapshot，deltas→session.delta）。
```ts
export type StreamablePath = "text" | "inputText" | "output.text" | "summaryText";
export type ConversationDelta =
  | { op: "row.appended"; row: ConversationRow }
  | { op: "row.upserted"; row: ConversationRow }
  | { op: "row.removed"; fromRowId: number }
  | { op: "row.delta"; rowId: number; path: StreamablePath; append: string }
  | { op: "state.updated"; patch: StatePatch }
  | { op: "workflowRun.updated"; /* v4 delta.ts:161-185 */ }
  | { op: "workflowRun.removed"; runId: string; revision: number }
  | { op: "pluginUi.resourceUpdated" | "pluginUi.resourceListChanged" | "pluginUi.instanceClosed" | "pluginUi.appToolCall"; /* live-only，桥可原样透传 */ };

export interface SessionDeltaEvent {
  sessionId: string;
  workspacePath: string;
  workspaceIdentity?: string;
  subscriptionId: string;
  topic: string;
  fromSeq: number;
  toSeq: number;
  sentAt: number;
  deltas: ConversationDelta[];
}
```
```json
{"event":"session.delta","params":{"sessionId":"sess_01","workspacePath":"/workspace/zcode-rune","subscriptionId":"sub_7f3a","topic":"conversation/sess_01","fromSeq":12,"toSeq":15,"sentAt":1797657361400,"deltas":[{"op":"row.delta","rowId":5,"path":"text","append":"## 结论\n\n先修复桥的权限回执顺序。\n\n"} ,{"op":"row.upserted","row":{"rowId":4,"turnId":"turn_1","createdAt":1797657360900,"createdAtSeq":4,"kind":"toolCall","assistantResponseId":"resp_1","toolCallId":"call_bash_1","toolName":"bash","status":"success","inputText":"{\"command\":\"pnpm test\"}","input":{"command":"pnpm test"},"output":{"output":"Tests: 12 passed","display":{"kind":"bash_output","output":"Tests: 12 passed"}},"endedAt":1797657361390}},{"op":"state.updated","patch":{"revision":6,"pendingInteractions":[],"control":{"phase":"running","sessionEnded":false,"canStop":true,"stopState":"stoppable","stopTargetKind":"assistant","activeWorks":[{"kind":"primaryTurn","startedAt":1797657360000}],"lastError":null,"apiRetry":null}}}]}}
```
说明：`toolCall.output` 的 schema 在 `shared/src/zcode-protocol-v4/toolDisplay.ts`（`toolOutputSchema`/progress/display union）；`row.delta` 仅对 streaming 态行的 `text`/`inputText`/`output.text`/`summaryText` 追加；`state.updated.patch` 是**键级整体替换**（`delta.ts:40-70`），缺席键保持不变，绝不深合并。完整 StatePatch 键集：`runtimeInitialization, revision, control, sharedContextImport, availability, inputRouting, meta, config, modelTransition, usage, queue, pendingInteractions, pendingCommands, backgroundWorks, activitySummaryDismissed, activityAvatarDismissed, completedActivityCount, subagents, workflowRuns, goal, plan, latestFileChanges, workspaceHookAdmission, workspaceMcpAdmission`。

### 4.5 `session.status`

由 snapshot 与每次 delta 后桥内的规范化状态派生；**字段变化时**发送（允许合并；客户端以最后一条及 `revision` 为准）。`phase` 直接取 `snapshot.control.phase`（`sessionPhaseSchema` snapshot.ts:29-40），不是另造状态机。
```ts
export interface SessionStatusEvent {
  sessionId: string;
  workspacePath: string;
  workspaceIdentity?: string;
  subscriptionId: string;
  revision: number;                 // snapshot.revision 或 state.updated.patch.revision
  phase: SessionPhase;
  sessionEnded: boolean;            // control.sessionEnded
  canStop: boolean;                 // control.canStop
  stopState: "idle" | "stoppable" | "stopping";
  stopTargetKind: string;           // "assistant"|"tool"|"subagent"|"compact"|"goalVerifier"|"goalContinuation"|"turnSteer"|"mixed"|"unknown"
  activeWorkCount: number;          // control.activeWorks.length
  hasBackgroundWork: boolean;       // backgroundWorks.some(w => w.status === "running")
  title: string;
  titleSource: "default" | "generated" | "custom";
  provider: string;
  model: string;
  thought: string;
  mode: string;                     // config.mode，如 "build"|"plan"|"yolo"
  lastError: SessionErrorInfo | null;
  pendingInteraction: { permissionCount: number; userInputCount: number } | null;
}
```
```json
{"event":"session.status","params":{"sessionId":"sess_01","workspacePath":"/workspace/zcode-rune","subscriptionId":"sub_7f3a","revision":6,"phase":"running","sessionEnded":false,"canStop":true,"stopState":"stoppable","stopTargetKind":"assistant","activeWorkCount":1,"hasBackgroundWork":false,"title":"实现 Local Host 桥","titleSource":"generated","provider":"zai","model":"glm-4.7","thought":"high","mode":"build","lastError":null,"pendingInteraction":null}}
```

### 4.6 `session.permission`

桥对 `pendingInteractions`（snapshot 初值 + 每次 `state.updated.patch.pendingInteractions` 整键替换后）按 `interactionId` 做差集：
- 新出现 → `action:"request"`，携带完整 `PendingInteraction`（含 `payload`；schema `snapshot.ts:347-391`，permission payload :273-295，userInput payload :303-345）。
- 消失（被 resolveInteraction 或其他端解决）→ `action:"resolved"`，`interaction:null`。
- 同 interactionId 内容更新（如 autoResolution 倒计时变化）→ 再发一次 `request`（携带最新 interaction），客户端按 interactionId 覆盖。
```ts
export interface SessionPermissionEvent {
  sessionId: string;
  workspacePath: string;
  workspaceIdentity?: string;
  subscriptionId: string;
  action: "request" | "resolved";
  interactionId: string;
  kind: "permission" | "userInput" | "workspaceHookReview" | "pluginInstall";
  interaction: PendingInteraction | null; // action=request 时为完整对象；resolved 时为 null
}
```
```json
{"event":"session.permission","params":{"sessionId":"sess_01","workspacePath":"/workspace/zcode-rune","subscriptionId":"sub_7f3a","action":"request","interactionId":"int_01","kind":"permission","interaction":{"interactionId":"int_01","kind":"permission","anchorRowId":4,"createdAt":1797657361200,"payload":{"kind":"permission","toolCallId":"call_bash_1","toolName":"bash","summary":"Run pnpm test","detail":{"command":"pnpm test"},"freeText":true,"options":[{"optionId":"allow","label":"Allow once","kind":"allowOnce"},{"optionId":"allowAlways","label":"Always allow","kind":"allowAlways"},{"optionId":"deny","label":"Deny","kind":"deny"}]}}}}
```
```json
{"event":"session.permission","params":{"sessionId":"sess_01","workspacePath":"/workspace/zcode-rune","subscriptionId":"sub_7f3a","action":"resolved","interactionId":"int_01","kind":"permission","interaction":null}}
```

### 4.7 `projects.changed`

触发源：桥自身 `projects.open/remove`，以及 live 中 `IBroadcastService.onMessage` 收到 `channel === "state:projects"`（`projectService` 的 afterChange 调 `broadcastService.send({channel:"state:projects",payload:{}})`，node.ts:2340-2345；`BroadcastService.send` 对本地 emitter 同步 fire，broadcastService.ts:236-250）。客户端收到后调用 `projects.list` 重新拉取。
```ts
export interface ProjectsChangedEvent {
  reason: "opened" | "removed" | "restored" | "updated" | "reordered" | "unknown";
  projectId: string | null;
  at: number;
}
```
```json
{"event":"projects.changed","params":{"reason":"opened","projectId":"3c5d1f7e-9a54-4d8b-a58f-0e1d8b7f6a21","at":1797657361308}}
```

### 4.8 `sessions.changed`

触发源：
1. live：对每个有订阅/被操作的 workspace 订阅 `taskService.onDynamicWorkspaceEvent(workspace)`（`zcodeTaskService.ts:806`；adapter 转 taskIndexSyncer workspace emitter，`zcodeTaskServiceAdapter.ts:3239`），把 `type === "workspace_task_list_changed"`（`shared/src/zcode-task-types.ts:207-216`）映射为 `sessions.changed`；`taskMeta` 转为 `SessionSummary`（缺少 projectId 时桥从索引补查）。
2. 桥自身的 `sessions.create/rename/delete` 操作后（即使上游事件迟到，保证客户端一定能刷新）。
3. demo 模式内部状态变化。
```ts
export interface SessionsChangedEvent {
  workspacePath: string;
  workspaceIdentity?: string;
  sessionId: string | null;
  reason: "task_created" | "task_deleted" | "task_meta_changed" | "task_title_changed" | "task_status_changed" | "task_model_changed" | "task_archived" | "task_unarchived" | "task_pinned" | "task_unpinned" | "user_message_saved" | "assistant_message_saved" | "bridge_renamed" | "bridge_deleted" | "demo";
  session: SessionSummary | null;
  at: number;
}
```
```json
{"event":"sessions.changed","params":{"workspacePath":"/workspace/zcode-rune","sessionId":"sess_01","reason":"task_title_changed","session":{"sessionId":"sess_01","projectId":"3c5d1f7e-9a54-4d8b-a58f-0e1d8b7f6a21","hostId":"local","workspacePath":"/workspace/zcode-rune","title":"实现 Local Host 桥","titleOverridden":false,"createdAt":1797657360000,"updatedAt":1797657361400,"archived":false,"pinned":false,"provider":"zai","model":"glm-4.7","thoughtLevel":"high","status":"running"},"at":1797657361400}}
```

---

## 5. 方法契约（请求 → 响应）

所有 `session.*` 方法都携带 `sessionId + workspacePath`（`workspaceIdentity?` 本地通常省略），与底层 v4 target 一一对应，避免桥内隐式猜测。params 校验失败统一返回 `bridge.invalid_params`，下文不再逐个重复。

### 5.1 `hello` / `ping`

`hello` params：可选 `{client?: string, version?: string}`（忽略未知字段）。result：
```ts
export interface HelloResult { info: BridgeInfo; now: number; }
```
```json
{"id":1,"method":"hello","params":{"client":"zcode-rune","version":"0.1.0"}}
```
```json
{"id":1,"result":{"info":{"protocolVersion":1,"bridgeVersion":"0.1.0","mode":"demo","zcodeVersion":"demo-4.2.0","pid":41230,"startedAt":1797657361308,"capabilities":{"streaming":true,"permissions":true,"files":true,"git":true,"demo":true}},"now":1797657361400}}
```

`ping` params：可选 `{nonce?: string|number}`。result：`{pong: true, now: number, nonce?: string|number}`。
```json
{"id":2,"method":"ping","params":{"nonce":"abc"}}
```
```json
{"id":2,"result":{"pong":true,"now":1797657361410,"nonce":"abc"}}
```

### 5.2 `projects.list`

params：`{includeDeleted?: boolean}`（默认 false）。
result：`{projects: ProjectSummary[]}`，按 `position ASC, id ASC` 排序。
实现：live 用 `projectService.readTree({includeDeleted, includeTasks:true})` 或 `readProjects` + tasks 聚合；demo 读内存 fixtures。
```json
{"id":3,"method":"projects.list","params":{"includeDeleted":false}}
```
```json
{"id":3,"result":{"projects":[{"id":"3c5d1f7e-9a54-4d8b-a58f-0e1d8b7f6a21","name":"zcode-rune","nameOverridden":false,"hostId":"local","roots":[{"rootPath":"/workspace/zcode-rune","position":0,"isPrimary":true}],"primaryRoot":"/workspace/zcode-rune","primaryRootStatus":"available","pinned":true,"deleted":false,"position":0,"createdAt":1797657300000,"updatedAt":1797657360000,"sessionCount":4,"lastActivityAt":1797657361308}]}}
```

### 5.3 `projects.open`

params：`{path: string, name?: string}`。`path` 必须是绝对路径；live 校验目录存在（`saveProject` 会 stat 并抛 `project.directory-required`）。
- 无 `name` 且该 path 已是未删除项目 root：返回现有项目，不修改名称/roots/顺序（底层 `saveProject({roots:[path], reuseExistingRoot:true})`，`project-repository.ts:300-313`）。
- 无 `name` 且新路径：桥先查 readTree，存在则复用，否则 `saveProject({roots:[path], primaryRoot:path})`。
- 带 `name`：`saveProject({roots:[path], primaryRoot:path, name})`；若同路径已有项目，应传现有 `id` 更新而不是新建重复行（`SaveProjectInput.id` 是更新键，`project-repository.ts:295-298`）。
result：`{project: ProjectSummary, created: boolean}`；触发 `projects.changed {reason:"opened", projectId}`。
```json
{"id":4,"method":"projects.open","params":{"path":"/workspace/zcode-rune"}}
```
```json
{"id":4,"result":{"created":false,"project":{"id":"3c5d1f7e-9a54-4d8b-a58f-0e1d8b7f6a21","name":"zcode-rune","nameOverridden":false,"hostId":"local","roots":[{"rootPath":"/workspace/zcode-rune","position":0,"isPrimary":true}],"primaryRoot":"/workspace/zcode-rune","primaryRootStatus":"available","pinned":true,"deleted":false,"position":0,"createdAt":1797657300000,"updatedAt":1797657360000,"sessionCount":4,"lastActivityAt":1797657361308}}}
```

### 5.4 `projects.remove`

params：`{projectId: string, purgeData?: boolean}`（`purgeData` 默认 false）。
- live：`projectService.deleteProject(projectId)` 软删除（幂等，`project/contract.ts:48-49`）；若 `purgeData:true`，接着调用 `projectService.deleteProjectData(projectId)`（要求已软删除且本机，契约 `contract.ts:66-69`）；返回 `purged` 标记。
- result：`{projectId: string, removed: true, purged: boolean}`；触发 `projects.changed {reason:"removed", projectId}`，并为该 workspace 发 `sessions.changed`（session=null, reason:"task_deleted"）或让客户端重拉 sessions。
```json
{"id":5,"method":"projects.remove","params":{"projectId":"3c5d1f7e-9a54-4d8b-a58f-0e1d8b7f6a21"}}
```
```json
{"id":5,"result":{"projectId":"3c5d1f7e-9a54-4d8b-a58f-0e1d8b7f6a21","removed":true,"purged":false}}
```

### 5.5 `sessions.list`

params：
```ts
export interface SessionsListParams {
  projectId?: string | null;   // 省略/null：不按项目过滤（null 不是"全局任务"过滤）
  workspacePath?: string;
  includeArchived?: boolean;   // 默认 true（ZCode 侧栏同时展示 archived 分组）
  includeDeleted?: boolean;    // 默认 false
}
```
result：`{sessions: SessionSummary[]}`。排序：`pinned DESC, updatedAt DESC, sessionId ASC`。
实现：live 用 `projectService.readTree({includeDeletedTasks: includeDeleted, includeTasks:true})`（`tree.tasks` 即 `ProjectTask[]`）；按 `projectId` / `task.workspacePath` 过滤；`archived===false` 过滤仅当 includeArchived=false；合并桥内 active 订阅已知的 `phase` 与 latest snapshot meta（title 等）。demo 返回内存列表。
```json
{"id":6,"method":"sessions.list","params":{"projectId":"3c5d1f7e-9a54-4d8b-a58f-0e1d8b7f6a21","includeArchived":true}}
```
```json
{"id":6,"result":{"sessions":[{"sessionId":"sess_01","projectId":"3c5d1f7e-9a54-4d8b-a58f-0e1d8b7f6a21","hostId":"local","workspacePath":"/workspace/zcode-rune","title":"实现 Local Host 桥","titleOverridden":false,"createdAt":1797657300000,"updatedAt":1797657361400,"archived":false,"pinned":true,"provider":"zai","model":"glm-4.7","thoughtLevel":"high","status":"running","phase":"running"}]}}
```

### 5.6 `sessions.create`

params：
```ts
export interface SessionsCreateParams {
  projectId?: string | null;       // 有值：projectService.prepareSession({projectId}) 固化为项目 root
  workspacePath?: string;          // 无 projectId 时可显式指定已有目录（不经 prepareSession）
  modelSelection?: ModelSelection; // 省略时用桥内 defaultSelection（models.select 无 sessionId 设置）
  firstMessage?: string;           // 有值：createSession.firstInput 一起提交；无值：创建 draft 会话
  mode?: "build" | "edit" | "plan" | "yolo" | "guarded";
  planEnabled?: boolean;
  sessionId?: string;              // 省略由桥生成 sess_<uuidv4>
}
export interface SessionsCreateResult {
  sessionId: string;
  projectId: string | null;
  workspacePath: string;
  workspaceIdentity?: string;
  additionalDirectories: string[];
  ackStatus: "accepted" | "duplicate";
}
```
live 流程（对应 v4 `createSession` 命令，schema `command.ts:89-131`；Host 装配 `zcodeAgentService.ts:4609-4636`、`zcodeTaskServiceAdapter.ts:1781-1815`）：
1. 目标目录：有 `projectId` → `await projectService.prepareSession({projectId})`；无 `projectId` 且无 `workspacePath` → `projectService.prepareSession()`（在 `~/.zcode/workspace/<ts>-<uuid>` 创建无项目对话目录，project/index.ts:275-305）；给了 `workspacePath` → 直接使用（projectId=null）。
2. 构造 `CommandEnvelope`：`commandId=uuidv7()`，`clientId="zcode-rune-bridge"`，`sessionId:null`，`type:"createSession"`，`issuedAt:Date.now()`，payload：
   `{sessionId: params.sessionId ?? "sess_"+randomUUID(), workspaceId: prepared.workspacePath, additionalDirectories, config:{ provider,model, thought?, modelSelection?, mode?, planEnabled? }, ...(firstMessage!==undefined ? {firstInput:{text:firstMessage, modelSelection?, mode?, planEnabled?}} : {}) }`
   （createSession schema 要求 `workspaceId`；本地 workspace key 即 `workspaceIdentity?.trim() || workspacePath`，无 remote identity 时就是 workspacePath。）
3. `agent.sendConversationCommandV4({...preparedTarget, projectId: prepared.projectId, envelope})`（桥梁使用 scope.service）。
4. ACK 校验：status 必须为 `accepted` 或 `duplicate` 且 `result.type==="createSession"` 且有 `result.sessionId`；否则返回 `zcode.command_rejected`（details.ack）。
5. 触发 `sessions.changed`（reason `task_created`）。draft 语义：无 firstMessage 时 CLI 建立 phase=draft 的纯内存会话（`snapshot.ts:31-35`），只在首次 `session.send` 后持久化进 tasks-index；桥重启后未发送的 draft 会消失。有 firstMessage 时直接持久化并进入 running。
6. 注意：桥不要在 createSession 之后额外调用 taskService.createTask；v4 createSession 由 Host 的 `prepareSessionCreation`（node.ts:2450-2458）在 ACK 链路里 reserve 任务行。
```json
{"id":7,"method":"sessions.create","params":{"projectId":"3c5d1f7e-9a54-4d8b-a58f-0e1d8b7f6a21","modelSelection":{"providerId":"zai","modelId":"glm-4.7","options":{"reasoningLevel":"high"}},"firstMessage":"帮我检查这个仓库并跑测试","mode":"build"}}
```
```json
{"id":7,"result":{"sessionId":"sess_8d6e5b2c-1111-4a2b-9f00-0d1e2f3a4b5c","projectId":"3c5d1f7e-9a54-4d8b-a58f-0e1d8b7f6a21","workspacePath":"/workspace/zcode-rune","additionalDirectories":[],"ackStatus":"accepted"}}
```

### 5.7 `sessions.rename` / `sessions.delete`

**rename** params `{sessionId, workspacePath, workspaceIdentity?, title: string}`。
live：`taskService.renameTask({taskId: sessionId, workspacePath, workspaceIdentity, title})`（`zcodeTaskService.ts:728`；adapter `zcodeTaskServiceAdapter.ts:3107`：写 tasks-index 并经 syncer 向运行中的 CLI 发 `renameSession` v4 命令）。result：`{session: SessionSummary}`。触发 `sessions.changed {reason:"bridge_renamed"}`（上游还会发 `task_title_changed`）。
```json
{"id":8,"method":"sessions.rename","params":{"sessionId":"sess_01","workspacePath":"/workspace/zcode-rune","title":"重构 NDJSON 桥"}}
```
```json
{"id":8,"result":{"session":{"sessionId":"sess_01","projectId":"3c5d1f7e-9a54-4d8b-a58f-0e1d8b7f6a21","hostId":"local","workspacePath":"/workspace/zcode-rune","title":"重构 NDJSON 桥","titleOverridden":true,"createdAt":1797657300000,"updatedAt":1797657361500,"archived":false,"pinned":false,"provider":"zai","model":"glm-4.7","thoughtLevel":"high","status":"running"}}}
```
**delete** params `{sessionId, workspacePath, workspaceIdentity?}`（Phase 1 只做任务列表软删除/隐藏；永久删除已归档会话的 `permanentlyDeleteArchivedTask` 属 Phase 2）。
live：`taskService.deleteTask({taskId: sessionId, workspacePath, workspaceIdentity})`（`zcodeTaskService.ts:707`；adapter :3041；内部经 syncer 向 CLI 发 `deleteSession` 并更新 tasks-index）。result：`{sessionId, deleted:true}`。触发 `sessions.changed {reason:"bridge_deleted", session:null}`。若桥持有该 session 订阅，收到/完成删除后应保留订阅直到主动 `session.unsubscribe` 或 CLI 关闭；不主动伪造 `row.removed`。
```json
{"id":9,"method":"sessions.delete","params":{"sessionId":"sess_01","workspacePath":"/workspace/zcode-rune"}}
```
```json
{"id":9,"result":{"sessionId":"sess_01","deleted":true}}
```

### 5.8 `session.subscribe` / `session.unsubscribe`

**subscribe** params：
```ts
export interface SessionSubscribeParams {
  sessionId: string;
  workspacePath: string;
  workspaceIdentity?: string;
  base?: { logEpoch: string; seq: number };  // 仅当客户端真持有该水位一致状态
  visibility?: "foreground" | "background";
}
export interface SessionSubscribeResult {
  sessionId: string;
  workspacePath: string;
  subscriptionId: string;
  mode: "snapshot" | "resume";
  logEpoch: string;
  topic: string;              // "conversation/<sessionId>"
  openTiming?: Record<string, unknown>; // 透传 ConversationSubscribeAck.openTiming
}
```
live 映射：在调用前确保 workspace 级 frame 监听已注册；调用 `agent.subscribeConversationV4({sessionId, workspacePath, workspaceIdentity?, base?, visibility?})`（`zcodeAgent.ts:1021`；实现 `zcodeAgentService.ts:7020`；返回 `{ack:{subscriptionId,mode,logEpoch,openTiming?}}`，schema `transport.ts:464-498`）。响应 `SessionSubscribeResult` 先写 stdout；随后把 ACK 前缓冲的该 topic 帧以及之后帧按 §4.3/4.4 转成 `session.snapshot`/`session.delta`，并在 snapshot/状态变化后发 `session.status` 与 `session.permission`。**同一 session 再次 subscribe 会替换旧订阅（底层 ownership key 按 workspace+topic），旧 subscriptionId 不再产生事件。** 
结果/事件示例见 §4.3-4.6 与 §4.4。
```json
{"id":10,"method":"session.subscribe","params":{"sessionId":"sess_01","workspacePath":"/workspace/zcode-rune"}}
```
```json
{"id":10,"result":{"sessionId":"sess_01","workspacePath":"/workspace/zcode-rune","subscriptionId":"sub_7f3a","mode":"snapshot","logEpoch":"epoch_ab12","topic":"conversation/sess_01"}}
```

**unsubscribe** params `{sessionId, workspacePath, workspaceIdentity?, subscriptionId: string}`。live：`agent.unsubscribeConversationV4({workspacePath, workspaceIdentity?, subscriptionId})`（参数类型 `ZCodeAgentConversationUnsubscribeParams` `zcodeAgent.ts:460-463`；scope 要求 trusted carrier + 订阅路由匹配，scope 内部 `withTrustedUnsubscribeRoute`，:903-916）。result：`{unsubscribed: true}`。此后不再发送该 subscriptionId 的事件（已写入 stdout 的在途行除外）。
```json
{"id":11,"method":"session.unsubscribe","params":{"sessionId":"sess_01","workspacePath":"/workspace/zcode-rune","subscriptionId":"sub_7f3a"}}
```
```json
{"id":11,"result":{"unsubscribed":true}}
```

### 5.9 `session.send`

params：
```ts
export interface SessionSendParams {
  sessionId: string;
  workspacePath: string;
  workspaceIdentity?: string;
  text: string;
  requestedDelivery?: "startNow" | "queue" | "guide"; // v4 sendText.requestedDelivery
  modelSelection?: ModelSelection;  // 省略时若桥有 defaultSelection 则带上，否则省略让 CLI 用会话配置
  mode?: "build" | "edit" | "plan" | "yolo" | "guarded";
  planEnabled?: boolean;
  commandId?: string;               // 幂等重试可复用；默认桥生成 uuidv7
}
export interface CommandAckResult { ack: CommandAck; } // §6.3
```
live：构造 `sendText` 信封（`command.ts:142-235`）：`{commandId: params.commandId ?? uuidv7(), clientId:"zcode-rune-bridge", sessionId, type:"sendText", issuedAt:Date.now(), payload:{text, ...(requestedDelivery?{requestedDelivery}:{}), ...(modelSelection?{modelSelection}:{}), ...(mode?{mode}:{}), ...(planEnabled!==undefined?{planEnabled}:{}), inputOrigin:"desktop"}}`，调用 `agent.sendConversationCommandV4({sessionId,workspacePath,workspaceIdentity?,envelope})`（`zcodeAgent.ts:1076`；实现 `zcodeAgentService.ts:7139+`；内部对 sendText 注入 `inputOrigin` 并做模型/附带上下文处理）。`sendText` 不在 CAS 集合（`command.ts:411-436`），无需 baseRevision。返回 `{ack: CommandAck}`（任何合法 ACK 都返回 result，包括 rejected/stale/failed；客户端检查 `ack.status` 与 `ack.reasonCode`）。
```json
{"id":12,"method":"session.send","params":{"sessionId":"sess_01","workspacePath":"/workspace/zcode-rune","text":"继续检查测试失败原因","requestedDelivery":"startNow","modelSelection":{"providerId":"zai","modelId":"glm-4.7","options":{"reasoningLevel":"high"}}}}
```
```json
{"id":12,"result":{"ack":{"commandId":"0190b6a2-7f00-7000-8000-000000000001","status":"accepted","revisionAtDecision":6,"result":{"type":"inputAccepted","delivery":"startNow","inputId":"inp_01","messageId":"msg_01"}}}}
```

### 5.10 `session.cancel`

params：
```ts
export interface SessionCancelParams {
  sessionId: string;
  workspacePath: string;
  workspaceIdentity?: string;
  expectedForegroundExecutionId?: string; // 取 control.activeWorks[].foregroundExecutionId
  commandId?: string;
}
```
live：v4 `stop` 命令（`command.ts:236-240` payload 可带 `expectedForegroundExecutionId`）经 `sendConversationCommandV4`；result：`{ack: CommandAck}`。
```json
{"id":13,"method":"session.cancel","params":{"sessionId":"sess_01","workspacePath":"/workspace/zcode-rune","expectedForegroundExecutionId":"exec_01"}}
```
```json
{"id":13,"result":{"ack":{"commandId":"0190b6a2-7f00-7000-8000-000000000002","status":"accepted","revisionAtDecision":6,"result":{"type":"inputAccepted","delivery":"startNow","inputId":"inp_02"}}}}
```

### 5.11 `session.replyPermission`

params：
```ts
export interface SessionReplyPermissionParams {
  sessionId: string;
  workspacePath: string;
  workspaceIdentity?: string;
  interactionId: string;           // 来自 session.permission/snapshot.pendingInteractions
  optionId?: string;               // permission: optionId；userInput: 对应 option
  freeText?: string;               // permission 自由文本
  action?: "accept" | "decline" | "cancel"; // userInput/elicitation 回执
  content?: Record<string, unknown>;         // AskUserQuestion 多题答案等
  commandId?: string;
}
```
live：v4 `resolveInteraction` 命令（`command.ts:318-329`：payload `{interactionId, answer:{optionId?,freeText?,action?,content?}}`）经 `sendConversationCommandV4`；不需要 baseRevision（不在 CAS 集合）。result：`{ack: CommandAck}`。成功时 ack.result.type===`"resolveInteraction"`（`command.ts:516-522`）。桥在收到后续 `state.updated.patch.pendingInteractions` 消失该 interaction 后发 `session.permission {action:"resolved"}`；demo 模式在 replyPermission 内同步推进并立即发 delta/permission/status。
```json
{"id":14,"method":"session.replyPermission","params":{"sessionId":"sess_01","workspacePath":"/workspace/zcode-rune","interactionId":"int_01","optionId":"allow"}}
```
```json
{"id":14,"result":{"ack":{"commandId":"0190b6a2-7f00-7000-8000-000000000003","status":"accepted","revisionAtDecision":6,"result":{"type":"resolveInteraction","resolvedBy":{"clientId":"zcode-rune-bridge","optionId":"allow"}}}}}
```

### 5.12 `models.list`

params：可选 `{selection?: ModelSelection | null}`（用于计算 effectiveSelection；省略时桥用 defaultSelection 或 null）。live：`modelSelectionService.getView(input)`（`providerFacadeServices.ts:95-98,212-262`；`getView(input?: {selection: ModelSelection|null})` 内部 await 注册表就绪后返回 `ModelSelectionView`，`provider/src/facades.ts:201-205`；无 input 时只返回 preferredSelection）。桥规范化结果：
```ts
export interface ModelOptionView {
  modelId: string;
  config: unknown;                // RegistryModelConfigObject 原样（含 properties / optionSpecs / enabled）
  reasoningLevels: string[];      // config.optionSpecs?.reasoningLevel?.values ?? []
}
export interface ModelProviderView {
  providerId: string;
  providerName?: string;
  templateId?: string;
  config: unknown;                // ProviderConfigObject 原样
  models: ModelOptionView[];
}
export interface ModelsListResult {
  revision: number;
  providers: ModelProviderView[];
  preferredSelection?: ModelSelection;
  effectiveSelection: ModelSelection | null;  // view.effectiveSelection ?? preferredSelection ?? null
  selectionIssue?: string;                    // EffectiveModelSelectionResult.selectionIssue
  defaultSelection: ModelSelection | null;    // 桥内 models.select（无 sessionId）设置的值
}
```
```json
{"id":15,"method":"models.list","params":{}}
```
```json
{"id":15,"result":{"revision":7,"providers":[{"providerId":"zai","providerName":"Z.ai","templateId":"zai-api","config":{"api":{"type":"anthropic","baseUrl":"https://api.z.ai/api/anthropic"}},"models":[{"modelId":"glm-4.7","config":{"enabled":true,"optionSpecs":{"reasoningLevel":{"values":["low","medium","high"],"map":"low=low,medium=medium,high=high"}}},"reasoningLevels":["low","medium","high"]}]}],"preferredSelection":{"providerId":"zai","modelId":"glm-4.7","options":{"reasoningLevel":"high"}},"effectiveSelection":{"providerId":"zai","modelId":"glm-4.7","options":{"reasoningLevel":"high"}},"defaultSelection":null}}
```

### 5.13 `models.select`

params：
```ts
export interface ModelsSelectParams {
  providerId: string;
  modelId: string;
  reasoningLevel?: string;
  sessionId?: string;        // 有值 = 切换该会话（需要 active 订阅）
  workspacePath?: string;    // sessionId 存在时必填
  workspaceIdentity?: string;
}
export interface ModelsSelectResult {
  selection: ModelSelection;
  scope: "session" | "default";
  ack?: CommandAck;          // scope=session 时返回 switchModelConfig 的 ACK
}
```
- **scope=default**（无 sessionId）：桥进程内保存 `defaultSelection = {providerId, modelId, ...(reasoningLevel?{options:{reasoningLevel}}:{})}`；后续 `sessions.create`（config/firstInput）与 `session.send`（未显式给 modelSelection 时）使用它。不写 ZCode Personal 配置/全局默认（`ModelSelectionConfiguredDefaultSource.saveConfiguredDefault` 当前无公开 RPC 入口，`provider-node/src/model-selection-config-repository.ts:22` 仅内部可用）；桥重启后丢失，客户端应重新调用。
- **scope=session**：要求桥持有该 session 的 active 订阅（`zcode.session_not_subscribed` 否则）。`reasoningLevel` 若省略：用订阅 snapshot 的 `config.thought`；若为空则取 `models.list` 对应模型的 `reasoningLevels[0]`；都没有返回 `bridge.invalid_params`。发送 v4 `switchModelConfig` 命令（`command.ts:350-354` payload `{provider, model, thought}`；CAS 命令，必须带 `baseRevision`，见 `command.ts:411-428`；baseRevision = 桥订阅状态最新 revision）。result 带 ack；状态变化经后续 session.delta/session.status 到达。
```json
{"id":16,"method":"models.select","params":{"providerId":"zai","modelId":"glm-4.7","reasoningLevel":"high"}}
```
```json
{"id":16,"result":{"selection":{"providerId":"zai","modelId":"glm-4.7","options":{"reasoningLevel":"high"}},"scope":"default"}}
```
```json
{"id":17,"method":"models.select","params":{"sessionId":"sess_01","workspacePath":"/workspace/zcode-rune","providerId":"zai","modelId":"glm-4.7","reasoningLevel":"high"}}
```
```json
{"id":17,"result":{"selection":{"providerId":"zai","modelId":"glm-4.7","options":{"reasoningLevel":"high"}},"scope":"session","ack":{"commandId":"0190b6a2-7f00-7000-8000-000000000004","status":"accepted","revisionAtDecision":6}}}
```

### 5.14 `files.list`

params：`{path: string, includeHidden?: boolean}`（`path` 为绝对路径；相对路径客户端应先用项目 root 拼好）。
live：桥校验 path 位于当前已打开项目 roots 或已知 session workspace 下（含 symlink 解析后仍在范围内），否则 `zcode.path_outside_workspace`；调用 `fileService.readdir({path, includeHidden})`（`file.ts:24`）。result：`{path: string, entries: FileEntry[]}`，`FileEntry = {name,path,type:"file"|"directory",isSymbolicLink?:boolean}`（`shared/src/protocol.ts:14-20`）。demo：返回合成文件树（§7）。
```json
{"id":18,"method":"files.list","params":{"path":"/workspace/zcode-rune","includeHidden":false}}
```
```json
{"id":18,"result":{"path":"/workspace/zcode-rune","entries":[{"name":"bridge","path":"/workspace/zcode-rune/bridge","type":"directory"},{"name":"docs","path":"/workspace/zcode-rune/docs","type":"directory"},{"name":"README.md","path":"/workspace/zcode-rune/README.md","type":"file"}]}}
```

### 5.15 `files.read`

params：`{path: string, offset?: number, length?: number}`（**字节**偏移/长度；`fileService.readTextFile` 默认 256KiB，范围 1..512KiB，`fileService.ts:35,57-62,552-596`）。
result：`FileTextSlice` 原样（`shared/src/protocol.ts:42-50`）：
```ts
export interface FileTextSlice {
  path: string; content: string; offset: number; bytesRead: number;
  totalBytes: number; truncated: boolean; isBinary: boolean;
}
```
```json
{"id":19,"method":"files.read","params":{"path":"/workspace/zcode-rune/README.md","offset":0,"length":1024}}
```
```json
{"id":19,"result":{"path":"/workspace/zcode-rune/README.md","content":"# zcode-rune\n","offset":0,"bytesRead":14,"totalBytes":14,"truncated":false,"isBinary":false}}
```

### 5.16 `git.status`

params：`{workspacePath: string}`。
live：`gitService.getRepositorySummary({workspacePath})` + `gitService.getChanges({workspacePath, sourceId:"unstaged"})` + `sourceId:"staged"`（`git.ts:33-41`；`gitService.ts:207-250`）。result：
```ts
export interface GitStatusResult {
  summary: GitRepositorySummary;  // shared/src/git.ts:37-51
  unstaged: GitFileChange[];      // shared/src/git.ts:58-71（含 unstaged/untracked/conflicted）
  staged: GitFileChange[];        // section="staged"
}
```
```json
{"id":20,"method":"git.status","params":{"workspacePath":"/workspace/zcode-rune"}}
```
```json
{"id":20,"result":{"summary":{"workspacePath":"/workspace/zcode-rune","repoRoot":"/workspace/zcode-rune","workspaceInRepoPath":"","autoRefreshWatchPaths":[],"branchName":"main","trackingBranchName":null,"headRefType":"branch","ahead":0,"behind":0,"isDirty":true,"isGitAvailable":true,"isRepository":true},"unstaged":[{"path":"/workspace/zcode-rune/docs/bridge-protocol.md","repoRelativePath":"docs/bridge-protocol.md","workspaceRelativePath":"docs/bridge-protocol.md","kind":"modified","section":"unstaged","added":12,"removed":2,"isStaged":false,"isUntracked":false,"isConflicted":false}],"staged":[]}}
```

### 5.17 `git.diff`

params：`{workspacePath: string, path: string, staged?: boolean, sourceId?: "unstaged"|"staged"|"branch"|"last-turn"}`（`GitDiffQuery = GitRepositoryRequest & GitDiffRequest`，`git.ts:73-77,376`；`path` 可绝对或 workspace 相对，`gitCliRepo.ts:1454-1457`）。
live：`gitService.getDiff(params)`（`git.ts:41`）。result：`GitDiffResult`（`git.ts:79-86`）。
```json
{"id":21,"method":"git.diff","params":{"workspacePath":"/workspace/zcode-rune","path":"docs/bridge-protocol.md","sourceId":"unstaged"}}
```
```json
{"id":21,"result":{"path":"/workspace/zcode-rune/docs/bridge-protocol.md","availability":"patch","patch":"@@ -1,1 +1,2 @@\n # title\n+new line\n","beforeContent":"# title\n","afterContent":"# title\nnew line\n","summary":null}}
```

---

## 6. 内嵌 ZCode v4 结构（桥透传 / 客户端解析依据）

### 6.1 `ConversationSnapshot`（`conversationSnapshotSchema`, snapshot.ts:559-609）

| 字段 | 类型/要点 | schema 行 |
|---|---|---|
| `protocolVersion` | 字面量 1 | :561 |
| `sessionId, logEpoch, seq, revision` | string, string, number, number | :562-566 |
| `runtimeInitialization?` | `{status:"initializing",attemptId}` | `{status:"ready",attemptId}` | `{status:"failed",attemptId,reasonCode,message}` | :548-556 |
| `control` | `sessionControlSchema`：`phase`, `sessionEnded`, `canStop`, `stopState:"idle"|"stoppable"|"stopping"`, `stopTargetKind`, `activeWorks`, `lastError`, `apiRetry` | :137-153 |
| `availability` | `{fork,compact,switchModelConfig,setFollowupMode,queueEdit,sendQueuedNow,pauseGoal,resumeGoal,rewindFiles?}`，每项 `{allowed:true}` 或 `{allowed:false,reasonCode}` | :160-180 |
| `inputRouting` | `{mode:"startNow"|"enqueue"|"guide"|"reject"|"choice", reasonCode?}` | :183-190 |
| `meta` | `{title:string, titleSource:"default"|"generated"|"custom"}` | :193-197 |
| `config` | `sessionConfigStateSchema`（§6.2） | session-config.ts |
| `modelTransition` | `sessionModelTransitionSchema nullable` | :288-297 |
| `usage` | `{contextWindow: null | {usedTokens,maxTokens,autoCompactThresholdTokens,cache?,breakdown?}, cumulative:{inputTokens,outputTokens,cacheReadTokens,cacheWriteTokens}}` | :221-239 |
| `queue` | `{items: QueueItem[], autoDrain:boolean, pauseReason?:"stopped"|"manual"|"error"}` | :244-267 |
| `pendingInteractions` | `PendingInteraction[]`（§6.4） | :347-391 |
| `pendingCommands` | `{commandId,clientId,type,state:"accepted"|"executing",at}[]` | :393-401 |
| `backgroundWorks` | `{workId,kind:"bash"|"subagent"|"workflow",title,status,startedAt,...}[]` | :404-426 |
| `subagents?, workflowRuns?, goal, plan` | 见 schema；`goal`/`plan` 必填可 null | :450-518 |
| `latestFileChanges?` | `TurnHeaderRow nullable` | :601 |
| `workspaceHookAdmission` | nullable，默认 null | :605 |
| `rows` | `{window: ConversationRow[], totalCount:number, firstRowId:number|null}`；window 为尾部窗口（`snapshotTailWindowRows=60`，core.ts:85），行按 rowId 升序 | :519-530 |

### 6.2 `SessionConfigState`（session-config.ts:5-31）
必填：`provider: string`, `model: string`, `thought: string`, `thoughtLevels: string[]`, `followupMode: "queue"|"guide"`, `mode: string`（默认 build）；可选：`modelSelection?: ModelSelection`, `planEnabled?: boolean`, `permissionGrant?: {interactionId}`, `planTransition?: {toolCallId,planEnabled}`。

### 6.3 `CommandEnvelope` / `CommandAck`

`CommandEnvelope`（command.ts:440-459）：`{workspace?, pluginDiscoveryUi?, inputOrigin?, ttft?, commandId, clientId, sessionId:string|null, baseRevision?, baseLogEpoch?, type: CommandType, payload:unknown, issuedAt:number}`。`CommandType` 全集在 `command.ts:89-390`（含 `createSession, sendText, stop, resolveInteraction, switchModelConfig, renameSession, deleteSession, ...`）。
`CommandAck`（command.ts:564-578）：
```ts
export interface CommandAck {
  memoryEnabled?: boolean;
  ttftExcluded?: "capacity";
  commandId: string;
  status: "accepted" | "rejected" | "stale" | "duplicate" | "noop" | "failed";
  reasonCode?: string;      // rejected/stale/noop/failed 必带：guard id 或 fault.*
  message?: string;
  revisionAtDecision: number;
  result?: CommandResult;   // 见 command.ts:503-562（createSession/inputAccepted/resolveInteraction/...）
}
```
CAS 命令集合（必须带 `baseRevision`，command.ts:411-436）：`applyFileRewind, forkAssistant, editUserQuery, retryTurn, setAssistantFeedback, sendQueuedNow, reorderQueueItem, deleteQueueItem, setAutoDrain, switchModelConfig, switchCollaborationMode, setFollowupMode, pauseGoal, resumeGoal`；Row-targeting（同时需 `baseLogEpoch`）：`applyFileRewind, forkAssistant, editUserQuery, retryTurn, setAssistantFeedback, setHighspeedMetrics`。

### 6.4 行（Row）与消息部件（rows.ts）

所有行共享 `rowBaseFields`（rows.ts:16-42）：`rowId:number`（session 内单调、永不复用）、`turnId:string`、`entityId?:string`、`productTurnId?:string`、`visibility?:"visible"`、`createdAt:number`、`createdAtSeq:number`、`actions?:{canFork?,canEdit?,canRetry?,canRewindFiles?,editDisposition?}`。wire 行共 9 种（conversationRowSchema，rows.ts:459-470）：

| kind | 关键字段 / 语义 | schema 行 |
|---|---|---|
| `turnHeader` | `origin:"userInput"|"backgroundResult"|"goalContinuation"|"editRerun"|"workflowLaunch"`, `executionKind?:"agent"|"controlOnly"`, `state:"running"|"completedSuccess"|"completedInterrupted"|"failed"`, `startedAt`, `endedAt?`, `activeMs?`, `outputTokens?`, `workSegments?`, `fileChanges?:{additions,deletions,files,...}` —— 一轮 turn 的生命周期边界 | :68-118 |
| `userInput` | `origin:"realUser"|"backgroundResult"|"goalContinuation"|"mailbox"|"synthetic"|"workflowLaunch"`, `inputKind?:"sendText"|"sendGoalCommand"`, `inputOrigin?:"desktop"|"mobile"`, `text`, `sourceCommandId?`, `modelSelection?`, `mode?`, `planEnabled?`, `attachments?`, `epilogueStart?` | :121-176 |
| `assistantText` | `text`, `state:"streaming"|"complete"|"interrupted"|"failed"`, `assistantResponseId?`, `model?`, `feedback?:"like"|"dislike"` | :182-192 |
| `reasoning` | thinking：`text`, `state:"streaming"|"complete"|"interrupted"`, `assistantResponseId?`, `durationMs?`；流式追加路径 `row.delta.path="text"` | :194-203 |
| `toolCall` | `toolCallId`, `toolName`, `status:"inputStreaming"|"pendingApproval"|"running"|"success"|"error"|"cancelled"`, `inputText`（原始 JSON 文本，流式追加 path="inputText"）, `input?:unknown`, `output?:ToolOutput`, `display?", `error?:{code,message}`, `progress?`, `approvalInteractionId?`（指向 pendingInteractions）, `startedAt?/endedAt?`, `backgrounded?/workId?` | :217-246 |
| `artifact` | 产物：`artifactVersionId,logicalArtifactKey,displayName,artifactType,mimeType,sizeBytes,sha256,ref,state:"current"` | :262-275 |
| `subagent` | `parentToolCallId?,subagentType,status:"running"|"success"|"failed"|"cancelled",summaryText,childSessionId?,startedAt?,endedAt?` | :278-293 |
| `hookInvocation` | hook 执行投影（toolDisplay/workflow 用） | :333-355 |
| `timelineMarker` | `lane?`, `marker`（边界/标记 union） | :445-457 |

消费端行：`displayConversationRowSchema = union([conversationRowSchema, unreadableRowSchema])`（rows.ts:526）；读不懂的行降级为 `{kind:"unreadable", rowId, turnId, createdAt, createdAtSeq, sourceKind}`（:484-526），Rust 端必须同样容忍未知 kind/未知字段。
- **tool result** 不是独立 row；它是 `toolCall.output`（`toolOutputSchema`，toolDisplay.ts）以及终态 `status:"success"|"error"` + `error`。`output` 中有界展示模型（bash_output/file_diff/local_agent_message/task_stop/task_output/cua/...）；大输出由 `executionOutputPreview`/`progress` 承载。
- **error**：turn 级错误在 `control.lastError: SessionErrorInfo|null`（`{code,message,recoverable,at,source:"provider"|"runtime"|"tool"|"network",traceId?,detail?,underlyingErrorMessage?,attribution?}`，snapshot.ts:94-135）；工具错误在 `toolCall.error`；重试在 `control.apiRetry`（`{attempt,maxAttempts,nextRetryAt,reasonCode}`，:126-134）；`SessionControl.stopTargetKind` 区分 stop 对象。
- **turn lifecycle**：turnHeader.state（running → completedSuccess / completedInterrupted / failed）+ `control.phase`（draft → prewarming → running → completedSuccess / completedInterrupted / error，snapshot.ts:29-40）+ `control.sessionEnded` / `canStop` / `stopState` / `activeWorks`。注意两者并非一一同步：turn 是行上的标签，session phase 是会话控制面；以 v4 投影为唯一事实。
- row 更新规则（delta.ts 文件头 :1-10）：没有 `row.inserted`（中间插入）、`row.moved` 或字段级 JSON patch；结构变化一律 `row.upserted` 整行替换；文本增长只允许 `row.delta`（仅 streaming 态行的 streamablePath：`text|inputText|output.text|summaryText`）；不可表达则服务端发 snapshot resync。客户端不得自行深合并 row。

### 6.5 PendingInteraction / Permission Payload（snapshot.ts:261-391）

```ts
export interface PendingInteraction {
  interactionId: string;
  kind: "permission" | "userInput" | "workspaceHookReview" | "pluginInstall";
  anchorRowId: number | null;
  createdAt: number;
  autoResolution?: {state:"hiddenGrace"|"visibleCountdown",startedAt,visibleAt,deadlineAt} | {state:"snoozed",startedAt,snoozedAt};
  payload: PermissionRequestPayload | UserInputRequestPayload | WorkspaceHookReviewRequestPayload | PluginInstallRequestPayload;
}
export interface PermissionRequestPayload {
  kind: "permission";
  toolCallId: string;
  toolName: string;
  summary: string;
  detail: unknown;
  freeText?: boolean;
  origin?: unknown;
  display?: unknown;
  modeSwitch?: "choose" | "fullAccessOnly";
  fullAccessOption?: { optionId: "fullAccess"; label: string; kind: "custom"; response?: unknown };
  options: Array<{ optionId: string; label: string; kind: "allowOnce" | "allowAlways" | "deny" | "custom"; response?: unknown }>;
}
export const PERMISSION_FULL_ACCESS_OPTION_ID = "fullAccess";
export const PERMISSION_GUARDED_OPTION_ID = "allowAndSwitchGuarded";
```
`UserInputRequestPayload`：`{kind:"userInput", prompt, freeText:boolean, options?:{optionId,label}[], sensitive?, toolName?, toolCallId?, traceId?, input?, schema?, questions?:{question,header,options:{value,label,description?,preview?}[],multiSelect?}[], currentQuestionIndex?, answerDrafts?, origin?}`（:303-345）。

---

## 7. `--demo` 模式设计（离线演示 + 左右同屏 benchmark）

### 7.1 启动与零依赖

```bash
node /workspace/zcode-rune/bridge/src/main.mjs --demo [--demo-rate 50] [--demo-chunk-chars 160] [--demo-seed 1]
# 或经由 tsx；demo 路径不得 import @zcode/* / 不读 ZCode 账号、凭据、API key、SQLite、网络
```
- CLI flags：
  - `--demo`：启用内存 demo backend；`bridge.ready.mode="demo"`、`capabilities.demo=true`、`zcodeVersion="demo-4.2.0"`。
  - `--demo-rate <N>`：流式回放 tick 频率（chunks/秒），默认 50，范围 1..2000。
  - `--demo-chunk-chars <N>`：每次 `row.delta` 的 append 切片长度（Unicode code points 或 UTF-16 单元，建议按 code points 并避免拆开 surrogate pair），默认 160。
  - `--demo-auto-approve-ms <N>`：可选；设置后 demo 权限请求在 N ms 后自动以 `optionId` 第一个 allow 选项 resolve（benchmark 无人值守用；不设则一直等待 `session.replyPermission`）。
  - `--demo-loop`：可选，mega replay 结束后（可选）自动从头循环；默认关闭。
  - 所有 demo 模式方法/事件与 live 共用 §2-§6 契约；live 模式调用 `demo.*` 返回 `bridge.method_not_found`。
- fixture 全部内置于 `bridge/demo/`（可执行文件自包含、离线、确定性）；除 `--demo-data <dir>` 外不读外部文件。
- 时间戳：fixture 使用固定基准 `DEMO_BASE_AT = 1797657600000`（2026-12-19T12:00:00Z）相对偏移；流式实时事件使用 `Date.now()` 生成 `sentAt/createdAt` 并保持单调。为可重复 benchmark，行/文本内容完全确定（seed 只影响可选的变化文案，默认 seed=1）。

### 7.2 内置项目与会话（3 项目 / 9 会话）

| 项目 id / 名称 / root | 会话 id / 标题 | 特性覆盖 |
|---|---|---|
| `proj_zcode_rune` / **zcode-rune** / `/workspace/zcode-rune` (pinned) | `sess_rune_mega` **全链路评审：3200 行架构手册流式压测** | ★ mega 3000+ 行流式；thinking；3 并发 toolCall；permission 弹窗；LaTeX/Mermaid/代码块/表格 |
| | `sess_rune_bridge` **NDJSON 桥协议与权限回执** | 权限请求（permission pending，subscribe 即可见）；choice/allowOnce/deny；完成后 toolCall success；代码块 bash/json |
| | `sess_rune_ui` **对话流 1:1 视觉还原：代码块 / LaTeX / Mermaid** | 已完成的富文本历史（Markdown 标题/列表/引用/表格/脚注、ts/rust 代码块、行内+块级 LaTeX、2 个 Mermaid、reasoning） |
| | `sess_rune_git` **Git diff 面板与文件树状态** | 多 toolCall（bash_output、file_diff display）、文件改动摘要、completedSuccess |
| `proj_demo_web` / **demo-web** / `/workspace/demo-web` | `sess_console_failover` **推理路由 failover 排查** | thinking 流式 + 并行 toolCall（grep/read/bash）+ 一次 tool error + turn completedSuccess；plan/goal 状态示例 |
| | `sess_console_r2` **R2 lake 对账脚本** | 长代码块、bash 输出、usage 数据、completed |
| | `sess_console_pricing` **定价 schema 迁移评审** | 快速流式短回答、Mermaid、archived=false pinned=false；演示 `models.select` 切换 |
| `proj_demo-cli` / **demo-cli** / `/workspace/demo-cli` | `sess_demo-cli_rbsm` **RBSM 异步求解线程死锁定位** | running 中：thinking + 并发 toolCall（其中 bash pending permission）+ 中途 `session.cancel` 场景 |
| | `sess_demo-cli_world` **无限山谷流式地形性能回放** | archived=true 的已完成会话；表格 + 代码块 |

- 每个项目在 demo 中有合成文件树（供 `files.list/read`）与合成 Git 状态/diff（供 `git.status/diff`）：
  - `zcode-rune`：`README.md`、`docs/bridge-protocol.md`（本文件摘要，≥ 200 行）、`bridge/src/main.mjs`、`bridge/demo/projects.json` 等；`git.status`：branch `main`，dirty，unstaged `docs/bridge-protocol.md`（+120/-8）、`bridge/src/main.mjs`（+48/-2），staged `README.md`（+3）；`git.diff` 返回真实 unified patch、beforeContent/afterContent。
  - `demo-web`：`packages/console/src/routing/failover.ts`、`packages/console/src/ledger/reconcile.ts` 等；branch `dev`，clean=false 两处修改。
  - `demo-cli`：`src/physics/rbsm.rs`、`src/world/terrain.rs`；branch `main`，clean=true；`git.diff` 对未知 path 返回 `availability:"unavailable"` 的合法结果。
- `projects.list` 的 sessionCount / lastActivityAt 与 9 个会话一致；`sessions.list` 返回上述完整字段（demo 的 `phase` 总是提供）。

### 7.3 `sess_rune_mega`：3200+ 行超大流式压测会话

目标：最终 `assistantText.text.split("\n").length >= 3200` 且 `Buffer.byteLength(text) >= 120_000`；所有事件都走真实 v4 形状（`row.appended/upserted/delta`、`state.updated`、`session.snapshot/delta/status/permission`）。
初始（subscribe snapshot）：
- `turnHeader` rowId=1 state=running；`userInput` rowId=2 text="请生成一份 3200 行以上的全链路架构评审手册，覆盖协议、并发、性能、测试与风险。"；`reasoning` rowId=3 state=streaming；`control.phase="running"`，queued 空，pendingInteractions=[]，rows.totalCount 从初始 6 行起。
- **首次 `session.subscribe`（无 base）** 或显式 `demo.replay` 后启动 replay 定时器（同一时刻仅一个 timer；广播给该 session 所有 active 订阅）。后订阅者先拿当前完整 snapshot（含已流出的部分），随后继续收剩余 delta。
脚本阶段（由 replay engine 按 tick 顺序生成）：
1. reasoning rowId=3：约 40 个 chunk 逐段 append（思考文字，约 1,800 chars），完成后 `row.upserted` state=complete, durationMs。
2. 并发 toolCall 组（同一 tick 批量 append 3 个 rowId 4/5/6，验证多并发 tool call）：
   - rowId=4 toolCall `read_file`（inputStreaming→running→success；output.display `file_diff` 或文本）；
   - rowId=5 toolCall `grep`（inputStreaming→running→success）；
   - rowId=6 toolCall `bash`（inputStreaming→pendingApproval，`approvalInteractionId="int_mega_1"`；`state.updated {pendingInteractions:[{interactionId:"int_mega_1",kind:"permission",anchorRowId:6,...payload permission options allowOnce/allowAlways/deny}]}` + `session.permission request` + `session.status`，然后**暂停 replay**；`replyPermission` 后 rowId=6 running→success，发 `session.permission resolved` 并恢复。若启动时设置了 `--demo-auto-approve-ms` 则定时自动 resolve）。
3. 主 `assistantText` rowId=7（text=""）以 `row.appended` 插入 state=streaming，然后按 `--demo-chunk-chars` 切片持续 `row.delta path="text"` 追加。内容生成器 `buildMegaMarkdown(seed)`（确定性、固定总行数目标 **3240 行**）：
   - 封面与目录约 60 行（标题、摘要、目录链接）；
   - 12 个章节（每章 250–280 行）：二级/三级标题、段落、嵌套列表、引用块；至少每章 1 个 fenced code block（语言轮换 `ts,rust,bash,json,toml,text`），每 3 章 1 个 ===/--- 表格，第 2/6/10 章各有 1 个块级 LaTeX `$$...$$` 与行内 `$...$`，第 4/8 章各有 1 个 Mermaid ```mermaid flowchart LR / sequenceDiagram```，文末脚注与风险清单；
   - 使用循环模板 `for chapter in 1..12 { for section in 1..8 { ... } }` 填充到精确行数 3240（可写死生成器目标行数，末尾补水/裁剪到 3240 行）；内容包含中文+英文+符号，覆盖长行（>300 chars）与大量换行。
   - 每个 delta chunk 只追加正文；为 benchmark 给每次 tick 固定 1 个 chunk（间隔 `1000/demoRate` ms），因此默认 50 chunks/s 时约 (总字符/160/50) 秒；`demo.configure` 可在线改 rate/pause/resume。
4. 主文本完成后：`row.upserted` rowId=7 state=complete；追加一个 toolCall `write_file`（rowId=8，display file_diff，running→success）；追加最终短 `assistantText` rowId=9（300–500 chars 总结，state complete）；最后 `state.updated`：`control.phase="completedSuccess"`, sessionEnded=true, canStop=false, stopState="idle", activeWorks=[], `turnHeader` rowId=1 upserted state=completedSuccess + endedAt；`session.status` phase completedSuccess。
- benchmark 指标验收：订阅后收到 ≥1 条 snapshot、≥1 条包含并发 row.appended 的 delta、≥300 行 tool/permission 相关事件、总 `row.delta` append 拼接后行数 ≥3200；`session.delta.fromSeq/toSeq` 单调连续（每 tick 一个 frame，seq 从 snapshot.toSeq+1 起递增）；左右客户端订阅同一 bridge 时收到字节一致的事件流（时间戳除外）。
- 初始 snapshot 行数：6（turnHeader/userInput/reasoning + 3 toolCall 初始状态）；完成后 rows.totalCount=9，rows.window 含全部 9 行（> trailing window 时也保留全部或用 tail window 规则，demo 建议全量放入 window 以便直接检查 3200 行）。`rows.firstRowId=1`。
- 在 `sess_rune_mega` 之外的会话，`session.send` 触发对应 fixture 脚本回放（按标题对应场景编排 10–40 个 chunks），演示流式速度同样受 `--demo-rate` 控制；`session.cancel` 立即停止 timer，把 streaming 行 upsert 为 interrupted/complete 对应态，turnHeader failed、phase completedInterrupted、sessionEnded=true，并广播。
- demo 错误场景：`sess_console_failover` 中一个 toolCall 最终 status=error + error{code:"tool.timeout",message:...}；`sess_demo-cli_rbsm` snapshot 的 control.lastError 可留 null（运行中），or 在脚本末给一次 apiRetry 示例（`{attempt:1,maxAttempts:3,nextRetryAt,reasonCode:"provider.rateLimit"}`）。

### 7.4 Demo 专属控制方法（仅 demo 模式）

`demo.configure` params `{rate?: number, chunkChars?: number, paused?: boolean, autoApproveMs?: number | null}`；result 回显 `{rate, chunkChars, paused, autoApproveMs}`。修改实时生效（rate 变更后下一 tick 重新计算间隔；paused=true 暂停当前 timer，恢复时从暂停处继续）。
```json
{"id":30,"method":"demo.configure","params":{"rate":200,"chunkChars":160,"paused":false}}
```
```json
{"id":30,"result":{"rate":200,"chunkChars":160,"paused":false,"autoApproveMs":null}}
```

`demo.replay` params `{sessionId: string, reset?: boolean}`（reset 默认 true：把该会话恢复为初始 snapshot 行/控制态并清空 timer 后从第一个 chunk 重放；所有当前订阅者收到重置用 `session.snapshot`（新 subscriptionId? 或同一订阅用新 logEpoch/seq 重置——推荐桥直接重建订阅：重新调用 subscribeConversation 不适用于 demo；demo 可保留同一 subscriptionId 但先发一条完整 `session.snapshot` 且 fromSeq=0,toSeq=N，随后 deltas 从 N+1 开始；Rust 客户端必须能处理同 subscriptionId 的 snapshot 重置）。result `{started:true, sessionId, totalChunks:number, totalLines:number, estimatedDurationMs:number}`。非 mega 会话 `session.send` 用 `sessionId` 的脚本；mega 用本方法启动/重置。
```json
{"id":31,"method":"demo.replay","params":{"sessionId":"sess_rune_mega","reset":true}}
```
```json
{"id":31,"result":{"started":true,"sessionId":"sess_rune_mega","totalChunks":1012,"totalLines":3240,"estimatedDurationMs":20240}}
```

`demo.state` params 可选 `{sessionId?: string}`；result `{sessions: {sessionId, streaming:boolean, paused:boolean, chunksEmitted:number, totalChunks:number, subscribers:number}[]}`（调试/benchmark 自动判停用）。

### 7.5 Demo 方法映射与一致性

- `hello/ping/projects.*/sessions.*/session.*/models.*/files.*/git.*` 全部按 §4-§5 相同参数与 result/event 形状实现，内部为内存 store + 脚本引擎 + 合成文件/Git/模型数据。
- demo 的 `session.send`：result 立即回 `{ack:{commandId,status:"accepted",revisionAtDecision,result:{type:"inputAccepted",delivery:"startNow",inputId}}}`，再以定时器发 snapshot 之后的事件；`session.cancel` 回 accepted 并终止。
- demo 的 `session.subscribe` 响应和 `session.snapshot` 顺序同 §5.8；`session.delta.fromSeq/toSeq` 自增（每帧 toSeq = fromSeq + deltas.length，初始 snapshot.toSeq 可设为初始事件序号；至少单调递增，客户端按帧 seq 对齐，不要求等于行数）。
- demo 的 `projects.open` 可为任意合成绝对路径创建项目（含合成文件树与 git clean 状态）；`projects.remove` 软删并隐藏其会话；`sessions.create` 生成新 sessionId 并给一个默认短脚本（echo 用户文本 + Markdown 代码块）以支持端到端交互。
- 确定性：同一 seed/参数下，除真实时钟时间戳（可用 DEMO 相对时钟可选 `--demo-deterministic-clock`）与 pause 外，事件序列与 payload 完全一致；左右同屏 benchmark 可在两个独立 `--demo` 进程上用相同 flags，或同一进程共享事件广播。

---

## 8. 计划实现布局（`/workspace/zcode-rune/bridge/`）

（供后续实现 worker 使用；本文件不创建代码）
```
bridge/
  package.json                 # 仅 demo 运行时零依赖；live 可声明对 ZCode 源码路径的 tsx/loader
  src/
    main.mjs                   # arg parse, stdin line reader/writer, dispatch, hello/ping, shutdown
    protocol.mjs               # 类型常量、错误码、line framing、校验 helpers
    live.mjs                   # 动态 import @zcode/services/node; createLocalServices + scope + mappings
    live-mapping.mjs           # v4 frame assembler, snapshot/delta/status/permission derivation, event emitters
    demo.mjs                   # demo backend implementing same method/event surface
    demo-fixtures.mjs          # 3 projects, 9 sessions, models, synthetic fs/git
    mega-markdown.mjs          # deterministic buildMegaMarkdown(seed) -> 3240-line markdown
  demo/
    projects.json / sessions.json / files.json / git.json  # 可选静态夹具；可全部由 demo-fixtures.mjs 生成
  test/
    protocol.smoke.mjs         # NDJSON examples + demo mega line count >=3200 + permission/cancel/replay smoke
```
- live 加载方式：在 ZCode 依赖安装完成后，可通过 `/workspace/ZCode/node_modules/.bin/tsx` 运行桥的 TS/ESM 入口（需让 `@zcode/*` 解析到 `/workspace/ZCode/packages/*`，例如从 ZCode 根启动 bridge 或让 bridge 以 `createRequire`/`NODE_PATH`/相对 file URL import 这些包的入口）；或构建时用 esbuild/tsup 把桥与 ZCode services 打成一个 bundle（参考 `packages/server/tsup.config.ts` 的 `noExternal:["@zcode/shared","@zcode/rpc","@zcode/services","@zcode/services/node","@zcode/client"]` 与 define `__ZCODE_BUILTIN_PROVIDER_CONFIG_JSON__`、外置 native/CJS 依赖列表）。优先选不修改 ZCode 仓库的加载方式。demo 入口不 import live.mjs（动态 import 保持独立）。

---

## 9. 验收清单（Phase 1 / 桥实现）

1. `--demo` 在没有任何 `@zcode/*` 依赖、无 `~/.zcode`、无 API key 时启动，输出 `bridge.ready`；`hello/ping` 通过。
2. `projects.list` 返回 3 个 demo 项目；`sessions.list` 共 9 个会话（含 archived）；`files.list/read`、`git.status/diff` 返回 §5 形状且与 fixtures 一致。
3. 订阅任一 demo 会话：先收到 `session.subscribe` result（ACK），随后恰好 `session.snapshot` → 若干 `session.delta` → `session.status`；`session.permission request` 可被 `session.replyPermission` 解决并收到 `session.permission resolved`。
4. `sess_rune_mega` replay 完成后：`rows.window` 中 assistantText 文本 `split("\n").length >= 3200`；至少 1 条 delta 同时含 3 个并发 toolCall 更新；`demo.configure` 改 rate 后间隔变化；`demo.replay reset` 可重放。
5. live 模式（依赖就绪后）：`projects.open/remove/list` 走真实 projectService + SQLite；`sessions.create/send/subscribe/rename/delete` 通过 scope.service v4 方法，能观察真实 app-server 帧；若 runtime 命令缺失返回结构化 `zcode.runtime_unavailable` 而不是崩溃。
6. 源码约束核对：`/workspace/ZCode` `git status` 仍 clean（依赖安装产生的 `node_modules/`、`dist/`、`out/`、`bundled-agents/` 均 gitignored；`docs/env-prep.md` 记录 before/after 均 0 行）；`/workspace/rune` 未被修改。

---

## 10. 精确源码索引（行号为 82a618d4 检出）

- `packages/desktop/src/host/index.ts:290,291-295,3280,4159,4236` — Electron parentPort 入口与 InitLocal/createLocalServices 位置；`packages/desktop/src/host/electronPort.ts:1-30` — Electron MessagePort 适配。
- `packages/desktop/src/main/desktopHostProcess.ts:90-114,289` — Main 通过 `utilityProcess.fork` 启动 Host 及 HostInitMessage 字段。
- `packages/services/src/node.ts:1261` — `createLocalServices` 定义；:2351 projectService；:2407 prepareProjectExecution；:2418 zcodeAgentService；:2450 prepareSessionCreation；:2826 zcodeTaskService adapter；:3060 IBroadcastService 注册；:3594 migrateApplicationStorage；:3626 createServerHostServices。
- `packages/services/src/zcode-agent/zcodeAgentConnectionScope.ts:265-330` — createZCodeAgentConnectionScope 与 trusted carrier/role 语义；:878-925 subscribe/unsubscribe/onDynamicConversationFrame 包装。
- `packages/services/src/zcode-agent/zcodeAgent.ts:453-480` — Conversation subscribe/unsubscribe/resync params；:702 IZCodeAgentService；:1021-1034 v4 subscribe/unsubscribe/resync；:1076 sendConversationCommandV4；:1107 onDynamicConversationFrame。
- `packages/services/src/zcode-agent/zcodeAgentService.ts:2296-2307` resolveV4Connection 默认；:7039-7135 subscribeConversationV4；:7328 queryConversationCommandsV4 trust；:7499-7510 rowsRange trust；:7800-7950 sessions-index subscribe；:4601-4666 buildConversationCommandEnvelope。
- `packages/services/src/zcode-agent/zcodeAgentProcessManager.ts:61-70` resolver 类型；:311-322 findUpward；:357-406 bundled resolver；:442-470 default resolver；`packages/shared/src/zcode-agent-runtime.ts:26-40` app-server spawnArgs。
- `packages/services/src/project/contract.ts:30-73` IProjectService；`packages/services/src/project/index.ts` saveProject/prepareSession（:174-305）；`packages/services/src/project-storage/repository-contract.ts:1-65` VirtualProject/ProjectTree/SaveProjectInput；`packages/services/src/project-storage/project-repository.ts:295-345` reuseExistingRoot/name/primary 逻辑。
- `packages/services/src/session/zcodeTaskService.ts:190` IZCodeTaskService；:367 stopGeneration；:398 respondPermission；:437 listTasks；:486 getTaskSnapshot；:707 deleteTask；:728 renameTask；:806 onDynamicWorkspaceEvent。`packages/services/src/zcode-agent/zcodeTaskServiceAdapter.ts:1781-1815` v4 createTask；:3041/3107 delete/rename；:3239 workspace events。
- `packages/services/src/model-provider/providerFacadeServices.ts:95-98,212-262` modelSelection service；`packages/provider/src/facades.ts:188-205,498-570` ModelSelectionView/Facade；`packages/provider-node/src/model-selection-config-repository.ts:8-31` configured default（无公开 RPC）。
- `packages/services/src/file/file.ts:21-91` IFileService；`fileService.ts:35,57-62,552-596` readTextFile；`packages/services/src/git/git.ts:17-44` IGitService；`gitService.ts:207-258`；`packages/shared/src/git.ts:5-86,368-376` git 类型。
- `packages/services/src/broadcast/broadcastService.ts:69-75,105-150,236-250` BroadcastService；`packages/services/src/broadcast/broadcast.ts:37-53` IBroadcastService；`shared/src/zcode-task-types.ts:180-230` workspace task list changed 事件。
- v4 协议：`packages/shared/src/zcode-protocol-v4/`：`core.ts:8-109` 常量/限额；`snapshot.ts:29-40,137-153,160-197,221-239,273-295,303-391,519-609`；`rows.ts:16-118,121-246,459-470,484-552`；`delta.ts:26-70,113-190`；`sessions-index.ts:29-100`；`transport.ts:123-143,196-237,349-460,464-498`；`wire.ts:10-125`；`wire-assembler.ts:144+`；`command.ts:89-131,142-235,236-240,318-329,350-387,411-436,440-578`；`session-config.ts:5-31`；`toolDisplay.ts:1-296`。
- 服务端入口参考：`packages/server/src/entry-stdio.ts:20-28,35-117`；`packages/server/src/stdio.ts:45-97`；`packages/server/src/http.ts:91-134`；`packages/server/src/stdioServices.ts:34-65`；`packages/server/tsup.config.ts:21-100`（bundle 外置/内置清单与 define）。
- 凭据：`packages/shared/src/credential-security/systemCredentialCipher.ts:321-380,685-704`；paths：`packages/services/src/paths.ts:90-111`。
```


---

## 11. Rust（serde）类型定义

以下覆盖 bridge 自有消息的**全部字段**（`serde_json` 默认 camelCase 映射）。v4 的 `ConversationSnapshot`/`ConversationRow`/`ConversationDelta` 体量大且允许 additive 字段演进：Phase 1 可在 `Rust` 侧用 `serde_json::Value` 承载整块快照/行，只强类型化 bridge 外壳；若要全强类型，按 §6 表逐字段建模并保留 `#[serde(flatten)] extra: Map<String, Value>` 容忍新字段。下面同时给出关键 v4 结构的骨架类型。

```rust
use std::collections::BTreeMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub type TimestampMs = i64;

// ── 传输信封 ──
#[derive(Debug, Serialize)]
pub struct ClientRequest<P: Serialize> {
    pub id: u64,
    pub method: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<P>,
}

#[derive(Debug, Deserialize)]
pub struct IncomingLine {
    pub id: Option<u64>,
    pub method: Option<String>,
    pub params: Option<Value>,
    pub event: Option<String>,
    pub result: Option<Value>,
    pub error: Option<BridgeError>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BridgeError {
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retryable: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeCapabilities {
    pub streaming: bool,
    pub permissions: bool,
    pub files: bool,
    pub git: bool,
    pub demo: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeInfo {
    pub protocol_version: u8, // 1
    pub bridge_version: String,
    pub mode: String,         // "live" | "demo"（或使用下面的 BridgeMode）
    pub zcode_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zcode_commit: Option<String>,
    pub pid: u32,
    pub started_at: TimestampMs,
    pub capabilities: BridgeCapabilities,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HelloResult { pub info: BridgeInfo, pub now: TimestampMs }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PingParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nonce: Option<Value>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PingResult {
    pub pong: bool,
    pub now: TimestampMs,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nonce: Option<Value>,
}

// ── 共享类型 ──
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSelectionOptions { pub reasoning_level: Option<String> }
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSelection {
    pub provider_id: String,
    pub model_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<ModelSelectionOptions>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectRootInfo { pub root_path: String, pub position: i64, pub is_primary: bool }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSummary {
    pub id: String,
    pub name: String,
    pub name_overridden: bool,
    pub host_id: String,
    pub roots: Vec<ProjectRootInfo>,
    pub primary_root: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary_root_status: Option<String>, // available|missing|unavailable
    pub pinned: bool,
    pub deleted: bool,
    pub position: i64,
    pub created_at: TimestampMs,
    pub updated_at: TimestampMs,
    pub session_count: i64,
    pub last_activity_at: Option<TimestampMs>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionLastError { pub code: Option<String>, pub message: String, pub trace_id: Option<String> }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSummary {
    pub session_id: String,
    pub project_id: Option<String>,
    pub host_id: String,
    pub workspace_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub cwd: Option<String>,
    pub worktree_root: Option<String>,
    pub title: String,
    pub title_overridden: bool,
    pub created_at: TimestampMs,
    pub updated_at: TimestampMs,
    pub archived: bool,
    pub pinned: bool,
    pub unread_at: Option<TimestampMs>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub thought_level: Option<String>,
    pub status: Option<String>, // running|completed|error
    pub phase: Option<String>,  // draft|prewarming|running|completedSuccess|completedInterrupted|error
    pub last_error: Option<SessionLastError>,
}

// ── 事件（adjacent tag: event/params）──
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event", content = "params")]
pub enum BridgeEvent {
    #[serde(rename = "bridge.ready")] BridgeReady(BridgeInfo),
    #[serde(rename = "bridge.error")] BridgeError(BridgeErrorEvent),
    #[serde(rename = "session.snapshot")] SessionSnapshot(SessionSnapshotEvent),
    #[serde(rename = "session.delta")] SessionDelta(SessionDeltaEvent),
    #[serde(rename = "session.status")] SessionStatus(SessionStatusEvent),
    #[serde(rename = "session.permission")] SessionPermission(SessionPermissionEvent),
    #[serde(rename = "projects.changed")] ProjectsChanged(ProjectsChangedEvent),
    #[serde(rename = "sessions.changed")] SessionsChanged(SessionsChangedEvent),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeErrorEvent {
    pub code: String,
    pub message: String,
    pub request_id: Option<u64>,
    pub fatal: bool,
    pub details: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSnapshotEvent {
    pub session_id: String,
    pub workspace_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub subscription_id: String,
    pub topic: String,
    pub log_epoch: String,
    pub from_seq: i64,
    pub to_seq: i64,
    pub sent_at: TimestampMs,
    pub snapshot: Value, // 强类型见 §6.1 ConversationSnapshot；阶段1可直接 Value
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionDeltaEvent {
    pub session_id: String,
    pub workspace_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub subscription_id: String,
    pub topic: String,
    pub from_seq: i64,
    pub to_seq: i64,
    pub sent_at: TimestampMs,
    pub deltas: Vec<Value>, // 或强类型 ConversationDelta，见 delta.ts:113-190
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingInteractionCounts { pub permission_count: i64, pub user_input_count: i64 }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionStatusEvent {
    pub session_id: String,
    pub workspace_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub subscription_id: String,
    pub revision: i64,
    pub phase: String,
    pub session_ended: bool,
    pub can_stop: bool,
    pub stop_state: String,      // idle|stoppable|stopping
    pub stop_target_kind: String,
    pub active_work_count: i64,
    pub has_background_work: bool,
    pub title: String,
    pub title_source: String,    // default|generated|custom
    pub provider: String,
    pub model: String,
    pub thought: String,
    pub mode: String,
    pub last_error: Option<Value>, // SessionErrorInfo | null
    pub pending_interaction: Option<PendingInteractionCounts>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionPermissionEvent {
    pub session_id: String,
    pub workspace_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub subscription_id: String,
    pub action: String,         // request|resolved
    pub interaction_id: String,
    pub kind: String,           // permission|userInput|workspaceHookReview|pluginInstall
    pub interaction: Option<Value>, // PendingInteraction | null
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectsChangedEvent { pub reason: String, pub project_id: Option<String>, pub at: TimestampMs }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionsChangedEvent {
    pub workspace_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub session_id: Option<String>,
    pub reason: String,
    pub session: Option<SessionSummary>,
    pub at: TimestampMs,
}

// ── 方法参数 / 结果 ──
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectsListParams { pub include_deleted: Option<bool> }
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectsListResult { pub projects: Vec<ProjectSummary> }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectsOpenParams { pub path: String, pub name: Option<String> }
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectsOpenResult { pub project: ProjectSummary, pub created: bool }
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectsRemoveParams { pub project_id: String, pub purge_data: Option<bool> }
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectsRemoveResult { pub project_id: String, pub removed: bool, pub purged: bool }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionsListParams {
    pub project_id: Option<String>,
    pub workspace_path: Option<String>,
    pub include_archived: Option<bool>,
    pub include_deleted: Option<bool>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionsListResult { pub sessions: Vec<SessionSummary> }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionsCreateParams {
    pub project_id: Option<String>,
    pub workspace_path: Option<String>,
    pub model_selection: Option<ModelSelection>,
    pub first_message: Option<String>,
    pub mode: Option<String>,
    pub plan_enabled: Option<bool>,
    pub session_id: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionsCreateResult {
    pub session_id: String,
    pub project_id: Option<String>,
    pub workspace_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub additional_directories: Vec<String>,
    pub ack_status: String, // accepted|duplicate
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionsRenameParams {
    pub session_id: String, pub workspace_path: String, pub workspace_identity: Option<String>, pub title: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionsRenameResult { pub session: SessionSummary }
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionsDeleteParams {
    pub session_id: String, pub workspace_path: String, pub workspace_identity: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionsDeleteResult { pub session_id: String, pub deleted: bool }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEpochSeq { pub log_epoch: String, pub seq: i64 }
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSubscribeParams {
    pub session_id: String,
    pub workspace_path: String,
    pub workspace_identity: Option<String>,
    pub base: Option<LogEpochSeq>,
    pub visibility: Option<String>, // foreground|background
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSubscribeResult {
    pub session_id: String,
    pub workspace_path: String,
    pub subscription_id: String,
    pub mode: String, // snapshot|resume
    pub log_epoch: String,
    pub topic: String,
    pub open_timing: Option<Value>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionUnsubscribeParams {
    pub session_id: String, pub workspace_path: String, pub workspace_identity: Option<String>, pub subscription_id: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionUnsubscribeResult { pub unsubscribed: bool }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSendParams {
    pub session_id: String,
    pub workspace_path: String,
    pub workspace_identity: Option<String>,
    pub text: String,
    pub requested_delivery: Option<String>, // startNow|queue|guide
    pub model_selection: Option<ModelSelection>,
    pub mode: Option<String>,               // build|edit|plan|yolo|guarded
    pub plan_enabled: Option<bool>,
    pub command_id: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionCancelParams {
    pub session_id: String,
    pub workspace_path: String,
    pub workspace_identity: Option<String>,
    pub expected_foreground_execution_id: Option<String>,
    pub command_id: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionReplyPermissionParams {
    pub session_id: String,
    pub workspace_path: String,
    pub workspace_identity: Option<String>,
    pub interaction_id: String,
    pub option_id: Option<String>,
    pub free_text: Option<String>,
    pub action: Option<String>, // accept|decline|cancel
    pub content: Option<BTreeMap<String, Value>>,
    pub command_id: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandAckResult { pub ack: CommandAck }
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandAck {
    pub memory_enabled: Option<bool>,
    pub ttft_excluded: Option<String>,
    pub command_id: String,
    pub status: String, // accepted|rejected|stale|duplicate|noop|failed
    pub reason_code: Option<String>,
    pub message: Option<String>,
    pub revision_at_decision: i64,
    pub result: Option<Value>, // CommandResult，command.ts:503-562
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelsListParams { pub selection: Option<ModelSelection> }
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelOptionView {
    pub model_id: String,
    pub config: Value,
    pub reasoning_levels: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelProviderView {
    pub provider_id: String,
    pub provider_name: Option<String>,
    pub template_id: Option<String>,
    pub config: Value,
    pub models: Vec<ModelOptionView>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelsListResult {
    pub revision: i64,
    pub providers: Vec<ModelProviderView>,
    pub preferred_selection: Option<ModelSelection>,
    pub effective_selection: Option<ModelSelection>,
    pub selection_issue: Option<String>,
    pub default_selection: Option<ModelSelection>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelsSelectParams {
    pub provider_id: String,
    pub model_id: String,
    pub reasoning_level: Option<String>,
    pub session_id: Option<String>,
    pub workspace_path: Option<String>,
    pub workspace_identity: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelsSelectResult {
    pub selection: ModelSelection,
    pub scope: String, // session|default
    pub ack: Option<CommandAck>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilesListParams { pub path: String, pub include_hidden: Option<bool> }
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry { pub name: String, pub path: String, #[serde(rename = "type")] pub entry_type: String, pub is_symbolic_link: Option<bool> }
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilesListResult { pub path: String, pub entries: Vec<FileEntry> }
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilesReadParams { pub path: String, pub offset: Option<u64>, pub length: Option<u64> }
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileTextSlice {
    pub path: String,
    pub content: String,
    pub offset: u64,
    pub bytes_read: u64,
    pub total_bytes: u64,
    pub truncated: bool,
    pub is_binary: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitStatusParams { pub workspace_path: String }
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitStatusResult { pub summary: Value, pub unstaged: Vec<Value>, pub staged: Vec<Value> } // 强类型见 shared/git.ts:37-86
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitDiffParams {
    pub workspace_path: String,
    pub path: String,
    pub staged: Option<bool>,
    pub source_id: Option<String>, // unstaged|staged|branch|last-turn
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitDiffResult {
    pub path: String,
    pub availability: String, // patch|binary|truncated|unavailable
    pub patch: Option<String>,
    pub before_content: Option<String>,
    pub after_content: Option<String>,
    pub summary: Option<String>,
}

// ── demo 专属 ──
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DemoConfigureParams {
    pub rate: Option<f64>,
    pub chunk_chars: Option<u32>,
    pub paused: Option<bool>,
    pub auto_approve_ms: Option<u64>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DemoConfigureResult { pub rate: f64, pub chunk_chars: u32, pub paused: bool, pub auto_approve_ms: Option<u64> }
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DemoReplayParams { pub session_id: String, pub reset: Option<bool> }
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DemoReplayResult {
    pub started: bool,
    pub session_id: String,
    pub total_chunks: u64,
    pub total_lines: u64,
    pub estimated_duration_ms: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DemoStateParams { pub session_id: Option<String> }
```

注意：
- `SessionSummary` 的 `Option` 字段若桥 JSON 中省略（`skip_serializing_if`）在 Rust 反序列化时默认 `Option::default()` 要求字段缺席也接受——serde 对 `Option<T>` 字段本就允许缺席，无需显式 `#[serde(default)]`。若启用 deny_unknown_fields 会破坏 v4 additive 兼容，禁止使用。
- 客户端解析 `IncomingLine`：`id.is_some() && event.is_none()` 为响应（`result` 或 `error`）；`event.is_some()` 为事件；两者同时出现属非法，可忽略或记录。

