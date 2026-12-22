import crypto from 'node:crypto';
import path from 'node:path';
import { BridgeError, isPlainObject } from './ndjson.mjs';
import { handleM3DemoRequest, getM3DemoCommands } from './m3-demo.mjs';

const BRIDGE_VERSION = '0.1.0';
const DEMO_ZCODE_VERSION = 'demo-4.2.0';
const DEMO_BASE_AT = 1797657600000;
const MEGA_TARGET_LINES = 3240;

function clone(value) {
  if (value === undefined) return undefined;
  if (typeof structuredClone === 'function') return structuredClone(value);
  return JSON.parse(JSON.stringify(value));
}

function invalidParams(issues) {
  throw new BridgeError('bridge.invalid_params', 'Invalid params', { issues });
}

function issue(pathValue, message) {
  return { path: pathValue, message };
}

function requireString(params, key, { nonEmpty = true, pathPrefix = '' } = {}) {
  const value = params[key];
  if (typeof value !== 'string' || (nonEmpty && value.trim().length === 0)) {
    invalidParams([issue(`${pathPrefix}${key}`, `must be a${nonEmpty ? ' non-empty' : ''} string`)]);
  }
  return value;
}

function optionalString(params, key) {
  const value = params[key];
  if (value === undefined || value === null) return null;
  if (typeof value !== 'string' || value.length === 0) {
    invalidParams([issue(key, 'must be a non-empty string')]);
  }
  return value;
}

function optionalBoolean(params, key, fallback) {
  const value = params[key];
  if (value === undefined || value === null) return fallback;
  if (typeof value !== 'boolean') invalidParams([issue(key, 'must be a boolean')]);
  return value;
}

function takeCodePoints(text, offsetUtf16, maxCodePoints) {
  let i = offsetUtf16;
  let count = 0;
  while (i < text.length && count < maxCodePoints) {
    const cp = text.codePointAt(i);
    i += cp > 0xffff ? 2 : 1;
    count += 1;
  }
  return { text: text.slice(offsetUtf16, i), nextOffset: i };
}

function countCodePoints(text) {
  let n = 0;
  for (const _ of text) n += 1;
  return n;
}

let commandCounter = 0;
function makeCommandId() {
  commandCounter += 1;
  const stamp = Date.now().toString(16).padStart(12, '0');
  const rand = crypto.randomBytes(6).toString('hex');
  return `0190${stamp.slice(-8)}-${rand.slice(0, 4)}-7${rand.slice(4, 7)}-8${rand.slice(7, 10)}-${rand}${commandCounter.toString(16).padStart(4, '0').slice(-4)}`;
}

function buildUnifiedPatch(relPath, beforeText, afterText) {
  const a = beforeText.split('\n');
  const b = afterText.split('\n');
  const n = a.length;
  const m = b.length;
  const dp = Array.from({ length: n + 1 }, () => new Int32Array(m + 1));
  for (let i = n - 1; i >= 0; i -= 1) {
    for (let j = m - 1; j >= 0; j -= 1) {
      dp[i][j] = a[i] === b[j] ? dp[i + 1][j + 1] + 1 : Math.max(dp[i + 1][j], dp[i][j + 1]);
    }
  }
  const ops = [];
  let i = 0;
  let j = 0;
  while (i < n && j < m) {
    if (a[i] === b[j]) {
      ops.push({ t: ' ', s: a[i] });
      i += 1;
      j += 1;
    } else if (dp[i + 1][j] >= dp[i][j + 1]) {
      ops.push({ t: '-', s: a[i] });
      i += 1;
    } else {
      ops.push({ t: '+', s: b[j] });
      j += 1;
    }
  }
  while (i < n) ops.push({ t: '-', s: a[i++] });
  while (j < m) ops.push({ t: '+', s: b[j++] });
  const first = ops.findIndex((o) => o.t !== ' ');
  if (first === -1) return '';
  let last = ops.length - 1;
  while (last >= 0 && ops[last].t === ' ') last -= 1;
  let oldLine = 1;
  let newLine = 1;
  for (let k = 0; k < first; k += 1) {
    if (ops[k].t === ' ') {
      oldLine += 1;
      newLine += 1;
    } else if (ops[k].t === '-') oldLine += 1;
    else newLine += 1;
  }
  const slice = ops.slice(first, last + 1);
  let oldCount = 0;
  let newCount = 0;
  for (const o of slice) {
    if (o.t !== '+') oldCount += 1;
    if (o.t !== '-') newCount += 1;
  }
  const header = `--- a/${relPath}\n+++ b/${relPath}\n@@ -${oldLine},${oldCount} +${newLine},${newCount} @@\n`;
  return `${header}${slice.map((o) => o.t + o.s).join('\n')}\n`;
}

// ───────────────────────────── mega markdown fixture ─────────────────────────────

const CHAPTER_TITLES = [
  '协议与传输契约',
  '并发与订阅生命周期',
  '性能预算与背压',
  '状态机与快照恢复',
  '工具调用与权限模型',
  '错误处理与重试策略',
  '安全边界与路径校验',
  '可观测性与日志',
  '测试矩阵与验收',
  '部署与回滚',
  '国际化与可访问性',
  '风险清单与后续路线',
];

function chapterTitle(c) {
  return CHAPTER_TITLES[(c - 1) % CHAPTER_TITLES.length];
}

function sectionKeyword(s) {
  return ['边界', '状态', '顺序', '预算', '失败', '回滚', '观测', '验收'][(s - 1) % 8];
}

function codeSample(lang, c, s) {
  switch (lang) {
    case 'ts':
      return [
        `// chapter ${c} section ${s}: typed NDJSON delta union`,
        `export interface Frame${c} {`,
        '  fromSeq: number;',
        '  toSeq: number;',
        '  deltas: Array<{ op: string }>;',
        '}',
        `export const frame_${c}_${s}: Frame${c} = { fromSeq: ${c}, toSeq: ${c + s}, deltas: [] };`,
      ];
    case 'rust':
      return [
        `// chapter ${c} section ${s}: streaming row accumulator`,
        '#[derive(Debug, Clone)]',
        `pub struct Row${c} {`,
        '    pub row_id: u64,',
        '    pub text: String,',
        '}',
        `impl Row${c} { pub fn len(&self) -> usize { self.text.len() } }`,
      ];
    case 'bash':
      return [
        'set -euo pipefail',
        `# chapter ${c}.${s}: start bridge and send a ping`,
        `node bridge/index.mjs --demo --demo-rate ${50 + c} --demo-chunk-chars ${120 + s * 8} &`,
        'BRIDGE_PID=$!',
        `printf '{"id":%d,"method":"ping"}\\n' ${c} | node -e 'process.stdin.pipe(process.stdout)'`,
        'kill "$BRIDGE_PID" 2>/dev/null || true',
      ];
    case 'json':
      return [
        '{',
        `  "chapter": ${c},`,
        `  "section": ${s},`,
        '  "bridge": { "protocolVersion": 1, "mode": "demo" },',
        '  "ok": true',
        '}',
      ];
    case 'toml':
      return [
        `[chapter.${c}]`,
        `index = ${s}`,
        `title = "${chapterTitle(c)}"`,
        'streaming = true',
        `rate = ${50 + c * 5}`,
        'tags = ["协议", "并发", "性能"]',
      ];
    default:
      return [
        `Chapter ${c}.${s} — deterministic plain-text block`,
        '状态所有者: session -> replay timer -> deltaLog',
        '不变量: fromSeq + deltas.length == toSeq',
        '检查项: snapshot -> delta -> status -> permission',
        '备注: 中文与 English 混排测试',
        '结束.',
      ];
  }
}

function latexOrMermaid(c, s) {
  if (s !== 5) return [];
  if (c === 2 || c === 6 || c === 10) {
    return [
      '$$',
      `\\mathrm{Throughput}_{${c}} = \\frac{N_{\\text{chunks}}}{T_{\\text{total}}} \\cdot \\frac{1}{1 - p_{\\text{drop}}}`,
      '$$',
      '',
      `行内公式：$E = mc^2$ 与 $\\sum_{i=1}^{n} \\Delta_i \\leq 1$，同时覆盖反斜杠与下标。`,
      '',
    ];
  }
  if (c === 4) {
    return [
      '```mermaid',
      'flowchart LR',
      '  A[NDJSON stdin] --> B[Bridge Router]',
      '  B --> C[Demo Backend]',
      '  B --> D[Live Backend]',
      '  C --> E[Session Delta]',
      '  D --> E',
      '  E --> F[Rune UI]',
      '```',
      '',
    ];
  }
  if (c === 8) {
    return [
      '```mermaid',
      'sequenceDiagram',
      '  participant UI as Rune UI',
      '  participant B as Node Bridge',
      '  participant Z as ZCode Services',
      '  UI->>B: session.subscribe',
      '  B->>Z: subscribeConversationV4',
      '  Z-->>B: ACK + snapshot',
      '  B-->>UI: session.snapshot',
      '  Z-->>B: deltas',
      '  B-->>UI: session.delta',
      '```',
      '',
    ];
  }
  return [];
}

function buildMegaHeader(seed) {
  const lines = [
    '# ZCode Rune 全链路架构评审手册',
    '',
    `> Phase 1 · 3200+ 行流式压测样本 · seed=${seed} · deterministic benchmark fixture`,
    '',
    '本文档由 `--demo` 模式确定性生成，用于验证 Rune 客户端的 Markdown、代码块、LaTeX、Mermaid、表格、长文滚动与并发增量更新。',
    '',
    '**版本**：v1.0 · **范围**：ZCode Rune Phase 1 Local Host Bridge · **语言**：中文 / English / 日本語 / 한국어',
    '',
    '---',
    '',
    '## 目录',
    '',
  ];
  for (let c = 1; c <= 12; c += 1) {
    lines.push(`${c}. [第 ${c} 章 ${chapterTitle(c)}](#chapter-${c})`);
  }
  lines.push(
    '',
    '### 阅读说明',
    '',
    '- 每章包含 8 个小节，覆盖协议、并发、性能、测试与风险。',
    '- 代码块语言轮换：`ts`、`rust`、`bash`、`json`、`toml`、`text`。',
    '- 标记 `[!]` 的段落为压测重点。',
    '',
    '```ts',
    '// mega fixture metadata',
    'export const mega = { lines: 3240, streaming: true, concurrentToolCalls: 3 };',
    '```',
    '',
    '[!] 本手册由确定性生成器构建，行数与内容在不同进程间保持一致。',
    '',
  );
  return lines;
}

function buildMegaBody(seed) {
  const body = [];
  for (let c = 1; c <= 12; c += 1) {
    body.push(`## 第 ${c} 章 ${chapterTitle(c)} {#chapter-${c}}`);
    body.push('');
    body.push(`> 本章摘要：围绕 **${chapterTitle(c)}** 给出可验证的边界、指标、失败模式与清单（seed=${seed}）。`);
    body.push('');
    const lang = ['ts', 'rust', 'bash', 'json', 'toml', 'text'][(c - 1) % 6];
    for (let s = 1; s <= 8; s += 1) {
      body.push(`### ${c}.${s} ${sectionKeyword(s)}：${chapterTitle(c)} 子主题`);
      body.push('');
      body.push(
        `在 ${chapterTitle(c)} 的 ${sectionKeyword(s)} 讨论中，本小节先给出结论，再列出证据与约束。桥协议固定使用 NDJSON，每行一个 JSON 值，stdout 只承载事件与响应。`,
      );
      body.push(
        `English note: deterministic fixture paragraph for chapter ${c} section ${s}; symbols & <tags> "quotes" ✓ 日本語 テスト 한국어 테스트.`,
      );
      body.push('');
      body.push(`- 要点 ${c}.${s}.1：唯一状态所有者与写入路径清晰，避免多源真相。`);
      body.push(`- 要点 ${c}.${s}.2：请求可并发，响应以 id 关联；同 id 同时仅一个 in-flight。`);
      body.push('  - 子项 A：订阅 ACK 必须先于 session.snapshot 写出。');
      body.push('  - 子项 B：同一 session 的 delta 以 fromSeq/toSeq 连续递增。');
      body.push('  - 子项 C：stdout 背压时暂停 replay timer，等待 drain 事件后继续。');
      body.push(`- 要点 ${c}.${s}.3：取消语义立即停止 timer 并广播 interrupted/status。`);
      body.push('');
      if (s === 1 || s === 4 || s === 7) {
        body.push('```' + lang);
        body.push(...codeSample(lang, c, s));
        body.push('```');
        body.push('');
      }
      if (s === 2) {
        body.push(`> 引用 ${c}.${s}：性能来自可观测的预算，而不是乐观的假设。seed=${seed}`);
        body.push('');
      }
      if (s === 5) {
        body.push(...latexOrMermaid(c, s));
      }
      if (s === 6) {
        if (c % 3 === 0) {
          body.push('| 指标 | 目标 | 实测 | 备注 |');
          body.push('| --- | ---: | ---: | --- |');
          body.push(`| 吞吐 chunks/s | ≥ 50 | ${50 + c} | rate=${50 + c} |`);
          body.push(`| P99 延迟 | ≤ 16 ms | ${6 + (c % 7)} ms | local loopback |`);
          body.push(`| 行数覆盖 | ≥ 3200 | 3240 | chapter ${c} |`);
          body.push('| 错误重试 | ≤ 3 | 1 | provider.rateLimit |');
          body.push('');
        } else {
          body.push('| 字段 | 值 |');
          body.push('| --- | --- |');
          body.push(`| chapter | ${c} |`);
          body.push(`| section | ${s} |`);
          body.push('| owner | bridge-demo |');
          body.push('');
        }
      }
      if (s === 8) {
        body.push(`#### 风险清单 ${c}.8`);
        body.push('');
        body.push('- [x] 核对 snapshot → delta → status 顺序');
        body.push('- [x] 核对 permission request → resolved 序列');
        body.push('- [ ] 长行渲染压测 > 300 chars');
        body.push('');
        body.push(
          `长行测试 ${c}.8：${'长行压测内容→ 协议/并发/性能/测试/风险 五维检查 '.repeat(11)}END_LONG_LINE_${c}_8`,
        );
        body.push('');
      }
      // deterministic filler keeps every chapter dense enough for the 3240-line target
      for (let k = 1; k <= 9; k += 1) {
        body.push(
          `补充说明 ${c}.${s}.${k}：本段为确定性填充内容，用于确保 mega 会话最终达到 3240 行目标；变量 chapter=${c}, section=${s}, seed=${seed}, index=${k}。`,
        );
      }
      body.push('补充说明：长文滚动、虚拟列表与 Markdown 增量渲染应保持稳定帧率，不因单帧过大而抖动。');
      body.push('补充说明：所有断言都可从事件流直接验证，无需读取宿主私有状态。');
      body.push('');
    }
    body.push(`### 本章小结 ${c}`);
    body.push('');
    body.push(`第 ${c} 章（${chapterTitle(c)}）到此结束；下一章继续覆盖协议、并发、性能与风险。`);
    body.push('');
  }
  return body;
}

function buildMegaFooter(seed) {
  const footer = [
    '## 脚注与风险清单',
    '',
    '1. [^1] 协议版本固定为 1，任何字段变更须同步 Rust serde 类型。',
    '2. [^2] 时间戳使用 Unix ms；fixture 基准为 1797657600000。',
    '3. [^3] 左右同屏对比以相同 flags 启动两个独立 --demo 进程。',
    '',
    '### 上线前风险核对',
    '',
  ];
  for (let i = 1; i <= 24; i += 1) {
    footer.push(
      `- 风险项 ${i}：${['权限回执顺序', '背压丢帧', '订阅 ownership 串扰', '未知行降级', '大帧内存峰值', '重复订阅清理', '时钟回拨', '路径越界'][(i - 1) % 8]}检查（seed=${seed}）。`,
    );
  }
  footer.push('');
  for (let i = 1; i <= 24; i += 1) {
    footer.push(
      `[^${(i % 3) + 1}]: 脚注说明 ${i}：${['所有事件都必须单行 JSON。', '订阅 ACK 先于 snapshot。', '取消后不再发送该 subscriptionId 的后续事件。'][(i - 1) % 3]}`,
    );
  }
  footer.push('');
  return footer;
}

function buildMegaMarkdown(seed = 1) {
  const header = buildMegaHeader(seed);
  let body = buildMegaBody(seed);
  const footer = buildMegaFooter(seed);
  const allowed = MEGA_TARGET_LINES - header.length - footer.length;
  if (body.length > allowed) {
    body = body.slice(0, allowed);
    let fences = body.reduce((n, line) => n + (line.startsWith('```') ? 1 : 0), 0);
    while (fences % 2 === 1 && body.length > 0) {
      const popped = body.pop();
      if (popped && popped.startsWith('```')) fences -= 1;
    }
  }
  let padIndex = 0;
  while (body.length < allowed) {
    body.push(
      `- 附录压测补充条目 ${padIndex}：deterministic padding line for line-count target (seed=${seed}).`,
    );
    padIndex += 1;
  }
  const lines = [...header, ...body, ...footer];
  if (lines.length !== MEGA_TARGET_LINES) {
    throw new Error(`mega markdown line target mismatch: ${lines.length}`);
  }
  const text = lines.join('\n');
  if (text.split('\n').length !== MEGA_TARGET_LINES) {
    throw new Error('mega markdown split line mismatch');
  }
  if (Buffer.byteLength(text, 'utf8') < 120000) {
    throw new Error('mega markdown byte target mismatch');
  }
  return text;
}

function buildMegaReasoning() {
  const unit =
    '正在分析任务：需要产出一份 3200 行以上的全链路架构评审手册，覆盖协议、并发、性能、测试与风险。先检查 NDJSON 握手与订阅顺序，确保 subscribe ACK 先于 snapshot，再核对 delta 的 seq 连续性与权限回执后的续跑路径。';
  let text = '';
  while (text.length < 1800) text += unit;
  return text.slice(0, 1800);
}

// ───────────────────────────── rich fixture texts ─────────────────────────────

function makeRichUiText() {
  return [
    '# 对话流 1:1 视觉还原样例',
    '',
    '这是一份用于验证 **Markdown 渲染** 的完整样例，覆盖标题、列表、引用、表格、脚注、多语言代码块、行内/块级 LaTeX 与 Mermaid。',
    '',
    '## 1. 标题与列表',
    '',
    '- 无序列表项一：支持中文与 English mixed text。',
    '- 无序列表项二：支持 `inline code` 与 **粗体**。',
    '  1. 有序嵌套一',
    '  2. 有序嵌套二',
    '',
    '> 引用块：先结论，再证据；不要把推断升级为实锤。',
    '',
    '## 2. 表格与代码',
    '',
    '| 能力 | 状态 | 备注 |',
    '| --- | --- | --- |',
    '| Markdown | ✅ | headings / lists / table |',
    '| 代码高亮 | ✅ | ts / rust |',
    '| LaTeX | ✅ | inline + block |',
    '| Mermaid | ✅ | flowchart + sequence |',
    '',
    '```ts',
    '// TypeScript 示例：NDJSON 桥帧',
    'export type Delta =',
    '  | { op: "row.appended"; row: unknown }',
    '  | { op: "row.delta"; rowId: number; path: "text"; append: string };',
    '',
    'export function applyDelta(state: Map<number, { text: string }>, delta: Delta) {',
    '  if (delta.op === "row.delta") {',
    '    const row = state.get(delta.rowId);',
    '    if (row) row.text += delta.append;',
    '  }',
    '}',
    '```',
    '',
    '```rust',
    '// Rust 示例：流式行累加',
    '#[derive(Debug, Clone)]',
    'pub struct RowDelta { pub row_id: u64, pub append: String }',
    '',
    'pub fn apply(rows: &mut std::collections::HashMap<u64, String>, d: RowDelta) {',
    '    rows.entry(d.row_id).or_default().push_str(&d.append);',
    '}',
    '```',
    '',
    '## 3. 数学公式',
    '',
    '行内公式：质能方程 $E = mc^2$，以及 $\\sum_{i=1}^{n} i = \\frac{n(n+1)}{2}$。',
    '',
    '块级公式：',
    '',
    '$$',
    '\\int_{0}^{\\infty} e^{-x^2} \\, dx = \\frac{\\sqrt{\\pi}}{2}',
    '$$',
    '',
    '## 4. Mermaid 图',
    '',
    '```mermaid',
    'flowchart LR',
    '  A[stdin NDJSON] --> B[Bridge]',
    '  B --> C[Demo Backend]',
    '  C --> D[session.delta]',
    '  D --> E[Rune UI]',
    '```',
    '',
    '```mermaid',
    'sequenceDiagram',
    '  participant UI as Rune UI',
    '  participant B as Bridge',
    '  UI->>B: session.subscribe',
    '  B-->>UI: ACK',
    '  B-->>UI: session.snapshot',
    '  B-->>UI: session.delta',
    '```',
    '',
    '## 5. 脚注',
    '',
    '这里是脚注引用[^1]，以及第二条脚注[^2]。',
    '',
    '[^1]: 第一脚注：subscribe ACK 必须先于 session.snapshot。',
    '[^2]: 第二脚注：fromSeq/toSeq 必须单调连续。',
  ].join('\n');
}

function makeFailoverText() {
  return [
    '## 结论',
    '',
    '这次 failover 的触发点是上游探测超时，而非路由表配置错误。`grep` 与 `read_file` 均完成，`bash` 探测命令在 30s 后返回 `tool.timeout`。',
    '',
    '### 证据',
    '',
    '| 工具 | 状态 | 说明 |',
    '| --- | --- | --- |',
    '| grep | success | 命中 3 处 provider.rateLimit 处理 |',
    '| read_file | success | failover.ts 重试窗口为 2 次 |',
    '| bash | error | tool.timeout / 30000ms |',
    '',
    '```json',
    '{',
    '  "provider": "zai",',
    '  "reasonCode": "provider.rateLimit",',
    '  "attempt": 1,',
    '  "maxAttempts": 3,',
    '  "nextRetryAt": 1797657605000',
    '}',
    '```',
    '',
    '- 建议把探测超时从 30s 降到 8s，并保留最后一次上游错误上下文。',
    '- 路由仍保持主备顺序，未触发降级切换。',
  ].join('\n');
}

function makeR2Text() {
  return [
    '## metrics sync 对账脚本',
    '',
    '已生成对账脚本并执行，发现 2 条差异记录：一条是日期分区边界，一条是重试导致的重复写入。',
    '',
    '### 对账输出',
    '',
    '```text',
    'window=2026-12-18T00:00Z..2026-12-19T00:00Z',
    'events_total=184230',
    'usage_rollup_total=184228',
    'missing_in_rollup=2',
    'duplicate_writes=1',
    '```',
    '',
    '### 脚本片段',
    '',
    '```ts',
    'import { listObjects, readParquet } from "./lake";',
    '',
    'export async function reconcile(day: string) {',
    '  const objects = await listObjects(`events/${day}/`);',
    '  const rows = await Promise.all(objects.map((key) => readParquet(key)));',
    '  const ids = new Set<string>();',
    '  for (const row of rows.flat()) ids.add(row.requestId);',
    '  return { day, uniqueRequests: ids.size, objects: objects.length };',
    '}',
    '```',
    '',
    '| 指标 | 数值 |',
    '| --- | ---: |',
    '| inputTokens | 12800 |',
    '| outputTokens | 4200 |',
    '| cacheReadTokens | 6400 |',
    '',
    '> 建议先修复分区边界，再重跑对账脚本确认差异归零。',
  ].join('\n');
}

function makePricingText() {
  return [
    '## 定价 schema 迁移评审',
    '',
    '结论：**先发布 v2 图片/视频价格字段，v1 保持只读投影**，避免旧客户端误读。',
    '',
    '```mermaid',
    'flowchart LR',
    '  A[cost.text] --> B[v1 cost]',
    '  A --> C[v2 cost]',
    '  D[cost.image] --> C',
    '  E[cost.video] --> C',
    '```',
    '',
    '| 字段 | v1 | v2 |',
    '| --- | --- | --- |',
    '| text.output | 必填 | 必填 |',
    '| image.output | 不回填 | 可选 |',
    '| video.input | 不回填 | 可选 |',
    '',
    '迁移步骤：',
    '',
    '1. 给 v2 schema 增加字段并补默认值。',
    '2. 更新 API 响应生成器，保留 v1 `cost.output` 读取 `cost.text.output`。',
    '3. 用 20 个小额档位样例校验单价折算。',
  ].join('\n');
}

function makeDemoCliWorldText() {
  return [
    '## 无限山谷流式地形性能回放',
    '',
    '| 指标 | 回放结果 |',
    '| --- | ---: |',
    '| loadMs | 420 |',
    '| p95FrameMs | 6.8 |',
    '| chunksReady | 64 |',
    '| crashes | 0 |',
    '',
    '```rust',
    'pub fn sample_height(chunk: &Chunk, x: f32, z: f32) -> f32 {',
    '    let base = chunk.noise.get(x * 0.01, z * 0.01);',
    '    base * 24.0 + chunk.biome_offset(x, z)',
    '}',
    '```',
    '',
    '> 回放期间未出现主线程阻塞，流式加载稳定。',
  ].join('\n');
}

function makeAsyncJobAnswer() {
  return [
    '## 死锁定位结论',
    '',
    '允许 bash 后，复现测试输出 `3 passed; 0 failed`。问题出在求解线程唤醒与主线程写锁顺序不一致：主线程持有 `AsyncJobWorld` 写锁时等待求解完成，而求解线程在尝试获取同一把锁后才发出完成通知。',
    '',
    '```rust',
    '// 修复前：求解线程在锁内 notify，主线程持锁等待 => 死锁',
    'let guard = world.lock().unwrap();',
    'solve(&mut guard);',
    '// 修复后：先释放锁再通知',
    'drop(guard);',
    'notify_solver_finished();',
    '```',
    '',
    '- 建议将求解结果通过独立 channel 回传，避免共享写锁。',
    '- 为异步求解线程增加 2s 看门狗测试，防止回归。',
  ].join('\n');
}

function makeGitSummaryText() {
  return [
    '## Git 状态汇总',
    '',
    '当前分支 `main`，工作区有 3 个文件发生变化：',
    '',
    '| 文件 | 状态 | 变更 |',
    '| --- | --- | --- |',
    '| docs/bridge-protocol.md | unstaged modified | +120 / -8 |',
    '| bridge/src/main.mjs | unstaged modified | +48 / -2 |',
    '| README.md | staged modified | +3 / -0 |',
    '',
    '```text',
    ' M docs/bridge-protocol.md',
    ' M bridge/src/main.mjs',
    'M  README.md',
    '```',
    '',
    '> 建议先审查协议文档 diff，再提交 README 与入口变更。',
  ].join('\n');
}

function defaultSyntheticReadme(name, root) {
  return [
    `# ${name}`,
    '',
    `Synthetic demo project root: \`${root}\``,
    '',
    'This project was created by `projects.open` in offline demo mode.',
    '',
    '```text',
    'STATUS: synthetic',
    'GIT: clean',
    '```',
    '',
  ].join('\n');
}

function buildProtocolDocSummary() {
  const lines = [
    '# Bridge Protocol Summary (demo fixture)',
    '',
    'This synthetic copy of the bridge protocol is embedded in the offline demo filesystem.',
    '',
    '## 1. Transport',
    '',
    '- NDJSON: one JSON value per line, UTF-8, stdout only carries frames.',
    '- Logs and console output are redirected to stderr.',
    '- Requests carry `id`, `method`, optional `params`; responses carry `id` and `result` or `error`.',
    '',
  ];
  for (let i = 1; i <= 200; i += 1) {
    lines.push(`- Rule ${String(i).padStart(3, '0')}: ${['subscribe ACK before snapshot', 'delta seq monotonic', 'permission reply resumes replay', 'stdout backpressure pauses timer', 'paths restricted to workspace roots'][i % 5]}.`);
  }
  lines.push('', '## End of summary', '');
  return lines.join('\n');
}

function buildGitFixtures() {
  const roots = {
    '/workspace/zcode-rune': {
      branchName: 'main',
      isDirty: true,
      staged: [
        { rel: 'README.md', kind: 'modified', added: 3, removed: 0 },
      ],
      unstaged: [
        { rel: 'docs/bridge-protocol.md', kind: 'modified', added: 120, removed: 8 },
        { rel: 'bridge/src/main.mjs', kind: 'modified', added: 48, removed: 2 },
      ],
    },
    '/workspace/demo-web': {
      branchName: 'dev',
      isDirty: true,
      staged: [],
      unstaged: [
        { rel: 'packages/console/src/routing/failover.ts', kind: 'modified', added: 24, removed: 6 },
        { rel: 'packages/console/src/ledger/reconcile.ts', kind: 'modified', added: 12, removed: 4 },
      ],
    },
    '/workspace/demo-cli': {
      branchName: 'main',
      isDirty: false,
      staged: [],
      unstaged: [],
    },
  };

  const beforeAfter = {
    'docs/bridge-protocol.md': (() => {
      const before = [
        '# ZCode Rune Bridge Protocol',
        '',
        '## 1. Transport',
        '',
        '- stdout carries one JSON line per frame.',
        '- stdin accepts requests and queues them before ready.',
        '- logs go to stdout for now.',
        '',
        '## 2. Events',
        '',
        'session.subscribe returns ACK only.',
        'The initial snapshot may arrive before the ACK.',
        '- session.delta contains v4 ConversationDelta array.',
      ];
      const after = [
        '# ZCode Rune Bridge Protocol',
        '',
        '## 1. Transport',
        '',
        '- stdout carries one JSON line per frame, flushed once per event.',
        '- stdin accepts requests and queues them before ready.',
        '- logs and console output are always redirected to stderr.',
        '- backpressure pauses replay timers until drain.',
        '',
        '## 2. Events',
        '',
        'session.subscribe returns ACK first, then session.snapshot.',
        'ACK always precedes the initial snapshot for the subscriptionId.',
        '- session.delta contains v4 ConversationDelta array, ordered unchanged.',
        '- fromSeq/toSeq are contiguous: toSeq = fromSeq + deltas.length.',
        '',
        '## 3. Permissions',
        '',
        'pendingInteractions are diffed by interactionId.',
        'replyPermission sends v4 resolveInteraction and resumes replay.',
      ];
      return { before: before.join('\n'), after: after.join('\n') };
    })(),
    'bridge/src/main.mjs': (() => {
      const before = [
        '// bridge entry (sketch)',
        'import { createBackend } from "./backend.mjs";',
        '',
        'const backend = await createBackend();',
        'process.stdin.on("data", (chunk) => {',
        '  process.stdout.write(chunk);',
        '});',
        'backend.start();',
      ];
      const after = [
        '// bridge entry (demo sketch)',
        'import { createDemoBackend } from "./demo.mjs";',
        '',
        'const backend = await createDemoBackend({ mode: "demo" }, io);',
        'const info = await backend.init();',
        'io.emit("bridge.ready", info);',
        'readLines(process.stdin, async (line) => {',
        '  const request = JSON.parse(line);',
        '  const result = await backend.handle(request.method, request.params ?? {});',
        '  io.respond(request.id, result);',
        '});',
        'backend.start();',
      ];
      return { before: before.join('\n'), after: after.join('\n') };
    })(),
    'README.md': (() => {
      const before = ['# zcode-rune', '', 'Phase 1 workspace.'];
      const after = ['# zcode-rune', '', 'Phase 1 workspace.', '', '## Bridge', '', 'Run `node bridge/index.mjs --demo`.', ''];
      return { before: before.join('\n'), after: after.join('\n') };
    })(),
    'packages/console/src/routing/failover.ts': (() => {
      const before = [
        'export async function routeWithFailover(provider: string) {',
        '  const probe = await probeProvider(provider);',
        '  if (!probe.ok) return fallbackProvider(provider);',
        '  return provider;',
        '}',
      ];
      const after = [
        'export async function routeWithFailover(provider: string) {',
        '  const probe = await probeProvider(provider, { timeoutMs: 8000 });',
        '  if (!probe.ok) {',
        '    logRetry({ provider, reasonCode: probe.reasonCode });',
        '    return fallbackProvider(provider);',
        '  }',
        '  return provider;',
        '}',
      ];
      return { before: before.join('\n'), after: after.join('\n') };
    })(),
    'packages/console/src/ledger/reconcile.ts': (() => {
      const before = [
        'export function partitionFor(day: string) {',
        '  return `events/${day}/`;',
        '}',
      ];
      const after = [
        'export function partitionFor(day: string) {',
        '  // Partition boundaries are UTC midnight inclusive-exclusive.',
        '  return `events/${day}/`;',
        '}',
        '',
        'export function dedupeByRequestId(rows: Row[]) {',
        '  return [...new Map(rows.map((r) => [r.requestId, r])).values()];',
        '}',
      ];
      return { before: before.join('\n'), after: after.join('\n') };
    })(),
  };

  const diffsByRoot = new Map();
  for (const [root, cfg] of Object.entries(roots)) {
    const diffs = new Map();
    const all = [...cfg.unstaged, ...cfg.staged];
    for (const entry of all) {
      const pair = beforeAfter[entry.rel];
      if (!pair) continue;
      diffs.set(entry.rel, {
        beforeContent: pair.before,
        afterContent: pair.after,
        patch: buildUnifiedPatch(entry.rel, pair.before, pair.after),
      });
    }
    diffsByRoot.set(root, diffs);
  }

  function statusFor(root, workspacePath) {
    const cfg = roots[root];
    if (!cfg) {
      return {
        summary: {
          workspacePath,
          repoRoot: root,
          workspaceInRepoPath: '',
          autoRefreshWatchPaths: [],
          branchName: 'main',
          trackingBranchName: null,
          headRefType: 'branch',
          ahead: 0,
          behind: 0,
          isDirty: false,
          isGitAvailable: true,
          isRepository: true,
        },
        unstaged: [],
        staged: [],
      };
    }
    const summarizeChanges = (list, section) =>
      list.map((entry) => ({
        path: `${root}/${entry.rel}`,
        repoRelativePath: entry.rel,
        workspaceRelativePath: entry.rel,
        kind: entry.kind,
        section,
        added: entry.added,
        removed: entry.removed,
        isStaged: section === 'staged',
        isUntracked: false,
        isConflicted: false,
      }));
    return {
      summary: {
        workspacePath,
        repoRoot: root,
        workspaceInRepoPath: '',
        autoRefreshWatchPaths: [],
        branchName: cfg.branchName,
        trackingBranchName: null,
        headRefType: 'branch',
        ahead: 0,
        behind: 0,
        isDirty: cfg.isDirty,
        isGitAvailable: true,
        isRepository: true,
      },
      unstaged: summarizeChanges(cfg.unstaged, 'unstaged'),
      staged: summarizeChanges(cfg.staged, 'staged'),
    };
  }

  return { roots: Object.keys(roots), diffsByRoot, statusFor };
}

function defaultUsage(overrides = {}) {
  return {
    contextWindow: {
      usedTokens: overrides.usedTokens ?? 1840,
      maxTokens: 200000,
      autoCompactThresholdTokens: 160000,
    },
    cumulative: {
      inputTokens: overrides.inputTokens ?? 1200,
      outputTokens: overrides.outputTokens ?? 640,
      cacheReadTokens: overrides.cacheReadTokens ?? 0,
      cacheWriteTokens: overrides.cacheWriteTokens ?? 0,
    },
  };
}

const DEMO_WORKFLOW_BASE = DEMO_BASE_AT + 60000;

function buildWorkflowFixtures() {
  const base = DEMO_WORKFLOW_BASE;
  const run1 = {
    id: 'wf_run_01',
    sessionId: 'sess_rune_workflow',
    title: '发布前全链路验证',
    status: 'running',
    startedAt: base,
    finishedAt: null,
    durationMs: 4280,
    summary: '正在并行检查构建与协议兼容',
    nodes: [
      {
        id: 'n1',
        label: '扫描改动文件',
        kind: 'world-read',
        status: 'completed',
        dependsOn: [],
        startedAt: base,
        durationMs: 320,
        summary: '共发现 14 个受影响模块',
        detail: 'src/ui/preview.rs, bridge/src/demo.mjs, docs/phase2-contract.md, src/protocol.rs ...',
        error: null,
      },
      {
        id: 'n2',
        label: '读取桥协议与工作流契约',
        kind: 'world-read',
        status: 'completed',
        dependsOn: ['n1'],
        startedAt: base + 340,
        durationMs: 420,
        summary: '解析 113 行 Phase 2 契约与 8 个事件',
        detail: 'docs/phase2-contract.md: terminal / git.write / workflow / browserExt / auth / attachments',
        error: null,
      },
      {
        id: 'n3',
        label: '并行检查 Rust 构建',
        kind: 'world-run',
        status: 'running',
        dependsOn: ['n2'],
        startedAt: base + 800,
        durationMs: 3480,
        summary: 'cargo check 正在检查 zcode-rune',
        detail: 'cargo check --offline: 72/89 crates checked; target/debug 缓存命中 61%',
        error: null,
      },
      {
        id: 'n4',
        label: '并行检查桥协议回归',
        kind: 'world-run',
        status: 'completed',
        dependsOn: ['n2'],
        startedAt: base + 800,
        durationMs: 2150,
        summary: '37 个桥回归用例通过',
        detail: 'node bridge/test-demo.mjs → demo bridge test groups passed (phase2 additions included)',
        error: null,
      },
      {
        id: 'n5',
        label: '桌面端截图对比',
        kind: 'world-run',
        status: 'failed',
        dependsOn: ['n3'],
        startedAt: base + 4300,
        durationMs: 2180,
        summary: '等待构建产物超时',
        detail: 'exit code 124: cargo build exceeded 180s window while n3 was still running',
        error: 'workflow.timeout: node n3 did not settle within 180s',
      },
      {
        id: 'n6',
        label: '汇总验证结果',
        kind: 'synthesis',
        status: 'pending',
        dependsOn: ['n3', 'n4', 'n5'],
        startedAt: null,
        durationMs: 0,
        summary: '等待并行检查与截图节点完成',
        detail: 'requires n3, n4, n5 before synthesis can start',
        error: null,
      },
      {
        id: 'n7',
        label: '生成发布建议',
        kind: 'synthesis',
        status: 'blocked',
        dependsOn: ['n6'],
        startedAt: null,
        durationMs: 0,
        summary: '等待汇总节点输出',
        detail: 'blocked by n6',
        error: null,
      },
    ],
  };
  const run2 = {
    id: 'wf_run_02',
    sessionId: 'sess_rune_mega',
    title: '文档与协议同步检查',
    status: 'completed',
    startedAt: base - 3600000,
    finishedAt: base - 3540000,
    durationMs: 60000,
    summary: '全部 7 个节点完成，文档与协议保持一致',
    nodes: [
      {
        id: 'n1',
        label: '扫描文档变更',
        kind: 'world-read',
        status: 'completed',
        dependsOn: [],
        startedAt: base - 3600000,
        durationMs: 480,
        summary: '共发现 6 个文档变更',
        detail: 'README.md, docs/bridge-protocol.md, docs/phase2-contract.md',
        error: null,
      },
      {
        id: 'n2',
        label: '读取协议事件表',
        kind: 'world-read',
        status: 'completed',
        dependsOn: ['n1'],
        startedAt: base - 3599500,
        durationMs: 300,
        summary: '8 个基础事件与 1 个浏览器扩展事件',
        detail: 'bridge.ready, session.*, projects.changed, sessions.changed, browserExt.changed',
        error: null,
      },
      {
        id: 'n3',
        label: '并行运行链接检查',
        kind: 'world-run',
        status: 'completed',
        dependsOn: ['n2'],
        startedAt: base - 3599000,
        durationMs: 18200,
        summary: '0 个断链，14 个锚点有效',
        detail: 'links checked: 38; broken: 0',
        error: null,
      },
      {
        id: 'n4',
        label: '并行运行中文排版检查',
        kind: 'step',
        status: 'completed',
        dependsOn: ['n2'],
        startedAt: base - 3599000,
        durationMs: 6400,
        summary: '中英文混排与表格宽度通过',
        detail: 'paragraphs: 124; tables: 9; overlong lines: 0 warnings',
        error: null,
      },
      {
        id: 'n5',
        label: '合并文档差异',
        kind: 'world-run',
        status: 'completed',
        dependsOn: ['n3', 'n4'],
        startedAt: base - 3590500,
        durationMs: 4200,
        summary: '已生成 128 行变更摘要',
        detail: 'merge base: docs/phase2-contract.md; conflicts: 0',
        error: null,
      },
      {
        id: 'n6',
        label: '汇总文档结论',
        kind: 'synthesis',
        status: 'completed',
        dependsOn: ['n5'],
        startedAt: base - 3586000,
        durationMs: 2100,
        summary: '文档与实现契约一致',
        detail: 'synthesis: all checks passed, ready to review',
        error: null,
      },
      {
        id: 'n7',
        label: '生成评审摘要',
        kind: 'synthesis',
        status: 'completed',
        dependsOn: ['n6'],
        startedAt: base - 3583500,
        durationMs: 1500,
        summary: '评审摘要已写入会话',
        detail: 'summary: 7/7 nodes completed in 60.0s',
        error: null,
      },
    ],
  };
  return [
    { workspacePath: '/workspace/zcode-rune', run: run1 },
    { workspacePath: '/workspace/zcode-rune', run: run2 },
  ];
}

const CHROME_EXT_PATH = '/workspace/ZCode/packages/desktop/resources/chrome-extension';
const CHROME_EXT_TABS = [
  {
    id: 101,
    windowId: 1,
    title: 'ZCode Rune — Release Checklist',
    url: 'https://zcode.ai/rune/release',
    active: true,
    attached: true,
  },
  {
    id: 102,
    windowId: 1,
    title: 'anomalyco/zcode — GitHub',
    url: 'https://github.com/anomalyco/zcode',
    active: false,
    attached: true,
  },
  {
    id: 103,
    windowId: 2,
    title: 'Chrome Extensions',
    url: 'chrome://extensions/?id=zcode-rune-bridge',
    active: false,
    attached: true,
  },
];

const DEMO_ASSET_DEFS = [
  {
    path: '/workspace/zcode-rune/assets/logo.png',
    mimeType: 'image/png',
    previewKind: 'image',
    base64:
      'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=',
    binary: true,
  },
  {
    path: '/workspace/zcode-rune/assets/diagram.svg',
    mimeType: 'image/svg+xml',
    previewKind: 'svg',
    text: '<svg xmlns="http://www.w3.org/2000/svg" width="240" height="120" viewBox="0 0 240 120"><rect width="240" height="120" rx="12" fill="#111827"/><text x="120" y="66" text-anchor="middle" fill="#f5f5f5" font-family="sans-serif" font-size="18">ZCode Rune</text></svg>\n',
  },
  {
    path: '/workspace/zcode-rune/docs/sample.pdf',
    mimeType: 'application/pdf',
    previewKind: 'pdf',
    text: '%PDF-1.4\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] >>\nendobj\ntrailer\n<< /Root 1 0 R >>\n%%EOF\n',
    binary: true,
  },
  {
    path: '/workspace/zcode-rune/docs/spec.docx',
    mimeType: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
    previewKind: 'office',
    buffer: Buffer.from('PK\x03\x04 demo docx package — Phase 2 contract spec\n', 'utf8'),
    binary: true,
  },
  {
    path: '/workspace/zcode-rune/docs/metrics.xlsx',
    mimeType: 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
    previewKind: 'office',
    buffer: Buffer.from('PK\x03\x04 demo xlsx package — benchmark metrics\n', 'utf8'),
    binary: true,
  },
  {
    path: '/workspace/zcode-rune/assets/preview.html',
    mimeType: 'text/html',
    previewKind: 'html',
    text: '<!doctype html>\n<html><head><meta charset="utf-8"><title>Rune Preview</title></head><body><h1>ZCode Rune</h1><p>HTML preview sample</p></body></html>\n',
  },
  {
    path: '/workspace/zcode-rune/assets/clip.mp4',
    mimeType: 'video/mp4',
    previewKind: 'media',
    buffer: Buffer.from('demo mp4 media header ftypisom\n', 'utf8'),
    binary: true,
  },
  {
    path: '/workspace/zcode-rune/assets/blob.bin',
    mimeType: 'application/octet-stream',
    previewKind: 'binary',
    buffer: Buffer.from([0x00, 0x01, 0x02, 0x03, 0xde, 0xad, 0xbe, 0xef]),
    binary: true,
  },
];

function previewInfoForPath(filePath, assetMeta) {
  if (assetMeta) {
    return { mimeType: assetMeta.mimeType, previewKind: assetMeta.previewKind };
  }
  const ext = path.posix.extname(filePath).toLowerCase();
  const table = {
    '.csv': ['text/csv', 'text'],
    '.tsv': ['text/tab-separated-values', 'text'],
    '.md': ['text/markdown', 'markdown'],
    '.markdown': ['text/markdown', 'markdown'],
    '.mdx': ['text/markdown', 'markdown'],
    '.png': ['image/png', 'image'],
    '.jpg': ['image/jpeg', 'image'],
    '.jpeg': ['image/jpeg', 'image'],
    '.gif': ['image/gif', 'image'],
    '.webp': ['image/webp', 'image'],
    '.bmp': ['image/bmp', 'image'],
    '.svg': ['image/svg+xml', 'svg'],
    '.pdf': ['application/pdf', 'pdf'],
    '.doc': ['application/msword', 'office'],
    '.docx': ['application/vnd.openxmlformats-officedocument.wordprocessingml.document', 'office'],
    '.xls': ['application/vnd.ms-excel', 'office'],
    '.xlsx': ['application/vnd.openxmlformats-officedocument.spreadsheetml.sheet', 'office'],
    '.ppt': ['application/vnd.ms-powerpoint', 'office'],
    '.pptx': ['application/vnd.openxmlformats-officedocument.presentationml.presentation', 'office'],
    '.html': ['text/html', 'html'],
    '.htm': ['text/html', 'html'],
    '.mp4': ['video/mp4', 'media'],
    '.webm': ['video/webm', 'media'],
    '.mov': ['video/quicktime', 'media'],
    '.mp3': ['audio/mpeg', 'media'],
    '.wav': ['audio/wav', 'media'],
    '.json': ['application/json', 'text'],
    '.toml': ['application/toml', 'text'],
    '.xml': ['application/xml', 'text'],
    '.css': ['text/css', 'text'],
    '.js': ['text/javascript', 'text'],
    '.mjs': ['text/javascript', 'text'],
    '.ts': ['text/typescript', 'text'],
    '.tsx': ['text/typescript', 'text'],
    '.rs': ['text/x-rust', 'text'],
    '.sh': ['text/x-shellscript', 'text'],
    '.yml': ['application/yaml', 'text'],
    '.yaml': ['application/yaml', 'text'],
    '.bin': ['application/octet-stream', 'binary'],
    '.zip': ['application/zip', 'binary'],
    '.gz': ['application/gzip', 'binary'],
    '.tar': ['application/x-tar', 'binary'],
    '.wasm': ['application/wasm', 'binary'],
  };
  if (table[ext]) return { mimeType: table[ext][0], previewKind: table[ext][1] };
  return { mimeType: 'text/plain', previewKind: 'text' };
}

export function createDemoBackend(opts = {}, io = {}) {
  const rawEmit = io && typeof io.emit === 'function' ? io.emit.bind(io) : null;
  const rawLog = io && typeof io.log === 'function' ? io.log.bind(io) : null;
  const rawIsBackpressured =
    io && typeof io.isBackpressured === 'function' ? io.isBackpressured.bind(io) : null;
  const rawWaitForDrain =
    io && typeof io.waitForDrain === 'function' ? io.waitForDrain.bind(io) : null;

  function safeEmit(event, params) {
    if (!rawEmit) return;
    try {
      rawEmit(event, params);
    } catch {
      // transport failures are handled by index.mjs; never crash the demo engine
    }
  }
  function safeLog(message) {
    if (!rawLog) return;
    try {
      rawLog(message);
    } catch {
      // ignore
    }
  }
  function isBackpressured() {
    try {
      return rawIsBackpressured ? Boolean(rawIsBackpressured()) : false;
    } catch {
      return false;
    }
  }
  async function waitForDrain() {
    if (!rawWaitForDrain) return;
    try {
      await rawWaitForDrain();
    } catch {
      // ignore
    }
  }

  const initialRate = Number(opts.demoRate ?? opts.rate);
  const initialChunkChars = Number(opts.demoChunkChars ?? opts.chunkChars);
  const initialAutoApprove = opts.demoAutoApproveMs ?? opts.autoApproveMs ?? null;
  const optsState = {
    rate: Number.isFinite(initialRate) && initialRate >= 1 && initialRate <= 2000 ? initialRate : 50,
    chunkChars:
      Number.isInteger(initialChunkChars) && initialChunkChars >= 1 ? initialChunkChars : 160,
    paused: false,
    autoApproveMs:
      initialAutoApprove === null || initialAutoApprove === undefined
        ? null
        : Number.isFinite(Number(initialAutoApprove))
          ? Math.max(0, Math.round(Number(initialAutoApprove)))
          : null,
    demoLoop: Boolean(opts.demoLoop),
    seed: Number.isInteger(opts.demoSeed) ? opts.demoSeed : 1,
    deterministicClock: Boolean(opts.demoDeterministicClock),
  };

  const startedAt = Date.now();
  let clockCounter = 0;
  function now() {
    if (optsState.deterministicClock) {
      clockCounter += 1;
      return DEMO_BASE_AT + clockCounter;
    }
    return Date.now();
  }

  const projects = new Map();
  const sessions = new Map();
  const fsFiles = new Map();
  const fsDirs = new Set();
  const extraWorkspaceRoots = new Set();
  const assetFiles = new Map();
  const gitRepos = new Map();
  const workflowRuns = buildWorkflowFixtures();
  const terminals = new Map();
  const browserExtState = {
    running: false,
    host: '127.0.0.1',
    port: 47821,
    connected: false,
    extensionVersion: '1.4.2',
    extensionPath: CHROME_EXT_PATH,
    generation: 0,
    tabs: [],
    error: null,
  };
  const authState = {
    authenticated: false,
    provider: null,
    accountLabel: null,
    loginUrl: 'https://zcode.ai/login?redirect_uri=zcode-rune%3A%2F%2Fauth%2Fcallback',
    pending: null,
  };
  const settingsState = {
    locale: 'zh-CN',
    localePreference: 'zh-CN',
    messageStreamShowReasoning: true,
    zcodeInteractionBehavior: 'queue',
    desktopWindowSize: { width: 1440, height: 900, maximized: false },
  };
  let lastUnreadAt = 0;
  const git = buildGitFixtures();
  let projectCounter = 0;
  let subCounter = 0;
  let inputCounter = 0;
  let gitCommitCounter = 0;
  let terminalCounter = 0;
  let authCounter = 0;
  let defaultSelection = null;
  let closed = false;
  let bridgeInfo = null;
  let modelRevision = 7;

  const MEGA_TEXT = buildMegaMarkdown(optsState.seed);
  const MEGA_REASONING = buildMegaReasoning();
  const MEGA_TOTAL_CP = countCodePoints(MEGA_TEXT);
  const MEGA_REASONING_CHUNKS = 40;
  const PREFERRED_SELECTION = {
    providerId: 'zai',
    modelId: 'glm-4.7',
    options: { reasoningLevel: 'high' },
  };
  const MODEL_PROVIDERS = [
    {
      providerId: 'zai',
      providerName: 'Z.ai',
      templateId: 'zai-api',
      config: {
        api: { type: 'anthropic', baseUrl: 'https://api.z.ai/api/anthropic' },
        enabled: true,
      },
      models: [
        {
          modelId: 'glm-4.7',
          config: {
            enabled: true,
            optionSpecs: {
              reasoningLevel: {
                values: ['low', 'medium', 'high'],
                map: 'low=low,medium=medium,high=high',
              },
            },
          },
          reasoningLevels: ['low', 'medium', 'high'],
        },
        {
          modelId: 'glm-4.7-flash',
          config: {
            enabled: true,
            optionSpecs: {
              reasoningLevel: {
                values: ['low', 'medium', 'high'],
                map: 'low=low,medium=medium,high=high',
              },
            },
          },
          reasoningLevels: ['low', 'medium', 'high'],
        },
      ],
    },
    {
      providerId: 'deepseek',
      providerName: 'DeepSeek',
      templateId: 'deepseek-api',
      config: {
        api: { type: 'openai', baseUrl: 'https://api.deepseek.com/v1' },
        enabled: true,
      },
      models: [
        {
          modelId: 'deepseek-v3',
          config: {
            enabled: true,
            optionSpecs: { reasoningLevel: { values: ['low', 'high', 'max'] } },
          },
          reasoningLevels: ['low', 'high', 'max'],
        },
      ],
    },
  ];

  function normalizePath(p) {
    let n = path.posix.normalize(p);
    if (n.length > 1 && n.endsWith('/')) n = n.slice(0, -1);
    return n;
  }

  function addFile(absPath, content) {
    fsFiles.set(normalizePath(absPath), content);
  }

  function addAssetFile(def) {
    const normalized = normalizePath(def.path);
    let buffer;
    if (def.buffer) buffer = Buffer.from(def.buffer);
    else if (def.base64) buffer = Buffer.from(def.base64, 'base64');
    else buffer = Buffer.from(def.text ?? '', 'utf8');
    assetFiles.set(normalized, {
      buffer,
      mimeType: def.mimeType,
      previewKind: def.previewKind,
      textContent: def.text,
      binary: Boolean(def.binary),
    });
    fsFiles.set(normalized, def.text ?? '');
  }

  function ensureSyntheticRoot(rootPath, name) {
    const normalized = normalizePath(rootPath);
    const prefix = `${normalized}/`;
    for (const filePath of fsFiles.keys()) {
      if (filePath.startsWith(prefix)) return;
    }
    addFile(`${normalized}/README.md`, defaultSyntheticReadme(name, normalized));
    addFile(
      `${normalized}/src/index.ts`,
      `// synthetic entry for ${name}\nexport const root = ${JSON.stringify(normalized)};\n`,
    );
  }

  function allowedRoots() {
    const roots = new Set();
    for (const project of projects.values()) {
      if (project.deleted) continue;
      for (const r of project.roots) roots.add(normalizePath(r.rootPath));
    }
    for (const session of sessions.values()) {
      if (session.deleted) continue;
      roots.add(normalizePath(session.workspacePath));
    }
    for (const root of extraWorkspaceRoots) roots.add(root);
    return [...roots].sort();
  }

  function isWithinAllowed(p, roots = allowedRoots()) {
    const np = normalizePath(p);
    return roots.some((root) => {
      if (np === root) return true;
      if (root === '/') return true;
      return np.startsWith(`${root}/`);
    });
  }

  function row(rowId, turnId, kind, offsetMs, extra) {
    return {
      rowId,
      turnId,
      createdAt: DEMO_BASE_AT + offsetMs,
      createdAtSeq: rowId,
      kind,
      ...extra,
    };
  }

  function permissionInteraction(interactionId, anchorRowId, toolCallId, toolName, summary, detail, at) {
    return {
      interactionId,
      kind: 'permission',
      anchorRowId,
      createdAt: at,
      payload: {
        kind: 'permission',
        toolCallId,
        toolName,
        summary,
        detail,
        freeText: true,
        options: [
          { optionId: 'allow', label: 'Allow once', kind: 'allowOnce' },
          { optionId: 'allowAlways', label: 'Always allow', kind: 'allowAlways' },
          { optionId: 'deny', label: 'Deny', kind: 'deny' },
        ],
      },
    };
  }

  function controlForPhase(phase, extra = {}) {
    const started = extra.startedAt ?? DEMO_BASE_AT;
    const lastError = extra.lastError ?? null;
    const apiRetry = extra.apiRetry ?? null;
    const stopTargetKind = extra.stopTargetKind ?? 'assistant';
    if (phase === 'running' || phase === 'prewarming') {
      return {
        phase,
        sessionEnded: false,
        canStop: true,
        stopState: phase === 'running' ? 'stoppable' : 'idle',
        stopTargetKind,
        activeWorks: phase === 'running' ? [{ kind: 'primaryTurn', startedAt: started }] : [],
        lastError,
        apiRetry,
      };
    }
    if (phase === 'completedSuccess' || phase === 'completedInterrupted' || phase === 'error') {
      return {
        phase,
        sessionEnded: true,
        canStop: false,
        stopState: 'idle',
        stopTargetKind,
        activeWorks: [],
        lastError,
        apiRetry,
      };
    }
    return {
      phase: 'draft',
      sessionEnded: false,
      canStop: false,
      stopState: 'idle',
      stopTargetKind,
      activeWorks: [],
      lastError,
      apiRetry,
    };
  }

  function newMegaReplay() {
    return {
      kind: 'mega',
      active: false,
      timer: null,
      waitingPermission: false,
      stage: 'reasoning',
      chunksEmitted: 0,
      reasoningOffset: 0,
      reasoningChunksDone: 0,
      mainOffset: 0,
      mainRemaining: MEGA_TOTAL_CP,
      autoApproveTimer: null,
    };
  }

  function makeReplay(session, kind) {
    if (kind === 'mega') return newMegaReplay();
    if (kind === 'bridge' || kind === 'async-job') {
      return {
        kind: 'permission',
        target: kind,
        active: false,
        timer: null,
        waitingPermission: true,
        stage: 'pending',
        chunksEmitted: 0,
      };
    }
    return null;
  }

  function createSessionRecord(spec) {
    const provider = spec.provider ?? 'zai';
    const model = spec.model ?? 'glm-4.7';
    const thought = spec.thought ?? 'high';
    const modelSelection = spec.modelSelection
      ? clone(spec.modelSelection)
      : { providerId: provider, modelId: model, options: { reasoningLevel: thought } };
    const rowsSorted = sortRows(clone(spec.rows ?? []));
    const control = controlForPhase(spec.phase ?? 'draft', {
      startedAt: spec.startedAt ?? DEMO_BASE_AT,
      lastError: spec.lastError ?? null,
      apiRetry: spec.apiRetry ?? null,
      stopTargetKind: spec.stopTargetKind,
    });
    if (spec.controlExtra) Object.assign(control, clone(spec.controlExtra));
    let maxTurn = 0;
    for (const r of rowsSorted) {
      if (typeof r.turnId === 'string' && r.turnId.startsWith('turn_')) {
        const num = Number.parseInt(r.turnId.slice(5), 10);
        if (Number.isInteger(num) && num > maxTurn) maxTurn = num;
      }
    }
    const session = {
      sessionId: spec.sessionId,
      projectId: spec.projectId ?? null,
      workspacePath: normalizePath(spec.workspacePath),
      title: spec.title ?? 'New chat',
      titleOverridden: Boolean(spec.titleOverridden),
      createdAt: spec.createdAt ?? now(),
      updatedAt: spec.updatedAt ?? spec.createdAt ?? now(),
      archived: Boolean(spec.archived),
      pinned: Boolean(spec.pinned),
      unreadAt: spec.unreadAt ?? null,
      deleted: false,
      provider,
      model,
      thought,
      thoughtLevels: clone(spec.thoughtLevels ?? ['low', 'medium', 'high']),
      modelSelection,
      mode: spec.mode ?? 'build',
      planEnabled: Boolean(spec.planEnabled),
      followupMode: 'queue',
      logEpoch: `epoch_demo_${spec.sessionId}`,
      epochGeneration: 0,
      epochInitialSeq: 0,
      seq: 0,
      revision: spec.revision ?? 1,
      control,
      inputRouting: { mode: 'enqueue' },
      queue: { items: [], autoDrain: true },
      pendingInteractions: clone(spec.pendingInteractions ?? []),
      pendingCommands: [],
      backgroundWorks: [],
      goal: spec.goal ?? null,
      plan: spec.plan ?? null,
      latestFileChanges: spec.latestFileChanges ?? null,
      workspaceHookAdmission: null,
      modelTransition: null,
      usage: spec.usage ?? defaultUsage(),
      rows: rowsSorted,
      nextRowId: rowsSorted.reduce((m, r) => Math.max(m, r.rowId), 0) + 1,
      turnCounter: maxTurn,
      responseCounter: 0,
      subscriptions: new Map(),
      deltaLog: [],
      replay: null,
      autoApproveTimers: new Map(),
      availabilityOverride: null,
    };
    const initialSeq = spec.initialSeq ?? rowsSorted.length;
    session.initialSeq = initialSeq;
    session.epochInitialSeq = initialSeq;
    session.seq = initialSeq;
    if (spec.replayKind) session.replay = makeReplay(session, spec.replayKind);
    sessions.set(session.sessionId, session);
    return session;
  }

  function initFixtures() {
    projects.set('proj_zcode_rune', {
      id: 'proj_zcode_rune',
      name: 'zcode-rune',
      nameOverridden: false,
      roots: [{ rootPath: '/workspace/zcode-rune', position: 0, isPrimary: true }],
      primaryRoot: '/workspace/zcode-rune',
      pinned: true,
      deleted: false,
      position: 0,
      createdAt: DEMO_BASE_AT - 5 * 86400000,
      updatedAt: DEMO_BASE_AT + 5000,
    });
    projects.set('proj_demo_web', {
      id: 'proj_demo_web',
      name: 'demo-web',
      nameOverridden: false,
      roots: [{ rootPath: '/workspace/demo-web', position: 0, isPrimary: true }],
      primaryRoot: '/workspace/demo-web',
      pinned: false,
      deleted: false,
      position: 1,
      createdAt: DEMO_BASE_AT - 4 * 86400000,
      updatedAt: DEMO_BASE_AT + 4000,
    });
    projects.set('proj_demo_cli', {
      id: 'proj_demo_cli',
      name: 'demo-cli',
      nameOverridden: false,
      roots: [{ rootPath: '/workspace/demo-cli', position: 0, isPrimary: true }],
      primaryRoot: '/workspace/demo-cli',
      pinned: false,
      deleted: false,
      position: 2,
      createdAt: DEMO_BASE_AT - 3 * 86400000,
      updatedAt: DEMO_BASE_AT + 3000,
    });

    // ── synthetic zcode-rune filesystem ──
    addFile(
      '/workspace/zcode-rune/README.md',
      [
        '# zcode-rune',
        '',
        'ZCode Rune Phase 1 — 1:1 ZCode Rune desktop client + thin Node Local Host bridge.',
        '',
        '## Run demo bridge',
        '',
        '```bash',
        'node bridge/index.mjs --demo',
        'node bridge/test-demo.mjs',
        '```',
        '',
        'See `docs/bridge-protocol.md` for the full NDJSON contract.',
        '',
      ].join('\n'),
    );
    addFile('/workspace/zcode-rune/docs/bridge-protocol.md', buildProtocolDocSummary());
    addFile(
      '/workspace/zcode-rune/data/metrics.csv',
      [
        'service,region,latency_ms,notes',
        'gateway,us-east,42,"healthy, p99 85ms"',
        'gateway,eu-west,57,"warming, p99 110ms"',
        'router,us-east,38,"ok, no retries"',
        'router,ap-south,91,"elevated, watch queue"',
        'ledger,us-east,64,"steady, 0 diffs"',
        'worker,eu-west,73,"retry, rateLimit=3"',
      ].join('\n') + '\n',
    );
    addFile(
      '/workspace/zcode-rune/bridge/src/main.mjs',
      [
        '// Reference bridge entry sketch (actual entry: bridge/index.mjs)',
        'import { createDemoBackend } from "./demo.mjs";',
        '',
        'export async function boot(opts, io) {',
        '  const backend = await createDemoBackend(opts, io);',
        '  const info = await backend.init();',
        '  io.emit("bridge.ready", info);',
        '  return backend;',
        '}',
        '',
      ].join('\n'),
    );
    addFile(
      '/workspace/zcode-rune/bridge/demo/projects.json',
      JSON.stringify(
        [
          { id: 'proj_zcode_rune', name: 'zcode-rune', root: '/workspace/zcode-rune' },
          { id: 'proj_demo_web', name: 'demo-web', root: '/workspace/demo-web' },
          { id: 'proj_demo_cli', name: 'demo-cli', root: '/workspace/demo-cli' },
        ],
        null,
        2,
      ) + '\n',
    );
    addFile(
      '/workspace/zcode-rune/packages/desktop/src/main.ts',
      [
        '// Minimal desktop main fixture',
        'export function createWindow() {',
        '  return { title: "ZCode Rune", width: 1440, height: 900 };',
        '}',
        '',
      ].join('\n'),
    );
    addFile('/workspace/zcode-rune/.gitignore', 'node_modules/\ndist/\nout/\n');

    // ── synthetic demo-web filesystem ──
    addFile(
      '/workspace/demo-web/README.md',
      '# demo-web\n\nHosted control plane for LLM infrastructure.\n',
    );
    addFile(
      '/workspace/demo-web/package.json',
      '{\n  "name": "demo-web",\n  "private": true,\n  "type": "module"\n}\n',
    );
    addFile(
      '/workspace/demo-web/packages/console/src/routing/failover.ts',
      [
        'export async function routeWithFailover(provider: string) {',
        '  const probe = await probeProvider(provider, { timeoutMs: 8000 });',
        '  if (!probe.ok) {',
        '    logRetry({ provider, reasonCode: probe.reasonCode });',
        '    return fallbackProvider(provider);',
        '  }',
        '  return provider;',
        '}',
        '',
      ].join('\n'),
    );
    addFile(
      '/workspace/demo-web/packages/console/src/ledger/reconcile.ts',
      [
        'export function partitionFor(day: string) {',
        '  return `events/${day}/`;',
        '}',
        '',
        'export function dedupeByRequestId(rows: Row[]) {',
        '  return [...new Map(rows.map((r) => [r.requestId, r])).values()];',
        '}',
        '',
      ].join('\n'),
    );
    addFile(
      '/workspace/demo-web/packages/console/src/pricing/schema.ts',
      [
        'export interface ModelCost {',
        '  text?: { input: number; output: number };',
        '  image?: { input?: number; output?: number };',
        '  video?: { input?: number; output?: number };',
        '}',
        '',
      ].join('\n'),
    );

    // ── synthetic demo-cli filesystem ──
    addFile(
      '/workspace/demo-cli/README.md',
      '# demo-cli\n\n3D voxel demolition sandbox (Godot 4.7.2 + Rust gdext + Jolt).\n',
    );
    addFile(
      '/workspace/demo-cli/Cargo.toml',
      '[package]\nname = "demo-cli"\nversion = "0.1.0"\nedition = "2024"\n',
    );
    addFile(
      '/workspace/demo-cli/src/physics/async_job.rs',
      [
        '// Rigid Body Stress Model (demo fixture)',
        'pub struct AsyncJobWorld {',
        '    pub solver_running: bool,',
        '    pub chunks: Vec<Chunk>,',
        '}',
        '',
        'pub fn solve_step(world: &mut AsyncJobWorld) {',
        '    for chunk in &mut world.chunks {',
        '        chunk.resolve_contacts();',
        '    }',
        '}',
        '',
      ].join('\n'),
    );
    addFile(
      '/workspace/demo-cli/src/world/terrain.rs',
      [
        '// Infinite valley streaming terrain fixture',
        'pub struct Chunk {',
        '    pub seed: u64,',
        '    pub height: f32,',
        '}',
        '',
        'pub fn sample_height(seed: u64, x: f32, z: f32) -> f32 {',
        '    ((x * 0.01).sin() + (z * 0.013).cos()) * 24.0 + (seed % 7) as f32',
        '}',
        '',
      ].join('\n'),
    );

    for (const def of DEMO_ASSET_DEFS) addAssetFile(def);

    // ── sessions ──
    const megaTurn = 'turn_mega_1';
    createSessionRecord({
      sessionId: 'sess_rune_mega',
      projectId: 'proj_zcode_rune',
      workspacePath: '/workspace/zcode-rune',
      title: '全链路评审：3200 行架构手册流式压测',
      createdAt: DEMO_BASE_AT - 1800000,
      updatedAt: DEMO_BASE_AT + 1000,
      pinned: true,
      archived: false,
      phase: 'running',
      modelSelection: {
        providerId: 'zai',
        modelId: 'glm-4.7',
        options: { reasoningLevel: 'high' },
      },
      thought: 'high',
      replayKind: 'mega',
      initialSeq: 6,
      revision: 1,
      rows: [
        row(1, megaTurn, 'turnHeader', 0, {
          origin: 'userInput',
          executionKind: 'agent',
          state: 'running',
          startedAt: DEMO_BASE_AT,
        }),
        row(2, megaTurn, 'userInput', 10, {
          origin: 'realUser',
          inputKind: 'sendText',
          text: '请生成一份 3200 行以上的全链路架构评审手册，覆盖协议、并发、性能、测试与风险。',
          sourceCommandId: 'cmd_demo_mega',
        }),
        row(3, megaTurn, 'reasoning', 20, {
          text: '',
          state: 'streaming',
          assistantResponseId: 'resp_mega_1',
        }),
        row(4, megaTurn, 'toolCall', 30, {
          assistantResponseId: 'resp_mega_1',
          toolCallId: 'call_mega_read',
          toolName: 'read_file',
          status: 'inputStreaming',
          inputText: '',
        }),
        row(5, megaTurn, 'toolCall', 32, {
          assistantResponseId: 'resp_mega_1',
          toolCallId: 'call_mega_grep',
          toolName: 'grep',
          status: 'inputStreaming',
          inputText: '',
        }),
        row(6, megaTurn, 'toolCall', 34, {
          assistantResponseId: 'resp_mega_1',
          toolCallId: 'call_mega_bash',
          toolName: 'bash',
          status: 'inputStreaming',
          inputText: '',
        }),
      ],
    });

    const workflowBase = DEMO_WORKFLOW_BASE;
    const workflowLaunchMeta = {
      runId: 'wf_run_01',
      toolCallId: 'launch_wf_01',
      name: '发布前全链路验证',
      scope: 'project',
      path: '/workspace/zcode-rune/.zcode/workflows/release-verify.md',
      args: { profile: 'release', checks: ['build', 'protocol', 'desktop'] },
      description: '并行执行构建、协议兼容与桌面端回归检查',
    };
    const workflowSession = createSessionRecord({
      sessionId: 'sess_rune_workflow',
      projectId: 'proj_zcode_rune',
      workspacePath: '/workspace/zcode-rune',
      title: '发布前全链路验证（动态工作流）',
      createdAt: workflowBase - 12000,
      updatedAt: workflowBase + 4280,
      archived: false,
      pinned: false,
      phase: 'running',
      initialSeq: 3,
      revision: 2,
      rows: [
        row(1, 'turn_workflow_1', 'turnHeader', 48000, {
          origin: 'workflowLaunch',
          executionKind: 'controlOnly',
          state: 'running',
          startedAt: workflowBase,
          workflowLaunch: clone(workflowLaunchMeta),
        }),
        row(2, 'turn_workflow_1', 'userInput', 48010, {
          origin: 'workflowLaunch',
          inputKind: 'sendText',
          inputOrigin: 'desktop',
          text: '运行工作流：发布前全链路验证',
          sourceCommandId: 'cmd_demo_workflow',
          workflowLaunch: clone(workflowLaunchMeta),
        }),
        row(3, 'turn_workflow_1', 'assistantText', 48020, {
          assistantResponseId: 'resp_workflow_1',
          text: '动态工作流已启动（`wf_run_01`），正在并行执行 Rust 构建检查与桥协议回归；n5 等待 n3，n6 汇总全部节点。\n\n- 当前运行：wf_run_01 · running\n- 节点：7 个（2 read / 3 run / 2 synthesis）\n- 并行分支：n3、n4 均依赖 n2',
          state: 'streaming',
        }),
      ],
    });
    workflowSession.backgroundWorks = [
      {
        workId: 'wf_run_01',
        kind: 'workflow',
        title: '发布前全链路验证',
        status: 'running',
        startedAt: workflowBase,
      },
    ];

    const bridgeCmd = { command: 'pnpm --filter @zcode/rune-bridge test', cwd: '/workspace/zcode-rune' };
    const bridgeInteraction = permissionInteraction(
      'int_rune_1',
      4,
      'call_bridge_bash_1',
      'bash',
      'Run bridge protocol tests',
      bridgeCmd,
      DEMO_BASE_AT + 900,
    );
    const bridgeSession = createSessionRecord({
      sessionId: 'sess_rune_bridge',
      projectId: 'proj_zcode_rune',
      workspacePath: '/workspace/zcode-rune',
      title: 'NDJSON 桥协议与权限回执',
      createdAt: DEMO_BASE_AT - 1200000,
      updatedAt: DEMO_BASE_AT + 900,
      pinned: false,
      archived: false,
      phase: 'running',
      replayKind: 'bridge',
      pendingInteractions: [bridgeInteraction],
      initialSeq: 4,
      revision: 3,
      rows: [
        row(1, 'turn_1', 'turnHeader', -1200000, {
          origin: 'userInput',
          executionKind: 'agent',
          state: 'running',
          startedAt: DEMO_BASE_AT - 1200000,
        }),
        row(2, 'turn_1', 'userInput', -1199990, {
          origin: 'realUser',
          inputKind: 'sendText',
          text: '请实现 NDJSON 桥的权限回执流程，并在测试通过后汇报结果。',
          sourceCommandId: 'cmd_demo_bridge',
        }),
        row(3, 'turn_1', 'reasoning', -1199500, {
          text: '先核对协议：subscribe ACK 先于 snapshot；权限请求必须等 replyPermission 后再续跑 bash 工具。',
          state: 'complete',
          durationMs: 820,
          assistantResponseId: 'resp_bridge_1',
        }),
        row(4, 'turn_1', 'toolCall', -1199000, {
          assistantResponseId: 'resp_bridge_1',
          toolCallId: 'call_bridge_bash_1',
          toolName: 'bash',
          status: 'pendingApproval',
          inputText: JSON.stringify(bridgeCmd),
          input: bridgeCmd,
          approvalInteractionId: 'int_rune_1',
        }),
      ],
    });
    const makeQueuedItem = (queueItemId, text, seq, extra = {}) => ({
      sourceCommandId: `cmd_${queueItemId}`,
      queueItemId,
      clientId: 'zcode-rune-bridge',
      kind: 'sendText',
      text,
      attachments: [],
      mode: 'build',
      planEnabled: false,
      delivery: { requested: 'queue', admitted: 'queue' },
      order: { admissionSeq: seq, queuePosition: seq - 1 },
      steer: { state: 'notRequested' },
      dispatch: { state: 'queued' },
      admittedAt: DEMO_BASE_AT + 800 + seq,
      ...extra,
    });
    bridgeSession.queue = {
      autoDrain: true,
      items: [
        makeQueuedItem('q_bridge_1', '补充检查权限回执顺序', 1, {
          attachments: [
            {
              name: 'bridge-protocol.md',
              path: '/workspace/zcode-rune/docs/bridge-protocol.md',
            },
          ],
        }),
        makeQueuedItem('q_bridge_2', '完成后运行一次完整回归测试', 2),
      ],
    };

    createSessionRecord({
      sessionId: 'sess_rune_ui',
      projectId: 'proj_zcode_rune',
      workspacePath: '/workspace/zcode-rune',
      title: '对话流 1:1 视觉还原：代码块 / LaTeX / Mermaid',
      createdAt: DEMO_BASE_AT - 900000,
      updatedAt: DEMO_BASE_AT + 800,
      archived: false,
      phase: 'completedSuccess',
      initialSeq: 5,
      revision: 5,
      rows: [
        row(1, 'turn_1', 'turnHeader', -900000, {
          origin: 'userInput',
          executionKind: 'agent',
          state: 'completedSuccess',
          startedAt: DEMO_BASE_AT - 900000,
          endedAt: DEMO_BASE_AT - 897000,
          entityId: 'turn_ui_1',
          actions: { canRewindFiles: true },
        }),
        row(2, 'turn_1', 'userInput', -899990, {
          origin: 'realUser',
          inputKind: 'sendText',
          text: '展示 Markdown 标题、列表、引用、表格、脚注、ts/rust 代码、行内与块级 LaTeX、Mermaid 渲染。',
          sourceCommandId: 'cmd_demo_ui',
          entityId: 'row_ui_user_2',
          actions: { canEdit: true },
        }),
        row(3, 'turn_1', 'reasoning', -899500, {
          text: '整理富文本样例，确保每种语法都有至少一处覆盖。',
          state: 'complete',
          durationMs: 610,
          assistantResponseId: 'resp_ui_1',
        }),
        row(4, 'turn_1', 'toolCall', -899000, {
          assistantResponseId: 'resp_ui_1',
          toolCallId: 'call_ui_read',
          toolName: 'read_file',
          status: 'success',
          inputText: JSON.stringify({ path: '/workspace/zcode-rune/docs/bridge-protocol.md' }),
          input: { path: '/workspace/zcode-rune/docs/bridge-protocol.md' },
          output: { output: 'Read protocol summary (200+ lines)' },
          startedAt: DEMO_BASE_AT - 899000,
          endedAt: DEMO_BASE_AT - 898500,
        }),
        row(5, 'turn_1', 'assistantText', -898000, {
          assistantResponseId: 'resp_ui_2',
          text: makeRichUiText(),
          state: 'complete',
          entityId: 'row_ui_assistant_5',
          actions: { canFork: true },
        }),
      ],
    });

    createSessionRecord({
      sessionId: 'sess_rune_git',
      projectId: 'proj_zcode_rune',
      workspacePath: '/workspace/zcode-rune',
      title: 'Git diff 面板与文件树状态',
      createdAt: DEMO_BASE_AT - 800000,
      updatedAt: DEMO_BASE_AT + 700,
      archived: false,
      phase: 'completedSuccess',
      initialSeq: 6,
      revision: 5,
      rows: [
        row(1, 'turn_1', 'turnHeader', -800000, {
          origin: 'userInput',
          executionKind: 'agent',
          state: 'completedSuccess',
          startedAt: DEMO_BASE_AT - 800000,
          endedAt: DEMO_BASE_AT - 797000,
          fileChanges: {
            additions: 171,
            deletions: 10,
            files: ['docs/bridge-protocol.md', 'bridge/src/main.mjs', 'README.md'],
          },
        }),
        row(2, 'turn_1', 'userInput', -799990, {
          origin: 'realUser',
          inputKind: 'sendText',
          text: '检查 docs/bridge-protocol.md 与 bridge/src/main.mjs 的改动并汇总 Git 状态。',
          sourceCommandId: 'cmd_demo_git',
        }),
        row(3, 'turn_1', 'reasoning', -799500, {
          text: '先看 git status，再读取两个未暂存文件的 diff 与 README 的暂存变更。',
          state: 'complete',
          durationMs: 540,
        }),
        row(4, 'turn_1', 'toolCall', -799000, {
          assistantResponseId: 'resp_git_1',
          toolCallId: 'call_git_status',
          toolName: 'bash',
          status: 'success',
          inputText: JSON.stringify({ command: 'git status --short' }),
          input: { command: 'git status --short' },
          output: {
            output: ' M docs/bridge-protocol.md\n M bridge/src/main.mjs\nM  README.md',
            display: {
              kind: 'bash_output',
              output: ' M docs/bridge-protocol.md\n M bridge/src/main.mjs\nM  README.md',
            },
          },
          startedAt: DEMO_BASE_AT - 799000,
          endedAt: DEMO_BASE_AT - 798600,
        }),
        row(5, 'turn_1', 'toolCall', -798500, {
          assistantResponseId: 'resp_git_1',
          toolCallId: 'call_git_diff_protocol',
          toolName: 'read_file',
          status: 'success',
          inputText: JSON.stringify({ path: '/workspace/zcode-rune/docs/bridge-protocol.md' }),
          input: { path: '/workspace/zcode-rune/docs/bridge-protocol.md' },
          output: {
            output: '120 additions, 8 deletions',
            display: {
              kind: 'file_diff',
              path: '/workspace/zcode-rune/docs/bridge-protocol.md',
              additions: 120,
              deletions: 8,
              patch: '@@ -6,6 +6,10 @@\n+logs go to stderr\n+backpressure pauses replay\n',
            },
          },
          startedAt: DEMO_BASE_AT - 798500,
          endedAt: DEMO_BASE_AT - 798000,
        }),
        row(6, 'turn_1', 'assistantText', -797500, {
          assistantResponseId: 'resp_git_2',
          text: makeGitSummaryText(),
          state: 'complete',
        }),
      ],
    });

    const failoverCmd = { command: 'pnpm console probe --provider zai' };
    createSessionRecord({
      sessionId: 'sess_console_failover',
      projectId: 'proj_demo_web',
      workspacePath: '/workspace/demo-web',
      title: '推理路由 failover 排查',
      createdAt: DEMO_BASE_AT - 700000,
      updatedAt: DEMO_BASE_AT + 600,
      archived: false,
      phase: 'completedSuccess',
      apiRetry: {
        attempt: 1,
        maxAttempts: 3,
        nextRetryAt: DEMO_BASE_AT + 5000,
        reasonCode: 'provider.rateLimit',
      },
      initialSeq: 7,
      revision: 6,
      rows: [
        row(1, 'turn_1', 'turnHeader', -700000, {
          origin: 'userInput',
          executionKind: 'agent',
          state: 'completedSuccess',
          startedAt: DEMO_BASE_AT - 700000,
          endedAt: DEMO_BASE_AT - 697000,
        }),
        row(2, 'turn_1', 'userInput', -699990, {
          origin: 'realUser',
          inputKind: 'sendText',
          text: '排查推理路由 failover 为何触发限流，以及 tool 超时根因。',
          sourceCommandId: 'cmd_demo_failover',
        }),
        row(3, 'turn_1', 'reasoning', -699500, {
          text: '并行检查路由代码、限流分支与上游探测命令，确认 failover 是由 provider.rateLimit 与探测超时共同触发。',
          state: 'complete',
          durationMs: 910,
          assistantResponseId: 'resp_failover_1',
        }),
        row(4, 'turn_1', 'toolCall', -699000, {
          assistantResponseId: 'resp_failover_1',
          toolCallId: 'call_failover_grep',
          toolName: 'grep',
          status: 'success',
          inputText: JSON.stringify({
            pattern: 'provider.rateLimit',
            path: '/workspace/demo-web/packages/console/src/routing',
          }),
          input: {
            pattern: 'provider.rateLimit',
            path: '/workspace/demo-web/packages/console/src/routing',
          },
          output: { output: '3 matches in failover.ts' },
          startedAt: DEMO_BASE_AT - 699000,
          endedAt: DEMO_BASE_AT - 698500,
        }),
        row(5, 'turn_1', 'toolCall', -698900, {
          assistantResponseId: 'resp_failover_1',
          toolCallId: 'call_failover_read',
          toolName: 'read_file',
          status: 'success',
          inputText: JSON.stringify({
            path: '/workspace/demo-web/packages/console/src/routing/failover.ts',
          }),
          input: { path: '/workspace/demo-web/packages/console/src/routing/failover.ts' },
          output: { output: 'Read 8 lines from failover.ts' },
          startedAt: DEMO_BASE_AT - 698900,
          endedAt: DEMO_BASE_AT - 698400,
        }),
        row(6, 'turn_1', 'toolCall', -698300, {
          assistantResponseId: 'resp_failover_1',
          toolCallId: 'call_failover_bash',
          toolName: 'bash',
          status: 'error',
          inputText: JSON.stringify(failoverCmd),
          input: failoverCmd,
          output: { output: 'timeout after 30000ms' },
          error: { code: 'tool.timeout', message: 'Upstream probe timed out after 30000ms' },
          startedAt: DEMO_BASE_AT - 698300,
          endedAt: DEMO_BASE_AT - 667000,
        }),
        row(7, 'turn_1', 'assistantText', -666000, {
          assistantResponseId: 'resp_failover_2',
          text: makeFailoverText(),
          state: 'complete',
        }),
      ],
    });

    const r2Session = createSessionRecord({
      sessionId: 'sess_console_r2',
      projectId: 'proj_demo_web',
      workspacePath: '/workspace/demo-web',
      title: 'metrics sync 对账脚本',
      createdAt: DEMO_BASE_AT - 600000,
      updatedAt: DEMO_BASE_AT + 500,
      archived: false,
      phase: 'completedSuccess',
      initialSeq: 6,
      revision: 5,
      usage: defaultUsage({ usedTokens: 12800, inputTokens: 12800, outputTokens: 4200, cacheReadTokens: 6400 }),
      rows: [
        row(1, 'turn_1', 'turnHeader', -600000, {
          origin: 'userInput',
          executionKind: 'agent',
          state: 'completedSuccess',
          startedAt: DEMO_BASE_AT - 600000,
          endedAt: DEMO_BASE_AT - 597000,
        }),
        row(2, 'turn_1', 'userInput', -599990, {
          origin: 'realUser',
          inputKind: 'sendText',
          text: '编写并执行 metrics sync 对账脚本，输出差异与 usage 数据。',
          sourceCommandId: 'cmd_demo_r2',
        }),
        row(3, 'turn_1', 'reasoning', -599500, {
          text: '按日期分区列出对象，按 requestId 去重并与 usage rollup 总量比对。',
          state: 'complete',
          durationMs: 760,
        }),
        row(4, 'turn_1', 'toolCall', -599000, {
          assistantResponseId: 'resp_r2_1',
          toolCallId: 'call_r2_bash',
          toolName: 'bash',
          status: 'success',
          inputText: JSON.stringify({ command: 'node scripts/reconcile.mjs --day 2026-12-18' }),
          input: { command: 'node scripts/reconcile.mjs --day 2026-12-18' },
          output: {
            output: 'events_total=184230\nusage_rollup_total=184228\nmissing_in_rollup=2',
            display: {
              kind: 'bash_output',
              output: 'events_total=184230\nusage_rollup_total=184228\nmissing_in_rollup=2',
            },
          },
          startedAt: DEMO_BASE_AT - 599000,
          endedAt: DEMO_BASE_AT - 598200,
        }),
        row(5, 'turn_1', 'assistantText', -598000, {
          assistantResponseId: 'resp_r2_2',
          text: makeR2Text(),
          state: 'complete',
        }),
      ],
    });
    r2Session.pendingInteractions = [
      {
        interactionId: 'int_ask_r2_1',
        kind: 'userInput',
        anchorRowId: 4,
        createdAt: DEMO_BASE_AT + 520,
        payload: {
          kind: 'userInput',
          prompt: '对账发现 2 条差异，请选择下一步操作',
          freeText: true,
          toolName: 'AskUserQuestion',
          toolCallId: 'call_ask_r2_1',
          questions: [
            {
              header: '对账范围',
              question: '要对整个日期还是仅异常分区重跑？',
              multiSelect: false,
              options: [
                { value: 'full', label: '整个日期重新对账' },
                { value: 'partial', label: '仅重跑异常分区' },
              ],
            },
          ],
        },
      },
    ];

    createSessionRecord({
      sessionId: 'sess_console_pricing',
      projectId: 'proj_demo_web',
      workspacePath: '/workspace/demo-web',
      title: '定价 schema 迁移评审',
      createdAt: DEMO_BASE_AT - 500000,
      updatedAt: DEMO_BASE_AT + 400,
      archived: false,
      pinned: false,
      phase: 'completedSuccess',
      initialSeq: 4,
      revision: 4,
      rows: [
        row(1, 'turn_1', 'turnHeader', -500000, {
          origin: 'userInput',
          executionKind: 'agent',
          state: 'completedSuccess',
          startedAt: DEMO_BASE_AT - 500000,
          endedAt: DEMO_BASE_AT - 498500,
        }),
        row(2, 'turn_1', 'userInput', -499990, {
          origin: 'realUser',
          inputKind: 'sendText',
          text: '评审定价 schema 迁移，确认 v1/v2 字段兼容策略。',
          sourceCommandId: 'cmd_demo_pricing',
        }),
        row(3, 'turn_1', 'reasoning', -499800, {
          text: '确认 v1 只投影文本价格，v2 才发布图片与视频价格。',
          state: 'complete',
          durationMs: 320,
        }),
        row(4, 'turn_1', 'assistantText', -499500, {
          assistantResponseId: 'resp_pricing_1',
          text: makePricingText(),
          state: 'complete',
        }),
      ],
    });

    const asyncJobCmd = { command: 'cargo test -p demo-cli --lib async_job -- --nocapture', cwd: '/workspace/demo-cli' };
    const asyncJobInteraction = permissionInteraction(
      'int_demo_cli_1',
      6,
      'call_async_job_bash',
      'bash',
      'Run async job deadlock reproduction test',
      asyncJobCmd,
      DEMO_BASE_AT + 300,
    );
    createSessionRecord({
      sessionId: 'sess_demo_cli_async',
      projectId: 'proj_demo_cli',
      workspacePath: '/workspace/demo-cli',
      title: 'async job 异步求解线程死锁定位',
      createdAt: DEMO_BASE_AT - 400000,
      updatedAt: DEMO_BASE_AT + 300,
      archived: false,
      phase: 'running',
      replayKind: 'async-job',
      pendingInteractions: [asyncJobInteraction],
      initialSeq: 6,
      revision: 2,
      rows: [
        row(1, 'turn_1', 'turnHeader', -400000, {
          origin: 'userInput',
          executionKind: 'agent',
          state: 'running',
          startedAt: DEMO_BASE_AT - 400000,
        }),
        row(2, 'turn_1', 'userInput', -399990, {
          origin: 'realUser',
          inputKind: 'sendText',
          text: '定位 async job 异步求解线程死锁：检查求解线程与主线程的 async job 同步路径。',
          sourceCommandId: 'cmd_demo_async_job',
        }),
        row(3, 'turn_1', 'reasoning', -399900, {
          text: '正在比对求解线程的唤醒条件与主线程写锁顺序，疑似主线程持锁等待求解完成。',
          state: 'streaming',
          assistantResponseId: 'resp_async_job_1',
        }),
        row(4, 'turn_1', 'toolCall', -399500, {
          assistantResponseId: 'resp_async_job_1',
          toolCallId: 'call_async_job_read',
          toolName: 'read_file',
          status: 'running',
          inputText: JSON.stringify({ path: '/workspace/demo-cli/src/physics/async_job.rs' }),
          input: { path: '/workspace/demo-cli/src/physics/async_job.rs' },
          startedAt: DEMO_BASE_AT - 399500,
        }),
        row(5, 'turn_1', 'toolCall', -399400, {
          assistantResponseId: 'resp_async_job_1',
          toolCallId: 'call_async_job_grep',
          toolName: 'grep',
          status: 'running',
          inputText: JSON.stringify({ pattern: 'Mutex|Condvar|solve', path: '/workspace/demo-cli/src' }),
          input: { pattern: 'Mutex|Condvar|solve', path: '/workspace/demo-cli/src' },
          startedAt: DEMO_BASE_AT - 399400,
        }),
        row(6, 'turn_1', 'toolCall', -399300, {
          assistantResponseId: 'resp_async_job_1',
          toolCallId: 'call_async_job_bash',
          toolName: 'bash',
          status: 'pendingApproval',
          inputText: JSON.stringify(asyncJobCmd),
          input: asyncJobCmd,
          approvalInteractionId: 'int_demo_cli_1',
          startedAt: DEMO_BASE_AT - 399300,
        }),
      ],
    });

    createSessionRecord({
      sessionId: 'sess_demo_cli_world',
      projectId: 'proj_demo_cli',
      workspacePath: '/workspace/demo-cli',
      title: '无限山谷流式地形性能回放',
      createdAt: DEMO_BASE_AT - 300000,
      updatedAt: DEMO_BASE_AT + 200,
      archived: true,
      phase: 'completedSuccess',
      initialSeq: 5,
      revision: 4,
      rows: [
        row(1, 'turn_1', 'turnHeader', -300000, {
          origin: 'userInput',
          executionKind: 'agent',
          state: 'completedSuccess',
          startedAt: DEMO_BASE_AT - 300000,
          endedAt: DEMO_BASE_AT - 298000,
        }),
        row(2, 'turn_1', 'userInput', -299990, {
          origin: 'realUser',
          inputKind: 'sendText',
          text: '回放无限山谷流式地形，汇总帧率与加载指标。',
          sourceCommandId: 'cmd_demo_world',
        }),
        row(3, 'turn_1', 'reasoning', -299800, {
          text: '采样 64 个地形 chunk 的加载耗时与帧时间分布。',
          state: 'complete',
          durationMs: 280,
        }),
        row(4, 'turn_1', 'toolCall', -299600, {
          assistantResponseId: 'resp_world_1',
          toolCallId: 'call_world_bash',
          toolName: 'bash',
          status: 'success',
          inputText: JSON.stringify({ command: 'godot --headless --script res://tools/replay_world.gd' }),
          input: { command: 'godot --headless --script res://tools/replay_world.gd' },
          output: {
            output: 'loadMs=420 p95FrameMs=6.8 chunksReady=64 crashes=0',
            display: {
              kind: 'bash_output',
              output: 'loadMs=420 p95FrameMs=6.8 chunksReady=64 crashes=0',
            },
          },
          startedAt: DEMO_BASE_AT - 299600,
          endedAt: DEMO_BASE_AT - 298600,
        }),
        row(5, 'turn_1', 'assistantText', -298500, {
          assistantResponseId: 'resp_world_2',
          text: makeDemoCliWorldText(),
          state: 'complete',
        }),
      ],
    });
  }

  // ───────────────────────────── projections & events ─────────────────────────────

  function sortRows(rows) {
    return [...rows].sort((a, b) => a.rowId - b.rowId);
  }

  function findRow(session, rowId) {
    return session.rows.find((r) => r.rowId === rowId) || null;
  }

  function computeSessionSummary(session) {
    let status;
    const phase = session.control.phase;
    if (phase === 'running' || phase === 'prewarming') status = 'running';
    else if (phase === 'error') status = 'error';
    else status = 'completed';
    const summary = {
      sessionId: session.sessionId,
      projectId: session.projectId ?? null,
      hostId: 'local',
      workspacePath: session.workspacePath,
      title: session.title,
      titleOverridden: Boolean(session.titleOverridden),
      createdAt: session.createdAt,
      updatedAt: session.updatedAt,
      archived: Boolean(session.archived),
      pinned: Boolean(session.pinned),
      ...(session.unreadAt ? { unreadAt: session.unreadAt } : {}),
      provider: session.provider,
      model: session.model,
      thoughtLevel: session.thought,
      status,
      phase,
      lastError: session.control.lastError
        ? {
            ...(session.control.lastError.code !== undefined
              ? { code: session.control.lastError.code }
              : {}),
            message: session.control.lastError.message ?? '',
            ...(session.control.lastError.traceId !== undefined
              ? { traceId: session.control.lastError.traceId }
              : {}),
          }
        : null,
    };
    return summary;
  }

  function computeProjectSummary(project) {
    const projSessions = [...sessions.values()].filter(
      (s) => s.projectId === project.id && !s.deleted,
    );
    let lastActivityAt = null;
    for (const s of projSessions) {
      if (lastActivityAt === null || s.updatedAt > lastActivityAt) lastActivityAt = s.updatedAt;
    }
    return {
      id: project.id,
      name: project.name,
      nameOverridden: Boolean(project.nameOverridden),
      hostId: 'local',
      roots: clone(project.roots),
      primaryRoot: project.primaryRoot ?? null,
      primaryRootStatus: 'available',
      pinned: Boolean(project.pinned),
      deleted: Boolean(project.deleted),
      position: project.position,
      createdAt: project.createdAt,
      updatedAt: project.updatedAt,
      sessionCount: projSessions.length,
      lastActivityAt,
    };
  }

  function buildAvailability(session) {
    const busy = session.control.phase === 'running' || session.control.phase === 'prewarming';
    const availability = {
      fork: busy ? { allowed: false, reasonCode: 'session.busy' } : { allowed: true },
      compact: { allowed: true },
      switchModelConfig: { allowed: true },
      setFollowupMode: { allowed: true },
      queueEdit: { allowed: true },
      sendQueuedNow: { allowed: true },
      pauseGoal: { allowed: false, reasonCode: 'goal.none' },
      resumeGoal: { allowed: false, reasonCode: 'goal.none' },
    };
    if (session.availabilityOverride && typeof session.availabilityOverride === 'object') {
      Object.assign(availability, clone(session.availabilityOverride));
    }
    return availability;
  }

  function buildSnapshot(session) {
    return {
      protocolVersion: 1,
      sessionId: session.sessionId,
      logEpoch: session.logEpoch,
      seq: session.seq,
      revision: session.revision,
      control: clone(session.control),
      availability: buildAvailability(session),
      inputRouting: clone(session.inputRouting),
      meta: {
        title: session.title,
        titleSource: session.titleOverridden ? 'custom' : 'generated',
      },
      config: {
        modelSelection: clone(session.modelSelection),
        provider: session.provider,
        model: session.model,
        thought: session.thought,
        thoughtLevels: clone(session.thoughtLevels),
        followupMode: session.followupMode,
        mode: session.mode,
        planEnabled: Boolean(session.planEnabled),
      },
      modelTransition: session.modelTransition ? clone(session.modelTransition) : null,
      usage: clone(session.usage),
      queue: clone(session.queue),
      pendingInteractions: clone(session.pendingInteractions),
      pendingCommands: clone(session.pendingCommands),
      backgroundWorks: clone(session.backgroundWorks),
      goal: session.goal ?? null,
      plan: session.plan ?? null,
      latestFileChanges: session.latestFileChanges ?? null,
      workspaceHookAdmission: session.workspaceHookAdmission ?? null,
      rows: {
        window: clone(session.rows),
        totalCount: session.rows.length,
        firstRowId: session.rows.length > 0 ? session.rows[0].rowId : null,
      },
    };
  }

  function buildStatusParams(session, sub) {
    const pending = session.pendingInteractions ?? [];
    return {
      sessionId: session.sessionId,
      workspacePath: sub.workspacePath,
      ...(sub.workspaceIdentity ? { workspaceIdentity: sub.workspaceIdentity } : {}),
      subscriptionId: sub.subscriptionId,
      revision: session.revision,
      phase: session.control.phase,
      sessionEnded: Boolean(session.control.sessionEnded),
      canStop: Boolean(session.control.canStop),
      stopState: session.control.stopState,
      stopTargetKind: session.control.stopTargetKind,
      activeWorkCount: Array.isArray(session.control.activeWorks)
        ? session.control.activeWorks.length
        : 0,
      hasBackgroundWork: (session.backgroundWorks ?? []).some((w) => w && w.status === 'running'),
      title: session.title,
      titleSource: session.titleOverridden ? 'custom' : 'generated',
      provider: session.provider,
      model: session.model,
      thought: session.thought,
      mode: session.mode,
      lastError: session.control.lastError ? clone(session.control.lastError) : null,
      pendingInteraction:
        pending.length > 0
          ? {
              permissionCount: pending.filter((i) => i.kind === 'permission').length,
              userInputCount: pending.filter((i) => i.kind === 'userInput').length,
            }
          : null,
    };
  }

  function emitStatus(session, sub, force = false) {
    if (!sub.active) return;
    const params = buildStatusParams(session, sub);
    const signature = JSON.stringify(params);
    if (!force && sub.lastStatusSig === signature) return;
    sub.lastStatusSig = signature;
    safeEmit('session.status', params);
  }

  function topicFor(session) {
    return `conversation/${session.sessionId}`;
  }

  function emitDeltaToSub(session, sub, frame, sentAt) {
    if (!sub.active) return;
    safeEmit('session.delta', {
      sessionId: session.sessionId,
      workspacePath: sub.workspacePath,
      ...(sub.workspaceIdentity ? { workspaceIdentity: sub.workspaceIdentity } : {}),
      subscriptionId: sub.subscriptionId,
      topic: sub.topic,
      fromSeq: frame.fromSeq,
      toSeq: frame.toSeq,
      sentAt,
      deltas: clone(frame.deltas),
    });
  }

  function emitPermissionEvents(session, sub, diff) {
    for (const item of diff) {
      safeEmit('session.permission', {
        sessionId: session.sessionId,
        workspacePath: sub.workspacePath,
        ...(sub.workspaceIdentity ? { workspaceIdentity: sub.workspaceIdentity } : {}),
        subscriptionId: sub.subscriptionId,
        action: item.action,
        interactionId: item.interactionId,
        kind: item.kind,
        interaction: item.action === 'request' ? clone(item.interaction) : null,
      });
    }
  }

  function diffInteractions(oldList, newList) {
    const oldMap = new Map((oldList ?? []).map((i) => [i.interactionId, i]));
    const newMap = new Map((newList ?? []).map((i) => [i.interactionId, i]));
    const diff = [];
    for (const [id, oldI] of oldMap) {
      if (!newMap.has(id)) {
        diff.push({ action: 'resolved', interactionId: id, kind: oldI.kind, interaction: null });
      }
    }
    for (const [id, newI] of newMap) {
      const oldI = oldMap.get(id);
      if (!oldI || JSON.stringify(oldI) !== JSON.stringify(newI)) {
        diff.push({ action: 'request', interactionId: id, kind: newI.kind, interaction: newI });
      }
    }
    return diff;
  }

  function sendSnapshotToSub(session, sub) {
    if (!sub.active) return;
    const snapshot = buildSnapshot(session);
    safeEmit('session.snapshot', {
      sessionId: session.sessionId,
      workspacePath: sub.workspacePath,
      ...(sub.workspaceIdentity ? { workspaceIdentity: sub.workspaceIdentity } : {}),
      subscriptionId: sub.subscriptionId,
      topic: sub.topic,
      logEpoch: session.logEpoch,
      fromSeq: 0,
      toSeq: snapshot.seq,
      sentAt: now(),
      snapshot,
    });
    const requestDiff = (session.pendingInteractions ?? []).map((interaction) => ({
      action: 'request',
      interactionId: interaction.interactionId,
      kind: interaction.kind,
      interaction,
    }));
    if (requestDiff.length > 0) emitPermissionEvents(session, sub, requestDiff);
    sub.lastStatusSig = null;
    emitStatus(session, sub, true);
    for (const interaction of session.pendingInteractions ?? []) {
      if (interaction.kind === 'permission') scheduleAutoApprove(session, interaction.interactionId);
    }
  }

  function applySessionConfig(session, cfg) {
    if (!cfg || typeof cfg !== 'object') return;
    if (cfg.modelSelection !== undefined) session.modelSelection = clone(cfg.modelSelection);
    if (cfg.provider !== undefined) session.provider = cfg.provider;
    if (cfg.model !== undefined) session.model = cfg.model;
    if (cfg.thought !== undefined) session.thought = cfg.thought;
    if (cfg.thoughtLevels !== undefined) session.thoughtLevels = clone(cfg.thoughtLevels);
    if (cfg.followupMode !== undefined) session.followupMode = cfg.followupMode;
    if (cfg.mode !== undefined) session.mode = cfg.mode;
    if (cfg.planEnabled !== undefined) session.planEnabled = Boolean(cfg.planEnabled);
  }

  function applyDeltaToSession(session, delta) {
    switch (delta.op) {
      case 'row.appended':
      case 'row.upserted': {
        const next = clone(delta.row);
        const idx = session.rows.findIndex((r) => r.rowId === next.rowId);
        if (idx === -1) session.rows.push(next);
        else session.rows[idx] = next;
        session.rows.sort((a, b) => a.rowId - b.rowId);
        break;
      }
      case 'row.removed': {
        const id = delta.fromRowId ?? delta.rowId;
        session.rows = session.rows.filter((r) => r.rowId !== id);
        break;
      }
      case 'row.delta': {
        const r = findRow(session, delta.rowId);
        if (!r) break;
        const addition = typeof delta.append === 'string' ? delta.append : '';
        if (delta.path === 'output.text') {
          const out = r.output && typeof r.output === 'object' ? r.output : {};
          r.output = {
            ...out,
            text: (typeof out.text === 'string' ? out.text : '') + addition,
          };
        } else {
          const key = typeof delta.path === 'string' && delta.path ? delta.path : 'text';
          r[key] = (typeof r[key] === 'string' ? r[key] : '') + addition;
        }
        break;
      }
      case 'state.updated': {
        const patch = delta.patch ?? {};
        for (const [key, value] of Object.entries(patch)) {
          switch (key) {
            case 'revision':
              session.revision = value;
              break;
            case 'control':
              session.control = clone(value);
              break;
            case 'pendingInteractions':
              session.pendingInteractions = clone(value);
              break;
            case 'meta':
              if (value && typeof value === 'object') {
                if (typeof value.title === 'string') session.title = value.title;
                if (value.titleSource) session.titleOverridden = value.titleSource === 'custom';
              }
              break;
            case 'config':
              applySessionConfig(session, value);
              break;
            default:
              session[key] = clone(value);
          }
        }
        break;
      }
      default:
        break;
    }
  }

  function pushDeltas(session, deltas) {
    if (!Array.isArray(deltas) || deltas.length === 0) return null;
    const cleaned = deltas.map((d) => clone(d));
    const oldPending = clone(session.pendingInteractions ?? []);
    for (const d of cleaned) applyDeltaToSession(session, d);
    const fromSeq = session.seq;
    const toSeq = fromSeq + cleaned.length;
    session.seq = toSeq;
    const frame = { fromSeq, toSeq, deltas: cleaned };
    session.deltaLog.push(frame);
    const sentAt = now();
    const subs = [...session.subscriptions.values()].filter((sub) => sub.active);
    for (const sub of subs) emitDeltaToSub(session, sub, frame, sentAt);
    const diff = diffInteractions(oldPending, session.pendingInteractions ?? []);
    if (diff.length > 0) {
      for (const sub of subs) emitPermissionEvents(session, sub, diff);
    }
    for (const sub of subs) emitStatus(session, sub, false);
    for (const item of diff) {
      if (item.action === 'request' && item.kind === 'permission') {
        scheduleAutoApprove(session, item.interactionId);
      }
    }
    return frame;
  }

  // ───────────────────────────── replay timers & permission automation ─────────────────────────────

  function clearSessionTimer(session) {
    const r = session.replay;
    if (r && r.timer) {
      clearTimeout(r.timer);
      r.timer = null;
    }
  }

  function clearAutoApproveTimer(session, interactionId) {
    const timer = session.autoApproveTimers?.get(interactionId);
    if (timer) {
      clearTimeout(timer);
      session.autoApproveTimers.delete(interactionId);
    }
  }

  function clearAllAutoApproveTimers(session) {
    if (!session.autoApproveTimers) return;
    for (const timer of session.autoApproveTimers.values()) clearTimeout(timer);
    session.autoApproveTimers.clear();
  }

  function scheduleAutoApprove(session, interactionId) {
    if (closed) return;
    if (optsState.autoApproveMs === null || optsState.autoApproveMs === undefined) return;
    if (!session.autoApproveTimers) session.autoApproveTimers = new Map();
    if (session.autoApproveTimers.has(interactionId)) return;
    const interaction = (session.pendingInteractions ?? []).find(
      (i) => i.interactionId === interactionId,
    );
    if (!interaction || interaction.kind !== 'permission') return;
    const options = interaction.payload?.options ?? [];
    const allowOption =
      options.find((o) => o.kind === 'allowOnce' || o.kind === 'allowAlways') ||
      options.find((o) => o.optionId === 'allow') ||
      options[0];
    if (!allowOption) return;
    const timer = setTimeout(() => {
      session.autoApproveTimers.delete(interactionId);
      if (closed) return;
      const stillPending = (session.pendingInteractions ?? []).some(
        (i) => i.interactionId === interactionId,
      );
      if (!stillPending) return;
      try {
        resolvePermissionInternal(session, interactionId, { optionId: allowOption.optionId });
      } catch (err) {
        safeLog(`auto-approve failed: ${err?.message || err}`);
      }
    }, optsState.autoApproveMs);
    session.autoApproveTimers.set(interactionId, timer);
  }

  function megaRemainingTicks(r) {
    const M = Math.ceil(r.mainRemaining / optsState.chunkChars);
    switch (r.stage) {
      case 'reasoning':
        return Math.max(0, MEGA_REASONING_CHUNKS - r.reasoningChunksDone) + 10 + M;
      case 'reasoningComplete':
        return 10 + M;
      case 'tools':
        return 9 + M;
      case 'waitingPermission':
        return 8 + M;
      case 'toolResults':
        return 7 + M;
      case 'mainAppend':
        return 6 + M;
      case 'mainText':
        return M + 5;
      case 'mainComplete':
        return 5;
      case 'writeStart':
        return 4;
      case 'writeDone':
        return 3;
      case 'summary':
        return 2;
      case 'final':
        return 1;
      default:
        return 0;
    }
  }

  function genericRemainingTicks(r) {
    if (!r || !r.active) return 0;
    if (r.phase === 'done' || r.phase === 'cancelled') return 0;
    let rem = 0;
    if (r.phase === 'init') rem += 1;
    const remainingText = r.text.slice(r.offset);
    rem += Math.ceil(countCodePoints(remainingText) / optsState.chunkChars);
    rem += 1; // final frame
    return rem;
  }

  function estimateTotalChunks(session) {
    const r = session.replay;
    if (!r) return 0;
    if (r.kind === 'mega') return (r.chunksEmitted ?? 0) + megaRemainingTicks(r);
    if (r.kind === 'generic') return (r.chunksEmitted ?? 0) + genericRemainingTicks(r);
    return r.chunksEmitted ?? 0;
  }

  function scheduleNextTick(session, delayOverride) {
    const r = session.replay;
    if (!r || !r.active || closed) return;
    if (optsState.paused || r.waitingPermission) return;
    clearSessionTimer(session);
    const interval = delayOverride !== undefined ? delayOverride : 1000 / optsState.rate;
    r.timer = setTimeout(() => {
      r.timer = null;
      void runTick(session);
    }, Math.max(0, interval));
  }

  async function runTick(session) {
    const r = session.replay;
    if (!r || !r.active || closed || optsState.paused || r.waitingPermission) return;
    if (isBackpressured()) {
      await waitForDrain();
      if (!r.active || closed || optsState.paused || r.waitingPermission) return;
    }
    try {
      if (r.kind === 'mega') tickMega(session);
      else if (r.kind === 'generic') tickGeneric(session);
      else {
        r.active = false;
        return;
      }
    } catch (err) {
      safeLog(`demo tick failed: ${err?.stack || err}`);
      safeEmit('bridge.error', {
        code: 'bridge.internal_error',
        message: err?.message || String(err),
        requestId: null,
        fatal: false,
        details: { stack: err?.stack },
      });
      r.active = false;
      return;
    }
    if (r.active && !r.waitingPermission) scheduleNextTick(session);
  }

  function buildMegaSummaryText() {
    let text =
      '## 评审完成\n\n已生成 3240 行全链路架构评审手册，并写入 `docs/architecture-review.md`。';
    const filler =
      ' 覆盖协议、并发、性能、测试与风险五个维度，所有事件均按 NDJSON 契约流式输出，可被 Rune 客户端稳定消费。';
    while (text.length < 320) text += filler;
    if (text.length > 490) text = text.slice(0, 490);
    return text;
  }

  function tickMega(session) {
    const r = session.replay;
    if (!r || r.kind !== 'mega') return;
    const t = now();
    switch (r.stage) {
      case 'reasoning': {
        const piece = takeCodePoints(MEGA_REASONING, r.reasoningOffset, 45);
        r.reasoningOffset = piece.nextOffset;
        r.reasoningChunksDone += 1;
        r.chunksEmitted += 1;
        pushDeltas(session, [{ op: 'row.delta', rowId: 3, path: 'text', append: piece.text }]);
        if (r.reasoningChunksDone >= MEGA_REASONING_CHUNKS) r.stage = 'reasoningComplete';
        return;
      }
      case 'reasoningComplete': {
        const row3 = findRow(session, 3);
        if (row3) {
          r.chunksEmitted += 1;
          pushDeltas(session, [
            { op: 'row.upserted', row: { ...row3, state: 'complete', durationMs: 1234 } },
          ]);
        }
        r.stage = 'tools';
        return;
      }
      case 'tools': {
        const input4 = { path: '/workspace/zcode-rune/docs/bridge-protocol.md' };
        const input5 = {
          pattern: 'subscribeConversationV4',
          path: '/workspace/zcode-rune/packages/services',
        };
        const input6 = {
          command: 'pnpm --filter @zcode/rune-bridge test',
          cwd: '/workspace/zcode-rune',
        };
        const row4 = {
          ...findRow(session, 4),
          status: 'running',
          inputText: JSON.stringify(input4),
          input: input4,
          startedAt: t,
        };
        const row5 = {
          ...findRow(session, 5),
          status: 'running',
          inputText: JSON.stringify(input5),
          input: input5,
          startedAt: t,
        };
        const row6 = {
          ...findRow(session, 6),
          status: 'pendingApproval',
          inputText: JSON.stringify(input6),
          input: input6,
          approvalInteractionId: 'int_mega_1',
          startedAt: t,
        };
        const interaction = permissionInteraction(
          'int_mega_1',
          6,
          'call_mega_bash',
          'bash',
          'Run bridge protocol tests',
          input6,
          t,
        );
        const rev = session.revision + 1;
        const control = {
          ...session.control,
          phase: 'running',
          sessionEnded: false,
          canStop: true,
          stopState: 'stoppable',
          stopTargetKind: 'tool',
          activeWorks: [
            { kind: 'primaryTurn', startedAt: DEMO_BASE_AT },
            { kind: 'tool', startedAt: t },
          ],
          lastError: null,
          apiRetry: null,
        };
        r.chunksEmitted += 1;
        r.stage = 'waitingPermission';
        r.waitingPermission = true;
        pushDeltas(session, [
          { op: 'row.appended', row: row4 },
          { op: 'row.appended', row: row5 },
          { op: 'row.appended', row: row6 },
          {
            op: 'state.updated',
            patch: { revision: rev, control, pendingInteractions: [interaction] },
          },
        ]);
        return;
      }
      case 'toolResults': {
        const input4 = { path: '/workspace/zcode-rune/docs/bridge-protocol.md' };
        const input5 = {
          pattern: 'subscribeConversationV4',
          path: '/workspace/zcode-rune/packages/services',
        };
        const input6 = {
          command: 'pnpm --filter @zcode/rune-bridge test',
          cwd: '/workspace/zcode-rune',
        };
        const cur4 = findRow(session, 4);
        const cur5 = findRow(session, 5);
        const cur6 = findRow(session, 6);
        const row4 = {
          ...cur4,
          status: 'success',
          input: input4,
          inputText: JSON.stringify(input4),
          endedAt: t,
          output: {
            output: 'Read protocol summary (200+ lines)',
            display: {
              kind: 'file_diff',
              path: input4.path,
              additions: 120,
              deletions: 8,
              patch: '@@ bridge-protocol.md @@',
            },
          },
        };
        const row5 = {
          ...cur5,
          status: 'success',
          input: input5,
          inputText: JSON.stringify(input5),
          endedAt: t,
          output: {
            output: 'packages/services/src/zcode-agent/zcodeAgent.ts:1021 subscribeConversationV4',
          },
        };
        const row6 = {
          ...cur6,
          status: 'success',
          input: input6,
          inputText: JSON.stringify(input6),
          endedAt: t,
          output: {
            output: 'Tests: 24 passed',
            display: { kind: 'bash_output', output: 'Tests: 24 passed' },
          },
        };
        const rev = session.revision + 1;
        const control = {
          ...session.control,
          phase: 'running',
          stopTargetKind: 'assistant',
          activeWorks: [{ kind: 'primaryTurn', startedAt: DEMO_BASE_AT }],
          canStop: true,
          stopState: 'stoppable',
        };
        r.chunksEmitted += 1;
        r.stage = 'mainAppend';
        pushDeltas(session, [
          { op: 'row.upserted', row: row4 },
          { op: 'row.upserted', row: row5 },
          { op: 'row.upserted', row: row6 },
          { op: 'state.updated', patch: { revision: rev, control } },
        ]);
        return;
      }
      case 'mainAppend': {
        const row7 = {
          rowId: 7,
          turnId: 'turn_mega_1',
          createdAt: t,
          createdAtSeq: 7,
          kind: 'assistantText',
          assistantResponseId: 'resp_mega_2',
          text: '',
          state: 'streaming',
        };
        r.chunksEmitted += 1;
        r.stage = 'mainText';
        r.mainOffset = 0;
        r.mainRemaining = MEGA_TOTAL_CP;
        pushDeltas(session, [{ op: 'row.appended', row: row7 }]);
        return;
      }
      case 'mainText': {
        if (r.mainOffset >= MEGA_TEXT.length) {
          r.stage = 'mainComplete';
          return;
        }
        const piece = takeCodePoints(MEGA_TEXT, r.mainOffset, optsState.chunkChars);
        r.mainOffset = piece.nextOffset;
        r.mainRemaining = Math.max(0, r.mainRemaining - countCodePoints(piece.text));
        r.chunksEmitted += 1;
        pushDeltas(session, [
          { op: 'row.delta', rowId: 7, path: 'text', append: piece.text },
        ]);
        if (r.mainOffset >= MEGA_TEXT.length) r.stage = 'mainComplete';
        return;
      }
      case 'mainComplete': {
        const row7 = findRow(session, 7);
        if (row7) {
          r.chunksEmitted += 1;
          pushDeltas(session, [{ op: 'row.upserted', row: { ...row7, state: 'complete' } }]);
        }
        r.stage = 'writeStart';
        return;
      }
      case 'writeStart': {
        const input = { path: '/workspace/zcode-rune/docs/architecture-review.md' };
        const row8 = {
          rowId: 8,
          turnId: 'turn_mega_1',
          createdAt: t,
          createdAtSeq: 8,
          kind: 'toolCall',
          assistantResponseId: 'resp_mega_2',
          toolCallId: 'call_mega_write',
          toolName: 'write_file',
          status: 'running',
          inputText: JSON.stringify(input),
          input,
          startedAt: t,
        };
        r.chunksEmitted += 1;
        r.stage = 'writeDone';
        pushDeltas(session, [{ op: 'row.appended', row: row8 }]);
        return;
      }
      case 'writeDone': {
        const row8 = findRow(session, 8);
        if (row8) {
          r.chunksEmitted += 1;
          pushDeltas(session, [
            {
              op: 'row.upserted',
              row: {
                ...row8,
                status: 'success',
                endedAt: t,
                output: {
                  output: `Wrote ${MEGA_TARGET_LINES} lines`,
                  display: {
                    kind: 'file_diff',
                    path: '/workspace/zcode-rune/docs/architecture-review.md',
                    additions: MEGA_TARGET_LINES,
                    deletions: 0,
                    patch: '@@ architecture-review.md @@',
                  },
                },
              },
            },
          ]);
        }
        r.stage = 'summary';
        return;
      }
      case 'summary': {
        const row9 = {
          rowId: 9,
          turnId: 'turn_mega_1',
          createdAt: t,
          createdAtSeq: 9,
          kind: 'assistantText',
          assistantResponseId: 'resp_mega_3',
          text: buildMegaSummaryText(),
          state: 'complete',
        };
        r.chunksEmitted += 1;
        r.stage = 'final';
        pushDeltas(session, [{ op: 'row.appended', row: row9 }]);
        return;
      }
      case 'final': {
        const row1 = findRow(session, 1);
        const rev = session.revision + 1;
        const control = {
          phase: 'completedSuccess',
          sessionEnded: true,
          canStop: false,
          stopState: 'idle',
          stopTargetKind: 'assistant',
          activeWorks: [],
          lastError: null,
          apiRetry: null,
        };
        const deltas = [];
        if (row1) {
          deltas.push({
            op: 'row.upserted',
            row: { ...row1, state: 'completedSuccess', endedAt: t },
          });
        }
        deltas.push({ op: 'state.updated', patch: { revision: rev, control } });
        r.chunksEmitted += 1;
        r.stage = 'done';
        r.active = false;
        session.updatedAt = t;
        pushDeltas(session, deltas);
        if (optsState.demoLoop && !closed && session.sessionId === 'sess_rune_mega') {
          const loopTimer = setTimeout(() => {
            if (closed) return;
            const s = sessions.get('sess_rune_mega');
            if (!s) return;
            resetMegaState(s);
            broadcastSnapshotReset(s);
            startMegaReplay(s);
          }, 400);
          if (loopTimer.unref) loopTimer.unref();
        }
        return;
      }
      default:
        r.active = false;
        return;
    }
  }

  function tickGeneric(session) {
    const r = session.replay;
    if (!r || r.kind !== 'generic') return;
    const t = now();
    if (r.phase === 'init') {
      const deltas = [];
      for (const initialRow of r.initRows ?? []) {
        deltas.push({ op: 'row.appended', row: clone(initialRow) });
      }
      const rev = session.revision + 1;
      const control = {
        phase: 'running',
        sessionEnded: false,
        canStop: true,
        stopState: 'stoppable',
        stopTargetKind: 'assistant',
        activeWorks: [{ kind: 'primaryTurn', startedAt: r.startedAt }],
        lastError: null,
        apiRetry: null,
      };
      deltas.push({ op: 'state.updated', patch: { revision: rev, control } });
      r.chunksEmitted += 1;
      r.phase = 'streaming';
      pushDeltas(session, deltas);
      return;
    }
    if (r.phase === 'streaming') {
      if (r.offset < r.text.length) {
        const piece = takeCodePoints(r.text, r.offset, optsState.chunkChars);
        r.offset = piece.nextOffset;
        r.chunksEmitted += 1;
        pushDeltas(session, [
          { op: 'row.delta', rowId: r.assistantRowId, path: 'text', append: piece.text },
        ]);
        if (r.offset >= r.text.length) r.phase = 'final';
        return;
      }
      r.phase = 'final';
    }
    if (r.phase === 'final') {
      const assistant = findRow(session, r.assistantRowId);
      const header = findRow(session, r.turnHeaderRowId);
      const deltas = [];
      if (assistant) {
        deltas.push({ op: 'row.upserted', row: { ...assistant, state: 'complete' } });
      }
      if (header) {
        deltas.push({
          op: 'row.upserted',
          row: { ...header, state: 'completedSuccess', endedAt: t },
        });
      }
      const rev = session.revision + 1;
      const control = {
        phase: 'completedSuccess',
        sessionEnded: true,
        canStop: false,
        stopState: 'idle',
        stopTargetKind: 'assistant',
        activeWorks: [],
        lastError: null,
        apiRetry: null,
      };
      deltas.push({ op: 'state.updated', patch: { revision: rev, control } });
      r.chunksEmitted += 1;
      r.phase = 'done';
      r.active = false;
      session.updatedAt = t;
      pushDeltas(session, deltas);
    }
  }

  function buildShortAnswer(session, inputText) {
    const snippets = {
      sess_console_failover:
        '已重新检查 failover 探测路径：建议将上游超时降至 8s，并保留 provider.rateLimit 的退避上下文。',
      sess_console_pricing:
        '定价 schema 迁移保持 v1 `cost.output` 读取 `cost.text.output`，v2 单独承载图片与视频价格。',
      sess_rune_ui: '这是新的一轮流式回答，用于验证 Markdown 追加渲染与取消语义。',
      sess_rune_git: '已重新读取 Git 状态，三个文件的改动与摘要保持一致。',
      sess_console_r2: '对账脚本已重新排队，等待下一次窗口回放。',
      sess_demo_cli_world: '地形流式回放指标保持稳定。',
    };
    const extra = snippets[session.sessionId] ? `\n\n${snippets[session.sessionId]}` : '';
    const lines = [
      '## 已处理',
      '',
      `> 用户输入：${inputText}`,
      '',
      '桥已接收消息并开始流式回放，以下内容用于端到端验证 `session.send` → `row.delta` → 完成态。',
      '',
      '```ts',
      'export const bridge = { mode: "demo", streaming: true };',
      '```',
      '',
      '- 支持 Markdown、代码块与流式增量。',
      '- 可随时调用 `session.cancel` 中断。',
      extra,
      '',
      '### 补充说明',
      '',
    ];
    for (let i = 1; i <= 14; i += 1) {
      lines.push(
        `- 流式切片 ${i}：每次 tick 追加一个 chunk，行宽与换行保持稳定；stdout 背压时等待 drain 后继续发送。`,
      );
    }
    return lines.join('\n');
  }

  function beginSend(session, text, commandId, params = {}) {
    clearSessionTimer(session);
    const t = now();
    if (params.modelSelection) {
      const sel = params.modelSelection;
      if (
        sel &&
        typeof sel === 'object' &&
        typeof sel.providerId === 'string' &&
        typeof sel.modelId === 'string'
      ) {
        session.modelSelection = clone(sel);
        session.provider = sel.providerId;
        session.model = sel.modelId;
        if (sel.options && typeof sel.options.reasoningLevel === 'string') {
          session.thought = sel.options.reasoningLevel;
        }
      }
    }
    if (typeof params.mode === 'string') session.mode = params.mode;
    if (typeof params.planEnabled === 'boolean') session.planEnabled = params.planEnabled;
    const turnId = `turn_${(session.turnCounter ?? 0) + 1}`;
    session.turnCounter = (session.turnCounter ?? 0) + 1;
    const headerId = session.nextRowId;
    session.nextRowId += 1;
    const userRowId = session.nextRowId;
    session.nextRowId += 1;
    const assistantId = session.nextRowId;
    session.nextRowId += 1;
    const header = {
      rowId: headerId,
      turnId,
      createdAt: t,
      createdAtSeq: headerId,
      kind: 'turnHeader',
      origin: 'userInput',
      executionKind: 'agent',
      state: 'running',
      startedAt: t,
    };
    const userRow = {
      rowId: userRowId,
      turnId,
      createdAt: t + 1,
      createdAtSeq: userRowId,
      kind: 'userInput',
      origin: 'realUser',
      inputKind: 'sendText',
      inputOrigin: 'desktop',
      text,
      sourceCommandId: commandId,
      ...(params.modelSelection ? { modelSelection: clone(params.modelSelection) } : {}),
      ...(typeof params.mode === 'string' ? { mode: params.mode } : {}),
      ...(Array.isArray(params.attachments) ? { attachments: clone(params.attachments) } : {}),
    };
    const assistantRow = {
      rowId: assistantId,
      turnId,
      createdAt: t + 2,
      createdAtSeq: assistantId,
      kind: 'assistantText',
      assistantResponseId: `resp_demo_${++session.responseCounter}`,
      text: '',
      state: 'streaming',
    };
    const answer = buildShortAnswer(session, text);
    session.replay = {
      kind: 'generic',
      active: true,
      timer: null,
      waitingPermission: false,
      phase: 'init',
      chunksEmitted: 0,
      text: answer,
      offset: 0,
      assistantRowId: assistantId,
      turnHeaderRowId: headerId,
      turnId,
      initRows: [header, userRow, assistantRow],
      startedAt: t,
    };
    session.updatedAt = t;
    scheduleNextTick(session);
  }

  function startMegaReplay(session) {
    const r = session.replay;
    if (!r || r.kind !== 'mega' || r.active || closed) return;
    if (r.stage === 'done') return;
    r.active = true;
    r.waitingPermission = false;
    scheduleNextTick(session);
  }

  function resetMegaState(session) {
    clearSessionTimer(session);
    clearAllAutoApproveTimers(session);
    session.epochGeneration += 1;
    session.logEpoch = `epoch_demo_${session.sessionId}_g${session.epochGeneration}`;
    session.epochInitialSeq = 6;
    session.seq = 6;
    session.revision = 1;
    session.rows = [
      row(1, 'turn_mega_1', 'turnHeader', 0, {
        origin: 'userInput',
        executionKind: 'agent',
        state: 'running',
        startedAt: DEMO_BASE_AT,
      }),
      row(2, 'turn_mega_1', 'userInput', 10, {
        origin: 'realUser',
        inputKind: 'sendText',
        text: '请生成一份 3200 行以上的全链路架构评审手册，覆盖协议、并发、性能、测试与风险。',
        sourceCommandId: 'cmd_demo_mega',
      }),
      row(3, 'turn_mega_1', 'reasoning', 20, {
        text: '',
        state: 'streaming',
        assistantResponseId: 'resp_mega_1',
      }),
      row(4, 'turn_mega_1', 'toolCall', 30, {
        assistantResponseId: 'resp_mega_1',
        toolCallId: 'call_mega_read',
        toolName: 'read_file',
        status: 'inputStreaming',
        inputText: '',
      }),
      row(5, 'turn_mega_1', 'toolCall', 32, {
        assistantResponseId: 'resp_mega_1',
        toolCallId: 'call_mega_grep',
        toolName: 'grep',
        status: 'inputStreaming',
        inputText: '',
      }),
      row(6, 'turn_mega_1', 'toolCall', 34, {
        assistantResponseId: 'resp_mega_1',
        toolCallId: 'call_mega_bash',
        toolName: 'bash',
        status: 'inputStreaming',
        inputText: '',
      }),
    ];
    session.pendingInteractions = [];
    session.control = controlForPhase('running', { startedAt: DEMO_BASE_AT });
    session.nextRowId = 7;
    session.turnCounter = 1;
    session.responseCounter = 1;
    session.deltaLog = [];
    session.goal = null;
    session.plan = null;
    session.latestFileChanges = null;
    session.updatedAt = now();
    session.replay = newMegaReplay();
    for (const sub of session.subscriptions.values()) sub.lastStatusSig = null;
  }

  function broadcastSnapshotReset(session) {
    for (const sub of [...session.subscriptions.values()]) {
      if (!sub.active) continue;
      sub.lastStatusSig = null;
      sendSnapshotToSub(session, sub);
    }
  }

  function applyCancel(session) {
    clearSessionTimer(session);
    clearAllAutoApproveTimers(session);
    const r = session.replay;
    if (r) {
      r.active = false;
      r.waitingPermission = false;
      if (r.kind === 'mega') r.stage = 'cancelled';
      else r.phase = 'cancelled';
    }
    const t = now();
    const deltas = [];
    for (const current of session.rows) {
      let updated = null;
      if (current.kind === 'assistantText' && current.state === 'streaming') {
        updated = { ...current, state: 'interrupted' };
      } else if (current.kind === 'reasoning' && current.state === 'streaming') {
        updated = { ...current, state: 'interrupted' };
      } else if (
        current.kind === 'toolCall' &&
        (current.status === 'running' ||
          current.status === 'inputStreaming' ||
          current.status === 'pendingApproval')
      ) {
        const { approvalInteractionId, ...rest } = current;
        updated = { ...rest, status: 'cancelled', endedAt: t };
      } else if (current.kind === 'turnHeader' && current.state === 'running') {
        updated = { ...current, state: 'failed', endedAt: t };
      }
      if (updated) deltas.push({ op: 'row.upserted', row: updated });
    }
    const rev = session.revision + 1;
    const control = {
      phase: 'completedInterrupted',
      sessionEnded: true,
      canStop: false,
      stopState: 'idle',
      stopTargetKind: 'assistant',
      activeWorks: [],
      lastError: null,
      apiRetry: null,
    };
    deltas.push({
      op: 'state.updated',
      patch: { revision: rev, pendingInteractions: [], control },
    });
    session.updatedAt = t;
    pushDeltas(session, deltas);
  }

  function resolvePermissionInternal(session, interactionId, answer) {
    if (closed) return;
    const interaction = (session.pendingInteractions ?? []).find(
      (i) => i.interactionId === interactionId,
    );
    if (!interaction) return;
    clearAutoApproveTimer(session, interactionId);
    const selectedOptionId = typeof answer.optionId === 'string' ? answer.optionId : null;
    const selectedOption = (interaction.payload?.options ?? []).find(
      (o) => o.optionId === selectedOptionId,
    );
    const action = typeof answer.action === 'string' ? answer.action : null;
    const isDeny =
      action === 'decline' ||
      action === 'cancel' ||
      selectedOptionId === 'deny' ||
      (selectedOption && selectedOption.kind === 'deny') ||
      (!selectedOptionId && !action);

    if (session.sessionId === 'sess_rune_mega' && interactionId === 'int_mega_1') {
      const r = session.replay;
      if (!r || r.kind !== 'mega') return;
      const t = now();
      r.waitingPermission = false;
      const current6 = findRow(session, 6);
      if (current6) {
        const { approvalInteractionId, ...rest } = current6;
        const updated6 = isDeny
          ? {
              ...rest,
              status: 'cancelled',
              endedAt: t,
              error: { code: 'permission.denied', message: 'Permission denied by user' },
            }
          : { ...rest, status: 'running', startedAt: t };
        const rev = session.revision + 1;
        r.chunksEmitted += 1;
        r.stage = 'toolResults';
        pushDeltas(session, [
          { op: 'row.upserted', row: updated6 },
          {
            op: 'state.updated',
            patch: {
              revision: rev,
              pendingInteractions: [],
              control: { ...session.control, stopState: 'stoppable', canStop: true },
            },
          },
        ]);
      } else {
        r.stage = 'toolResults';
      }
      if (!optsState.paused && r.active) scheduleNextTick(session);
      return;
    }

    if (session.sessionId === 'sess_rune_bridge' && interactionId === 'int_rune_1') {
      const t = now();
      const deltas = [];
      const current4 = findRow(session, 4);
      if (current4) {
        const { approvalInteractionId, ...rest } = current4;
        const updated4 = isDeny
          ? {
              ...rest,
              status: 'cancelled',
              endedAt: t,
              error: { code: 'permission.denied', message: 'Permission denied by user' },
            }
          : {
              ...rest,
              status: 'success',
              endedAt: t,
              output: {
                output: 'Tests: 24 passed',
                display: { kind: 'bash_output', output: 'Tests: 24 passed' },
              },
            };
        deltas.push({ op: 'row.upserted', row: updated4 });
      }
      const current1 = findRow(session, 1);
      if (current1) {
        deltas.push({
          op: 'row.upserted',
          row: { ...current1, state: 'completedSuccess', endedAt: t },
        });
      }
      const assistantId = session.nextRowId;
      session.nextRowId += 1;
      const text = isDeny
        ? '已拒绝执行 bash 权限请求，未运行测试。\n\n- 未产生副作用\n- 可重新发送消息再次触发'
        : '权限已确认，bash 测试执行完成：**24 项通过**。\n\n- 权限请求 `int_rune_1` 已 resolve\n- 工具状态 pendingApproval → success\n- 会话进入 `completedSuccess`\n\n```json\n{"passed":24,"failed":0,"command":"pnpm --filter @zcode/rune-bridge test"}\n```';
      deltas.push({
        op: 'row.appended',
        row: {
          rowId: assistantId,
          turnId: 'turn_1',
          createdAt: t + 1,
          createdAtSeq: assistantId,
          kind: 'assistantText',
          assistantResponseId: `resp_bridge_${++session.responseCounter}`,
          text,
          state: 'complete',
        },
      });
      const rev = session.revision + 1;
      const control = {
        phase: 'completedSuccess',
        sessionEnded: true,
        canStop: false,
        stopState: 'idle',
        stopTargetKind: 'assistant',
        activeWorks: [],
        lastError: null,
        apiRetry: null,
      };
      deltas.push({
        op: 'state.updated',
        patch: { revision: rev, pendingInteractions: [], control },
      });
      if (session.replay) {
        session.replay.active = false;
        session.replay.stage = 'done';
        session.replay.waitingPermission = false;
      }
      session.updatedAt = t;
      pushDeltas(session, deltas);
      return;
    }

    if (session.sessionId === 'sess_demo_cli_async' && interactionId === 'int_demo_cli_1') {
      const t = now();
      const deltas = [];
      const current6 = findRow(session, 6);
      if (current6) {
        const { approvalInteractionId, ...rest } = current6;
        const updated6 = isDeny
          ? {
              ...rest,
              status: 'cancelled',
              endedAt: t,
              error: { code: 'permission.denied', message: 'Permission denied by user' },
            }
          : {
              ...rest,
              status: 'success',
              endedAt: t,
              output: {
                output:
                  "running 3 tests\nthread 'async_job_solver' panicked? no\ntest result: ok. 3 passed; 0 failed; finished in 2.14s",
                display: {
                  kind: 'bash_output',
                  output: 'test result: ok. 3 passed; 0 failed; finished in 2.14s',
                },
              },
            };
        deltas.push({ op: 'row.upserted', row: updated6 });
      }
      const current3 = findRow(session, 3);
      if (current3) {
        deltas.push({ op: 'row.upserted', row: { ...current3, state: 'complete', durationMs: 1840 } });
      }
      const current4 = findRow(session, 4);
      if (current4) {
        deltas.push({
          op: 'row.upserted',
          row: {
            ...current4,
            status: 'success',
            endedAt: t,
            output: { output: 'Read 412 lines from src/physics/async_job.rs' },
          },
        });
      }
      const current5 = findRow(session, 5);
      if (current5) {
        deltas.push({
          op: 'row.upserted',
          row: {
            ...current5,
            status: 'success',
            endedAt: t,
            output: { output: 'Found 6 matches for Mutex|Condvar|solve' },
          },
        });
      }
      const assistantId = session.nextRowId;
      session.nextRowId += 1;
      deltas.push({
        op: 'row.appended',
        row: {
          rowId: assistantId,
          turnId: 'turn_1',
          createdAt: t + 1,
          createdAtSeq: assistantId,
          kind: 'assistantText',
          assistantResponseId: `resp_async_job_${++session.responseCounter}`,
          text: '',
          state: 'streaming',
        },
      });
      const rev = session.revision + 1;
      const control = {
        phase: 'running',
        sessionEnded: false,
        canStop: true,
        stopState: 'stoppable',
        stopTargetKind: 'assistant',
        activeWorks: [{ kind: 'primaryTurn', startedAt: DEMO_BASE_AT + 300 }],
        lastError: null,
        apiRetry: null,
      };
      deltas.push({
        op: 'state.updated',
        patch: { revision: rev, pendingInteractions: [], control },
      });
      const answer = isDeny
        ? '已拒绝执行 async job 复现测试，求解线程未被触发。\n\n- 建议先静态检查 Mutex 与 Condvar 获取顺序。\n- 如需复现可在下一次会话中允许 bash 权限。'
        : makeAsyncJobAnswer();
      session.replay = {
        kind: 'generic',
        active: true,
        timer: null,
        waitingPermission: false,
        phase: 'streaming',
        chunksEmitted: 1,
        text: answer,
        offset: 0,
        assistantRowId: assistantId,
        turnHeaderRowId: 1,
        turnId: 'turn_1',
        initRows: null,
        startedAt: t,
      };
      session.updatedAt = t;
      pushDeltas(session, deltas);
      if (!optsState.paused) scheduleNextTick(session);
      return;
    }

    // generic pending interaction (userInput or unknown permission)
    const newPending = (session.pendingInteractions ?? []).filter(
      (i) => i.interactionId !== interactionId,
    );
    const rev = session.revision + 1;
    if (session.replay && session.replay.waitingPermission) {
      session.replay.waitingPermission = false;
    }
    pushDeltas(session, [
      {
        op: 'state.updated',
        patch: { revision: rev, pendingInteractions: newPending },
      },
    ]);
  }

  let fixturesInitialized = false;

  function defer(fn) {
    setImmediate(() => {
      if (closed) return;
      try {
        fn();
      } catch (err) {
        safeLog(`deferred error: ${err?.stack || err}`);
      }
    });
  }

  function sessionNotFound(sessionId, workspacePath) {
    throw new BridgeError('zcode.session_not_found', `Session not found: ${sessionId}`, {
      sessionId,
      ...(workspacePath !== undefined ? { workspacePath } : {}),
    });
  }

  function projectNotFound(projectId) {
    throw new BridgeError('zcode.project_not_found', `Project not found: ${projectId}`, {
      projectId,
    });
  }

  function requireSessionWithWorkspace(params) {
    const sessionId = requireString(params, 'sessionId');
    const workspacePath = requireString(params, 'workspacePath');
    const session = sessions.get(sessionId);
    if (!session || session.deleted) sessionNotFound(sessionId, workspacePath);
    return session;
  }

  function assertPathAllowed(rawPath) {
    if (!rawPath.startsWith('/')) {
      invalidParams([issue('path', 'must be an absolute path')]);
    }
    const p = normalizePath(rawPath);
    const roots = allowedRoots();
    if (!isWithinAllowed(p, roots)) {
      throw new BridgeError('zcode.path_outside_workspace', `Path is outside workspace roots: ${p}`, {
        path: p,
        allowedRoots: roots,
      });
    }
    return p;
  }

  function listFiles(params) {
    const rawPath = requireString(params, 'path');
    const includeHidden = optionalBoolean(params, 'includeHidden', false);
    const dir = assertPathAllowed(rawPath);
    if (fsFiles.has(dir)) {
      throw new BridgeError('zcode.upstream_error', `ENOTDIR: not a directory, scandir '${dir}'`, {
        cause: 'ENOTDIR',
      });
    }
    const prefix = dir === '/' ? '/' : `${dir}/`;
    const entriesMap = new Map();
    for (const filePath of fsFiles.keys()) {
      if (!filePath.startsWith(prefix)) continue;
      const rest = filePath.slice(prefix.length);
      if (!rest) continue;
      const slash = rest.indexOf('/');
      if (slash === -1) {
        entriesMap.set(rest, { name: rest, path: filePath, type: 'file', isSymbolicLink: false });
      } else {
        const name = rest.slice(0, slash);
        if (!entriesMap.has(name)) {
          const childPath = dir === '/' ? `/${name}` : `${dir}/${name}`;
          entriesMap.set(name, {
            name,
            path: childPath,
            type: 'directory',
            isSymbolicLink: false,
          });
        }
      }
    }
    for (const explicitDir of fsDirs) {
      if (!explicitDir.startsWith(prefix)) continue;
      const rest = explicitDir.slice(prefix.length);
      if (!rest) continue;
      const slash = rest.indexOf('/');
      const name = slash === -1 ? rest : rest.slice(0, slash);
      if (!name || entriesMap.has(name)) continue;
      const childPath = dir === '/' ? `/${name}` : `${dir}/${name}`;
      entriesMap.set(name, {
        name,
        path: childPath,
        type: 'directory',
        isSymbolicLink: false,
      });
    }
    if (entriesMap.size === 0 && !fsDirs.has(dir)) {
      throw new BridgeError('zcode.upstream_error', `ENOENT: no such file or directory, scandir '${dir}'`, {
        cause: 'ENOENT',
      });
    }
    let entries = [...entriesMap.values()];
    if (!includeHidden) entries = entries.filter((e) => !e.name.startsWith('.'));
    entries.sort((a, b) => {
      if (a.type !== b.type) return a.type === 'directory' ? -1 : 1;
      return a.name.localeCompare(b.name);
    });
    return { path: dir, entries };
  }

  function readFileSlice(params) {
    const rawPath = requireString(params, 'path');
    const p = assertPathAllowed(rawPath);
    let offset = 0;
    if (params.offset !== undefined && params.offset !== null) {
      if (!Number.isInteger(params.offset) || params.offset < 0) {
        invalidParams([issue('offset', 'must be a non-negative integer')]);
      }
      offset = params.offset;
    }
    let length = 262144;
    if (params.length !== undefined && params.length !== null) {
      if (!Number.isInteger(params.length) || params.length < 1 || params.length > 524288) {
        invalidParams([issue('length', 'must be an integer between 1 and 524288')]);
      }
      length = params.length;
    }
    const asset = assetFiles.get(p);
    if (!asset && !fsFiles.has(p)) {
      const isDir =
        fsDirs.has(p) ||
        [...fsDirs].some((k) => k.startsWith(`${p}/`)) ||
        [...fsFiles.keys()].some((k) => k.startsWith(`${p}/`));
      throw new BridgeError(
        'zcode.upstream_error',
        isDir
          ? `EISDIR: illegal operation on a directory, read '${p}'`
          : `ENOENT: no such file or directory, open '${p}'`,
        { cause: isDir ? 'EISDIR' : 'ENOENT' },
      );
    }
    let buffer;
    let previewInfo;
    if (asset) {
      buffer = asset.buffer;
      previewInfo = { mimeType: asset.mimeType, previewKind: asset.previewKind };
    } else {
      buffer = Buffer.from(fsFiles.get(p), 'utf8');
      previewInfo = previewInfoForPath(p, null);
    }
    const totalBytes = buffer.length;
    const start = Math.min(offset, totalBytes);
    const end = Math.min(totalBytes, start + length);
    const slice = buffer.subarray(start, end);
    const textual = ['text', 'markdown', 'svg', 'html'].includes(previewInfo.previewKind);
    const result = {
      path: p,
      content: textual ? slice.toString('utf8') : '',
      offset,
      bytesRead: slice.length,
      totalBytes,
      truncated: start + slice.length < totalBytes,
      isBinary: !textual,
      localPath: p,
      mimeType: previewInfo.mimeType,
      previewKind: previewInfo.previewKind,
    };
    if (
      (previewInfo.previewKind === 'image' || previewInfo.previewKind === 'svg') &&
      buffer.length <= 2 * 1024 * 1024
    ) {
      result.base64 = buffer.toString('base64');
    }
    return result;
  }

  function findFixtureRoot(absPath) {
    for (const root of git.roots) {
      if (absPath === root || absPath.startsWith(`${root}/`)) return root;
    }
    return null;
  }

  function initialCommitsFor(root, branch) {
    const definitions =
      root === '/workspace/zcode-rune'
        ? [
            { subject: 'feat: implement M1 everyday workflow features', hours: 2, author: 'demo-user' },
            { subject: 'feat: add Ghostty terminal and workflow timeline', hours: 9, author: 'demo-user' },
            { subject: 'docs: freeze Phase 2 bridge contract', hours: 27, author: 'Demo User' },
            { subject: 'chore: bootstrap zcode-rune workspace', hours: 51, author: 'Demo User' },
          ]
        : root === '/workspace/demo-web'
          ? [
              { subject: 'feat: add Chrome extension browser backend', hours: 4, author: 'demo-user' },
              { subject: 'fix: reduce provider failover probe timeout', hours: 16, author: 'demo-user' },
              { subject: 'feat: add pricing schema v2 fields', hours: 30, author: 'Demo User' },
            ]
          : root === '/workspace/demo-cli'
            ? [
                { subject: 'perf: stream valley terrain chunks incrementally', hours: 6, author: 'demo-user' },
                { subject: 'fix: release async job solver lock before notify', hours: 22, author: 'Demo User' },
              ]
            : [
                { subject: 'chore: initial demo commit', hours: 3, author: 'Demo User' },
                { subject: 'docs: add project readme', hours: 12, author: 'Demo User' },
              ];
    return definitions.map((item, index) => {
      const at = DEMO_BASE_AT - item.hours * 3600000;
      const hash = crypto
        .createHash('sha1')
        .update(`${root}:${branch}:${index}:${item.subject}`)
        .digest('hex');
      return {
        hash,
        shortHash: hash.slice(0, 7),
        subject: item.subject,
        message: item.subject,
        summary: item.subject,
        author: item.author,
        date: new Date(at).toISOString(),
        branch,
        at,
      };
    });
  }

  function defaultBranchesFor(root) {
    if (root === '/workspace/zcode-rune') {
      return [
        { name: 'main', upstream: 'origin/main', ahead: 0, behind: 0 },
        { name: 'feature/phase2', upstream: 'origin/feature/phase2', ahead: 2, behind: 0 },
        { name: 'dev', upstream: 'origin/dev', ahead: 1, behind: 2 },
      ];
    }
    if (root === '/workspace/demo-web') {
      return [
        { name: 'dev', upstream: 'origin/dev', ahead: 1, behind: 0 },
        { name: 'main', upstream: 'origin/main', ahead: 0, behind: 2 },
        { name: 'release' },
        { name: 'feat/workflow' },
      ];
    }
    if (root === '/workspace/demo-cli') {
      return [
        { name: 'main', upstream: 'origin/main', ahead: 0, behind: 0 },
        { name: 'physics/async-job' },
        { name: 'world-streaming' },
      ];
    }
    return [
      { name: 'main', upstream: 'origin/main', ahead: 0, behind: 0 },
      { name: 'dev', upstream: 'origin/dev', ahead: 0, behind: 0 },
    ];
  }

  function ensureGitRepo(workspacePath) {
    const ws = normalizePath(workspacePath);
    const fixtureRoot = findFixtureRoot(ws);
    const root = fixtureRoot ?? ws;
    const existing = gitRepos.get(root);
    if (existing) return existing;
    const st = git.statusFor(root, ws);
    const branches = defaultBranchesFor(root).map((b) => ({
      ...b,
      current: b.name === st.summary.branchName,
    }));
    if (!branches.some((b) => b.current)) {
      branches.unshift({
        name: st.summary.branchName,
        upstream: `origin/${st.summary.branchName}`,
        ahead: 0,
        behind: 0,
        current: true,
      });
    }
    const staged = st.staged.map((entry) => ({
      rel: entry.repoRelativePath,
      kind: entry.kind,
      added: entry.added,
      removed: entry.removed,
    }));
    const unstaged = st.unstaged.map((entry) => ({
      rel: entry.repoRelativePath,
      kind: entry.kind,
      added: entry.added,
      removed: entry.removed,
    }));
    const repo = {
      root,
      branch: st.summary.branchName,
      branches,
      staged,
      unstaged,
      diffs: git.diffsByRoot.get(root) ?? new Map(),
      commits: initialCommitsFor(root, st.summary.branchName),
      stashes: [],
    };
    gitRepos.set(root, repo);
    return repo;
  }

  function buildGitStatusObject(repo, workspacePath) {
    const ws = normalizePath(workspacePath);
    const currentBranch = repo.branches.find((b) => b.name === repo.branch) ?? { name: repo.branch };
    const summarize = (list, section) =>
      list.map((entry) => ({
        path: `${repo.root}/${entry.rel}`,
        repoRelativePath: entry.rel,
        workspaceRelativePath: entry.rel,
        kind: entry.kind,
        section,
        added: entry.added,
        removed: entry.removed,
        isStaged: section === 'staged',
        staged: section === 'staged',
        isUntracked: entry.kind === 'untracked',
        isConflicted: false,
      }));
    const repoRelative =
      ws === repo.root
        ? ''
        : ws.startsWith(`${repo.root}/`)
          ? ws.slice(repo.root.length + 1)
          : '';
    return {
      summary: {
        workspacePath: ws,
        repoRoot: repo.root,
        workspaceInRepoPath: repoRelative,
        autoRefreshWatchPaths: [],
        branchName: repo.branch,
        trackingBranchName: currentBranch.upstream ?? null,
        headRefType: 'branch',
        ahead: currentBranch.ahead ?? 0,
        behind: currentBranch.behind ?? 0,
        isDirty: repo.staged.length + repo.unstaged.length > 0,
        isGitAvailable: true,
        isRepository: true,
      },
      unstaged: summarize(repo.unstaged, 'unstaged'),
      staged: summarize(repo.staged, 'staged'),
    };
  }

  function gitStatus(params) {
    const wsRaw = requireString(params, 'workspacePath');
    if (!wsRaw.startsWith('/')) invalidParams([issue('workspacePath', 'must be an absolute path')]);
    const ws = normalizePath(wsRaw);
    const repo = ensureGitRepo(ws);
    return buildGitStatusObject(repo, ws);
  }

  function resolveGitChangePath(repo, rawPath) {
    let abs;
    if (rawPath.startsWith('/')) abs = normalizePath(rawPath);
    else abs = normalizePath(`${repo.root}/${rawPath}`);
    let rel;
    if (abs === repo.root) rel = '';
    else if (abs.startsWith(`${repo.root}/`)) rel = abs.slice(repo.root.length + 1);
    else {
      throw new BridgeError('zcode.upstream_error', `pathspec '${rawPath}' is outside repository`, {
        cause: 'git.pathspec',
      });
    }
    if (!rel || rel === '.' || rel.split('/').includes('..')) {
      throw new BridgeError('zcode.upstream_error', `pathspec '${rawPath}' did not match any files`, {
        cause: 'git.pathspec',
      });
    }
    return { abs, rel };
  }

  function requirePathsArray(params) {
    if (!Array.isArray(params.paths)) {
      invalidParams([issue('paths', 'must be an array of strings')]);
    }
    return params.paths.map((value, index) => {
      if (typeof value !== 'string' || value.length === 0) {
        invalidParams([issue(`paths[${index}]`, 'must be a non-empty string')]);
      }
      return value;
    });
  }

  function ensureDiffFor(repo, rel, abs) {
    if (repo.diffs.has(rel)) return;
    let after = '';
    if (assetFiles.has(abs)) {
      const asset = assetFiles.get(abs);
      after = asset.textContent ?? asset.buffer.toString('utf8');
    } else if (fsFiles.has(abs)) {
      after = fsFiles.get(abs);
    } else {
      after = `// demo synthetic change for ${rel}\n`;
    }
    repo.diffs.set(rel, {
      beforeContent: '',
      afterContent: after,
      patch: buildUnifiedPatch(rel, '', after),
    });
  }

  function gitBranches(params) {
    const wsRaw = requireString(params, 'workspacePath');
    if (!wsRaw.startsWith('/')) invalidParams([issue('workspacePath', 'must be an absolute path')]);
    const ws = normalizePath(wsRaw);
    const repo = ensureGitRepo(ws);
    return {
      current: repo.branch,
      branches: repo.branches.map((b) => ({
        name: b.name,
        current: b.name === repo.branch,
        ...(b.upstream ? { upstream: b.upstream } : {}),
        ...(b.ahead !== undefined ? { ahead: b.ahead } : {}),
        ...(b.behind !== undefined ? { behind: b.behind } : {}),
      })),
    };
  }

  function gitSwitchBranch(params) {
    const wsRaw = requireString(params, 'workspacePath');
    if (!wsRaw.startsWith('/')) invalidParams([issue('workspacePath', 'must be an absolute path')]);
    const ws = normalizePath(wsRaw);
    const branch = requireString(params, 'branch');
    const repo = ensureGitRepo(ws);
    const target = repo.branches.find((b) => b.name === branch);
    if (!target) {
      throw new BridgeError('zcode.upstream_error', `git switch: invalid reference: ${branch}`, {
        cause: 'git.branch_not_found',
      });
    }
    repo.branch = branch;
    for (const b of repo.branches) b.current = b.name === branch;
    return { ok: true, branch };
  }

  function gitStagePaths(params) {
    const wsRaw = requireString(params, 'workspacePath');
    if (!wsRaw.startsWith('/')) invalidParams([issue('workspacePath', 'must be an absolute path')]);
    const ws = normalizePath(wsRaw);
    const paths = requirePathsArray(params);
    const repo = ensureGitRepo(ws);
    for (const raw of paths) {
      const { abs, rel } = resolveGitChangePath(repo, raw);
      let change = null;
      const idx = repo.unstaged.findIndex((c) => c.rel === rel);
      if (idx !== -1) {
        change = repo.unstaged.splice(idx, 1)[0];
        ensureDiffFor(repo, rel, abs);
      } else if (repo.staged.some((c) => c.rel === rel)) {
        continue;
      } else if (fsFiles.has(abs) || assetFiles.has(abs)) {
        let added = 0;
        if (fsFiles.has(abs)) added = fsFiles.get(abs).split('\n').length;
        change = { rel, kind: 'modified', added, removed: 0 };
        ensureDiffFor(repo, rel, abs);
      } else {
        throw new BridgeError('zcode.upstream_error', `pathspec '${raw}' did not match any files`, {
          cause: 'git.pathspec',
        });
      }
      if (change && !repo.staged.some((c) => c.rel === rel)) repo.staged.push(change);
    }
    return { ok: true };
  }

  function gitUnstagePaths(params) {
    const wsRaw = requireString(params, 'workspacePath');
    if (!wsRaw.startsWith('/')) invalidParams([issue('workspacePath', 'must be an absolute path')]);
    const ws = normalizePath(wsRaw);
    const paths = requirePathsArray(params);
    const repo = ensureGitRepo(ws);
    for (const raw of paths) {
      const { rel } = resolveGitChangePath(repo, raw);
      const idx = repo.staged.findIndex((c) => c.rel === rel);
      if (idx !== -1) {
        const change = repo.staged.splice(idx, 1)[0];
        if (!repo.unstaged.some((c) => c.rel === rel)) repo.unstaged.push(change);
      }
    }
    return { ok: true };
  }

  function gitDiscardPaths(params) {
    const wsRaw = requireString(params, 'workspacePath');
    if (!wsRaw.startsWith('/')) invalidParams([issue('workspacePath', 'must be an absolute path')]);
    const ws = normalizePath(wsRaw);
    const paths = requirePathsArray(params);
    const repo = ensureGitRepo(ws);
    for (const raw of paths) {
      const { rel } = resolveGitChangePath(repo, raw);
      repo.staged = repo.staged.filter((c) => c.rel !== rel);
      repo.unstaged = repo.unstaged.filter((c) => c.rel !== rel);
    }
    return { ok: true };
  }

  function gitCommitChanges(params) {
    const wsRaw = requireString(params, 'workspacePath');
    if (!wsRaw.startsWith('/')) invalidParams([issue('workspacePath', 'must be an absolute path')]);
    const ws = normalizePath(wsRaw);
    const message = requireString(params, 'message');
    const repo = ensureGitRepo(ws);
    if (repo.staged.length === 0) {
      throw new BridgeError('zcode.upstream_error', 'nothing to commit, working tree clean', {
        cause: 'git.nothing_to_commit',
      });
    }
    const files = repo.staged.length;
    let additions = 0;
    let deletions = 0;
    for (const change of repo.staged) {
      additions += change.added ?? 0;
      deletions += change.removed ?? 0;
    }
    gitCommitCounter += 1;
    const digestInput = `${repo.branch}\0${message}\0${gitCommitCounter}\0${repo.staged
      .map((c) => c.rel)
      .join(',')}`;
    const hash = crypto.createHash('sha1').update(digestInput).digest('hex');
    const shortHash = hash.slice(0, 7);
    const summary = `[${repo.branch} ${shortHash}] ${message}\n ${files} file${files === 1 ? '' : 's'} changed, ${additions} insertion${additions === 1 ? '' : 's'}(+), ${deletions} deletion${deletions === 1 ? '' : 's'}(-)`;
    repo.staged = [];
    const at = now();
    repo.commits.unshift({
      hash,
      shortHash,
      subject: message,
      message,
      summary,
      author: 'Demo User',
      date: new Date(at).toISOString(),
      branch: repo.branch,
      at,
    });
    return { ok: true, hash, summary };
  }

  function gitDiff(params) {
    const wsRaw = requireString(params, 'workspacePath');
    if (!wsRaw.startsWith('/')) invalidParams([issue('workspacePath', 'must be an absolute path')]);
    const ws = normalizePath(wsRaw);
    const rawPath = requireString(params, 'path');
    let source = params.sourceId;
    if (source !== undefined && !['unstaged', 'staged', 'branch', 'last-turn'].includes(source)) {
      invalidParams([issue('sourceId', 'must be unstaged|staged|branch|last-turn')]);
    }
    if (source === undefined) {
      source = optionalBoolean(params, 'staged', false) ? 'staged' : 'unstaged';
    }
    const absPath = rawPath.startsWith('/') ? normalizePath(rawPath) : normalizePath(`${ws}/${rawPath}`);
    const repo = ensureGitRepo(ws);
    const rel = absPath.startsWith(`${repo.root}/`)
      ? absPath.slice(repo.root.length + 1)
      : rawPath;
    const sectionList =
      source === 'staged' ? repo.staged : source === 'unstaged' ? repo.unstaged : [];
    const listed = sectionList.some((c) => c.rel === rel);
    const entry = listed ? repo.diffs.get(rel) : null;
    if (!entry) {
      return {
        path: absPath,
        availability: 'unavailable',
        patch: null,
        beforeContent: null,
        afterContent: null,
        summary: null,
      };
    }
    return {
      path: absPath,
      availability: 'patch',
      patch: entry.patch,
      beforeContent: entry.beforeContent,
      afterContent: entry.afterContent,
      summary: null,
    };
  }

  function normalizeSelectionOrNull(value, fieldPath) {
    if (value === undefined || value === null) return null;
    if (!isPlainObject(value)) {
      invalidParams([issue(fieldPath, 'must be an object')]);
    }
    if (typeof value.providerId !== 'string' || value.providerId.length === 0) {
      invalidParams([issue(`${fieldPath}.providerId`, 'must be a non-empty string')]);
    }
    if (typeof value.modelId !== 'string' || value.modelId.length === 0) {
      invalidParams([issue(`${fieldPath}.modelId`, 'must be a non-empty string')]);
    }
    const out = { providerId: value.providerId, modelId: value.modelId };
    if (value.options !== undefined && value.options !== null) {
      if (!isPlainObject(value.options)) {
        invalidParams([issue(`${fieldPath}.options`, 'must be an object')]);
      }
      if (value.options.reasoningLevel !== undefined) {
        if (typeof value.options.reasoningLevel !== 'string') {
          invalidParams([issue(`${fieldPath}.options.reasoningLevel`, 'must be a string')]);
        }
        out.options = { reasoningLevel: value.options.reasoningLevel };
      }
    }
    return out;
  }

  function findModel(providerId, modelId) {
    const provider = MODEL_PROVIDERS.find((p) => p.providerId === providerId);
    if (!provider) return null;
    const model = provider.models.find((m) => m.modelId === modelId);
    if (!model) return null;
    return { provider, model };
  }

  function terminalPrompt(term) {
    const home = '/workspace';
    let shown = term.cwd;
    if (shown === home) shown = '~';
    else if (shown.startsWith(`${home}/`)) shown = `~${shown.slice(home.length)}`;
    return `\x1b[1;32mdemo-user@zcode-rune\x1b[0m:\x1b[1;34m${shown}\x1b[0m$ `;
  }

  function terminalListEntries(cwd) {
    const prefix = cwd === '/' ? '/' : `${cwd}/`;
    const dirs = new Set();
    const files = new Set();
    const allPaths = new Set([...fsFiles.keys(), ...assetFiles.keys()]);
    for (const filePath of allPaths) {
      if (!filePath.startsWith(prefix)) continue;
      const rest = filePath.slice(prefix.length);
      if (!rest) continue;
      const slash = rest.indexOf('/');
      if (slash === -1) files.add(rest);
      else dirs.add(rest.slice(0, slash));
    }
    return { dirs: [...dirs].sort(), files: [...files].sort() };
  }

  function terminalDirExists(dir) {
    if (dir === '/') return true;
    if (allowedRoots().includes(dir)) return true;
    const prefix = `${dir}/`;
    for (const filePath of fsFiles.keys()) {
      if (filePath.startsWith(prefix)) return true;
    }
    return false;
  }

  function splitShellArgs(line) {
    const args = [];
    let current = '';
    let quote = null;
    for (const ch of line) {
      if (quote) {
        if (ch === quote) quote = null;
        else current += ch;
      } else if (ch === '"' || ch === "'") {
        quote = ch;
      } else if (/\s/.test(ch)) {
        if (current) {
          args.push(current);
          current = '';
        }
      } else {
        current += ch;
      }
    }
    if (current) args.push(current);
    return args;
  }

  function terminalGitStatusText(cwd) {
    const repo = ensureGitRepo(cwd);
    const st = buildGitStatusObject(repo, repo.root);
    const lines = [];
    lines.push(`On branch \x1b[1m${st.summary.branchName}\x1b[0m`);
    if (st.summary.trackingBranchName) {
      lines.push(`Your branch is up to date with '${st.summary.trackingBranchName}'.`);
    }
    lines.push('');
    if (st.staged.length > 0) {
      lines.push('Changes to be committed:');
      lines.push('  (use "git restore --staged <file>..." to unstage)');
      for (const c of st.staged) {
        lines.push(`\x1b[32m\t${c.kind === 'modified' ? 'modified' : c.kind}:   ${c.repoRelativePath}\x1b[0m`);
      }
      lines.push('');
    }
    if (st.unstaged.length > 0) {
      lines.push('Changes not staged for commit:');
      lines.push('  (use "git add <file>..." to update what will be committed)');
      for (const c of st.unstaged) {
        lines.push(`\x1b[31m\t${c.kind === 'modified' ? 'modified' : c.kind}:   ${c.repoRelativePath}\x1b[0m`);
      }
      lines.push('');
    }
    if (st.staged.length === 0 && st.unstaged.length === 0) {
      lines.push('nothing to commit, working tree clean');
    } else if (st.staged.length === 0) {
      lines.push('no changes added to commit (use "git add" and/or "git commit -a")');
    }
    return `${lines.join('\r\n')}\r\n`;
  }

  function runTerminalCommand(term, rawLine) {
    const trimmed = rawLine.trim();
    if (!trimmed) return { output: '' };
    const args = splitShellArgs(trimmed);
    const cmd = args[0];
    const rest = args.slice(1);
    switch (cmd) {
      case 'help':
        return {
          output:
            [
              'Available commands:',
              '  help                     Show this help',
              '  clear                    Clear the terminal screen',
              '  echo <text>              Print text',
              '  pwd                      Print working directory',
              '  ls [-la] [path]          List directory contents',
              '  cd [path]                Change working directory',
              '  git status|branch|log    Inspect demo git repository',
              '  cargo check              Simulate cargo check',
              '  whoami / uname / date    Environment info',
              '  exit                     Exit the simulated shell',
            ].join('\r\n') + '\r\n',
        };
      case 'clear':
        return { output: '\x1b[2J\x1b[H' };
      case 'pwd':
        return { output: `${term.cwd}\r\n` };
      case 'echo': {
        let echoArgs = rest;
        let newline = true;
        if (echoArgs[0] === '-n') {
          newline = false;
          echoArgs = echoArgs.slice(1);
        }
        return { output: `${echoArgs.join(' ')}${newline ? '\r\n' : ''}` };
      }
      case 'ls': {
        let showAll = false;
        let long = false;
        let target = null;
        for (const arg of rest) {
          if (arg === '-la' || arg === '-al') {
            showAll = true;
            long = true;
          } else if (arg === '-a') {
            showAll = true;
          } else if (arg === '-l') {
            long = true;
          } else if (arg.startsWith('-') && arg.length > 1) {
            if (arg.includes('a')) showAll = true;
            if (arg.includes('l')) long = true;
          } else {
            target = arg;
          }
        }
        let dir = term.cwd;
        if (target) {
          if (target === '~') dir = '/workspace';
          else if (target.startsWith('~/')) dir = `/workspace/${target.slice(2)}`;
          else dir = path.posix.resolve(term.cwd, target);
          dir = normalizePath(dir);
        }
        if (fsFiles.has(dir) && !assetFiles.has(dir)) {
          return { output: `${dir.split('/').pop()}\r\n` };
        }
        if (!terminalDirExists(dir)) {
          return { output: `ls: cannot access '${target ?? dir}': No such file or directory\r\n` };
        }
        const { dirs, files } = terminalListEntries(dir);
        let names = [];
        if (showAll) names.push('.', '..');
        for (const d of dirs) names.push(`${d}/`);
        for (const f of files) names.push(f);
        if (!showAll) names = names.filter((n) => !n.startsWith('.'));
        if (long) {
          const lines = [`total ${names.length}`];
          for (const n of names) {
            const isDir = n.endsWith('/');
            lines.push(
              `${isDir ? 'drwxr-xr-x' : '-rw-r--r--'}  1 demo-user  staff  ${String(128).padStart(5)} Dec 19 12:00 ${n}`,
            );
          }
          return { output: `${lines.join('\r\n')}\r\n` };
        }
        return {
          output: `${names
            .map((n) => (n.endsWith('/') ? `\x1b[1;34m${n}\x1b[0m` : n))
            .join('  ')}\r\n`,
        };
      }
      case 'cd': {
        let target = rest[0] ?? '~';
        if (target === '~') target = '/workspace';
        else if (target.startsWith('~/')) target = `/workspace/${target.slice(2)}`;
        else target = path.posix.resolve(term.cwd, target);
        target = normalizePath(target);
        if (!terminalDirExists(target)) {
          return { output: `cd: no such file or directory: ${rest[0] ?? target}\r\n` };
        }
        term.cwd = target;
        return { output: '' };
      }
      case 'git': {
        const sub = rest[0] ?? '';
        if (sub === 'status') return { output: terminalGitStatusText(term.cwd) };
        if (sub === 'branch') {
          const repo = ensureGitRepo(term.cwd);
          const lines = repo.branches.map(
            (b) =>
              `${b.name === repo.branch ? '\x1b[32m*\x1b[0m ' : '  '}${b.name === repo.branch ? `\x1b[1m${b.name}\x1b[0m` : b.name}${b.upstream ? ` ${b.upstream}` : ''}`,
          );
          return { output: `${lines.join('\r\n')}\r\n` };
        }
        if (sub === 'log') {
          const repo = ensureGitRepo(term.cwd);
          if (repo.commits.length === 0) {
            return { output: 'commit (demo)\n\n    Initial demo snapshot\n' };
          }
          const lines = [];
          for (const c of repo.commits) {
            lines.push(`\x1b[33mcommit ${c.hash}\x1b[0m`);
            lines.push(`Author: Demo User <demo@zcode.ai>`);
            lines.push('');
            lines.push(`    ${c.message}`);
            lines.push('');
          }
          return { output: `${lines.join('\r\n')}\r\n` };
        }
        if (sub === 'rev-parse') {
          const repo = ensureGitRepo(term.cwd);
          if (rest.includes('--abbrev-ref')) return { output: `${repo.branch}\r\n` };
          return { output: `${repo.branch}\r\n` };
        }
        return { output: `git: '${sub}' is not a git command. See 'git --help'.\r\n` };
      }
      case 'cargo': {
        const sub = rest[0] ?? 'check';
        if (sub === 'check') {
          const crate = term.cwd.includes('/demo-cli')
            ? { name: 'demo-cli', dir: '/workspace/demo-cli' }
            : { name: 'zcode-rune', dir: '/workspace/zcode-rune' };
          return {
            output:
              `\x1b[1;32m    Checking\x1b[0m ${crate.name} v0.1.0 (${crate.dir})\r\n` +
              `\x1b[1;32m   Compiling\x1b[0m ${crate.name} v0.1.0 (${crate.dir})\r\n` +
              `\x1b[1;32m    Finished\x1b[0m \`dev\` profile [unoptimized + debuginfo] target(s) in 0.42s\r\n`,
          };
        }
        return { output: `error: no such subcommand: \`${sub}\`\r\n` };
      }
      case 'whoami':
        return { output: 'demo-user\r\n' };
      case 'uname':
        return { output: 'Linux zcode-rune 6.8.0-demo #1 SMP x86_64 GNU/Linux\r\n' };
      case 'date':
        return { output: 'Sat Dec 19 12:00:00 UTC 2026\r\n' };
      case 'exit':
      case 'logout':
        return { output: '', exit: true, exitCode: 0 };
      default:
        return { output: `\x1b[31mzsh: command not found: ${cmd}\x1b[0m\r\n` };
    }
  }

  function splitTerminalCommands(line) {
    const parts = [];
    let current = '';
    let quote = null;
    for (let i = 0; i < line.length; i += 1) {
      const ch = line[i];
      if (quote) {
        current += ch;
        if (ch === quote) quote = null;
      } else if (ch === '"' || ch === "'") {
        quote = ch;
        current += ch;
      } else if (ch === ';') {
        parts.push(current);
        current = '';
      } else if (ch === '&' && line[i + 1] === '&') {
        parts.push(current);
        current = '';
        i += 1;
      } else {
        current += ch;
      }
    }
    parts.push(current);
    return parts.map((part) => part.trim()).filter((part) => part.length > 0);
  }

  function processTerminalInput(term, data) {
    let out = '';
    let exitCode = null;
    const commitLine = (line) => {
      const chain = splitTerminalCommands(line);
      for (const single of chain) {
        const result = runTerminalCommand(term, single);
        out += result.output;
        if (result.exit) {
          exitCode = result.exitCode ?? 0;
          break;
        }
      }
      if (exitCode === null) out += terminalPrompt(term);
    };
    for (const ch of data) {
      if (term.exited) break;
      if (term.skipNextLF && ch === '\n') {
        term.skipNextLF = false;
        continue;
      }
      term.skipNextLF = false;
      if (term.escState) {
        if (term.escState === 'esc') {
          if (ch === '[') term.escState = 'csi';
          else term.escState = null;
          continue;
        }
        if (term.escState === 'csi') {
          if (ch >= '@' && ch <= '~') term.escState = null;
          continue;
        }
        continue;
      }
      if (ch === '\x1b') {
        term.escState = 'esc';
        continue;
      }
      if (ch === '\x03') {
        term.buffer = '';
        out += '^C\r\n';
        out += terminalPrompt(term);
        continue;
      }
      if (ch === '\x04') {
        if (term.buffer.length === 0) {
          out += 'logout\r\n';
          exitCode = 0;
          break;
        }
        continue;
      }
      if (ch === '\r' || ch === '\n') {
        out += '\r\n';
        if (ch === '\r') term.skipNextLF = true;
        const line = term.buffer;
        term.buffer = '';
        commitLine(line);
        if (exitCode !== null) break;
        continue;
      }
      if (ch === '\x7f' || ch === '\b') {
        if (term.buffer.length > 0) {
          const chars = [...term.buffer];
          chars.pop();
          term.buffer = chars.join('');
          out += '\b \b';
        }
        continue;
      }
      if (ch === '\t') {
        term.buffer += '  ';
        out += '  ';
        continue;
      }
      if (ch < ' ') continue;
      term.buffer += ch;
      out += ch;
    }
    return { data: out, exitCode };
  }

  function normalizeAttachmentsInput(raw) {
    if (raw === undefined || raw === null) return [];
    if (!Array.isArray(raw)) invalidParams([issue('attachments', 'must be an array')]);
    return raw.map((item, index) => {
      const prefix = `attachments[${index}]`;
      if (!isPlainObject(item)) invalidParams([issue(prefix, 'must be an object')]);
      if (typeof item.path !== 'string' || item.path.length === 0) {
        invalidParams([issue(`${prefix}.path`, 'must be a non-empty string')]);
      }
      if (typeof item.name !== 'string' || item.name.length === 0) {
        invalidParams([issue(`${prefix}.name`, 'must be a non-empty string')]);
      }
      const out = { path: item.path, name: item.name };
      if (item.kind !== undefined) {
        if (!['image', 'text', 'pdf', 'office', 'media', 'binary'].includes(item.kind)) {
          invalidParams([
            issue(`${prefix}.kind`, 'must be image|text|pdf|office|media|binary'),
          ]);
        }
        out.kind = item.kind;
      }
      if (item.mimeType !== undefined) {
        if (typeof item.mimeType !== 'string' || item.mimeType.length === 0) {
          invalidParams([issue(`${prefix}.mimeType`, 'must be a non-empty string')]);
        }
        out.mimeType = item.mimeType;
      }
      if (item.sizeBytes !== undefined) {
        if (
          typeof item.sizeBytes !== 'number' ||
          !Number.isFinite(item.sizeBytes) ||
          item.sizeBytes < 0
        ) {
          invalidParams([issue(`${prefix}.sizeBytes`, 'must be a non-negative number')]);
        }
        out.sizeBytes = item.sizeBytes;
      }
      return out;
    });
  }

  function browserExtStatusPayload() {
    return {
      running: browserExtState.running,
      ...(browserExtState.running
        ? {
            port: browserExtState.port,
            host: browserExtState.host,
            extensionVersion: browserExtState.extensionVersion,
          }
        : {}),
      connected: browserExtState.connected,
      extensionPath: browserExtState.extensionPath,
      generation: browserExtState.generation,
      tabs: clone(browserExtState.tabs),
      ...(browserExtState.error ? { error: browserExtState.error } : {}),
    };
  }

  function browserExtStart() {
    browserExtState.running = true;
    browserExtState.connected = true;
    browserExtState.host = '127.0.0.1';
    browserExtState.port = 47821;
    browserExtState.extensionPath = CHROME_EXT_PATH;
    browserExtState.tabs = clone(CHROME_EXT_TABS);
    browserExtState.error = null;
    browserExtState.generation += 1;
    const payload = browserExtStatusPayload();
    defer(() => safeEmit('browserExt.changed', clone(payload)));
    return payload;
  }

  function browserExtStop() {
    browserExtState.running = false;
    browserExtState.connected = false;
    browserExtState.tabs = [];
    browserExtState.error = null;
    browserExtState.generation += 1;
    const payload = browserExtStatusPayload();
    defer(() => safeEmit('browserExt.changed', clone(payload)));
    return payload;
  }

  function authStatusPayload() {
    return {
      authenticated: authState.authenticated,
      ...(authState.provider ? { provider: authState.provider } : {}),
      ...(authState.accountLabel ? { accountLabel: authState.accountLabel } : {}),
      loginUrl: authState.loginUrl,
      mode: 'demo',
    };
  }

  function authStartOAuth(params) {
    let provider = 'zai';
    if (params.provider !== undefined && params.provider !== null) {
      if (typeof params.provider !== 'string' || params.provider.trim().length === 0) {
        invalidParams([issue('provider', 'must be a non-empty string')]);
      }
      provider = params.provider.trim();
    }
    authCounter += 1;
    const state = `demo_oauth_${authCounter}_${crypto.randomBytes(8).toString('hex')}`;
    const authorizeUrl =
      `https://zcode.ai/oauth/authorize?provider=${encodeURIComponent(provider)}` +
      `&state=${encodeURIComponent(state)}` +
      `&redirect_uri=${encodeURIComponent('zcode-rune://auth/callback')}`;
    authState.pending = { state, provider };
    authState.loginUrl = authorizeUrl;
    return { authorizeUrl, state, provider };
  }

  function authHandleCallback(params) {
    const url = requireString(params, 'url');
    let parsed;
    try {
      parsed = new URL(url);
    } catch {
      return { ok: false, message: 'Invalid callback URL' };
    }
    const readParam = (name) => {
      const direct = parsed.searchParams.get(name);
      if (direct !== null) return direct;
      if (parsed.hash) {
        const hash = parsed.hash.startsWith('#') ? parsed.hash.slice(1) : parsed.hash;
        const fromHash = new URLSearchParams(hash).get(name);
        if (fromHash !== null) return fromHash;
      }
      return null;
    };
    const error = readParam('error');
    if (error) return { ok: false, message: `OAuth error: ${error}` };
    const pending = authState.pending;
    if (!pending) return { ok: false, message: 'No OAuth flow in progress' };
    const state = readParam('state');
    if (!state) return { ok: false, message: 'Missing OAuth state' };
    if (state !== pending.state) return { ok: false, message: 'OAuth state mismatch' };
    authState.authenticated = true;
    authState.provider = pending.provider;
    authState.accountLabel =
      pending.provider === 'deepseek' ? 'demo@deepseek.com' : 'demo@zai.chat';
    authState.pending = null;
    return { ok: true, message: `Signed in as ${authState.accountLabel}` };
  }
  function requireNumberParam(params, key) {
    const value = params[key];
    if (typeof value !== 'number' || !Number.isFinite(value)) {
      invalidParams([issue(key, 'must be a number')]);
    }
    return value;
  }

  function settingsGetDemo() {
    return { settings: clone(settingsState) };
  }

  function settingsUpdateDemo(params) {
    const patch = params.patch;
    if (!isPlainObject(patch)) invalidParams([issue('patch', 'must be an object')]);
    const keys = Object.keys(patch);
    for (const key of keys) {
      const value = patch[key];
      if (
        key === 'desktopWindowSize' &&
        isPlainObject(value) &&
        isPlainObject(settingsState.desktopWindowSize)
      ) {
        settingsState.desktopWindowSize = { ...settingsState.desktopWindowSize, ...clone(value) };
      } else {
        settingsState[key] = clone(value);
      }
    }
    const payload = { keys, settings: clone(settingsState) };
    defer(() => safeEmit('settings.changed', clone(payload)));
    return { settings: clone(settingsState) };
  }

  function authLogoutDemo(params) {
    if (
      params.provider !== undefined &&
      params.provider !== null &&
      (typeof params.provider !== 'string' || params.provider.length === 0)
    ) {
      invalidParams([issue('provider', 'must be a non-empty string')]);
    }
    if (params.all !== undefined && params.all !== null && typeof params.all !== 'boolean') {
      invalidParams([issue('all', 'must be a boolean')]);
    }
    authState.authenticated = false;
    authState.provider = null;
    authState.accountLabel = null;
    authState.pending = null;
    if (Object.prototype.hasOwnProperty.call(settingsState, 'providerFamilyDomain')) {
      settingsState.providerFamilyDomain = '';
    }
    const auth = authStatusPayload();
    defer(() => safeEmit('auth.changed', clone(auth)));
    return { ok: true, auth };
  }

  function filesSearchDemo(params) {
    const rootRaw = requireString(params, 'rootPath');
    if (!rootRaw.startsWith('/')) invalidParams([issue('rootPath', 'must be an absolute path')]);
    const root = assertPathAllowed(rootRaw);
    if (typeof params.query !== 'string') invalidParams([issue('query', 'must be a string')]);
    let limit = 1000;
    if (params.limit !== undefined && params.limit !== null) {
      if (typeof params.limit !== 'number' || !Number.isInteger(params.limit) || params.limit < 0) {
        invalidParams([issue('limit', 'must be a non-negative integer')]);
      }
      limit = Math.min(params.limit, 1000);
    }
    optionalBoolean(params, 'refresh', false);
    if (limit === 0) return { files: [] };
    if (fsFiles.has(root) || assetFiles.has(root)) return { files: [] };
    const allPaths = new Set([...fsFiles.keys(), ...assetFiles.keys()]);
    const directories = new Map();
    const candidates = [];
    const prefix = `${root}/`;
    for (const filePath of allPaths) {
      if (!filePath.startsWith(prefix)) continue;
      const relativePath = filePath.slice(prefix.length);
      if (!relativePath) continue;
      const parts = relativePath.split('/');
      let cursor = '';
      for (let i = 0; i < parts.length - 1; i += 1) {
        cursor = cursor ? `${cursor}/${parts[i]}` : parts[i];
        const absDir = `${root}/${cursor}`;
        if (!directories.has(absDir)) {
          directories.set(absDir, {
            name: parts[i],
            path: absDir,
            relativePath: cursor,
            type: 'directory',
          });
        }
      }
      candidates.push({
        name: parts[parts.length - 1],
        path: filePath,
        relativePath,
        type: 'file',
      });
    }
    for (const dir of directories.values()) candidates.push(dir);
    const q = params.query.trim().toLowerCase();
    const scoreEntry = (entry) => {
      if (!q) return 1;
      const name = entry.name.toLowerCase();
      const rel = entry.relativePath.toLowerCase();
      const full = entry.path.toLowerCase();
      if (name === q) return 100;
      if (name.startsWith(q)) return 90;
      if (name.includes(q)) return 80;
      if (rel.includes(q)) return 70;
      if (full.includes(q)) return 60;
      let qi = 0;
      for (const ch of rel) {
        if (ch === q[qi]) qi += 1;
        if (qi === q.length) break;
      }
      return qi === q.length ? 40 : -1;
    };
    const scored = [];
    for (const entry of candidates) {
      const score = scoreEntry(entry);
      if (score >= 0) scored.push({ entry, score });
    }
    scored.sort((a, b) => {
      if (a.score !== b.score) return b.score - a.score;
      if (a.entry.type !== b.entry.type) return a.entry.type === 'directory' ? -1 : 1;
      return a.entry.relativePath.localeCompare(b.entry.relativePath);
    });
    return { files: scored.slice(0, limit).map((item) => clone(item.entry)) };
  }

  function commandsListDemo(params) {
    const workspaceRaw = requireString(params, 'workspacePath');
    const workspacePath = workspaceRaw.startsWith('/')
      ? normalizePath(workspaceRaw)
      : normalizePath(`/workspace/zcode-rune/${workspaceRaw}`);
    if (
      params.workspaceIdentity !== undefined &&
      params.workspaceIdentity !== null &&
      typeof params.workspaceIdentity !== 'string'
    ) {
      invalidParams([issue('workspaceIdentity', 'must be a string')]);
    }
    if (
      params.sessionId !== undefined &&
      params.sessionId !== null &&
      (typeof params.sessionId !== 'string' || params.sessionId.length === 0)
    ) {
      invalidParams([issue('sessionId', 'must be a non-empty string')]);
    }
    const includeDisabled = optionalBoolean(params, 'includeDisabled', false);
    return {
      commands: [
        ...getM3DemoCommands({ includeDisabled }),
        {
          name: 'help',
          description: 'Show available commands and keyboard shortcuts',
          inputHint: '/help',
          source: 'builtin',
          enabled: true,
        },
        {
          name: 'clear',
          description: 'Clear the current conversation view',
          inputHint: '/clear',
          source: 'builtin',
          enabled: true,
        },
        {
          name: 'compact',
          description: 'Compact the conversation context to free tokens',
          inputHint: '/compact',
          source: 'builtin',
          enabled: true,
        },
        {
          name: 'review',
          description: 'Review current changes or a pull request',
          inputHint: '/review [path]',
          source: 'builtin',
          enabled: true,
        },
      ],
      skills: [
        {
          id: 'skill_review_checklist',
          name: 'review-checklist',
          description: 'Checklist for reviewing Rust and TypeScript changes',
          path: `${workspacePath}/.zcode/skills/review-checklist/SKILL.md`,
          scope: 'workspace',
        },
        {
          id: 'skill_release_notes',
          name: 'release-notes',
          description: 'Draft concise release notes from git history',
          path: '/workspace/.zcode/skills/release-notes/SKILL.md',
          scope: 'user',
        },
        {
          id: 'skill_zcode_docs',
          name: 'zcode-docs',
          description: 'Look up ZCode protocol and command documentation',
          path: '/workspace/.zcode/plugins/zcode-docs/skills/zcode-docs/SKILL.md',
          scope: 'plugin',
          pluginName: 'zcode-docs',
        },
      ],
    };
  }
  function requireAbsWorkspace(params, key = 'workspacePath') {
    const raw = requireString(params, key);
    if (!raw.startsWith('/')) invalidParams([issue(key, 'must be an absolute path')]);
    return normalizePath(raw);
  }

  function validateOptionalWorkspaceIdentity(params) {
    if (
      params.workspaceIdentity !== undefined &&
      params.workspaceIdentity !== null &&
      typeof params.workspaceIdentity !== 'string'
    ) {
      invalidParams([issue('workspaceIdentity', 'must be a string')]);
    }
  }

  function requireFsWorkspace(params) {
    const ws = requireAbsWorkspace(params);
    validateOptionalWorkspaceIdentity(params);
    extraWorkspaceRoots.add(ws);
    return ws;
  }

  function resolveContainedPath(ws, targetRaw, field = 'path') {
    if (typeof targetRaw !== 'string' || targetRaw.length === 0) {
      invalidParams([issue(field, 'must be a non-empty string')]);
    }
    const wsAbs = path.resolve(ws);
    const abs = path.resolve(wsAbs, targetRaw);
    const rel = path.relative(wsAbs, abs);
    if (rel === '' || rel === '.') {
      invalidParams([issue(field, 'must be inside the workspace root')]);
    }
    if (rel.startsWith('..') || path.isAbsolute(rel)) {
      const absNorm = normalizePath(abs);
      throw new BridgeError('zcode.path_outside_workspace', `Path is outside workspace roots: ${absNorm}`, {
        path: absNorm,
        allowedRoots: [normalizePath(wsAbs)],
      });
    }
    return {
      ws: normalizePath(wsAbs),
      abs: normalizePath(abs),
      rel: rel.split(path.sep).join('/'),
    };
  }

  function addFsDirAncestors(ws, dirPath) {
    const wsNorm = normalizePath(ws);
    let current = normalizePath(dirPath);
    while (current !== wsNorm && current.startsWith(`${wsNorm}/`)) {
      fsDirs.add(current);
      current = path.posix.dirname(current);
    }
  }

  function fsDirectoryExists(abs) {
    if (fsDirs.has(abs)) return true;
    const prefix = `${abs}/`;
    for (const dir of fsDirs) {
      if (dir.startsWith(prefix)) return true;
    }
    for (const filePath of fsFiles.keys()) {
      if (filePath.startsWith(prefix)) return true;
    }
    for (const filePath of assetFiles.keys()) {
      if (filePath.startsWith(prefix)) return true;
    }
    return false;
  }

  function filesWriteDemo(params) {
    const ws = requireFsWorkspace(params);
    if (typeof params.content !== 'string') {
      invalidParams([issue('content', 'must be a string')]);
    }
    const target = resolveContainedPath(ws, params.path, 'path');
    if (fsDirectoryExists(target.abs)) {
      throw new BridgeError(
        'zcode.upstream_error',
        `EISDIR: illegal operation on a directory, open '${target.abs}'`,
        { cause: 'EISDIR' },
      );
    }
    assetFiles.delete(target.abs);
    fsFiles.set(target.abs, params.content);
    addFsDirAncestors(ws, path.posix.dirname(target.abs));
    return { ok: true, bytes: Buffer.byteLength(params.content, 'utf8') };
  }

  function filesCreateDirDemo(params) {
    const ws = requireFsWorkspace(params);
    const target = resolveContainedPath(ws, params.path, 'path');
    if (fsFiles.has(target.abs) || assetFiles.has(target.abs)) {
      throw new BridgeError(
        'zcode.upstream_error',
        `EEXIST: file already exists, mkdir '${target.abs}'`,
        { cause: 'EEXIST' },
      );
    }
    addFsDirAncestors(ws, target.abs);
    return { ok: true };
  }

  function filesRenameDemo(params) {
    const ws = requireFsWorkspace(params);
    const from = resolveContainedPath(ws, params.from, 'from');
    const to = resolveContainedPath(ws, params.to, 'to');
    if (from.abs === to.abs) return { ok: true };
    const fromIsFile = fsFiles.has(from.abs) || assetFiles.has(from.abs);
    const fromIsDir = !fromIsFile && fsDirectoryExists(from.abs);
    if (!fromIsFile && !fromIsDir) {
      throw new BridgeError(
        'zcode.upstream_error',
        `ENOENT: no such file or directory, rename '${from.abs}' -> '${to.abs}'`,
        { cause: 'ENOENT' },
      );
    }
    if (fsFiles.has(to.abs) || assetFiles.has(to.abs)) {
      fsFiles.delete(to.abs);
      assetFiles.delete(to.abs);
    } else if (fsDirectoryExists(to.abs)) {
      throw new BridgeError('zcode.upstream_error', `EEXIST: destination already exists '${to.abs}'`, {
        cause: 'EEXIST',
      });
    }
    if (fromIsFile) {
      const textContent = fsFiles.has(from.abs) ? fsFiles.get(from.abs) : '';
      fsFiles.delete(from.abs);
      fsFiles.set(to.abs, textContent);
      if (assetFiles.has(from.abs)) {
        const asset = assetFiles.get(from.abs);
        assetFiles.delete(from.abs);
        assetFiles.set(to.abs, asset);
      }
      addFsDirAncestors(ws, path.posix.dirname(to.abs));
      return { ok: true };
    }
    const prefixFrom = `${from.abs}/`;
    const prefixTo = `${to.abs}/`;
    for (const key of [...fsFiles.keys()]) {
      if (!key.startsWith(prefixFrom)) continue;
      const value = fsFiles.get(key);
      fsFiles.delete(key);
      fsFiles.set(prefixTo + key.slice(prefixFrom.length), value);
    }
    for (const key of [...assetFiles.keys()]) {
      if (!key.startsWith(prefixFrom)) continue;
      const value = assetFiles.get(key);
      assetFiles.delete(key);
      assetFiles.set(prefixTo + key.slice(prefixFrom.length), value);
    }
    for (const dir of [...fsDirs]) {
      if (dir === from.abs || dir.startsWith(prefixFrom)) {
        fsDirs.delete(dir);
        const nextDir = dir === from.abs ? to.abs : prefixTo + dir.slice(prefixFrom.length);
        fsDirs.add(nextDir);
      }
    }
    fsDirs.add(to.abs);
    addFsDirAncestors(ws, path.posix.dirname(to.abs));
    return { ok: true };
  }

  function filesDeleteDemo(params) {
    const ws = requireFsWorkspace(params);
    if (typeof params.path !== 'string' || params.path.length === 0) {
      invalidParams([issue('path', 'must be a non-empty string')]);
    }
    const wsAbs = path.resolve(ws);
    const absRaw = path.resolve(wsAbs, params.path);
    const rel = path.relative(wsAbs, absRaw);
    if (rel === '' || rel === '.') {
      invalidParams([issue('path', 'refusing to delete the workspace root')]);
    }
    if (rel.startsWith('..') || path.isAbsolute(rel)) {
      const absNorm = normalizePath(absRaw);
      throw new BridgeError('zcode.path_outside_workspace', `Path is outside workspace roots: ${absNorm}`, {
        path: absNorm,
        allowedRoots: [normalizePath(wsAbs)],
      });
    }
    const abs = normalizePath(absRaw);
    if (fsFiles.has(abs) || assetFiles.has(abs)) {
      fsFiles.delete(abs);
      assetFiles.delete(abs);
      return { ok: true };
    }
    if (fsDirectoryExists(abs)) {
      const prefix = `${abs}/`;
      for (const key of [...fsFiles.keys()]) {
        if (key.startsWith(prefix)) fsFiles.delete(key);
      }
      for (const key of [...assetFiles.keys()]) {
        if (key.startsWith(prefix)) assetFiles.delete(key);
      }
      for (const dir of [...fsDirs]) {
        if (dir === abs || dir.startsWith(prefix)) fsDirs.delete(dir);
      }
      return { ok: true };
    }
    throw new BridgeError('zcode.upstream_error', `ENOENT: no such file or directory, unlink '${abs}'`, {
      cause: 'ENOENT',
    });
  }

  function filesSearchTextDemo(params) {
    const ws = requireFsWorkspace(params);
    if (typeof params.query !== 'string') {
      invalidParams([issue('query', 'must be a string')]);
    }
    let limit = 100;
    if (params.limit !== undefined) {
      if (typeof params.limit !== 'number' || !Number.isFinite(params.limit)) {
        invalidParams([issue('limit', 'must be a number')]);
      }
      limit = Math.max(1, Math.min(500, Math.trunc(params.limit)));
    }
    const query = params.query;
    if (query.length === 0) return { matches: [] };
    const caseSensitive = query !== query.toLowerCase();
    const needle = caseSensitive ? query : query.toLowerCase();
    const prefix = `${ws}/`;
    const candidates = [];
    const addCandidate = (filePath, content) => {
      if (!filePath.startsWith(prefix)) return;
      const relativePath = filePath.slice(prefix.length);
      if (relativePath.split('/').some((segment) => segment.startsWith('.'))) return;
      if (typeof content !== 'string' || content.length > 1024 * 1024) return;
      if (content.includes('\0')) return;
      candidates.push({ path: filePath, relativePath, content });
    };
    for (const [filePath, content] of fsFiles.entries()) {
      if (assetFiles.has(filePath)) continue;
      addCandidate(filePath, content);
    }
    for (const [filePath, asset] of assetFiles.entries()) {
      if (typeof asset.textContent !== 'string') continue;
      addCandidate(filePath, asset.textContent);
    }
    candidates.sort((a, b) => a.relativePath.localeCompare(b.relativePath));
    const matches = [];
    for (const candidate of candidates) {
      const lines = candidate.content.split(/\r?\n/);
      let fileMatchCount = 0;
      for (let lineIndex = 0; lineIndex < lines.length; lineIndex += 1) {
        if (fileMatchCount >= 20) break;
        const line = lines[lineIndex];
        const haystack = caseSensitive ? line : line.toLowerCase();
        const found = haystack.indexOf(needle);
        if (found === -1) continue;
        matches.push({
          path: candidate.path,
          relativePath: candidate.relativePath,
          line: lineIndex + 1,
          column: found + 1,
          text: line,
        });
        fileMatchCount += 1;
        if (matches.length >= limit) return { matches };
      }
    }
    return { matches };
  }

  function gitBranchNameError(value) {
    if (typeof value !== 'string' || value.length === 0) return 'must be a non-empty string';
    if (value.startsWith('-')) return "must not start with '-'";
    if (value === '@') return "must not be '@'";
    if (value === 'HEAD') return "must not be 'HEAD'";
    if (value.includes('..') || value.includes('//')) return 'contains invalid branch sequence';
    if (value.endsWith('/') || value.endsWith('.') || value.endsWith('.lock')) {
      return 'has invalid branch suffix';
    }
    for (const ch of value) {
      const code = ch.codePointAt(0);
      if (code === undefined || code <= 0x20 || code === 0x7f || ch.trim().length === 0) {
        return 'must not contain whitespace or control characters';
      }
      if ('~^:\\*?['.includes(ch)) return `must not contain '${ch}'`;
    }
    return null;
  }

  function validateGitBranchName(params, key = 'name') {
    const name = params[key];
    const error = gitBranchNameError(name);
    if (error) invalidParams([issue(key, `${key} ${error}`)]);
    return name;
  }

  function gitRemoteNameError(value) {
    if (typeof value !== 'string' || value.length === 0) return 'must be a non-empty string';
    if (value.startsWith('-')) return "must not start with '-'";
    for (const ch of value) {
      const code = ch.codePointAt(0);
      if (code === undefined || code <= 0x20 || code === 0x7f || ch.trim().length === 0) {
        return 'must not contain whitespace or control characters';
      }
      if (ch === '/' || ch === '\\' || ch === ':') {
        return `must not contain '${ch}'`;
      }
    }
    return null;
  }

  function gitPushDemo(params) {
    const ws = requireAbsWorkspace(params);
    validateOptionalWorkspaceIdentity(params);
    let remote = 'origin';
    if (params.remote !== undefined && params.remote !== null) {
      const remoteError = gitRemoteNameError(params.remote);
      if (remoteError) invalidParams([issue('remote', `remote ${remoteError}`)]);
      remote = params.remote;
    }
    let branchParam = null;
    if (params.branch !== undefined && params.branch !== null) {
      branchParam = validateGitBranchName(params, 'branch');
    }
    const setUpstream = optionalBoolean(params, 'setUpstream', false);
    const repo = ensureGitRepo(ws);
    const targetBranch = branchParam ?? repo.branch;
    const branchInfo = repo.branches.find((b) => b.name === targetBranch);
    if (branchParam !== null && !branchInfo) {
      throw new BridgeError('zcode.upstream_error', `error: src refspec ${targetBranch} does not match any`, {
        cause: 'git.branch_not_found',
      });
    }
    if (branchInfo) {
      branchInfo.ahead = 0;
      if (setUpstream) branchInfo.upstream = `${remote}/${targetBranch}`;
    }
    const repoName = path.posix.basename(repo.root);
    const ref = repo.commits[0]?.shortHash ?? repo.commits[0]?.hash?.slice(0, 7) ?? '0000000';
    const lines = [`To github.com:zcode-rune/${repoName}.git`];
    if (setUpstream) {
      lines.push(` * [new branch]      ${targetBranch} -> ${targetBranch}`);
      lines.push(`Branch '${targetBranch}' set up to track '${remote}/${targetBranch}'.`);
    } else {
      lines.push(`   ${ref}..${ref}  ${targetBranch} -> ${targetBranch}`);
      lines.push('Everything up-to-date');
    }
    return { ok: true, output: lines.join('\n') };
  }

  function gitPullDemo(params) {
    const ws = requireAbsWorkspace(params);
    validateOptionalWorkspaceIdentity(params);
    const repo = ensureGitRepo(ws);
    const branchInfo = repo.branches.find((b) => b.name === repo.branch);
    if (branchInfo) {
      branchInfo.ahead = 0;
      branchInfo.behind = 0;
    }
    const repoName = path.posix.basename(repo.root);
    return {
      ok: true,
      output: `From github.com:zcode-rune/${repoName}\n * branch            ${repo.branch}       -> FETCH_HEAD\nAlready up to date.`,
    };
  }

  function gitFetchDemo(params) {
    const ws = requireAbsWorkspace(params);
    validateOptionalWorkspaceIdentity(params);
    const repo = ensureGitRepo(ws);
    const repoName = path.posix.basename(repo.root);
    return {
      ok: true,
      output: `From github.com:zcode-rune/${repoName}\n * [up to date]      ${repo.branch} -> origin/${repo.branch}`,
    };
  }

  function gitCreateBranchDemo(params) {
    const ws = requireAbsWorkspace(params);
    validateOptionalWorkspaceIdentity(params);
    const name = validateGitBranchName(params, 'name');
    const checkout = optionalBoolean(params, 'checkout', true);
    const repo = ensureGitRepo(ws);
    if (repo.branches.some((b) => b.name === name)) {
      throw new BridgeError('zcode.upstream_error', `fatal: A branch named '${name}' already exists`, {
        cause: 'git.branch_exists',
      });
    }
    repo.branches.push({ name, current: false, ahead: 0, behind: 0 });
    if (checkout) {
      repo.branch = name;
      for (const branch of repo.branches) branch.current = branch.name === name;
    }
    return { ok: true, branch: name };
  }

  function gitDeleteBranchDemo(params) {
    const ws = requireAbsWorkspace(params);
    validateOptionalWorkspaceIdentity(params);
    const name = validateGitBranchName(params, 'name');
    const force = optionalBoolean(params, 'force', false);
    void force;
    const repo = ensureGitRepo(ws);
    const idx = repo.branches.findIndex((b) => b.name === name);
    if (idx === -1) {
      throw new BridgeError('zcode.upstream_error', `error: branch '${name}' not found`, {
        cause: 'git.branch_not_found',
      });
    }
    if (name === repo.branch) {
      throw new BridgeError(
        'zcode.upstream_error',
        `error: Cannot delete branch '${name}' checked out at '${repo.root}'`,
        { cause: 'git.branch_checked_out' },
      );
    }
    repo.branches.splice(idx, 1);
    return { ok: true };
  }

  function gitStashDemo(params) {
    const ws = requireAbsWorkspace(params);
    validateOptionalWorkspaceIdentity(params);
    let message;
    if (params.message !== undefined && params.message !== null) {
      if (typeof params.message !== 'string') {
        invalidParams([issue('message', 'must be a string')]);
      }
      message = params.message;
    }
    const repo = ensureGitRepo(ws);
    if (!Array.isArray(repo.stashes)) repo.stashes = [];
    if (repo.staged.length === 0 && repo.unstaged.length === 0) {
      return { ok: true, output: 'No local changes to save' };
    }
    const head = repo.commits[0];
    const stashMessage =
      message ?? `WIP on ${repo.branch}${head ? `: ${head.shortHash} ${head.subject}` : ''}`;
    repo.stashes.push({
      id: `stash@{${repo.stashes.length}}`,
      message: stashMessage,
      branch: repo.branch,
      staged: clone(repo.staged),
      unstaged: clone(repo.unstaged),
    });
    repo.staged = [];
    repo.unstaged = [];
    return {
      ok: true,
      output: `Saved working directory and index state ${stashMessage}`,
    };
  }

  function gitStashPopDemo(params) {
    const ws = requireAbsWorkspace(params);
    validateOptionalWorkspaceIdentity(params);
    const repo = ensureGitRepo(ws);
    if (!Array.isArray(repo.stashes)) repo.stashes = [];
    if (repo.stashes.length === 0) {
      throw new BridgeError('zcode.upstream_error', 'No stash entries found.', {
        cause: 'git.no_stash',
      });
    }
    const entry = repo.stashes.pop();
    repo.staged = clone(entry.staged);
    repo.unstaged = clone(entry.unstaged);
    return {
      ok: true,
      output: `On branch ${repo.branch}\nRestored changes from ${entry.message}\nDropped refs/stash@{0}`,
    };
  }

  function gitLogDemo(params) {
    const ws = requireAbsWorkspace(params);
    validateOptionalWorkspaceIdentity(params);
    let limit = 20;
    if (params.limit !== undefined) {
      if (typeof params.limit !== 'number' || !Number.isFinite(params.limit)) {
        invalidParams([issue('limit', 'must be a number')]);
      }
      limit = Math.max(1, Math.min(100, Math.trunc(params.limit)));
    }
    const repo = ensureGitRepo(ws);
    const commits = repo.commits.slice(0, limit).map((commit) => ({
      hash: commit.hash,
      shortHash: commit.shortHash ?? commit.hash.slice(0, 7),
      subject: commit.subject ?? commit.message ?? '',
      author: commit.author ?? 'Demo User',
      date: commit.date ?? new Date(commit.at ?? DEMO_BASE_AT).toISOString(),
    }));
    return { commits };
  }

  function browserBackendDescriptorsDemo() {
    if (!browserExtState.running || !browserExtState.connected) return [];
    return [
      {
        id: 'extension:demo-chrome-1',
        generation: Math.max(1, browserExtState.generation),
        type: 'extension',
        name: 'Google Chrome',
        capabilities: {
          browser: [
            { id: 'tabs', description: 'List and control browser tabs' },
            { id: 'navigate', description: 'Navigate the active tab' },
            { id: 'snapshot', description: 'Capture an accessibility snapshot' },
            { id: 'screenshot', description: 'Capture a page screenshot' },
            { id: 'evaluate', description: 'Evaluate JavaScript in the page' },
          ],
          tab: [
            { id: 'snapshot', description: 'Capture tab snapshot' },
            { id: 'screenshot', description: 'Capture tab screenshot' },
          ],
        },
        metadata: {
          browserName: 'Google Chrome',
          extensionVersion: browserExtState.extensionVersion,
          extensionPath: CHROME_EXT_PATH,
          host: browserExtState.host,
          port: String(browserExtState.port),
        },
      },
    ];
  }

  function browserExtDescribeDemo() {
    const browsers = browserBackendDescriptorsDemo();
    return { browsers, connectedCount: browsers.length };
  }

  function browserExtExecuteDemo(params) {
    const sessionId = requireString(params, 'sessionId');
    const ws = requireAbsWorkspace(params);
    validateOptionalWorkspaceIdentity(params);
    if (
      params.browserId !== undefined &&
      params.browserId !== null &&
      (typeof params.browserId !== 'string' || params.browserId.length === 0)
    ) {
      invalidParams([issue('browserId', 'must be a non-empty string')]);
    }
    if (!isPlainObject(params.command)) {
      invalidParams([issue('command', 'must be an object')]);
    }
    const command = params.command;
    if (typeof command.method !== 'string' || command.method.length === 0) {
      invalidParams([issue('command.method', 'must be a non-empty string')]);
    }
    void sessionId;
    void ws;
    const errorResult = (error) => ({ ok: false, result: { ok: false, error }, error });
    if (!browserExtState.running || !browserExtState.connected) {
      return errorResult({
        code: 'backend_unavailable',
        message: 'Chrome extension browser backend is not connected',
        sideEffect: 'none',
      });
    }
    const descriptors = browserBackendDescriptorsDemo();
    const descriptor = descriptors[0];
    if (!descriptor) {
      return errorResult({
        code: 'backend_unavailable',
        message: 'No browser backend is available',
        sideEffect: 'none',
      });
    }
    if (params.browserId && params.browserId !== descriptor.id) {
      return errorResult({
        code: 'backend_unavailable',
        message: `Unknown browser backend: ${params.browserId}`,
        sideEffect: 'none',
      });
    }
    const tabs = clone(browserExtState.tabs);
    const makeSummary = (tab) => ({
      tabId: `tab_${tab.id}`,
      url: tab.url,
      title: tab.title,
      viewport: { width: 1280, height: 720 },
      active: Boolean(tab.active),
      lifecycle: 'active',
    });
    let targetTab = tabs.find((tab) => tab.active) ?? tabs[0] ?? null;
    if (typeof command.tabId === 'string' && command.tabId.length > 0) {
      const found = tabs.find(
        (tab) => `tab_${tab.id}` === command.tabId || String(tab.id) === command.tabId,
      );
      if (!found) {
        return errorResult({
          code: 'ref_not_found',
          message: `Browser tab not found: ${command.tabId}`,
          sideEffect: 'none',
        });
      }
      targetTab = found;
    }
    const result = { ok: true, elapsedMs: 1 };
    const method = command.method;
    const knownMethods = new Set([
      'navigate',
      'back',
      'forward',
      'reload',
      'snapshot',
      'click',
      'fill',
      'type',
      'press',
      'cuaKeypress',
      'scroll',
      'cuaScroll',
      'domCuaScroll',
      'screenshot',
      'getState',
      'hover',
      'select',
      'check',
      'drag',
      'cuaDrag',
      'elementInfo',
      'evaluate',
      'getDialog',
      'handleDialog',
      'waitFor',
      'playwrightWaitForTimeout',
      'playwright',
      'capabilities',
      'browserVisibilityGet',
      'browserVisibilitySet',
      'browserViewportSet',
      'browserViewportReset',
      'recordingStart',
      'recordingStatus',
      'recordingCancel',
      'activateTab',
      'newTab',
      'listUserTabs',
      'claimTab',
      'finalizeTabs',
      'markDeliverable',
      'markHandoff',
      'nameSession',
      'finalize',
      'openScope',
      'releaseScope',
      'turnEnded',
      'closeSession',
      'cancelRequest',
      'close',
      'list',
    ]);
    if (!knownMethods.has(method)) {
      return errorResult({
        code: 'capability_unsupported',
        message: `Unsupported browser command: ${method}`,
        sideEffect: 'none',
      });
    }
    switch (method) {
      case 'list': {
        result.tabs = tabs.map(makeSummary);
        break;
      }
      case 'listUserTabs': {
        result.userTabs = tabs.map((tab) => ({
          id: String(tab.id),
          lastOpened: new Date(DEMO_BASE_AT + 1000).toISOString(),
          title: tab.title,
          url: tab.url,
        }));
        break;
      }
      case 'newTab': {
        const nextId = Math.max(100, ...tabs.map((tab) => tab.id)) + 1;
        for (const tab of tabs) tab.active = false;
        const newTab = {
          id: nextId,
          windowId: 1,
          title: 'New Tab',
          url: 'about:blank',
          active: true,
          attached: true,
        };
        tabs.push(newTab);
        browserExtState.tabs = tabs;
        targetTab = newTab;
        result.tab = makeSummary(newTab);
        break;
      }
      case 'activateTab': {
        if (typeof command.tabId !== 'string' || command.tabId.length === 0) {
          return errorResult({
            code: 'execution_error',
            message: 'activateTab requires a tabId',
            sideEffect: 'none',
          });
        }
        let activated = null;
        for (const tab of tabs) {
          tab.active = `tab_${tab.id}` === command.tabId || String(tab.id) === command.tabId;
          if (tab.active) activated = tab;
        }
        if (!activated) {
          return errorResult({
            code: 'ref_not_found',
            message: `Browser tab not found: ${command.tabId}`,
            sideEffect: 'none',
          });
        }
        browserExtState.tabs = tabs;
        targetTab = activated;
        result.tab = makeSummary(activated);
        break;
      }
      case 'navigate': {
        if (typeof command.url !== 'string' || command.url.trim().length === 0) {
          return errorResult({
            code: 'navigation_blocked',
            message: 'navigate requires a non-empty url',
            sideEffect: 'none',
          });
        }
        const navigateUrl = command.url.trim();
        if (navigateUrl.toLowerCase().startsWith('javascript:')) {
          return errorResult({
            code: 'navigation_blocked',
            message: 'javascript: URLs are not allowed',
            sideEffect: 'none',
          });
        }
        if (!targetTab) {
          return errorResult({
            code: 'execution_error',
            message: 'No active browser tab to navigate',
            sideEffect: 'none',
          });
        }
        targetTab.url = navigateUrl;
        try {
          targetTab.title = new URL(navigateUrl).hostname || navigateUrl;
        } catch {
          targetTab.title = navigateUrl;
        }
        browserExtState.tabs = tabs;
        result.state = {
          url: targetTab.url,
          title: targetTab.title,
          loading: false,
          canGoBack: true,
          canGoForward: false,
        };
        break;
      }
      case 'getState':
      case 'back':
      case 'forward':
      case 'reload': {
        const url = targetTab?.url ?? 'about:blank';
        result.state = {
          url,
          title: targetTab?.title ?? 'New Tab',
          loading: false,
          canGoBack: true,
          canGoForward: false,
        };
        break;
      }
      case 'snapshot': {
        const url = targetTab?.url ?? 'about:blank';
        const title = targetTab?.title ?? 'New Tab';
        result.snapshot = {
          url,
          title,
          text: `Demo snapshot of ${title}`,
          elements: [{ ref: 'e1', role: 'link', name: 'ZCode Rune', url }],
        };
        break;
      }
      case 'screenshot': {
        const pngDef = DEMO_ASSET_DEFS.find((def) => def.previewKind === 'image');
        result.image = {
          base64: pngDef?.base64 ?? '',
          mimeType: 'image/png',
        };
        break;
      }
      case 'evaluate': {
        result.value =
          typeof command.expression === 'string' ? `demo:${command.expression}` : 'demo-value';
        break;
      }
      case 'capabilities': {
        return errorResult({
          code: 'capability_unsupported',
          message: 'capabilities command is not supported by the extension backend',
          sideEffect: 'none',
        });
      }
      case 'getDialog':
      case 'handleDialog': {
        result.dialog = null;
        break;
      }
      default: {
        result.value = { method, accepted: true };
        if (targetTab) {
          result.state = {
            url: targetTab.url,
            title: targetTab.title,
            loading: false,
            canGoBack: true,
            canGoForward: false,
          };
        }
      }
    }
    result.meta = {
      browserUse: true,
      backendType: 'extension',
      browserId: descriptor.id,
      browserGeneration: descriptor.generation,
      openTabIds: tabs.map((tab) => `tab_${tab.id}`),
      ...(targetTab
        ? { tabId: `tab_${targetTab.id}`, currentUrl: targetTab.url }
        : {}),
      lifecycle: 'active',
    };
    return { ok: true, result };
  }
  async function init() {
    if (!fixturesInitialized) {
      initFixtures();
      fixturesInitialized = true;
    }
    bridgeInfo = {
      protocolVersion: 1,
      bridgeVersion: BRIDGE_VERSION,
      mode: 'demo',
      zcodeVersion: DEMO_ZCODE_VERSION,
      pid: process.pid,
      startedAt,
      capabilities: {
        streaming: true,
        permissions: true,
        files: true,
        git: true,
        demo: true,
        terminal: true,
        'git.write': true,
        workflow: true,
        browserExt: true,
        auth: true,
        attachments: true,
      },
    };
    return globalThis.structuredClone
      ? globalThis.structuredClone(bridgeInfo)
      : clone(bridgeInfo);
  }

  async function handle(method, paramsInput) {
    const params = isPlainObject(paramsInput) ? paramsInput : {};
    switch (method) {
      case 'hello': {
        return { info: clone(bridgeInfo), now: now() };
      }
      case 'ping': {
        const result = { pong: true, now: now() };
        if (params.nonce !== undefined) result.nonce = clone(params.nonce);
        return result;
      }
      case 'agent.prewarm': {
        return { available: true, cached: true };
      }
      case 'projects.list': {
        const includeDeleted = optionalBoolean(params, 'includeDeleted', false);
        const list = [...projects.values()]
          .filter((p) => includeDeleted || !p.deleted)
          .sort((a, b) => a.position - b.position || a.id.localeCompare(b.id))
          .map((p) => computeProjectSummary(p));
        return { projects: list };
      }
      case 'projects.open': {
        const rawPath = requireString(params, 'path');
        if (!rawPath.startsWith('/')) invalidParams([issue('path', 'must be an absolute path')]);
        const nameParam = optionalString(params, 'name');
        const root = normalizePath(rawPath);
        let project = [...projects.values()].find((p) =>
          p.roots.some((r) => normalizePath(r.rootPath) === root),
        );
        let created = false;
        if (project) {
          if (project.deleted) project.deleted = false;
          if (nameParam !== null) {
            project.name = nameParam;
            project.nameOverridden = true;
          }
          project.updatedAt = now();
          ensureSyntheticRoot(root, project.name);
        } else {
          projectCounter += 1;
          const maxPos = [...projects.values()].reduce((m, p) => Math.max(m, p.position), -1);
          const name = nameParam ?? (path.posix.basename(root) || 'project');
          const t = now();
          project = {
            id: `proj_demo_${projectCounter}`,
            name,
            nameOverridden: nameParam !== null,
            roots: [{ rootPath: root, position: 0, isPrimary: true }],
            primaryRoot: root,
            pinned: false,
            deleted: false,
            position: maxPos + 1,
            createdAt: t,
            updatedAt: t,
          };
          projects.set(project.id, project);
          ensureSyntheticRoot(root, name);
          created = true;
        }
        const summary = computeProjectSummary(project);
        const projectId = project.id;
        defer(() => {
          safeEmit('projects.changed', { reason: 'opened', projectId, at: now() });
        });
        return { project: summary, created };
      }
      case 'projects.remove': {
        const projectId = requireString(params, 'projectId');
        const purgeData = optionalBoolean(params, 'purgeData', false);
        const project = projects.get(projectId);
        if (!project) projectNotFound(projectId);
        if (!project.deleted) {
          project.deleted = true;
          project.updatedAt = now();
        }
        const affectedSessions = [...sessions.values()].filter((s) => s.projectId === projectId);
        for (const s of affectedSessions) {
          s.deleted = true;
          s.updatedAt = now();
          clearSessionTimer(s);
          clearAllAutoApproveTimers(s);
          if (s.replay) {
            s.replay.active = false;
            s.replay.waitingPermission = false;
          }
        }
        const primaryRoot = project.primaryRoot ?? project.roots[0]?.rootPath ?? '';
        if (purgeData) {
          for (const s of affectedSessions) sessions.delete(s.sessionId);
          for (const filePath of [...fsFiles.keys()]) {
            if (filePath === primaryRoot || filePath.startsWith(`${primaryRoot}/`)) {
              fsFiles.delete(filePath);
            }
          }
          projects.delete(projectId);
        }
        const affectedWorkspace = primaryRoot;
        defer(() => {
          safeEmit('projects.changed', { reason: 'removed', projectId, at: now() });
          safeEmit('sessions.changed', {
            workspacePath: affectedWorkspace,
            sessionId: null,
            reason: 'task_deleted',
            session: null,
            at: now(),
          });
        });
        return { projectId, removed: true, purged: Boolean(purgeData) };
      }
      case 'sessions.list': {
        const projectId =
          params.projectId === undefined || params.projectId === null
            ? null
            : requireString(params, 'projectId');
        const workspacePath =
          params.workspacePath === undefined || params.workspacePath === null
            ? null
            : requireString(params, 'workspacePath');
        const includeArchived = optionalBoolean(params, 'includeArchived', true);
        const includeDeleted = optionalBoolean(params, 'includeDeleted', false);
        let list = [...sessions.values()];
        if (!includeDeleted) list = list.filter((s) => !s.deleted);
        if (projectId !== null) list = list.filter((s) => s.projectId === projectId);
        if (workspacePath !== null) {
          const wp = normalizePath(workspacePath);
          list = list.filter((s) => normalizePath(s.workspacePath) === wp);
        }
        if (!includeArchived) list = list.filter((s) => !s.archived);
        list.sort((a, b) => {
          if (a.pinned !== b.pinned) return a.pinned ? -1 : 1;
          if (a.updatedAt !== b.updatedAt) return b.updatedAt - a.updatedAt;
          return a.sessionId.localeCompare(b.sessionId);
        });
        return { sessions: list.map((s) => computeSessionSummary(s)) };
      }
      case 'sessions.create': {
        const projectId =
          params.projectId === undefined || params.projectId === null
            ? null
            : requireString(params, 'projectId');
        const workspaceParam = optionalString(params, 'workspacePath');
        const firstMessage =
          params.firstMessage === undefined ? undefined : requireString(params, 'firstMessage', { nonEmpty: false });
        if (firstMessage !== undefined && typeof params.firstMessage !== 'string') {
          invalidParams([issue('firstMessage', 'must be a string')]);
        }
        let mode = 'build';
        if (params.mode !== undefined) {
          if (!['build', 'edit', 'plan', 'yolo', 'guarded'].includes(params.mode)) {
            invalidParams([issue('mode', 'must be build|edit|plan|yolo|guarded')]);
          }
          mode = params.mode;
        }
        const planEnabled = optionalBoolean(params, 'planEnabled', false);
        const modelSelectionParam = normalizeSelectionOrNull(params.modelSelection, 'modelSelection');
        let requestedSessionId = null;
        if (params.sessionId !== undefined && params.sessionId !== null) {
          requestedSessionId = requireString(params, 'sessionId');
          if (sessions.has(requestedSessionId)) {
            invalidParams([issue('sessionId', `session already exists: ${requestedSessionId}`)]);
          }
        }
        const sessionId = requestedSessionId ?? `sess_${crypto.randomUUID()}`;
        let resolvedProjectId = null;
        let workspacePath;
        if (projectId !== null) {
          const project = projects.get(projectId);
          if (!project || project.deleted) projectNotFound(projectId);
          resolvedProjectId = project.id;
          workspacePath = normalizePath(project.primaryRoot ?? project.roots[0].rootPath);
          ensureSyntheticRoot(workspacePath, project.name);
        } else if (workspaceParam !== null) {
          if (!workspaceParam.startsWith('/')) {
            invalidParams([issue('workspacePath', 'must be an absolute path')]);
          }
          workspacePath = normalizePath(workspaceParam);
          ensureSyntheticRoot(workspacePath, path.posix.basename(workspacePath) || 'workspace');
        } else {
          workspacePath = normalizePath(`/workspace/zcode-rune/workspaces/${sessionId}`);
          ensureSyntheticRoot(workspacePath, 'workspace');
        }
        const selection =
          modelSelectionParam ?? (defaultSelection ? clone(defaultSelection) : clone(PREFERRED_SELECTION));
        const providerId = selection.providerId;
        const modelId = selection.modelId;
        const thought =
          (selection.options && selection.options.reasoningLevel) || PREFERRED_SELECTION.options.reasoningLevel;
        const t = now();
        const hasFirst = typeof firstMessage === 'string' && firstMessage.length > 0;
        const session = createSessionRecord({
          sessionId,
          projectId: resolvedProjectId,
          workspacePath,
          title: 'New chat',
          createdAt: t,
          updatedAt: t,
          archived: false,
          pinned: false,
          phase: hasFirst ? 'running' : 'draft',
          provider: providerId,
          model: modelId,
          thought,
          modelSelection: selection,
          mode,
          planEnabled,
          rows: [],
          pendingInteractions: [],
          initialSeq: 0,
          revision: 1,
          startedAt: t,
        });
        const summary = computeSessionSummary(session);
        const firstCommandId = makeCommandId();
        defer(() => {
          safeEmit('sessions.changed', {
            workspacePath: session.workspacePath,
            sessionId: session.sessionId,
            reason: 'task_created',
            session: summary,
            at: now(),
          });
          if (hasFirst) {
            beginSend(session, firstMessage, firstCommandId, {
              modelSelection: selection,
              mode,
              planEnabled,
            });
          }
        });
        return {
          sessionId: session.sessionId,
          projectId: resolvedProjectId,
          workspacePath: session.workspacePath,
          additionalDirectories: [],
          ackStatus: 'accepted',
        };
      }
      case 'sessions.rename': {
        const session = requireSessionWithWorkspace(params);
        const title = requireString(params, 'title');
        session.title = title;
        session.titleOverridden = true;
        session.updatedAt = now();
        const summary = computeSessionSummary(session);
        const sessionId = session.sessionId;
        const workspacePath = session.workspacePath;
        defer(() => {
          safeEmit('sessions.changed', {
            workspacePath: params.workspacePath ?? workspacePath,
            ...(params.workspaceIdentity ? { workspaceIdentity: params.workspaceIdentity } : {}),
            sessionId,
            reason: 'bridge_renamed',
            session: computeSessionSummary(session),
            at: now(),
          });
        });
        return { session: summary };
      }
      case 'sessions.delete': {
        const session = requireSessionWithWorkspace(params);
        session.deleted = true;
        session.updatedAt = now();
        clearSessionTimer(session);
        clearAllAutoApproveTimers(session);
        if (session.replay) {
          session.replay.active = false;
          session.replay.waitingPermission = false;
        }
        const sessionId = session.sessionId;
        const workspacePath = session.workspacePath;
        defer(() => {
          safeEmit('sessions.changed', {
            workspacePath: params.workspacePath ?? workspacePath,
            ...(params.workspaceIdentity ? { workspaceIdentity: params.workspaceIdentity } : {}),
            sessionId,
            reason: 'bridge_deleted',
            session: null,
            at: now(),
          });
        });
        return { sessionId, deleted: true };
      }
      case 'session.subscribe': {
        const session = requireSessionWithWorkspace(params);
        let base = null;
        if (params.base !== undefined && params.base !== null) {
          if (!isPlainObject(params.base)) {
            invalidParams([issue('base', 'must be an object with logEpoch and seq')]);
          }
          if (typeof params.base.logEpoch !== 'string' || !Number.isInteger(params.base.seq)) {
            invalidParams([
              issue('base.logEpoch', 'must be a string'),
              issue('base.seq', 'must be an integer'),
            ]);
          }
          base = params.base;
        }
        if (params.visibility !== undefined && !['foreground', 'background'].includes(params.visibility)) {
          invalidParams([issue('visibility', 'must be foreground|background')]);
        }
        subCounter += 1;
        const subscriptionId = `sub_${subCounter.toString(16).padStart(4, '0')}`;
        const sub = {
          subscriptionId,
          sessionId: session.sessionId,
          workspacePath: session.workspacePath,
          workspaceIdentity:
            typeof params.workspaceIdentity === 'string' && params.workspaceIdentity
              ? params.workspaceIdentity
              : undefined,
          topic: topicFor(session),
          active: true,
          lastStatusSig: null,
        };
        session.subscriptions.set(subscriptionId, sub);
        const canResume =
          base !== null &&
          base.logEpoch === session.logEpoch &&
          base.seq >= session.epochInitialSeq &&
          base.seq <= session.seq;
        const mode = canResume ? 'resume' : 'snapshot';
        const result = {
          sessionId: session.sessionId,
          workspacePath: sub.workspacePath,
          subscriptionId,
          mode,
          logEpoch: session.logEpoch,
          topic: sub.topic,
        };
        const baseSeq = base ? base.seq : 0;
        defer(() => {
          if (closed || !sub.active || !session.subscriptions.has(subscriptionId)) return;
          if (mode === 'snapshot') {
            sendSnapshotToSub(session, sub);
            if (
              session.sessionId === 'sess_rune_mega' &&
              session.replay &&
              session.replay.kind === 'mega' &&
              !session.replay.active &&
              session.replay.stage === 'reasoning'
            ) {
              startMegaReplay(session);
            }
          } else {
            const missed = session.deltaLog.filter((frame) => frame.toSeq > baseSeq);
            for (const frame of missed) {
              emitDeltaToSub(session, sub, frame, now());
            }
            const requestDiff = (session.pendingInteractions ?? []).map((interaction) => ({
              action: 'request',
              interactionId: interaction.interactionId,
              kind: interaction.kind,
              interaction,
            }));
            if (requestDiff.length > 0) emitPermissionEvents(session, sub, requestDiff);
            sub.lastStatusSig = null;
            emitStatus(session, sub, true);
            for (const interaction of session.pendingInteractions ?? []) {
              if (interaction.kind === 'permission') scheduleAutoApprove(session, interaction.interactionId);
            }
          }
        });
        return result;
      }
      case 'session.unsubscribe': {
        const session = requireSessionWithWorkspace(params);
        const subscriptionId = requireString(params, 'subscriptionId');
        const sub = session.subscriptions.get(subscriptionId);
        if (sub) {
          sub.active = false;
          session.subscriptions.delete(subscriptionId);
        }
        return { unsubscribed: true };
      }
      case 'session.send': {
        const session = requireSessionWithWorkspace(params);
        const text = requireString(params, 'text');
        if (
          params.requestedDelivery !== undefined &&
          !['startNow', 'queue', 'guide'].includes(params.requestedDelivery)
        ) {
          invalidParams([issue('requestedDelivery', 'must be startNow|queue|guide')]);
        }
        const modelSelection = normalizeSelectionOrNull(params.modelSelection, 'modelSelection');
        const attachments = normalizeAttachmentsInput(params.attachments);
        if (
          params.mode !== undefined &&
          !['build', 'edit', 'plan', 'yolo', 'guarded'].includes(params.mode)
        ) {
          invalidParams([issue('mode', 'must be build|edit|plan|yolo|guarded')]);
        }
        const planEnabled =
          params.planEnabled === undefined ? undefined : optionalBoolean(params, 'planEnabled', false);
        const commandId =
          typeof params.commandId === 'string' && params.commandId.length > 0
            ? params.commandId
            : makeCommandId();
        const delivery = params.requestedDelivery ?? 'startNow';
        inputCounter += 1;
        const ack = {
          commandId,
          status: 'accepted',
          revisionAtDecision: session.revision,
          result: {
            type: 'inputAccepted',
            delivery,
            inputId: `inp_demo_${inputCounter}`,
            messageId: `msg_demo_${inputCounter}`,
          },
        };
        defer(() => {
          beginSend(session, text, commandId, {
            modelSelection,
            mode: params.mode,
            planEnabled,
            attachments,
          });
        });
        return { ack };
      }
      case 'session.cancel': {
        const session = requireSessionWithWorkspace(params);
        if (
          params.expectedForegroundExecutionId !== undefined &&
          typeof params.expectedForegroundExecutionId !== 'string'
        ) {
          invalidParams([issue('expectedForegroundExecutionId', 'must be a string')]);
        }
        const commandId =
          typeof params.commandId === 'string' && params.commandId.length > 0
            ? params.commandId
            : makeCommandId();
        inputCounter += 1;
        const ack = {
          commandId,
          status: 'accepted',
          revisionAtDecision: session.revision,
          result: {
            type: 'inputAccepted',
            delivery: 'startNow',
            inputId: `inp_demo_${inputCounter}`,
            messageId: `msg_demo_${inputCounter}`,
          },
        };
        const hasActiveRows = session.rows.some(
          (r) =>
            (r.kind === 'turnHeader' && r.state === 'running') ||
            (r.kind === 'assistantText' && r.state === 'streaming') ||
            (r.kind === 'reasoning' && r.state === 'streaming') ||
            (r.kind === 'toolCall' &&
              ['running', 'inputStreaming', 'pendingApproval'].includes(r.status)),
        );
        const activeReplay = Boolean(session.replay && session.replay.active);
        const pendingPermission = (session.pendingInteractions ?? []).length > 0;
        if (hasActiveRows || activeReplay || pendingPermission) {
          defer(() => applyCancel(session));
        }
        return { ack };
      }
      case 'session.replyPermission': {
        const session = requireSessionWithWorkspace(params);
        const interactionId = requireString(params, 'interactionId');
        const interaction = (session.pendingInteractions ?? []).find(
          (i) => i.interactionId === interactionId,
        );
        if (!interaction) {
          invalidParams([issue('interactionId', `unknown pending interaction: ${interactionId}`)]);
        }
        let optionId;
        if (params.optionId !== undefined) {
          if (typeof params.optionId !== 'string' || params.optionId.length === 0) {
            invalidParams([issue('optionId', 'must be a non-empty string')]);
          }
          optionId = params.optionId;
        }
        let freeText;
        if (params.freeText !== undefined) {
          if (typeof params.freeText !== 'string') {
            invalidParams([issue('freeText', 'must be a string')]);
          }
          freeText = params.freeText;
        }
        let action;
        if (params.action !== undefined) {
          if (!['accept', 'decline', 'cancel'].includes(params.action)) {
            invalidParams([issue('action', 'must be accept|decline|cancel')]);
          }
          action = params.action;
        }
        let content;
        if (params.content !== undefined) {
          if (!isPlainObject(params.content)) {
            invalidParams([issue('content', 'must be an object')]);
          }
          content = params.content;
        }
        if (interaction.kind === 'permission') {
          const options = interaction.payload?.options ?? [];
          if (optionId !== undefined && !options.some((o) => o.optionId === optionId)) {
            invalidParams([issue('optionId', `unknown option: ${optionId}`)]);
          }
          if (
            optionId === undefined &&
            freeText === undefined &&
            action === undefined &&
            content === undefined
          ) {
            invalidParams([issue('optionId', 'optionId, freeText, or action is required')]);
          }
        }
        const commandId =
          typeof params.commandId === 'string' && params.commandId.length > 0
            ? params.commandId
            : makeCommandId();
        const resolvedBy = { clientId: 'zcode-rune-bridge' };
        if (optionId !== undefined) resolvedBy.optionId = optionId;
        if (freeText !== undefined) resolvedBy.freeText = freeText;
        if (action !== undefined) resolvedBy.action = action;
        const ack = {
          commandId,
          status: 'accepted',
          revisionAtDecision: session.revision,
          result: { type: 'resolveInteraction', resolvedBy },
        };
        clearAutoApproveTimer(session, interactionId);
        defer(() => resolvePermissionInternal(session, interactionId, { optionId, freeText, action, content }));
        return { ack };
      }
      case 'models.list': {
        const selection = normalizeSelectionOrNull(params.selection, 'selection');
        let effective;
        let selectionIssue;
        const candidate = selection ?? defaultSelection ?? PREFERRED_SELECTION;
        if (findModel(candidate.providerId, candidate.modelId)) {
          effective = clone(candidate);
        } else {
          effective = clone(candidate);
          selectionIssue = 'modelSelection.unavailable';
        }
        const result = {
          revision: modelRevision,
          providers: clone(MODEL_PROVIDERS),
          preferredSelection: clone(PREFERRED_SELECTION),
          effectiveSelection: effective,
          defaultSelection: defaultSelection ? clone(defaultSelection) : null,
        };
        if (selectionIssue) result.selectionIssue = selectionIssue;
        return result;
      }
      case 'models.select': {
        const providerId = requireString(params, 'providerId');
        const modelId = requireString(params, 'modelId');
        let reasoningLevel;
        if (params.reasoningLevel !== undefined) {
          if (typeof params.reasoningLevel !== 'string' || params.reasoningLevel.length === 0) {
            invalidParams([issue('reasoningLevel', 'must be a non-empty string')]);
          }
          reasoningLevel = params.reasoningLevel;
        }
        const found = findModel(providerId, modelId);
        if (!found) {
          invalidParams([issue('providerId', `unknown provider/model: ${providerId}/${modelId}`)]);
        }
        const { model } = found;
        const sessionId =
          params.sessionId === undefined || params.sessionId === null
            ? null
            : requireString(params, 'sessionId');
        if (sessionId === null) {
          if (
            reasoningLevel !== undefined &&
            model.reasoningLevels.length > 0 &&
            !model.reasoningLevels.includes(reasoningLevel)
          ) {
            invalidParams([issue('reasoningLevel', `unsupported reasoning level: ${reasoningLevel}`)]);
          }
          const selection = { providerId, modelId };
          if (reasoningLevel !== undefined) selection.options = { reasoningLevel };
          defaultSelection = clone(selection);
          return { selection, scope: 'default' };
        }
        requireString(params, 'workspacePath');
        const session = sessions.get(sessionId);
        if (!session || session.deleted) sessionNotFound(sessionId, params.workspacePath);
        const hasActiveSub = [...session.subscriptions.values()].some((sub) => sub.active);
        if (!hasActiveSub) {
          throw new BridgeError(
            'zcode.session_not_subscribed',
            `Session has no active subscription: ${sessionId}`,
            { sessionId },
          );
        }
        const level = reasoningLevel ?? session.thought ?? model.reasoningLevels[0];
        if (!level) {
          invalidParams([issue('reasoningLevel', 'no reasoning level is available for this model')]);
        }
        if (model.reasoningLevels.length > 0 && !model.reasoningLevels.includes(level)) {
          invalidParams([issue('reasoningLevel', `unsupported reasoning level: ${level}`)]);
        }
        const selection = { providerId, modelId, options: { reasoningLevel: level } };
        const commandId = makeCommandId();
        const revisionAtDecision = session.revision;
        const ack = { commandId, status: 'accepted', revisionAtDecision };
        defer(() => {
          const rev = session.revision + 1;
          const config = {
            modelSelection: clone(selection),
            provider: providerId,
            model: modelId,
            thought: level,
            thoughtLevels: clone(model.reasoningLevels),
            followupMode: session.followupMode,
            mode: session.mode,
            planEnabled: session.planEnabled,
          };
          pushDeltas(session, [
            { op: 'state.updated', patch: { revision: rev, config } },
          ]);
          modelRevision += 1;
          safeEmit('sessions.changed', {
            workspacePath: session.workspacePath,
            ...(params.workspaceIdentity ? { workspaceIdentity: params.workspaceIdentity } : {}),
            sessionId: session.sessionId,
            reason: 'task_model_changed',
            session: computeSessionSummary(session),
            at: now(),
          });
        });
        return { selection, scope: 'session', ack };
      }
      case 'files.list': {
        return listFiles(params);
      }
      case 'files.read': {
        return readFileSlice(params);
      }
      case 'git.status': {
        return gitStatus(params);
      }
      case 'git.diff': {
        return gitDiff(params);
      }
      case 'terminal.create': {
        let cwd = '/workspace/zcode-rune';
        if (params.cwd !== undefined && params.cwd !== null) {
          if (typeof params.cwd !== 'string' || params.cwd.length === 0) {
            invalidParams([issue('cwd', 'must be a non-empty string')]);
          }
          cwd = params.cwd.startsWith('/')
            ? normalizePath(params.cwd)
            : normalizePath(path.posix.resolve('/workspace/zcode-rune', params.cwd));
        }
        let cols = 80;
        if (params.cols !== undefined) {
          if (!Number.isInteger(params.cols) || params.cols < 1 || params.cols > 4000) {
            invalidParams([issue('cols', 'must be an integer between 1 and 4000')]);
          }
          cols = params.cols;
        }
        let rows = 24;
        if (params.rows !== undefined) {
          if (!Number.isInteger(params.rows) || params.rows < 1 || params.rows > 2000) {
            invalidParams([issue('rows', 'must be an integer between 1 and 2000')]);
          }
          rows = params.rows;
        }
        let title;
        if (params.title !== undefined) {
          if (typeof params.title !== 'string' || params.title.length === 0) {
            invalidParams([issue('title', 'must be a non-empty string')]);
          }
          title = params.title;
        }
        terminalCounter += 1;
        const id = `term_${terminalCounter}`;
        const shell = '/bin/zsh';
        const term = {
          id,
          shell,
          cwd,
          cols,
          rows,
          title,
          buffer: '',
          escState: null,
          skipNextLF: false,
          exited: false,
          exitEmitted: false,
          pendingExitCode: null,
        };
        terminals.set(id, term);
        defer(() => {
          if (closed || term.exitEmitted || terminals.get(id) !== term) return;
          safeEmit('terminal.data', { id, data: terminalPrompt(term) });
        });
        const result = { id, shell, cwd, cols, rows };
        if (title !== undefined) result.title = title;
        return result;
      }
      case 'terminal.write': {
        const id = requireString(params, 'id');
        if (typeof params.data !== 'string') {
          invalidParams([issue('data', 'must be a string')]);
        }
        const term = terminals.get(id);
        if (!term) invalidParams([issue('id', `unknown terminal: ${id}`)]);
        if (term.exited) return { ok: true };
        const { data: out, exitCode } = processTerminalInput(term, params.data);
        if (exitCode !== null) {
          term.exited = true;
          term.pendingExitCode = exitCode;
        }
        defer(() => {
          if (closed) return;
          if (out) safeEmit('terminal.data', { id, data: out });
          if (term.exited && !term.exitEmitted && term.pendingExitCode !== null) {
            term.exitEmitted = true;
            safeEmit('terminal.exit', { id, exitCode: term.pendingExitCode });
          }
        });
        return { ok: true };
      }
      case 'terminal.resize': {
        const id = requireString(params, 'id');
        const term = terminals.get(id);
        if (!term) invalidParams([issue('id', `unknown terminal: ${id}`)]);
        if (!Number.isInteger(params.cols) || params.cols < 1 || params.cols > 2000) {
          invalidParams([issue('cols', 'must be an integer between 1 and 2000')]);
        }
        if (!Number.isInteger(params.rows) || params.rows < 1 || params.rows > 1000) {
          invalidParams([issue('rows', 'must be an integer between 1 and 1000')]);
        }
        term.cols = params.cols;
        term.rows = params.rows;
        return { ok: true };
      }
      case 'terminal.dispose': {
        const id = requireString(params, 'id');
        const term = terminals.get(id);
        if (term) {
          term.exited = true;
          terminals.delete(id);
          if (!term.exitEmitted) {
            term.exitEmitted = true;
            const exitCode = term.pendingExitCode ?? 0;
            defer(() => {
              if (!closed) safeEmit('terminal.exit', { id, exitCode });
            });
          }
        }
        return { ok: true };
      }
      case 'git.branches': {
        return gitBranches(params);
      }
      case 'git.switchBranch': {
        return gitSwitchBranch(params);
      }
      case 'git.stage': {
        return gitStagePaths(params);
      }
      case 'git.unstage': {
        return gitUnstagePaths(params);
      }
      case 'git.discard': {
        return gitDiscardPaths(params);
      }
      case 'git.commit': {
        return gitCommitChanges(params);
      }
      case 'workflow.listRuns': {
        const sessionFilter =
          params.sessionId === undefined || params.sessionId === null
            ? null
            : requireString(params, 'sessionId');
        const workspaceFilter =
          params.workspacePath === undefined || params.workspacePath === null
            ? null
            : normalizePath(requireString(params, 'workspacePath'));
        const list = workflowRuns.filter((entry) => {
          if (sessionFilter !== null && entry.run.sessionId !== sessionFilter) return false;
          if (workspaceFilter !== null) {
            const entrySession = sessions.get(entry.run.sessionId);
            const entryWorkspace = entrySession
              ? normalizePath(entrySession.workspacePath)
              : normalizePath(entry.workspacePath);
            if (entryWorkspace !== workspaceFilter) return false;
          }
          return true;
        });
        return { runs: list.map((entry) => clone(entry.run)) };
      }
      case 'workflow.getRun': {
        const runId = requireString(params, 'runId');
        const sessionFilter =
          params.sessionId === undefined || params.sessionId === null
            ? null
            : requireString(params, 'sessionId');
        const workspaceFilter =
          params.workspacePath === undefined || params.workspacePath === null
            ? null
            : normalizePath(requireString(params, 'workspacePath'));
        const entry = workflowRuns.find((item) => item.run.id === runId);
        if (!entry) invalidParams([issue('runId', `unknown workflow run: ${runId}`)]);
        if (sessionFilter !== null && entry.run.sessionId !== sessionFilter) {
          invalidParams([issue('sessionId', `run ${runId} does not belong to ${sessionFilter}`)]);
        }
        if (workspaceFilter !== null) {
          const entrySession = sessions.get(entry.run.sessionId);
          const entryWorkspace = entrySession
            ? normalizePath(entrySession.workspacePath)
            : normalizePath(entry.workspacePath);
          if (entryWorkspace !== workspaceFilter) {
            invalidParams([
              issue('workspacePath', `run ${runId} does not belong to ${workspaceFilter}`),
            ]);
          }
        }
        return { run: clone(entry.run) };
      }
      case 'browserExt.status': {
        return browserExtStatusPayload();
      }
      case 'browserExt.start': {
        return browserExtStart();
      }
      case 'browserExt.stop': {
        return browserExtStop();
      }
      case 'browserExt.tabs': {
        return { tabs: clone(browserExtState.tabs) };
      }
      case 'auth.status': {
        return authStatusPayload();
      }
      case 'auth.startOAuth': {
        return authStartOAuth(params);
      }
      case 'auth.handleCallback': {
        return authHandleCallback(params);
      }
      case 'demo.configure': {
        const updates = {};
        if (params.rate !== undefined) {
          if (typeof params.rate !== 'number' || !Number.isFinite(params.rate) || params.rate < 1 || params.rate > 2000) {
            invalidParams([issue('rate', 'must be a number between 1 and 2000')]);
          }
          updates.rate = params.rate;
        }
        if (params.chunkChars !== undefined) {
          if (!Number.isInteger(params.chunkChars) || params.chunkChars < 1 || params.chunkChars > 65536) {
            invalidParams([issue('chunkChars', 'must be an integer between 1 and 65536')]);
          }
          updates.chunkChars = params.chunkChars;
        }
        if (params.paused !== undefined) {
          if (typeof params.paused !== 'boolean') invalidParams([issue('paused', 'must be a boolean')]);
          updates.paused = params.paused;
        }
        if (params.autoApproveMs !== undefined) {
          if (
            params.autoApproveMs !== null &&
            (!Number.isInteger(params.autoApproveMs) || params.autoApproveMs < 0 || params.autoApproveMs > 3600000)
          ) {
            invalidParams([issue('autoApproveMs', 'must be null or a non-negative integer')]);
          }
          updates.autoApproveMs = params.autoApproveMs;
        }
        const oldPaused = optsState.paused;
        const oldRate = optsState.rate;
        const oldAuto = optsState.autoApproveMs;
        Object.assign(optsState, updates);
        if (optsState.paused) {
          for (const s of sessions.values()) clearSessionTimer(s);
        } else if (oldPaused || oldRate !== optsState.rate) {
          for (const s of sessions.values()) {
            const r = s.replay;
            if (r && r.active && !r.waitingPermission) {
              clearSessionTimer(s);
              scheduleNextTick(s);
            }
          }
        }
        if (oldAuto !== optsState.autoApproveMs) {
          for (const s of sessions.values()) {
            clearAllAutoApproveTimers(s);
            if (optsState.autoApproveMs !== null) {
              for (const interaction of s.pendingInteractions ?? []) {
                if (interaction.kind === 'permission') scheduleAutoApprove(s, interaction.interactionId);
              }
            }
          }
        }
        return {
          rate: optsState.rate,
          chunkChars: optsState.chunkChars,
          paused: optsState.paused,
          autoApproveMs: optsState.autoApproveMs,
        };
      }
      case 'demo.replay': {
        const sessionId = requireString(params, 'sessionId');
        const reset = optionalBoolean(params, 'reset', true);
        const session = sessions.get(sessionId);
        if (!session || session.deleted) sessionNotFound(sessionId);
        if (!session.replay || session.replay.kind !== 'mega') {
          invalidParams([issue('sessionId', 'demo.replay supports sess_rune_mega')]);
        }
        if (reset) {
          resetMegaState(session);
          const totalChunks = estimateTotalChunks(session);
          const estimatedDurationMs = Math.round((totalChunks * 1000) / optsState.rate);
          defer(() => {
            broadcastSnapshotReset(session);
            startMegaReplay(session);
          });
          return {
            started: true,
            sessionId,
            totalChunks,
            totalLines: MEGA_TARGET_LINES,
            estimatedDurationMs,
          };
        }
        const r = session.replay;
        if (!r.active && r.stage === 'done') {
          return {
            started: false,
            sessionId,
            totalChunks: estimateTotalChunks(session),
            totalLines: MEGA_TARGET_LINES,
            estimatedDurationMs: 0,
          };
        }
        const totalChunks = estimateTotalChunks(session);
        const estimatedDurationMs = Math.round((totalChunks * 1000) / optsState.rate);
        if (!r.active) defer(() => startMegaReplay(session));
        return {
          started: true,
          sessionId,
          totalChunks,
          totalLines: MEGA_TARGET_LINES,
          estimatedDurationMs,
        };
      }
      case 'demo.state': {
        const sessionId =
          params.sessionId === undefined || params.sessionId === null
            ? null
            : requireString(params, 'sessionId');
        if (sessionId !== null && !sessions.has(sessionId)) sessionNotFound(sessionId);
        const list =
          sessionId !== null
            ? [sessions.get(sessionId)]
            : [...sessions.values()].filter((s) => !s.deleted);
        return {
          sessions: list.map((s) => {
            const r = s.replay;
            return {
              sessionId: s.sessionId,
              streaming: Boolean(r && r.active),
              paused: Boolean(optsState.paused || (r && r.waitingPermission)),
              chunksEmitted: r?.chunksEmitted ?? 0,
              totalChunks: estimateTotalChunks(s),
              subscribers: [...s.subscriptions.values()].filter((sub) => sub.active).length,
            };
          }),
        };
      }
      case 'settings.get': {
        return settingsGetDemo();
      }
      case 'settings.update': {
        return settingsUpdateDemo(params);
      }
      case 'auth.logout': {
        return authLogoutDemo(params);
      }
      case 'sessions.pin': {
        const session = requireSessionWithWorkspace(params);
        if (typeof params.pinned !== 'boolean') {
          invalidParams([issue('pinned', 'must be a boolean')]);
        }
        const oldRev = session.revision;
        session.pinned = params.pinned;
        const summary = computeSessionSummary(session);
        const sessionId = session.sessionId;
        const workspacePath = session.workspacePath;
        defer(() =>
          safeEmit('sessions.changed', {
            workspacePath,
            ...(typeof params.workspaceIdentity === 'string' && params.workspaceIdentity
              ? { workspaceIdentity: params.workspaceIdentity }
              : {}),
            sessionId,
            reason: params.pinned ? 'task_pinned' : 'task_unpinned',
            session: computeSessionSummary(session),
            at: now(),
          }),
        );
        return { ok: true, session: summary };
      }
      case 'sessions.archive': {
        const session = requireSessionWithWorkspace(params);
        if (typeof params.archived !== 'boolean') {
          invalidParams([issue('archived', 'must be a boolean')]);
        }
        session.archived = params.archived;
        const summary = computeSessionSummary(session);
        const sessionId = session.sessionId;
        const workspacePath = session.workspacePath;
        defer(() =>
          safeEmit('sessions.changed', {
            workspacePath,
            ...(typeof params.workspaceIdentity === 'string' && params.workspaceIdentity
              ? { workspaceIdentity: params.workspaceIdentity }
              : {}),
            sessionId,
            reason: params.archived ? 'task_archived' : 'task_unarchived',
            session: computeSessionSummary(session),
            at: now(),
          }),
        );
        return { ok: true, session: summary };
      }
      case 'sessions.setUnread': {
        const session = requireSessionWithWorkspace(params);
        if (typeof params.unread !== 'boolean') {
          invalidParams([issue('unread', 'must be a boolean')]);
        }
        if (
          params.expectedUnreadAt !== undefined &&
          params.expectedUnreadAt !== null &&
          (typeof params.expectedUnreadAt !== 'number' ||
            !Number.isFinite(params.expectedUnreadAt))
        ) {
          invalidParams([issue('expectedUnreadAt', 'must be a number')]);
        }
        const sessionId = session.sessionId;
        const workspacePath = session.workspacePath;
        const workspaceIdentity =
          typeof params.workspaceIdentity === 'string' && params.workspaceIdentity
            ? params.workspaceIdentity
            : undefined;
        if (params.unread) {
          const nextUnreadAt = Math.max(
            now(),
            lastUnreadAt + 1,
            (session.unreadAt ?? 0) + 1,
          );
          lastUnreadAt = nextUnreadAt;
          session.unreadAt = nextUnreadAt;
          const summary = computeSessionSummary(session);
          defer(() =>
            safeEmit('sessions.changed', {
              workspacePath,
              ...(workspaceIdentity ? { workspaceIdentity } : {}),
              sessionId,
              reason: 'task_meta_changed',
              session: summary,
              at: now(),
            }),
          );
        } else {
          const expected = params.expectedUnreadAt;
          const matches =
            expected === undefined || expected === null || expected === session.unreadAt;
          if (matches) {
            const hadUnread = session.unreadAt !== null && session.unreadAt !== undefined;
            session.unreadAt = null;
            if (hadUnread) {
              const summary = computeSessionSummary(session);
              defer(() =>
                safeEmit('sessions.changed', {
                  workspacePath,
                  ...(workspaceIdentity ? { workspaceIdentity } : {}),
                  sessionId,
                  reason: 'task_meta_changed',
                  session: summary,
                  at: now(),
                }),
              );
            }
          }
        }
        return { ok: true };
      }
      case 'session.loadOlder': {
        const session = requireSessionWithWorkspace(params);
        if (!Number.isInteger(params.beforeRowId)) {
          invalidParams([issue('beforeRowId', 'must be an integer')]);
        }
        if (params.limit !== undefined && params.limit !== null) {
          if (!Number.isInteger(params.limit) || params.limit < 1 || params.limit > 1000) {
            invalidParams([issue('limit', 'must be an integer between 1 and 1000')]);
          }
        }
        return { rows: [], hasMore: false };
      }
      case 'session.replyUserInput': {
        const session = requireSessionWithWorkspace(params);
        const interactionId = requireString(params, 'interactionId');
        if (!isPlainObject(params.answer)) {
          invalidParams([issue('answer', 'must be an object')]);
        }
        const existing = (session.pendingInteractions ?? []).find(
          (i) => i.interactionId === interactionId,
        );
        const oldRev = session.revision;
        if (!existing) {
          const ack = {
            commandId: makeCommandId(),
            status: 'noop',
            reasonCode: 'interaction.notFound',
            revisionAtDecision: oldRev,
          };
          return { ok: true, ack };
        }
        const newPending = (session.pendingInteractions ?? []).filter(
          (i) => i.interactionId !== interactionId,
        );
        const ack = {
          commandId: makeCommandId(),
          status: 'accepted',
          revisionAtDecision: oldRev,
          result: {
            type: 'resolveInteraction',
            resolvedBy: { clientId: 'zcode-rune-bridge' },
          },
        };
        pushDeltas(session, [
          {
            op: 'state.updated',
            patch: { revision: oldRev + 1, pendingInteractions: clone(newPending) },
          },
        ]);
        session.updatedAt = now();
        return { ok: true, ack };
      }
      case 'session.editQuery': {
        const session = requireSessionWithWorkspace(params);
        if (!Number.isInteger(params.rowId)) {
          invalidParams([issue('rowId', 'must be an integer')]);
        }
        const entityId = requireString(params, 'entityId');
        if (typeof params.newText !== 'string') {
          invalidParams([issue('newText', 'must be a string')]);
        }
        requireNumberParam(params, 'baseRevision');
        requireString(params, 'baseLogEpoch');
        let workspaceMode = 'preserve';
        if (params.workspaceMode !== undefined) {
          if (!['preserve', 'rewind'].includes(params.workspaceMode)) {
            invalidParams([issue('workspaceMode', 'must be preserve|rewind')]);
          }
          workspaceMode = params.workspaceMode;
        }
        let attachments;
        if (params.attachments !== undefined) {
          attachments = normalizeAttachmentsInput(params.attachments);
        }
        const oldRev = session.revision;
        const targetRow = findRow(session, params.rowId);
        const deltas = [];
        if (targetRow) {
          const updated = {
            ...clone(targetRow),
            text: params.newText,
            entityId: targetRow.entityId ?? entityId,
          };
          if (attachments !== undefined) updated.attachments = clone(attachments);
          deltas.push({ op: 'row.upserted', row: updated });
        }
        deltas.push({ op: 'state.updated', patch: { revision: oldRev + 1 } });
        pushDeltas(session, deltas);
        session.updatedAt = now();
        const ack = {
          commandId: makeCommandId(),
          status: 'accepted',
          revisionAtDecision: oldRev,
          result: {
            type: 'editUserQuery',
            disposition: workspaceMode === 'rewind' ? 'rewind' : 'fork',
            sessionId: session.sessionId,
            replacementKind: 'sendText',
          },
        };
        return { ok: true, ack };
      }
      case 'session.fork': {
        const session = requireSessionWithWorkspace(params);
        if (!Number.isInteger(params.rowId)) {
          invalidParams([issue('rowId', 'must be an integer')]);
        }
        requireString(params, 'entityId');
        requireNumberParam(params, 'baseRevision');
        requireString(params, 'baseLogEpoch');
        const oldRev = session.revision;
        const targetRow = findRow(session, params.rowId);
        const boundary = targetRow
          ? session.rows.filter((r) => r.rowId <= targetRow.rowId).map((r) => clone(r))
          : session.rows.map((r) => clone(r));
        const newSessionId = `sess_${crypto.randomUUID()}`;
        const t = now();
        const child = createSessionRecord({
          sessionId: newSessionId,
          projectId: session.projectId,
          workspacePath: session.workspacePath,
          title: `${session.title} (fork)`,
          titleOverridden: true,
          createdAt: t,
          updatedAt: t,
          archived: false,
          pinned: false,
          phase: 'completedSuccess',
          provider: session.provider,
          model: session.model,
          thought: session.thought,
          thoughtLevels: session.thoughtLevels,
          modelSelection: session.modelSelection,
          mode: session.mode,
          planEnabled: session.planEnabled,
          rows: boundary,
          pendingInteractions: [],
          initialSeq: boundary.length,
          revision: 1,
          startedAt: t,
        });
        child.queue = { items: [], autoDrain: true };
        const ack = {
          commandId: makeCommandId(),
          status: 'accepted',
          revisionAtDecision: oldRev,
          result: { type: 'forkAssistant', sessionId: newSessionId },
        };
        defer(() =>
          safeEmit('sessions.changed', {
            workspacePath: child.workspacePath,
            ...(typeof params.workspaceIdentity === 'string' && params.workspaceIdentity
              ? { workspaceIdentity: params.workspaceIdentity }
              : {}),
            sessionId: newSessionId,
            reason: 'task_created',
            session: computeSessionSummary(child),
            at: now(),
          }),
        );
        return { ok: true, ack, sessionId: newSessionId };
      }
      case 'session.rewindFiles': {
        const session = requireSessionWithWorkspace(params);
        if (!Number.isInteger(params.rowId)) {
          invalidParams([issue('rowId', 'must be an integer')]);
        }
        requireString(params, 'entityId');
        requireNumberParam(params, 'baseRevision');
        requireString(params, 'baseLogEpoch');
        const oldRev = session.revision;
        const targetRow = findRow(session, params.rowId);
        let applied = false;
        if (targetRow) {
          const updated = clone(targetRow);
          if (updated.kind === 'turnHeader') {
            updated.fileChanges = {
              ...(updated.fileChanges && typeof updated.fileChanges === 'object'
                ? updated.fileChanges
                : {}),
              state: 'reverted',
            };
          } else {
            updated.actions = { ...(updated.actions ?? {}), canRewindFiles: false };
          }
          applied = true;
          pushDeltas(session, [
            { op: 'row.upserted', row: updated },
            { op: 'state.updated', patch: { revision: oldRev + 1 } },
          ]);
          session.updatedAt = now();
        }
        const ack = {
          commandId: makeCommandId(),
          status: 'accepted',
          revisionAtDecision: oldRev,
          result: {
            type: 'applyFileRewind',
            applied,
            preview: { canApply: true, safeFiles: [], unsafeFiles: [], ignoredFiles: [] },
            response: applied ? 'Reverted workspace files for turn' : 'No matching turn row',
          },
        };
        return { ok: true, ack };
      }
      case 'queue.delete': {
        const session = requireSessionWithWorkspace(params);
        const queueItemId = requireString(params, 'queueItemId');
        requireNumberParam(params, 'baseRevision');
        const oldRev = session.revision;
        const items = session.queue?.items ?? [];
        const idx = items.findIndex(
          (item) => item.queueItemId === queueItemId || item.id === queueItemId,
        );
        let status = 'accepted';
        let reasonCode;
        if (idx === -1) {
          status = 'noop';
          reasonCode = 'queue.itemMissing';
        } else if (items[idx].editLock && items[idx].editLock.editorId) {
          status = 'rejected';
          reasonCode = 'guard.queueItemEditLocked';
        } else {
          items.splice(idx, 1);
          items.forEach((item, index) => {
            if (item.order && typeof item.order === 'object') item.order.queuePosition = index;
          });
          if (!session.queue || typeof session.queue !== 'object') session.queue = { items, autoDrain: true };
          else session.queue.items = items;
          pushDeltas(session, [
            {
              op: 'state.updated',
              patch: { revision: oldRev + 1, queue: clone(session.queue) },
            },
          ]);
          session.updatedAt = now();
        }
        const ack = {
          commandId: makeCommandId(),
          status,
          ...(reasonCode ? { reasonCode } : {}),
          revisionAtDecision: oldRev,
        };
        return { ok: true, ack };
      }
      case 'queue.sendNow': {
        const session = requireSessionWithWorkspace(params);
        const queueItemId = requireString(params, 'queueItemId');
        requireNumberParam(params, 'baseRevision');
        const oldRev = session.revision;
        const items = session.queue?.items ?? [];
        const idx = items.findIndex(
          (item) => item.queueItemId === queueItemId || item.id === queueItemId,
        );
        let status = 'accepted';
        let reasonCode;
        let result;
        if (idx === -1) {
          status = 'noop';
          reasonCode = 'queue.itemMissing';
        } else if (items[idx].editLock && items[idx].editLock.editorId) {
          status = 'rejected';
          reasonCode = 'guard.queueItemEditLocked';
        } else {
          const [item] = items.splice(idx, 1);
          items.forEach((entry, index) => {
            if (entry.order && typeof entry.order === 'object') entry.order.queuePosition = index;
          });
          if (!session.queue || typeof session.queue !== 'object') session.queue = { items, autoDrain: true };
          else session.queue.items = items;
          inputCounter += 1;
          result = {
            type: 'inputAccepted',
            delivery: 'startNow',
            inputId: `inp_demo_${inputCounter}`,
            messageId: `msg_demo_${inputCounter}`,
            queueItemId: item.queueItemId ?? queueItemId,
          };
          pushDeltas(session, [
            {
              op: 'state.updated',
              patch: { revision: oldRev + 1, queue: clone(session.queue) },
            },
          ]);
          session.updatedAt = now();
        }
        const ack = {
          commandId: makeCommandId(),
          status,
          ...(reasonCode ? { reasonCode } : {}),
          revisionAtDecision: oldRev,
          ...(result ? { result } : {}),
        };
        return { ok: true, ack };
      }
      case 'queue.edit': {
        const session = requireSessionWithWorkspace(params);
        const queueItemId = requireString(params, 'queueItemId');
        if (typeof params.newText !== 'string') {
          invalidParams([issue('newText', 'must be a string')]);
        }
        let editorId;
        if (params.editorId !== undefined) {
          if (typeof params.editorId !== 'string' || params.editorId.length === 0) {
            invalidParams([issue('editorId', 'must be a non-empty string')]);
          }
          editorId = params.editorId;
        }
        const oldRev = session.revision;
        const items = session.queue?.items ?? [];
        const item = items.find(
          (entry) => entry.queueItemId === queueItemId || entry.id === queueItemId,
        );
        let status = 'accepted';
        let reasonCode;
        if (!item) {
          status = 'noop';
          reasonCode = 'queue.itemMissing';
        } else if (item.editLock && editorId && item.editLock.editorId !== editorId) {
          status = 'rejected';
          reasonCode = 'guard.queueEditLockLost';
        } else if (item.editLock && !editorId) {
          status = 'rejected';
          reasonCode = 'guard.queueItemEditLocked';
        } else {
          item.text = params.newText;
          delete item.editLock;
          pushDeltas(session, [
            {
              op: 'state.updated',
              patch: { revision: oldRev + 1, queue: clone(session.queue) },
            },
          ]);
          session.updatedAt = now();
        }
        const ack = {
          commandId: makeCommandId(),
          status,
          ...(reasonCode ? { reasonCode } : {}),
          revisionAtDecision: oldRev,
        };
        return { ok: true, ack };
      }
      case 'queue.setAutoDrain': {
        const session = requireSessionWithWorkspace(params);
        if (typeof params.autoDrain !== 'boolean') {
          invalidParams([issue('autoDrain', 'must be a boolean')]);
        }
        requireNumberParam(params, 'baseRevision');
        const oldRev = session.revision;
        const queue = isPlainObject(session.queue)
          ? { ...session.queue, autoDrain: params.autoDrain }
          : { items: [], autoDrain: params.autoDrain };
        if (params.autoDrain) delete queue.pauseReason;
        else queue.pauseReason = 'manual';
        session.queue = queue;
        pushDeltas(session, [
          { op: 'state.updated', patch: { revision: oldRev + 1, queue: clone(session.queue) } },
        ]);
        session.updatedAt = now();
        const ack = {
          commandId: makeCommandId(),
          status: 'accepted',
          revisionAtDecision: oldRev,
        };
        return { ok: true, ack };
      }
      case 'queue.setFollowupMode': {
        const session = requireSessionWithWorkspace(params);
        if (!['queue', 'guide'].includes(params.mode)) {
          invalidParams([issue('mode', 'must be queue|guide')]);
        }
        requireNumberParam(params, 'baseRevision');
        const oldRev = session.revision;
        session.followupMode = params.mode;
        const config = {
          modelSelection: clone(session.modelSelection),
          provider: session.provider,
          model: session.model,
          thought: session.thought,
          thoughtLevels: clone(session.thoughtLevels),
          followupMode: session.followupMode,
          mode: session.mode,
          planEnabled: Boolean(session.planEnabled),
        };
        pushDeltas(session, [
          { op: 'state.updated', patch: { revision: oldRev + 1, config } },
        ]);
        session.updatedAt = now();
        const ack = {
          commandId: makeCommandId(),
          status: 'accepted',
          revisionAtDecision: oldRev,
        };
        return { ok: true, ack };
      }
      case 'files.search': {
        return filesSearchDemo(params);
      }
      case 'commands.list': {
        return commandsListDemo(params);
      }
      case 'browserExt.describe': {
        return browserExtDescribeDemo();
      }
      case 'browserExt.execute': {
        return browserExtExecuteDemo(params);
      }
      case 'git.push': {
        return gitPushDemo(params);
      }
      case 'git.pull': {
        return gitPullDemo(params);
      }
      case 'git.fetch': {
        return gitFetchDemo(params);
      }
      case 'git.createBranch': {
        return gitCreateBranchDemo(params);
      }
      case 'git.deleteBranch': {
        return gitDeleteBranchDemo(params);
      }
      case 'git.stash': {
        return gitStashDemo(params);
      }
      case 'git.stashPop': {
        return gitStashPopDemo(params);
      }
      case 'git.log': {
        return gitLogDemo(params);
      }
      case 'files.write': {
        return filesWriteDemo(params);
      }
      case 'files.createDir': {
        return filesCreateDirDemo(params);
      }
      case 'files.rename': {
        return filesRenameDemo(params);
      }
      case 'files.delete': {
        return filesDeleteDemo(params);
      }
      case 'files.searchText': {
        return filesSearchTextDemo(params);
      }
      default: {
        return await handleM3DemoRequest(method, params, {
          emit: safeEmit,
          createSession: async ({ sessionId, workspacePath, title, firstMessage } = {}) => {
            const matchedProject =
              typeof workspacePath === 'string' && workspacePath.length > 0
                ? [...projects.values()].find(
                    (proj) =>
                      !proj.deleted &&
                      (normalizePath(proj.primaryRoot ?? '') === normalizePath(workspacePath) ||
                        proj.roots.some((r) => normalizePath(r.rootPath) === normalizePath(workspacePath))),
                  )
                : null;
            const res = await handle('sessions.create', {
              ...(sessionId ? { sessionId } : {}),
              ...(matchedProject ? { projectId: matchedProject.id } : workspacePath ? { workspacePath } : {}),
              ...(typeof firstMessage === 'string' && firstMessage.length > 0 ? { firstMessage } : {}),
            });
            const createdId = res?.session?.sessionId ?? sessionId;
            const rec = createdId ? sessions.get(createdId) : null;
            if (rec && typeof title === 'string' && title.length > 0) {
              rec.title = title;
              const updated = computeSessionSummary(rec);
              defer(() => {
                safeEmit('sessions.changed', {
                  workspacePath: rec.workspacePath,
                  sessionId: rec.sessionId,
                  reason: 'updated',
                  session: updated,
                  at: now(),
                });
              });
            }
            return res;
          },
        });
      }
    }
  }

  async function close() {
    if (closed) return;
    closed = true;
    for (const session of sessions.values()) {
      clearSessionTimer(session);
      clearAllAutoApproveTimers(session);
      if (session.replay) {
        session.replay.active = false;
        session.replay.waitingPermission = false;
      }
    }
  }

  return { init, handle, close };
}
