import crypto from 'node:crypto';
import { BridgeError, isPlainObject } from './ndjson.mjs';

const M3_BASE_AT = 1797657600000;
const DEFAULT_WORKSPACE = '/workspace/zcode-rune';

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

function requireString(params, key, { nonEmpty = true } = {}) {
  const value = params[key];
  if (typeof value !== 'string' || (nonEmpty && value.trim().length === 0)) {
    invalidParams([issue(key, `must be a${nonEmpty ? ' non-empty' : ''} string`)]);
  }
  return value;
}

function optionalString(params, key, { nonEmpty = false } = {}) {
  const value = params[key];
  if (value === undefined || value === null) return undefined;
  if (typeof value !== 'string' || (nonEmpty && value.length === 0)) {
    invalidParams([issue(key, 'must be a string')]);
  }
  return value;
}

function requireBoolean(params, key) {
  if (typeof params[key] !== 'boolean') {
    invalidParams([issue(key, 'must be a boolean')]);
  }
  return params[key];
}

function optionalBoolean(params, key) {
  const value = params[key];
  if (value === undefined || value === null) return undefined;
  if (typeof value !== 'boolean') invalidParams([issue(key, 'must be a boolean')]);
  return value;
}

function isMaskedSecret(value) {
  return (
    typeof value === 'string' &&
    (value.trim() === '' || [...value.trim()].every((ch) => ch === '•' || ch === '*'))
  );
}

const BUILTIN_COMMAND_NAMES = new Set(['help', 'clear', 'compact', 'review', 'goal', 'workflow', 'init']);

function validateCommandName(raw) {
  if (typeof raw !== 'string') invalidParams([issue('name', 'must be a string')]);
  const name = raw.startsWith('/') ? raw.slice(1) : raw;
  if (name.length < 1 || name.length > 64) {
    invalidParams([issue('name', 'must be 1..64 characters')]);
  }
  for (const ch of name) {
    const code = ch.codePointAt(0) ?? 0;
    const allowed =
      (code >= 48 && code <= 57) ||
      (code >= 65 && code <= 90) ||
      (code >= 97 && code <= 122) ||
      ch === '-' ||
      ch === '_';
    if (!allowed) {
      invalidParams([issue('name', 'must contain only ASCII letters, digits, - or _')]);
    }
  }
  return name;
}

function rejectBuiltinCommand(name) {
  if (BUILTIN_COMMAND_NAMES.has(name)) {
    throw new BridgeError('bridge.invalid_params', 'Built-in command cannot be modified', {
      issues: [issue('name', 'Built-in command cannot be modified')],
    });
  }
}

function validatePluginId(raw) {
  if (typeof raw !== 'string') invalidParams([issue('pluginId', 'must be a string')]);
  const id = raw.trim();
  if (id.length === 0) invalidParams([issue('pluginId', 'must be a non-empty string')]);
  if (id.includes('/') || id.includes('\\') || id.includes('..') || id === '.') {
    invalidParams([issue('pluginId', 'must not contain path traversal')]);
  }
  for (const ch of id) {
    const code = ch.codePointAt(0) ?? 0;
    if (code <= 0x20 || code === 0x7f || ch.trim().length === 0) {
      invalidParams([issue('pluginId', 'must not contain whitespace or control characters')]);
    }
  }
  return id;
}

const HOOK_EVENTS = [
  'SessionStart',
  'UserPromptSubmit',
  'PreToolUse',
  'PermissionRequest',
  'PostToolUse',
  'PostToolUseFailure',
  'Stop',
];
const HOOK_EVENT_SET = new Set(HOOK_EVENTS);

function requireWorkspacePath(params, { required = true, fallback = DEFAULT_WORKSPACE } = {}) {
  if (params.workspacePath === undefined || params.workspacePath === null) {
    if (required) invalidParams([issue('workspacePath', 'must be a non-empty string')]);
    return fallback;
  }
  const value = requireString(params, 'workspacePath');
  if (!value.startsWith('/')) invalidParams([issue('workspacePath', 'must be an absolute path')]);
  return value;
}

function optionalWorkspaceIdentity(params) {
  if (
    params.workspaceIdentity !== undefined &&
    params.workspaceIdentity !== null &&
    typeof params.workspaceIdentity !== 'string'
  ) {
    invalidParams([issue('workspaceIdentity', 'must be a string')]);
  }
}

let providerSeq = 0;
let subagentSeq = 0;
let mcpSeq = 0;
let botSeq = 0;
let feishuRegSeq = 0;
let weixinRegSeq = 0;
let weixinProviderBotSeq = 0;
let automationSeq = 0;
let workflowRunSeq = 0;
let shareSeq = 0;
let commandSeq = 0;
let workflowSeq = 0;
let pluginSourceSeq = 0;
let shareImportSeq = 0;
let offPeakSeq = 0;

const DEFAULT_IGNORE = [
  'node_modules/',
  'target/',
  'dist/',
  '.git/',
  '*.log',
  '*.lock',
  '',
].join('\n');

function providerModel(id, name, opts = {}) {
  const contextWindow = typeof opts.contextWindow === 'number' ? opts.contextWindow : 128000;
  const maxOutputTokens =
    typeof opts.maxOutputTokens === 'number' ? opts.maxOutputTokens : 16384;
  const reasoning = opts.reasoning !== false;
  const vision = Boolean(opts.vision);
  const tools = opts.tools !== false;
  const inputModalities = Array.isArray(opts.inputModalities)
    ? [...opts.inputModalities]
    : vision
      ? ['text', 'image']
      : ['text'];
  const reasoningLevels = Array.isArray(opts.reasoningLevels)
    ? [...opts.reasoningLevels]
    : reasoning
      ? ['low', 'medium', 'high']
      : [];
  return {
    id,
    name: name ?? id,
    contextWindow,
    maxOutputTokens,
    vision,
    reasoning,
    tools,
    inputModalities,
    reasoningLevels,
    isCustom: Boolean(opts.isCustom),
  };
}

function pluginComponent(name, description) {
  return {
    name,
    ...(typeof description === 'string' && description.length > 0 ? { description } : {}),
  };
}

function pluginEntry(id, name, opts = {}) {
  const marketplaceId = opts.marketplaceId ?? 'zcode-plugins-official';
  const categories = Array.isArray(opts.categories)
    ? [...opts.categories]
    : typeof opts.category === 'string'
      ? [opts.category]
      : ['other'];
  const source =
    opts.source ??
    (marketplaceId === 'zcode-plugins-official'
      ? opts.publisherType === 'community'
        ? 'community'
        : 'official'
      : 'personal');
  const rawComponents = opts.components && typeof opts.components === 'object' ? opts.components : {};
  const components = {
    commands: clone(Array.isArray(rawComponents.commands) ? rawComponents.commands : []),
    skills: clone(Array.isArray(rawComponents.skills) ? rawComponents.skills : []),
    mcp: clone(Array.isArray(rawComponents.mcp) ? rawComponents.mcp : []),
    hooks: clone(Array.isArray(rawComponents.hooks) ? rawComponents.hooks : []),
    agents: clone(Array.isArray(rawComponents.agents) ? rawComponents.agents : []),
  };
  return {
    id,
    name,
    displayName: opts.displayName ?? name,
    version: opts.version ?? '1.0.0',
    description: opts.description ?? name,
    category: opts.category ?? categories[0] ?? 'other',
    categories,
    source,
    marketplaceId,
    ...(opts.publisherType ? { publisherType: opts.publisherType } : {}),
    installed: Boolean(opts.installed),
    updateAvailable: Boolean(opts.updateAvailable),
    builtIn: Boolean(opts.builtIn),
    trusted: opts.trusted !== false,
    isUiApp: Boolean(opts.isUiApp),
    featured: Boolean(opts.featured),
    ...(typeof opts.iconUrl === 'string' ? { iconUrl: opts.iconUrl } : {}),
    ...(typeof opts.heroUrl === 'string' ? { heroUrl: opts.heroUrl } : {}),
    examplePrompts: Array.isArray(opts.examplePrompts) ? [...opts.examplePrompts] : [],
    components,
    componentCounts: {
      commands: components.commands.length,
      skills: components.skills.length,
      mcp: components.mcp.length,
      hooks: components.hooks.length,
      agents: components.agents.length,
    },
    permissions: Array.isArray(opts.permissions) ? [...opts.permissions] : [],
    restorable: Boolean(opts.restorable),
    orphaned: Boolean(opts.orphaned),
    ...(typeof opts.rootPath === 'string' ? { rootPath: opts.rootPath } : {}),
    userConfig: clone(opts.userConfig ?? {}),
    userConfigSchema: clone(opts.userConfigSchema ?? {}),
    diagnostics: Array.isArray(opts.diagnostics) ? [...opts.diagnostics] : [],
    author: opts.author ?? 'ZCode Labs',
    lastUpdated: opts.lastUpdated ?? '2026-12-19T08:00:00.000Z',
  };
}

function pluginFind(pluginId) {
  return (
    state.installedPlugins.find((item) => item.id === pluginId) ??
    state.pluginCatalog.find((item) => item.id === pluginId) ??
    null
  );
}

function isAllowedMarketplaceHttpUrl(value) {
  if (typeof value !== 'string') return false;
  const trimmed = value.trim();
  if (trimmed.length === 0) return false;
  const lower = trimmed.toLowerCase();
  if (!lower.startsWith('http://') && !lower.startsWith('https://')) return false;
  if (trimmed.includes('..')) return false;
  for (const ch of trimmed) {
    const code = ch.codePointAt(0) ?? 0;
    if (code <= 0x20 || code === 0x7f) return false;
  }
  const rest = trimmed.slice(lower.startsWith('https://') ? 8 : 7);
  if (rest.length === 0 || rest.startsWith('/')) return false;
  let host = rest;
  const slash = host.indexOf('/');
  if (slash >= 0) host = host.slice(0, slash);
  return host.length > 0;
}

const SENSITIVE_PLUGIN_CONFIG_PARTS = ['key', 'secret', 'token', 'auth', 'password', 'cookie'];

function isSensitivePluginConfigKey(key, schema) {
  const lower = String(key).toLowerCase();
  for (const part of SENSITIVE_PLUGIN_CONFIG_PARTS) {
    if (lower.includes(part)) return true;
  }
  if (isPlainObject(schema) && isPlainObject(schema[key]) && schema[key].sensitive === true) {
    return true;
  }
  return false;
}

function sanitizePluginUserConfigValues(entry) {
  const raw = isPlainObject(entry?.userConfig) ? entry.userConfig : {};
  const schema = isPlainObject(entry?.userConfigSchema) ? entry.userConfigSchema : {};
  const out = {};
  for (const [key, value] of Object.entries(raw)) {
    if (isSensitivePluginConfigKey(key, schema)) continue;
    out[key] = clone(value);
  }
  return out;
}

function pluginComponentsFor(entry) {
  if (isPlainObject(entry?.components)) return clone(entry.components);
  return { commands: [], skills: [], mcp: [], hooks: [], agents: [] };
}

function pluginCatalogEntry(entry) {
  if (!entry) return null;
  const out = {
    ...clone(entry),
    components: pluginComponentsFor(entry),
  };
  out.userConfig = sanitizePluginUserConfigValues(entry);
  return out;
}

const state = {
  dataBaseDir: '/workspace/.zcode',
  instructions: {
    content: [
      '# AGENTS.md',
      '',
      '- Keep diffs minimal and explain the root cause before fixing.',
      '- Prefer public package entry points in cross-package imports.',
      '- Never write secrets into logs, fixtures, or memory files.',
      '- Verify behavior with real runtime evidence before reporting complete.',
      '',
    ].join('\n'),
    maxBytes: 32768,
    path: '/workspace/.zcode/AGENTS.md',
  },
  ignores: new Map([[DEFAULT_WORKSPACE, DEFAULT_IGNORE]]),
  cua: {
    available: true,
    supported: true,
    accessibility: 'granted',
    screenRecording: 'granted',
    raw: {
      platform: 'linux',
      helper: 'zcode-cua-helper',
      version: '0.4.2',
      permissionModel: 'wayland-portal',
      restarts: 1,
    },
  },
  providerDomain: 'bigmodel',
  providerFamilySelections: {
    bigmodel: { kind: 'individual-coding-plan' },
    zai: { kind: 'individual-coding-plan' },
  },
  providerAccountSettings: {
    providerFamilyDomain: 'bigmodel',
    providerFamilyDomainUpdatedAt: M3_BASE_AT - 60000,
    providerFamilyDomainMigrated: true,
    providerFamilyConnectionSelections: {
      bigmodel: { kind: 'individual-coding-plan' },
      zai: { kind: 'individual-coding-plan' },
    },
  },
  providerFamilies: [
    {
      id: 'bigmodel',
      label: 'BigModel',
      domain: 'bigmodel',
      connectionMode: 'coding-plan',
      connected: true,
      accountLabel: 'demo@bigmodel.cn',
      status: 'ready',
      plans: [
        {
          id: 'bigmodel-individual-coding-plan',
          kind: 'coding',
          name: 'BigModel Coding Plan',
          priceText: '¥20/月',
          desc: 'GLM-4.7 等模型，个人编程套餐额度',
          active: true,
          upgradeUrl: 'https://bigmodel.cn/coding-plan/personal/overview',
        },
        {
          id: 'bigmodel-start-plan',
          kind: 'start',
          name: 'Start Plan',
          priceText: '免费体验',
          desc: '新用户专享体验套餐',
          active: false,
          upgradeUrl: 'https://bigmodel.cn/coding-plan/start',
        },
        {
          id: 'bigmodel-team-plan',
          kind: 'team',
          name: 'BigModel Team Plan',
          priceText: '¥120/人/月',
          desc: '团队协作套餐',
          active: false,
          upgradeUrl: 'https://bigmodel.cn/coding-plan/team',
        },
      ],
    },
    {
      id: 'zai',
      label: 'Z.AI',
      domain: 'zai',
      connectionMode: 'coding-plan',
      connected: true,
      accountLabel: 'demo@z.ai',
      status: 'ready',
      plans: [
        {
          id: 'zai-individual-coding-plan',
          kind: 'coding',
          name: 'Z.AI Coding Plan',
          priceText: '$10/月',
          desc: 'Z.AI 个人编程套餐额度',
          active: false,
          upgradeUrl: 'https://z.ai/pricing',
        },
        {
          id: 'zai-start-plan',
          kind: 'start',
          name: 'Start Plan',
          priceText: 'Free',
          desc: '新用户专享体验套餐',
          active: false,
          upgradeUrl: 'https://z.ai/pricing',
        },
        {
          id: 'zai-enterprise-plan',
          kind: 'enterprise',
          name: 'Z.AI Enterprise',
          priceText: 'Custom',
          desc: '企业定制套餐',
          active: false,
          upgradeUrl: 'https://z.ai/pricing',
        },
      ],
    },
  ],
  providers: [
    {
      id: 'zai',
      label: 'Z.AI',
      kind: 'preset',
      templateId: 'zai-api',
      familyId: 'zai',
      apiFormat: 'anthropic-messages',
      baseUrl: 'https://api.z.ai/api/anthropic',
      enabled: true,
      apiKey: 'zai-demo-secret-not-for-output',
      headers: {},
      models: [
        providerModel('glm-4.7', 'GLM-4.7', {
          contextWindow: 200000,
          maxOutputTokens: 65536,
          vision: false,
          reasoning: true,
          tools: true,
          inputModalities: ['text'],
          reasoningLevels: ['low', 'medium', 'high', 'max'],
          isCustom: false,
        }),
        providerModel('glm-4.7-flash', 'GLM-4.7 Flash', {
          contextWindow: 128000,
          maxOutputTokens: 32768,
          vision: false,
          reasoning: true,
          tools: true,
          inputModalities: ['text'],
          reasoningLevels: ['low', 'medium', 'high'],
          isCustom: false,
        }),
      ],
      connected: true,
      status: 'ready',
    },
    {
      id: 'acme-gateway',
      label: 'Acme Gateway (BYOK)',
      kind: 'custom',
      apiFormat: 'openai-chat-completions',
      baseUrl: 'https://gateway.acme.test/v1',
      enabled: true,
      apiKey: 'acme-demo-secret-not-for-output',
      headers: {
        'X-Acme-Tenant': 'acme_header_secret_not_for_output',
        'X-Acme-Workspace': 'acme-workspace-demo',
      },
      models: [
        providerModel('acme-chat', 'Acme Chat', {
          contextWindow: 128000,
          maxOutputTokens: 16384,
          vision: false,
          reasoning: false,
          tools: true,
          inputModalities: ['text'],
          reasoningLevels: [],
          isCustom: true,
        }),
        providerModel('acme-reasoner', 'Acme Reasoner', {
          contextWindow: 200000,
          maxOutputTokens: 32768,
          vision: false,
          reasoning: true,
          tools: true,
          inputModalities: ['text'],
          reasoningLevels: ['low', 'medium', 'high'],
          isCustom: true,
        }),
        providerModel('acme-vision', 'Acme Vision', {
          contextWindow: 128000,
          maxOutputTokens: 16384,
          vision: true,
          reasoning: true,
          tools: true,
          inputModalities: ['text', 'image'],
          reasoningLevels: ['low', 'medium', 'high'],
          isCustom: true,
        }),
      ],
      connected: true,
      status: 'ready',
    },
    {
      id: 'local-vllm',
      label: 'Local vLLM (BYOK)',
      kind: 'custom',
      apiFormat: 'anthropic-messages',
      baseUrl: 'https://llm.acme.test/anthropic',
      enabled: true,
      apiKey: 'local-vllm-demo-secret-not-for-output',
      headers: {
        Authorization: 'Bearer local_header_secret_not_for_output',
        'X-Inference-Route': 'demo-route',
      },
      models: [
        providerModel('local-coder', 'Local Coder 32B', {
          contextWindow: 65536,
          maxOutputTokens: 8192,
          vision: false,
          reasoning: true,
          tools: true,
          inputModalities: ['text'],
          reasoningLevels: ['low', 'medium', 'high'],
          isCustom: true,
        }),
        providerModel('local-vision', 'Local Vision 14B', {
          contextWindow: 32768,
          maxOutputTokens: 4096,
          vision: true,
          reasoning: false,
          tools: false,
          inputModalities: ['text', 'image'],
          reasoningLevels: [],
          isCustom: true,
        }),
      ],
      connected: true,
      status: 'ready',
    },
  ],
  codingPlan: {
    active: true,
    planName: 'Coding Plan Pro',
    status: 'active',
    upgradeUrl: 'https://zcode.ai/pricing',
    creditsRemainingPct: 62,
    packageCount: 2,
  },
  codingPlanCredits: {
    remainingPercent: 62,
    packageCount: 2,
    nearestExpireTime: '2027-01-15T00:00:00.000Z',
    purchasable: true,
    hasProducts: true,
  },
  codingPlanReset: {
    opportunities: [
      {
        id: 'reset_opp_five_hour_1',
        resetType: 'FIVE_HOUR',
        expiresAt: Date.now() + 45 * 60 * 1000,
      },
    ],
    cooldownUntil: 0,
    unreadCount: 0,
    history: [
      {
        id: 'reset_hist_week_1',
        resetType: 'WEEK',
        usedAt: Date.now() - 7 * 86400000,
        providerId: 'bigmodel',
      },
    ],
    nextId: 2,
  },
  userMemory: [
    '# User Memory',
    '',
    '- Prefers concise Chinese explanations with concrete examples.',
    '- Works in Rust, TypeScript, and Python on Linux.',
    '- Values reproducible evidence over speculation.',
    '',
  ].join('\n'),
  memoryDirectory: '/workspace/.zcode/memory',
  projectMemories: new Map(),
  subagents: [
    {
      id: 'explorer',
      name: 'Explorer',
      description: 'Read-only codebase search and architecture mapping',
      source: 'builtin',
      enabled: true,
      model: 'glm-4.7-flash',
      modelSelection: {
        providerId: 'zai',
        modelId: 'glm-4.7-flash',
        options: { reasoningLevel: 'medium' },
      },
      inheritParentModel: false,
      thoughtLevel: 'medium',
      color: 'blue',
      tools: ['Read', 'Grep', 'Glob'],
      permissionMode: 'readOnly',
      instructions: 'Search broadly, report file paths with line numbers, and never modify files.',
    },
    {
      id: 'code-reviewer',
      name: 'Code Reviewer',
      description: 'Reviews diffs for correctness, regressions, and missing tests',
      source: 'user',
      enabled: true,
      model: 'glm-4.7',
      modelSelection: {
        providerId: 'zai',
        modelId: 'glm-4.7',
        options: { reasoningLevel: 'high' },
      },
      inheritParentModel: false,
      thoughtLevel: 'high',
      color: 'purple',
      tools: ['Read', 'Grep', 'Glob', 'Bash'],
      permissionMode: 'ask',
      instructions: 'Focus on concrete bugs and regressions. Keep findings concise and actionable.',
    },
  ],
  installedPlugins: [
    {
      id: 'zcode-git-tools',
      name: 'Git Tools',
      displayName: 'Git Tools',
      version: '1.2.0',
      description: 'Streamlined branch, stash, and worktree actions for Rune',
      scope: 'user',
      enabled: true,
      updateAvailable: true,
      builtIn: false,
      trusted: true,
      isUiApp: false,
      featured: false,
      category: 'developer-tools',
      categories: ['developer-tools', 'productivity'],
      marketplaceId: 'zcode-plugins-official',
      source: 'official',
      iconUrl: 'https://plugins.zcode.ai/icons/git-tools.svg',
      examplePrompts: ['查看当前仓库状态并建议下一步', '整理未提交改动并生成提交信息'],
      components: {
        commands: [{ name: 'git:status', description: 'Show concise working tree status' }],
        skills: [],
        mcp: [],
        hooks: [],
        agents: [],
      },
      permissions: ['sessions.read', 'sessions.write', 'notifications'],
      restorable: false,
      orphaned: false,
      rootPath: '/workspace/.zcode/plugins/zcode-git-tools',
      userConfig: { defaultRemote: 'origin' },
      userConfigSchema: {
        defaultRemote: {
          type: 'string',
          label: 'Default remote',
          default: 'origin',
        },
      },
      diagnostics: [],
      lastUpdated: '2026-12-19T08:00:00.000Z',
      author: 'ZCode Labs',
    },
  ],
  pluginCatalog: [
    pluginEntry('zcode-git-tools', 'Git Tools', {
      version: '1.3.0',
      description: 'Streamlined branch, stash, and worktree actions for Rune',
      category: 'developer-tools',
      categories: ['developer-tools', 'productivity'],
      installed: true,
      featured: false,
      iconUrl: 'https://plugins.zcode.ai/icons/git-tools.svg',
      heroUrl: 'https://plugins.zcode.ai/hero/git-tools.png',
      examplePrompts: ['查看当前仓库状态并建议下一步', '整理未提交改动并生成提交信息'],
      components: {
        commands: [{ name: 'git:status', description: 'Show concise working tree status' }],
        skills: [{ name: 'git-commit', description: 'Draft conventional commit messages' }],
        mcp: [],
        hooks: [],
        agents: [],
      },
      permissions: ['sessions.read', 'sessions.write', 'notifications'],
      rootPath: '/workspace/.zcode/plugins/zcode-git-tools',
      author: 'ZCode Labs',
    }),
    pluginEntry('zcode-docs', 'ZCode Docs', {
      version: '0.9.4',
      description: 'Look up ZCode protocol and slash command documentation',
      category: 'productivity',
      categories: ['productivity', 'utilities'],
      featured: false,
      iconUrl: 'https://plugins.zcode.ai/icons/docs.svg',
      heroUrl: 'https://plugins.zcode.ai/hero/docs.png',
      examplePrompts: ['ZCode 的 bridge 协议是什么？', '如何配置 MCP 服务器？'],
      components: {
        commands: [{ name: 'docs:search', description: 'Search ZCode documentation' }],
        skills: [{ name: 'zcode-docs', description: 'Look up ZCode protocol and slash commands' }],
        mcp: [],
        hooks: [],
        agents: [],
      },
      permissions: ['sessions.read'],
      author: 'ZCode Labs',
    }),
    pluginEntry('pdf@zcode-plugins-official', 'PDF', {
      version: '1.4.0',
      description: '在侧边面板打开、批注并提取 PDF 文档内容。',
      category: 'productivity',
      categories: ['productivity', 'utilities'],
      isUiApp: true,
      featured: true,
      iconUrl: 'https://plugins.zcode.ai/icons/pdf.svg',
      heroUrl: 'https://plugins.zcode.ai/hero/pdf.png',
      examplePrompts: ['提取这份 PDF 的要点', '把 PDF 第 3 页转成可搜索的摘要'],
      components: {
        commands: [{ name: 'pdf:open', description: 'Open a PDF in the side panel' }],
        skills: [{ name: 'pdf-extract', description: 'Extract structured text and tables from PDF files' }],
        mcp: [{ name: 'pdf-tools', description: 'PDF document MCP tools' }],
        hooks: [],
        agents: [{ name: 'pdf-reader', description: 'Summarize long documents' }],
      },
      permissions: ['sessions.read', 'files.write', 'notifications'],
      author: 'ZCode Labs',
    }),
    pluginEntry('presentations@zcode-plugins-official', '演示文档', {
      version: '1.3.2',
      description: '生成、编辑并预览演示文稿和幻灯片。',
      category: 'productivity',
      categories: ['productivity', 'template'],
      isUiApp: true,
      featured: true,
      iconUrl: 'https://plugins.zcode.ai/icons/presentations.svg',
      heroUrl: 'https://plugins.zcode.ai/hero/presentations.png',
      examplePrompts: ['把这份大纲做成演示文档', '为季度总结生成 6 页幻灯片'],
      components: {
        commands: [{ name: 'slides:generate', description: 'Generate a presentation from an outline' }],
        skills: [{ name: 'presentation-design', description: 'Design clear slide decks' }],
        mcp: [],
        hooks: [],
        agents: [{ name: 'slide-writer', description: 'Draft slide content' }],
      },
      permissions: ['sessions.read', 'files.write', 'notifications'],
      author: 'ZCode Labs',
    }),
    pluginEntry('spreadsheets@zcode-plugins-official', '电子表格', {
      version: '1.2.5',
      description: '打开、分析并编辑电子表格数据。',
      category: 'productivity',
      categories: ['productivity', 'finance'],
      isUiApp: true,
      featured: true,
      iconUrl: 'https://plugins.zcode.ai/icons/spreadsheets.svg',
      heroUrl: 'https://plugins.zcode.ai/hero/spreadsheets.png',
      examplePrompts: ['分析这份销售表格的月度趋势', '生成费用汇总表'],
      components: {
        commands: [{ name: 'sheet:analyze', description: 'Analyze a spreadsheet range' }],
        skills: [{ name: 'spreadsheet-analysis', description: 'Summarize tabular data and trends' }],
        mcp: [{ name: 'spreadsheet-tools', description: 'Read and write spreadsheet files' }],
        hooks: [],
        agents: [],
      },
      permissions: ['sessions.read', 'files.write'],
      author: 'ZCode Labs',
    }),
    pluginEntry('documents@zcode-plugins-official', 'Word文档', {
      version: '1.1.8',
      description: '预览和编辑 Word 文档并保留格式。',
      category: 'productivity',
      categories: ['productivity', 'template'],
      isUiApp: true,
      featured: true,
      iconUrl: 'https://plugins.zcode.ai/icons/documents.svg',
      heroUrl: 'https://plugins.zcode.ai/hero/documents.png',
      examplePrompts: ['把会议纪要整理成 Word 文档', '检查这份文档的标题层级'],
      components: {
        commands: [{ name: 'docx:open', description: 'Open a Word document in the side panel' }],
        skills: [{ name: 'document-writing', description: 'Draft structured Word documents' }],
        mcp: [],
        hooks: [],
        agents: [{ name: 'document-editor', description: 'Edit document sections' }],
      },
      permissions: ['sessions.read', 'files.write'],
      author: 'ZCode Labs',
    }),
    pluginEntry('zcode-sites@zcode-plugins-official', 'ZCode Sites', {
      version: '0.8.0',
      description: '用对话生成并预览可部署的静态站点。',
      category: 'developer-tools',
      categories: ['developer-tools', 'productivity'],
      isUiApp: true,
      featured: true,
      iconUrl: 'https://plugins.zcode.ai/icons/zcode-sites.svg',
      heroUrl: 'https://plugins.zcode.ai/hero/zcode-sites.png',
      examplePrompts: ['为我的项目生成一个落地页', '搭建团队文档站点'],
      components: {
        commands: [{ name: 'sites:build', description: 'Build a static site preview' }],
        skills: [{ name: 'site-builder', description: 'Create responsive static pages' }],
        mcp: [{ name: 'sites-preview', description: 'Preview generated sites' }],
        hooks: [{ name: 'sites-rebuild', description: 'Rebuild after page edits' }],
        agents: [{ name: 'site-designer', description: 'Design page layout and copy' }],
      },
      permissions: ['sessions.read', 'sessions.write', 'files.write', 'network.request'],
      author: 'ZCode Labs',
    }),
    pluginEntry('frontend-design', 'Frontend Design', {
      version: '1.0.1',
      description: 'Design review checklist and UI polish guidance',
      category: 'template',
      categories: ['template', 'productivity'],
      source: 'community',
      publisherType: 'community',
      featured: false,
      iconUrl: 'https://plugins.zcode.ai/icons/frontend-design.svg',
      examplePrompts: ['审查这个设置页的视觉层级', '给出配色和排版改进建议'],
      components: {
        commands: [],
        skills: [{ name: 'frontend-design', description: 'Distinctive visual design guidance' }],
        mcp: [],
        hooks: [],
        agents: [],
      },
      permissions: ['sessions.read'],
      author: 'ZCode Community',
    }),
    pluginEntry('mcp-bridge', 'MCP Bridge', {
      version: '0.6.0',
      description: 'Connect local MCP servers to Rune sessions',
      category: 'developer-tools',
      categories: ['developer-tools', 'utilities'],
      source: 'community',
      publisherType: 'community',
      featured: false,
      iconUrl: 'https://plugins.zcode.ai/icons/mcp-bridge.svg',
      examplePrompts: ['把本地文件系统 MCP 接入当前会话', '检查 MCP 服务器连接状态'],
      components: {
        commands: [{ name: 'mcp:status', description: 'Show MCP connection status' }],
        skills: [],
        mcp: [{ name: 'mcp-bridge', description: 'Connect local MCP servers' }],
        hooks: [],
        agents: [],
      },
      permissions: ['sessions.read', 'sessions.write'],
      author: 'ZCode Community',
    }),
    pluginEntry('ui-theme-studio', '主题工作台', {
      version: '1.1.0',
      description: '可视化调整 ZCode 主题、强调色与代码高亮。',
      category: 'utilities',
      categories: ['utilities', 'template'],
      source: 'community',
      publisherType: 'community',
      isUiApp: true,
      featured: false,
      iconUrl: 'https://plugins.zcode.ai/icons/theme-studio.svg',
      heroUrl: 'https://plugins.zcode.ai/hero/theme-studio.png',
      examplePrompts: ['生成一套低对比度深色主题', '把强调色改成青绿色'],
      components: {
        commands: [{ name: 'theme:preview', description: 'Preview a theme palette' }],
        skills: [{ name: 'theme-designer', description: 'Build accessible color palettes' }],
        mcp: [],
        hooks: [],
        agents: [],
      },
      permissions: ['sessions.read', 'files.write'],
      author: 'Theme Makers',
    }),
    pluginEntry('rune-themes', 'Rune Themes', {
      version: '2.0.0',
      description: 'Community color themes for Rune',
      category: 'template',
      categories: ['template', 'other'],
      source: 'community',
      publisherType: 'community',
      featured: false,
      iconUrl: 'https://plugins.zcode.ai/icons/rune-themes.svg',
      examplePrompts: ['安装一套暖色代码主题', '列出可用的 Rune 主题'],
      components: {
        commands: [{ name: 'theme:list', description: 'List installed themes' }],
        skills: [],
        mcp: [],
        hooks: [],
        agents: [],
      },
      permissions: ['sessions.read'],
      author: 'Theme Makers',
    }),
    pluginEntry('code-reviewer', 'Code Reviewer', {
      version: '1.4.2',
      description: 'Automated diff review workflow with checklist output',
      category: 'developer-tools',
      categories: ['developer-tools', 'productivity'],
      marketplaceId: 'claude-plugins-official',
      source: 'personal',
      featured: true,
      iconUrl: 'https://plugins.zcode.ai/icons/code-reviewer.svg',
      heroUrl: 'https://plugins.zcode.ai/hero/code-reviewer.png',
      examplePrompts: ['审查当前分支的改动', '找出这次提交的回归风险'],
      components: {
        commands: [{ name: 'review', description: 'Review the current diff' }],
        skills: [{ name: 'code-review', description: 'Checklist-driven code review' }],
        mcp: [],
        hooks: [{ name: 'review-stop', description: 'Summarize review findings when a turn stops' }],
        agents: [{ name: 'code-reviewer', description: 'Focused diff reviewer' }],
      },
      permissions: ['sessions.read', 'notifications'],
      author: 'Claude Community',
      lastUpdated: '2026-12-18T08:00:00.000Z',
    }),
    pluginEntry('claude-skills-pack@claude-plugins-official', 'Claude Code 技能包', {
      version: '1.2.0',
      description: '一组来自 Claude Code 社区的常用技能。',
      category: 'template',
      categories: ['template', 'productivity'],
      marketplaceId: 'claude-plugins-official',
      source: 'personal',
      iconUrl: 'https://plugins.zcode.ai/icons/claude-skills.svg',
      examplePrompts: ['用技能包整理发布说明', '检查需求文档是否完整'],
      components: {
        commands: [{ name: 'release-notes', description: 'Draft concise release notes' }],
        skills: [
          { name: 'release-notes', description: 'Draft concise release notes from git history' },
          { name: 'prd-review', description: 'Review product requirements for gaps' },
        ],
        mcp: [],
        hooks: [],
        agents: [],
      },
      permissions: ['sessions.read'],
      author: 'Claude Community',
      lastUpdated: '2026-12-17T08:00:00.000Z',
    }),
    pluginEntry('linear-mcp@claude-plugins-official', 'Linear MCP', {
      version: '0.5.3',
      description: '连接 Linear 读取和更新问题。',
      category: 'developer-tools',
      categories: ['developer-tools', 'productivity'],
      marketplaceId: 'claude-plugins-official',
      source: 'personal',
      iconUrl: 'https://plugins.zcode.ai/icons/linear.svg',
      examplePrompts: ['列出分配给我的 Linear 问题', '为已完成的 Linear 问题生成发布说明'],
      components: {
        commands: [{ name: 'linear:issue', description: 'Create or update a Linear issue' }],
        skills: [],
        mcp: [{ name: 'linear', description: 'Linear MCP server' }],
        hooks: [],
        agents: [],
      },
      permissions: ['sessions.read', 'network.request'],
      userConfig: { workspace: 'demo' },
      userConfigSchema: {
        workspace: { type: 'string', label: 'Default workspace', default: 'demo' },
      },
      author: 'Claude Community',
      lastUpdated: '2026-12-16T08:00:00.000Z',
    }),
  ],
  pluginSecrets: new Map(),
  pluginSources: [
    {
      id: 'zcode-plugins-official',
      name: 'ZCode Official',
      url: 'https://plugins.zcode.ai/index.json',
      enabled: true,
      official: true,
      removable: false,
      lastUpdated: '2026-12-19T08:00:00.000Z',
      pluginCount: 11,
      featured: [
        'pdf@zcode-plugins-official',
        'presentations@zcode-plugins-official',
        'spreadsheets@zcode-plugins-official',
        'documents@zcode-plugins-official',
        'zcode-sites@zcode-plugins-official',
      ],
    },
    {
      id: 'claude-plugins-official',
      name: 'Claude Code 插件',
      url: 'https://plugins.claude.ai/index.json',
      enabled: true,
      official: false,
      removable: false,
      lastUpdated: '2026-12-18T08:00:00.000Z',
      pluginCount: 3,
      featured: [],
    },
  ],
  mcpServers: [
    {
      id: 'mcp_filesystem',
      name: 'filesystem',
      scope: 'user',
      transport: 'stdio',
      command: 'npx',
      args: ['-y', '@modelcontextprotocol/server-filesystem', '/workspace/zcode-rune'],
      enabled: true,
      status: 'connected',
      trusted: true,
      env: { GITHUB_TOKEN: 'DEMO_PLACEHOLDER_GH_TOKEN_1', FS_ROOT_PASSWORD: 'pw_demo_raw_secret_2' },
      headers: {},
      envKeys: ['FS_ROOT_PASSWORD', 'GITHUB_TOKEN'],
      headerKeys: [],
      hasSecrets: true,
      oauthStatus: 'not_applicable',
    },
    {
      id: 'mcp_linear',
      name: 'linear',
      scope: 'user',
      transport: 'http',
      url: 'https://mcp.linear.app/v1',
      enabled: true,
      status: 'connected',
      trusted: true,
      env: { LINEAR_ACCESS_TOKEN: 'lin_demo_raw_secret_3' },
      headers: { Authorization: 'Bearer lin_demo_raw_secret_4', 'X-API-Key': 'lin_demo_raw_secret_5' },
      envKeys: ['LINEAR_ACCESS_TOKEN'],
      headerKeys: ['Authorization', 'X-API-Key'],
      hasSecrets: true,
      oauthStatus: 'authorized',
    },
    {
      id: 'mcp_workspace_docs',
      name: 'workspace-docs',
      scope: 'workspace',
      transport: 'stdio',
      command: 'node',
      args: ['tools/mcp-docs.mjs'],
      enabled: false,
      status: 'disconnected',
      trusted: false,
      env: { DOCS_API_TOKEN: 'docs_demo_raw_secret_6' },
      headers: {},
      envKeys: ['DOCS_API_TOKEN'],
      headerKeys: [],
      hasSecrets: true,
      oauthStatus: 'not_applicable',
    },
    {
      id: 'plugin:documents:documents',
      name: 'documents',
      scope: 'plugin',
      source: 'plugin',
      pluginId: 'documents@zcode-plugins-official',
      pluginName: 'Word文档',
      transport: 'stdio',
      command: 'node',
      args: ['plugins/documents-mcp.mjs'],
      enabled: true,
      status: 'connected',
      trusted: true,
      env: {},
      headers: {},
      envKeys: [],
      headerKeys: [],
      hasSecrets: false,
    },
  ],
  skills: [
    {
      id: 'skill:workspace:review-checklist',
      name: 'review-checklist',
      description: 'Checklist for reviewing Rust and TypeScript changes',
      source: 'workspace',
      scope: 'workspace',
      enabled: true,
      isCommon: false,
      common: false,
      path: '/workspace/zcode-rune/.zcode/skills/review-checklist/SKILL.md',
    },
    {
      id: 'skill:user:release-notes',
      name: 'release-notes',
      description: 'Draft concise release notes from git history',
      source: 'user',
      scope: 'user',
      enabled: true,
      isCommon: true,
      common: true,
      path: '/workspace/.zcode/skills/release-notes/SKILL.md',
    },
    {
      id: 'skill:plugin:zcode-docs',
      name: 'zcode-docs',
      description: 'Look up ZCode protocol and slash command documentation',
      source: 'plugin',
      scope: 'plugin',
      pluginName: 'zcode-docs',
      enabled: true,
      isCommon: false,
      common: false,
      path: '/workspace/.zcode/plugins/zcode-docs/skills/zcode-docs/SKILL.md',
    },
    {
      id: 'skill:user:frontend-design',
      name: 'frontend-design',
      description: 'Distinctive visual design guidance for Rune UI work',
      source: 'user',
      scope: 'user',
      enabled: true,
      isCommon: false,
      common: false,
      path: '/workspace/.zcode/skills/frontend-design/SKILL.md',
    },
  ],
  customCommands: [
    {
      name: 'explain',
      description: 'Explain selected code or an error message',
      argumentHint: '[path]',
      body: 'Explain the selected code or error concisely, then list concrete next steps.',
      enabled: true,
    },
    {
      name: 'commit',
      description: 'Draft a concise commit message and summary',
      argumentHint: '[scope]',
      body: 'Inspect staged changes and write a concise commit message with a short summary.',
      enabled: true,
    },
    {
      name: 'test',
      description: 'Run targeted tests and summarize failures',
      argumentHint: '[filter]',
      body: 'Run the relevant test suite, summarize failures, and suggest the smallest fix.',
      enabled: true,
    },
  ],
  hooks: [
    {
      id: 'hook_format_check',
      event: 'PostToolUse',
      matcher: 'bash|write_file',
      type: 'command',
      command: './scripts/format-check.sh',
      args: [],
      shell: 'bash',
      async: false,
      statusMessage: '正在检查格式化结果',
      timeout: 60,
      custom: { blocking: false },
      scope: 'workspace',
      enabled: true,
      trusted: true,
      editable: true,
      location: {
        scope: 'project',
        sourcePath: '/workspace/zcode-rune/.zcode/hooks.json',
      },
      workspaceHook: {
        sourceRootEnabled: true,
        declarationEnabled: true,
        runtimeHooksEnabled: true,
        configuredEnabled: true,
        sourcePath: '.zcode/hooks.json',
        trustState: 'trusted',
        scriptUnavailable: false,
        scriptUnbound: false,
      },
    },
    {
      id: 'hook_session_notify',
      event: 'Stop',
      matcher: '',
      type: 'process',
      command: 'notify-send',
      args: ['Rune', 'Session finished'],
      shell: null,
      async: false,
      statusMessage: '会话完成通知',
      timeout: 30,
      custom: { cooldownSeconds: 5 },
      scope: 'user',
      enabled: false,
      trusted: true,
      editable: true,
      location: {
        scope: 'user',
        sourcePath: '/workspace/.zcode/hooks.json',
      },
    },
  ],  worktrees: [
    {
      id: 'wt_zcode_rune_m2',
      path: '/workspace/.zcode/worktrees/zcode-rune-feature-m2',
      branch: 'feature/phase2',
      projectName: 'zcode-rune',
      sizeBytes: 134217728,
      taskTitle: 'M2 review fixes and terminal parity',
      status: 'active',
    },
    {
      id: 'wt_demo_cli_async',
      path: '/workspace/.zcode/worktrees/demo-cli-physics-async_job',
      branch: 'physics/async-job',
      projectName: 'demo-cli',
      sizeBytes: 67108864,
      taskTitle: 'async job 异步求解线程死锁定位',
      status: 'stale',
    },
  ],
  shares: [
    {
      id: 'share_rune_m2',
      shareCode: 'share_rune_m2',
      title: 'Rune M2 架构与终端演示',
      status: 'active',
      visibility: 'link',
      accessMode: 'public_importable',
      importable: true,
      url: 'https://share.zcode.ai/s/share_rune_m2',
      createdAt: M3_BASE_AT - 86400000,
      expiresAt: M3_BASE_AT + 6 * 86400000,
      workspacePath: DEFAULT_WORKSPACE,
      sessionId: 'sess_rune_ui',
      turnCount: 6,
      author: 'Demo User',
    },
    {
      id: 'share_workflow_demo',
      shareCode: 'share_workflow_demo',
      title: '发布前动态工作流演示',
      status: 'revoked',
      visibility: 'private',
      accessMode: 'private',
      importable: false,
      url: 'https://share.zcode.ai/s/share_workflow_demo',
      createdAt: M3_BASE_AT - 3 * 86400000,
      expiresAt: M3_BASE_AT + 4 * 86400000,
      workspacePath: DEFAULT_WORKSPACE,
      sessionId: 'sess_rune_workflow',
      turnCount: 3,
      author: 'Demo User',
    },
  ],
  automations: [
    {
      id: 'auto_health_daily',
      title: '每日依赖与构建健康检查',
      prompt: '检查仓库依赖安全公告与 cargo check 结果，汇总风险与建议。',
      scheduleText: '每天 09:00',
      scheduleRule: {
        unit: 'daily',
        interval: 1,
        hour: 9,
        minute: 0,
        daysOfWeek: [1, 2, 3, 4, 5],
        dayOfMonth: 1,
        month: 1,
        endDate: null,
        maxRuns: null,
        recurring: true,
      },
      cronExpr: '0 9 * * *',
      enabled: true,
      mode: 'build',
      permissionMode: 'ask',
      modelSelection: {
        providerId: 'zai',
        modelId: 'glm-4.7',
        options: { reasoningLevel: 'high' },
      },
      workspacePath: DEFAULT_WORKSPACE,
      lastRunAt: M3_BASE_AT - 3600000,
      nextRunAt: M3_BASE_AT + 82800000,
      runCount: 14,
      status: 'active',
      dispatchStatus: 'dispatched',
      lastError: null,
    },
    {
      id: 'auto_nightly_tests',
      title: '夜间回归测试提醒',
      prompt: '运行 bridge/test-demo.mjs 并汇总失败用例与最近改动。',
      scheduleText: '工作日 22:00',
      scheduleRule: {
        unit: 'weekly',
        interval: 1,
        hour: 22,
        minute: 0,
        daysOfWeek: [1, 2, 3, 4, 5],
        dayOfMonth: 1,
        month: 1,
        endDate: null,
        maxRuns: 20,
        recurring: false,
      },
      cronExpr: '0 22 * * 1-5',
      enabled: false,
      mode: 'plan',
      permissionMode: 'readOnly',
      modelSelection: {
        providerId: 'zai',
        modelId: 'glm-4.7-flash',
        options: { reasoningLevel: 'medium' },
      },
      workspacePath: DEFAULT_WORKSPACE,
      lastRunAt: M3_BASE_AT - 20 * 3600000,
      nextRunAt: null,
      runCount: 6,
      status: 'paused',
      dispatchStatus: 'skipped',
      lastError: null,
    },
  ],
  automationRuns: {
    auto_health_daily: [
      {
        id: 'auto_health_daily:2026-12-19T09:00:00Z',
        status: 'succeeded',
        startedAt: M3_BASE_AT - 3600000,
        finishedAt: M3_BASE_AT - 3540000,
        durationMs: 60000,
        sessionId: 'sess_auto_health_4',
      },
      {
        id: 'auto_health_daily:2026-12-18T09:00:00Z',
        status: 'failed',
        startedAt: M3_BASE_AT - 27 * 3600000,
        finishedAt: M3_BASE_AT - 27 * 3600000 + 42000,
        durationMs: 42000,
        sessionId: 'sess_auto_health_3',
        error: 'Command timed out while running cargo check',
      },
      {
        id: 'auto_health_daily:2026-12-17T09:00:00Z',
        status: 'succeeded',
        startedAt: M3_BASE_AT - 51 * 3600000,
        finishedAt: M3_BASE_AT - 51 * 3600000 + 58000,
        durationMs: 58000,
        sessionId: 'sess_auto_health_2',
      },
      {
        id: 'auto_health_daily:2026-12-16T09:00:00Z',
        status: 'stopped',
        startedAt: M3_BASE_AT - 75 * 3600000,
        finishedAt: M3_BASE_AT - 75 * 3600000 + 12000,
        durationMs: 12000,
        sessionId: 'sess_auto_health_1',
        error: 'Stopped by user',
      },
    ],
    auto_nightly_tests: [
      {
        id: 'auto_nightly_tests:2026-12-18T22:00:00Z',
        status: 'succeeded',
        startedAt: M3_BASE_AT - 20 * 3600000,
        finishedAt: M3_BASE_AT - 20 * 3600000 + 74000,
        durationMs: 74000,
        sessionId: 'sess_auto_nightly_4',
      },
      {
        id: 'auto_nightly_tests:2026-12-17T22:00:00Z',
        status: 'failed',
        startedAt: M3_BASE_AT - 44 * 3600000,
        finishedAt: M3_BASE_AT - 44 * 3600000 + 38000,
        durationMs: 38000,
        sessionId: 'sess_auto_nightly_3',
        error: 'bridge/test-demo.mjs exited with code 1',
      },
      {
        id: 'auto_nightly_tests:2026-12-16T22:00:00Z',
        status: 'succeeded',
        startedAt: M3_BASE_AT - 68 * 3600000,
        finishedAt: M3_BASE_AT - 68 * 3600000 + 69000,
        durationMs: 69000,
        sessionId: 'sess_auto_nightly_2',
      },
      {
        id: 'auto_nightly_tests:2026-12-15T22:00:00Z',
        status: 'succeeded',
        startedAt: M3_BASE_AT - 92 * 3600000,
        finishedAt: M3_BASE_AT - 92 * 3600000 + 71000,
        durationMs: 71000,
        sessionId: 'sess_auto_nightly_1',
      },
    ],
  },
  workflows: [
    {
      id: 'wf_saved_release_verify',
      name: '发布前全链路验证',
      description: '并行检查 Rust 构建、桥协议回归与桌面端截图对比',
      scope: 'project',
      workspacePath: DEFAULT_WORKSPACE,
      updatedAt: M3_BASE_AT - 7200000,
      script: 'workflow "发布前全链路验证" {\n  parallel {\n    run "cargo check --offline"\n    run "node bridge/test-demo.mjs"\n  }\n}',
      args: [
        {
          name: 'profile',
          label: '构建配置',
          description: '构建配置',
          required: false,
          defaultValue: 'release',
        },
        {
          name: 'checks',
          label: '检查范围',
          description: '检查范围',
          required: true,
          defaultValue: 'all',
        },
      ],
    },
    {
      id: 'wf_saved_docs_sync',
      name: '文档与契约同步检查',
      description: '扫描文档变更并核对协议锚点与中英排版',
      scope: 'global',
      updatedAt: M3_BASE_AT - 14400000,
      script: 'workflow "文档与契约同步检查" {\n  step "scan-docs"\n  step "check-links"\n}',
      args: [
        {
          name: 'scope',
          label: '文档范围',
          description: '文档范围',
          required: false,
          defaultValue: 'all',
        },
      ],
    },
  ],
  workflowRuns: [
    {
      id: 'wf_run_rel_4',
      runId: 'wf_run_rel_4',
      workflowId: 'wf_saved_release_verify',
      name: '发布前全链路验证',
      status: 'completed',
      createdAt: M3_BASE_AT - 3600000,
      updatedAt: M3_BASE_AT - 3540000,
      spentTokens: 18420,
      parentSessionId: 'sess_rune_ui',
      toolCallId: 'call_wf_rel_4',
      args: { profile: 'release', checks: 'all' },
      cwd: DEFAULT_WORKSPACE,
      artifacts: [
        {
          id: 'art_rel_report',
          kind: 'file',
          title: 'verify-report.md',
          version: 1,
          contentType: 'text/markdown',
        },
      ],
    },
    {
      id: 'wf_run_rel_3',
      runId: 'wf_run_rel_3',
      workflowId: 'wf_saved_release_verify',
      name: '发布前全链路验证',
      status: 'errored',
      createdAt: M3_BASE_AT - 27 * 3600000,
      updatedAt: M3_BASE_AT - 27 * 3600000 + 24000,
      spentTokens: 5210,
      parentSessionId: 'sess_rune_ui',
      toolCallId: 'call_wf_rel_3',
      args: { profile: 'debug', checks: 'all' },
      cwd: DEFAULT_WORKSPACE,
      artifacts: [],
    },
    {
      id: 'wf_run_rel_2',
      runId: 'wf_run_rel_2',
      workflowId: 'wf_saved_release_verify',
      name: '发布前全链路验证',
      status: 'completed',
      createdAt: M3_BASE_AT - 51 * 3600000,
      updatedAt: M3_BASE_AT - 51 * 3600000 + 3600000,
      spentTokens: 16200,
      parentSessionId: 'sess_rune_ui',
      toolCallId: 'call_wf_rel_2',
      args: { profile: 'release', checks: 'bridge' },
      cwd: DEFAULT_WORKSPACE,
      artifacts: [
        {
          id: 'art_rel_table',
          kind: 'table',
          title: 'bridge-results',
          version: 1,
          contentType: 'application/json',
        },
      ],
    },
    {
      id: 'wf_run_docs_2',
      runId: 'wf_run_docs_2',
      workflowId: 'wf_saved_docs_sync',
      name: '文档与契约同步检查',
      status: 'completed',
      createdAt: M3_BASE_AT - 6000000,
      updatedAt: M3_BASE_AT - 5900000,
      spentTokens: 4320,
      parentSessionId: 'sess_rune_docs',
      toolCallId: 'call_wf_docs_2',
      args: { scope: 'all' },
      cwd: DEFAULT_WORKSPACE,
      artifacts: [
        {
          id: 'art_docs_report',
          kind: 'markdown',
          title: 'docs-sync.md',
          version: 1,
          contentType: 'text/markdown',
        },
      ],
    },
    {
      id: 'wf_run_docs_1',
      runId: 'wf_run_docs_1',
      workflowId: 'wf_saved_docs_sync',
      name: '文档与契约同步检查',
      status: 'running',
      createdAt: M3_BASE_AT - 180000,
      updatedAt: M3_BASE_AT - 60000,
      spentTokens: 1800,
      parentSessionId: 'sess_rune_docs',
      toolCallId: 'call_wf_docs_1',
      args: { scope: 'protocol' },
      cwd: DEFAULT_WORKSPACE,
      artifacts: [],
    },
  ],
  offPeak: [
    {
      id: 'offpeak_summary_batch',
      title: '低峰批量摘要生成',
      prompt: '汇总最近 24 小时的会话变更，生成低峰摘要。',
      status: 'queued',
      queuePosition: 2,
      createdAt: M3_BASE_AT - 5400000,
      workspacePath: DEFAULT_WORKSPACE,
      sessionId: 'sess_offpeak_summary_1',
      permissionMode: 'build',
      modelSelection: {
        providerId: 'zai',
        modelId: 'glm-4.7-flash',
        options: { reasoningLevel: 'medium' },
      },
      startedAt: null,
      endedAt: null,
    },
  ],
  offPeakGate: {
    enabled: true,
    eligible: true,
    quotaRemaining: 3,
    message: '闲时算力可用',
  },
  offPeakHistory: [
    {
      id: 'offpeak_hist_1',
      taskId: 'offpeak_summary_batch',
      title: '低峰批量摘要生成',
      prompt: '汇总最近 24 小时的会话变更，生成低峰摘要。',
      status: 'completed',
      startedAt: M3_BASE_AT - 2 * 86400000,
      endedAt: M3_BASE_AT - 2 * 86400000 + 12 * 60000,
      durationMinutes: 12,
      createdAt: M3_BASE_AT - 2 * 86400000 - 60000,
      workspacePath: DEFAULT_WORKSPACE,
      sessionId: 'sess_offpeak_hist_1',
    },
  ],
  settingsSyncCandidates: [
    {
      id: 'claudeCode:mcp:filesystem',
      source: 'claudeCode',
      kind: 'mcp',
      name: 'filesystem',
      description: 'Filesystem MCP server from Claude Code',
      alreadyExists: false,
    },
    {
      id: 'claudeCode:skill:frontend-design',
      source: 'claudeCode',
      kind: 'skill',
      name: 'frontend-design',
      description: 'Design guidance skill from Claude Code',
      alreadyExists: false,
    },
    {
      id: 'claudeCode:command:review',
      source: 'claudeCode',
      kind: 'command',
      name: 'review',
      description: 'Review current changes',
      alreadyExists: false,
    },
    {
      id: 'claudeCode:hook:format',
      source: 'claudeCode',
      kind: 'hook',
      name: 'format-on-save',
      description: 'Format files after Write or Edit',
      alreadyExists: false,
    },
    {
      id: 'claudeCode:agents:CLAUDE.md',
      source: 'claudeCode',
      kind: 'agents',
      name: 'CLAUDE.md',
      description: 'User-level Claude Code instructions file',
      alreadyExists: false,
    },
    {
      id: 'cursor:mcp:linear',
      source: 'cursor',
      kind: 'mcp',
      name: 'linear',
      description: 'Linear MCP server from Cursor',
      alreadyExists: false,
    },
    {
      id: 'cursor:command:explain',
      source: 'cursor',
      kind: 'command',
      name: 'explain',
      description: 'Explain selected code',
      alreadyExists: true,
    },
    {
      id: 'cursor:skill:sql-review',
      source: 'cursor',
      kind: 'skill',
      name: 'sql-review',
      description: 'Review SQL migrations for safety',
      alreadyExists: false,
    },
  ],
  claudeAgentsAvailable: true,
  bots: [
    {
      id: 'bot_feishu',
      name: 'Feishu 研发助手',
      displayName: '飞书研发助手',
      provider: 'feishu',
      enabled: true,
      feishuAppId: 'cli_demo_feishu_app',
      providerUserId: 'ou_demo_feishu_user',
      credential: 'feishu_demo_raw_secret_not_for_output',
      webhookSecret: '',
      allowedWorkspaces: ['proj_zcode_rune'],
      allowedCommands: {
        status: true,
        new: true,
        workspace: true,
        model: true,
        mode: true,
        thoughtLevel: true,
        sandboxMode: true,
        approvalPolicy: true,
        reply: true,
      },
      currentOptions: {
        modelSelection: {
          providerId: 'zai',
          modelId: 'glm-4.7',
          options: { reasoningLevel: 'high' },
        },
        mode: 'build',
        sandboxMode: 'workspace-write',
        approvalPolicy: 'on-request',
      },
      replyMode: 'streaming_card',
    },
    {
      id: 'bot_telegram',
      name: 'Telegram Ops Bot',
      provider: 'telegram',
      enabled: true,
      credential: 'telegram_demo_raw_secret_not_for_output',
      webhookSecret: '',
      allowedWorkspaces: ['proj_zcode_rune'],
      allowedCommands: {
        status: true,
        new: true,
        workspace: true,
        model: true,
        mode: true,
        thoughtLevel: true,
        sandboxMode: true,
        approvalPolicy: true,
        reply: true,
      },
      currentOptions: {
        modelSelection: {
          providerId: 'zai',
          modelId: 'glm-4.7',
          options: { reasoningLevel: 'high' },
        },
        mode: 'build',
        sandboxMode: 'workspace-write',
        approvalPolicy: 'on-request',
      },
      replyMode: 'assistant_changes',
    },
  ],
  botRuntime: [
    {
      botId: 'bot_feishu',
      provider: 'feishu',
      status: 'connected',
      messageId: 'bots.runtime.feishuWebSocketRunning',
      message: 'Feishu WebSocket is running.',
      lastUpdateAt: M3_BASE_AT - 60000,
    },
    {
      botId: 'bot_telegram',
      provider: 'telegram',
      status: 'error',
      messageId: 'bots.runtime.deliveryFailed',
      message: 'Telegram reply delivery failed.',
      lastUpdateAt: M3_BASE_AT - 30000,
      deliveryError: 'private delivery failed: timeout',
      deliveryRetryId: 'retry_delivery_1',
    },
  ],
  botWorkspaceRefs: [
    {
      id: 'proj_zcode_rune',
      label: 'zcode-rune',
      workspacePath: '/workspace/zcode-rune',
      projectId: 'proj_zcode_rune',
      hostId: 'local',
      rootPaths: ['/workspace/zcode-rune'],
    },
    {
      id: 'proj_demo_web',
      label: 'demo-web',
      workspacePath: '/workspace/demo-web',
      projectId: 'proj_demo_web',
      hostId: 'local',
      rootPaths: ['/workspace/demo-web'],
    },
    {
      id: 'proj_demo_cli',
      label: 'demo-cli',
      workspacePath: '/workspace/demo-cli',
      projectId: 'proj_demo_cli',
      hostId: 'local',
      rootPaths: ['/workspace/demo-cli'],
    },
  ],
  botStates: [
    {
      botId: 'bot_feishu',
      workspacePath: '/workspace/zcode-rune',
      mode: 'build',
      activeTaskId: 'task_feishu_group_1',
      updatedAt: M3_BASE_AT - 50000,
      group: {
        ownerId: 'ou_demo_feishu_user',
        chatId: 'oc_demo_feishu_group_1',
        name: '研发协作群',
        enabled: true,
        authorizationId: 'auth_feishu_group_1',
        deliveries: {
          delivery_group_1: {
            id: 'delivery_group_1',
            taskId: 'task_feishu_group_1',
            status: 'sent',
            updatedAt: M3_BASE_AT - 50000,
          },
        },
        inputs: {},
        taskIds: ['task_feishu_group_1'],
        taskWorkspaces: {
          task_feishu_group_1: { workspacePath: '/workspace/zcode-rune' },
        },
        historyEnabled: true,
      },
    },
    {
      botId: 'bot_feishu',
      workspacePath: '/workspace/zcode-rune',
      mode: 'build',
      activeTaskId: 'task_feishu_group_2',
      updatedAt: M3_BASE_AT - 40000,
      group: {
        ownerId: 'ou_demo_feishu_user',
        chatId: 'oc_demo_feishu_group_2',
        name: '发布值班群',
        enabled: false,
        authorizationId: 'auth_feishu_group_2',
        deliveries: {},
        inputs: {},
        taskIds: ['task_feishu_group_2'],
        taskWorkspaces: {
          task_feishu_group_2: { workspacePath: '/workspace/zcode-rune' },
        },
        historyEnabled: true,
      },
    },
  ],
  botStorageIssues: [],
  bindCodes: new Map(),
  feishuRegistration: null,
  weixinRegistration: null,
};

function ensureProjectMemory(workspacePath) {
  if (!state.projectMemories.has(workspacePath)) {
    const base = workspacePath === DEFAULT_WORKSPACE ? '/workspace/zcode-rune' : workspacePath;
    state.projectMemories.set(workspacePath, [
      {
        path: `${base}/.zcode/memory/project.md`,
        name: 'project.md',
        scope: 'project',
        content: [
          '# Project Memory',
          '',
          '- Phase 1–3 Rune client + thin Node bridge live in this repository.',
          '- Bridge NDJSON contract is frozen in docs/bridge-protocol.md.',
          '- Never modify /workspace/ZCode or /workspace/rune from Rune workers.',
          '',
        ].join('\n'),
        updatedAt: M3_BASE_AT - 3600000,
      },
      {
        path: `${base}/.zcode/memory/decisions.md`,
        name: 'decisions.md',
        scope: 'project',
        content: [
          '# Project Decisions',
          '',
          '- Keep protocol serde structs tolerant with #[serde(default)].',
          '- Prefer deterministic demo fixtures with no raw secrets.',
          '',
        ].join('\n'),
        updatedAt: M3_BASE_AT - 7200000,
      },
    ]);
  }
  return state.projectMemories.get(workspacePath);
}

const OFFICIAL_PROVIDER_TEMPLATES = [
  {
    "id": "bigmodel-api",
    "name": "BigModel Coding Plan",
    "nameZh": "BigModel Coding Plan",
    "group": "zhipu",
    "apiFormat": "anthropic-messages",
    "baseUrl": "https://open.bigmodel.cn/api/anthropic",
    "manageUrl": "https://bigmodel.cn/coding-plan/personal/overview",
    "defaultModels": [
      "GLM-4.7",
      "GLM-4.7",
      "GLM-4.7-Flash"
    ]
  },
  {
    "id": "zai-api",
    "name": "Z.ai Coding Plan",
    "nameZh": "Z.ai Coding Plan",
    "group": "zhipu",
    "apiFormat": "anthropic-messages",
    "baseUrl": "https://api.z.ai/api/anthropic",
    "manageUrl": "https://z.ai/manage-apikey/apikey-list",
    "defaultModels": [
      "GLM-4.7",
      "GLM-4.7",
      "GLM-4.7-Flash"
    ]
  },
  {
    "id": "bigmodel-standard-api",
    "name": "BigModel API",
    "nameZh": "BigModel API",
    "group": "zhipu",
    "apiFormat": "openai-chat-completions",
    "baseUrl": "https://open.bigmodel.cn/api/paas/v4",
    "manageUrl": "https://bigmodel.cn/usercenter/proj-mgmt/apikeys",
    "defaultModels": [
      "GLM-4.7",
      "GLM-4.7",
      "GLM-4.7-Flash",
      "GLM-5V-Turbo",
      "GLM-4.5",
      "GLM-4.5-Highspeed",
      "GLM-5",
      "GLM-5-Turbo",
      "GLM-4.7",
      "GLM-4.7-FlashX",
      "GLM-4.7-Flash",
      "GLM-4.6",
      "GLM-4.5-Air",
      "GLM-4.5",
      "GLM-4.6V",
      "GLM-4.6V-Flash",
      "GLM-4.6V-FlashX",
      "GLM-4.1V-Thinking-FlashX",
      "GLM-4.1V-Thinking-Flash",
      "GLM-4-FlashX-250414",
      "GLM-4-Flash-250414",
      "GLM-4V-Flash",
      "codegeex-4",
      "charglm-4",
      "emohaa"
    ]
  },
  {
    "id": "zai-standard-api",
    "name": "Z.ai API",
    "nameZh": "Z.ai API",
    "group": "zhipu",
    "apiFormat": "openai-chat-completions",
    "baseUrl": "https://api.z.ai/api/paas/v4",
    "manageUrl": "https://z.ai/manage-apikey/apikey-list",
    "defaultModels": [
      "GLM-4.7",
      "GLM-4.7",
      "GLM-4.7-Flash",
      "glm-4.5-air",
      "GLM-5V-Turbo",
      "GLM-4.5",
      "GLM-4.5-Highspeed",
      "GLM-5",
      "GLM-5-Turbo",
      "GLM-4.7",
      "GLM-4.7-FlashX",
      "GLM-4.7-Flash",
      "GLM-4.6",
      "GLM-4.5-Air",
      "GLM-4.5",
      "GLM-4.6V",
      "GLM-4.6V-Flash",
      "GLM-4.6V-FlashX",
      "GLM-4.1V-Thinking-FlashX",
      "GLM-4.1V-Thinking-Flash",
      "GLM-4-FlashX-250414",
      "GLM-4-Flash-250414",
      "GLM-4V-Flash",
      "codegeex-4",
      "charglm-4",
      "emohaa"
    ]
  },
  {
    "id": "moonshot-kimi",
    "name": "Kimi",
    "nameZh": "Kimi",
    "group": "other",
    "apiFormat": "anthropic-messages",
    "baseUrl": "https://api.moonshot.cn/anthropic",
    "manageUrl": "https://platform.kimi.com/console/api-keys",
    "defaultModels": [
      "kimi-k2",
      "kimi-k2-highspeed",
      "kimi-k2",
      "kimi-k2.7-code",
      "kimi-k2.6",
      "kimi-k2.7-code-highspeed",
      "k3",
      "k3-256k"
    ]
  },
  {
    "id": "kimi-code-cn",
    "name": "Kimi Code (China)",
    "nameZh": "Kimi Code（国内）",
    "group": "other",
    "apiFormat": "openai-chat-completions",
    "baseUrl": "https://api.kimi.com/coding/v1",
    "manageUrl": "https://www.kimi.com/code/console",
    "defaultModels": [
      "k3.1-pro",
      "k3.1-pro-highspeed",
      "k3",
      "k3-256k",
      "kimi-for-coding",
      "kimi-for-coding-highspeed"
    ]
  },
  {
    "id": "kimi-code-intl",
    "name": "Kimi Code (International)",
    "nameZh": "Kimi Code（国际）",
    "group": "other",
    "apiFormat": "openai-chat-completions",
    "baseUrl": "https://api.kimi.ai/coding/v1",
    "manageUrl": "https://www.kimi.com/code/console",
    "defaultModels": [
      "k3.1-pro",
      "k3.1-pro-highspeed",
      "k3",
      "k3-256k",
      "kimi-for-coding",
      "kimi-for-coding-highspeed"
    ]
  },
  {
    "id": "minimax",
    "name": "MiniMax",
    "nameZh": "MiniMax",
    "group": "other",
    "apiFormat": "anthropic-messages",
    "baseUrl": "https://api.minimaxi.com/anthropic",
    "manageUrl": "https://platform.minimaxi.com/console/access?tab=api-keys",
    "defaultModels": [
      "MiniMax-M4",
      "MiniMax-M3.1-Flash",
      "MiniMax-M3",
      "MiniMax-M2.7",
      "MiniMax-M2.7-highspeed",
      "MiniMax-M2.5",
      "MiniMax-M2.5-highspeed"
    ]
  },
  {
    "id": "minimax-m-plan-cn",
    "name": "MiniMax M Plan (China)",
    "nameZh": "MiniMax M Plan（中国）",
    "group": "other",
    "apiFormat": "anthropic-messages",
    "baseUrl": "https://api.minimax.cn/anthropic",
    "manageUrl": "https://platform.minimax.cn/console/plan",
    "defaultModels": [
      "MiniMax-M4",
      "MiniMax-M3.1-Flash",
      "MiniMax-M3.1-Flash-Preview"
    ]
  },
  {
    "id": "deepseek",
    "name": "DeepSeek",
    "nameZh": "DeepSeek",
    "group": "other",
    "apiFormat": "anthropic-messages",
    "baseUrl": "https://api.deepseek.com/anthropic",
    "manageUrl": "https://platform.deepseek.com/api_keys",
    "defaultModels": [
      "deepseek-flash",
      "deepseek-v3-pro"
    ]
  },
  {
    "id": "qwen-alibaba-model-studio-cn",
    "name": "Alibaba Cloud (China)",
    "nameZh": "阿里云百炼（中国）",
    "group": "other",
    "apiFormat": "anthropic-messages",
    "baseUrl": "https://dashscope.aliyuncs.com/apps/anthropic",
    "manageUrl": "https://bailian.console.aliyun.com/cn-beijing?tab=model",
    "defaultModels": [
      "qwen3.8-max",
      "qwen3.8-flash",
      "qwen3.7-max",
      "qwen3.7-plus",
      "qwen3.7-flash",
      "qwen3.6-plus",
      "qwen3.6-flash",
      "qwen3.5-plus",
      "qwen3.5-flash",
      "qwen3-max",
      "qwen-plus",
      "qwen-flash",
      "qwen3-vl-plus"
    ]
  },
  {
    "id": "qwen-alibaba-model-studio-intl",
    "name": "Alibaba Cloud (Global)",
    "nameZh": "阿里云百炼（国际）",
    "group": "other",
    "apiFormat": "openai-chat-completions",
    "baseUrl": "https://dashscope-intl.aliyuncs.com/compatible-mode/v1",
    "manageUrl": "https://modelstudio.console.aliyun.com/ap-southeast-1?tab=dashboard",
    "defaultModels": [
      "qwen3.8-max",
      "qwen3.8-flash",
      "qwen3.8-omni-flash",
      "qwen3.7-max",
      "qwen3.7-plus",
      "qwen3.7-flash",
      "qwen3.6-plus",
      "qwen3.6-flash",
      "qwen3.5-plus",
      "qwen3.5-flash",
      "qwen3-max",
      "qwen-plus",
      "qwen-flash",
      "qwen3-vl-plus"
    ]
  },
  {
    "id": "qwen-coding-plan-cn",
    "name": "Alibaba Coding Plan (China)",
    "nameZh": "阿里云百炼 Coding Plan（中国）",
    "group": "other",
    "apiFormat": "openai-chat-completions",
    "baseUrl": "https://coding.dashscope.aliyuncs.com/v1",
    "manageUrl": "https://bailian.console.aliyun.com/cn-beijing/?tab=coding-plan",
    "defaultModels": [
      "qwen3.7-plus"
    ]
  },
  {
    "id": "qwen-token-plan-team-cn",
    "name": "Alibaba Token Plan Team (China)",
    "nameZh": "阿里云百炼 Token Plan 团队版（中国）",
    "group": "other",
    "apiFormat": "openai-chat-completions",
    "baseUrl": "https://token-plan.cn-beijing.maas.aliyuncs.com/compatible-mode/v1",
    "manageUrl": "https://bailian.console.aliyun.com/",
    "defaultModels": [
      "qwen3.8-max",
      "qwen3.8-flash"
    ]
  },
  {
    "id": "xiaomi-mimo",
    "name": "Xiaomi MiMo API",
    "nameZh": "Xiaomi MiMo API",
    "group": "other",
    "apiFormat": "anthropic-messages",
    "baseUrl": "https://api.xiaomimimo.com/anthropic",
    "manageUrl": "https://platform.xiaomimimo.com/",
    "defaultModels": [
      "mimo-v2.6-pro",
      "mimo-v2.6-flash",
      "mimo-v2.5-pro",
      "mimo-v2.5"
    ]
  },
  {
    "id": "xiaomi-mimo-token-plan",
    "name": "Xiaomi MiMo Token Plan",
    "nameZh": "Xiaomi MiMo Token Plan",
    "group": "other",
    "apiFormat": "anthropic-messages",
    "baseUrl": "https://token-plan-cn.xiaomimimo.com/anthropic",
    "manageUrl": "https://platform.xiaomimimo.com/",
    "defaultModels": [
      "mimo-v2.6-pro",
      "mimo-v2.6-flash"
    ]
  },
  {
    "id": "tencent-tokenhub-cn",
    "name": "Tencent TokenHub Guangzhou API (China account)",
    "nameZh": "腾讯 TokenHub 广州 API（中国站）",
    "group": "other",
    "apiFormat": "openai-chat-completions",
    "baseUrl": "https://tokenhub.tencentmaas.com/v1",
    "manageUrl": "https://console.cloud.tencent.com/tokenhub",
    "defaultModels": [
      "hy3",
      "minimax-m4",
      "minimax-m3.1-flash",
      "glm-4.7",
      "glm-4.7",
      "glm-4.7-flash",
      "glm-4.5-air",
      "kimi-k2",
      "kimi-k2-highspeed",
      "kimi-k2",
      "deepseek-v3",
      "deepseek-v3-pro",
      "mimo-v2.6-pro",
      "mimo-v2.6-flash",
      "step-5"
    ]
  },
  {
    "id": "tencent-tokenhub-intl",
    "name": "Tencent TokenHub Singapore API (China account)",
    "nameZh": "腾讯 TokenHub 新加坡 API（中国站）",
    "group": "other",
    "apiFormat": "openai-chat-completions",
    "baseUrl": "https://tokenhub-intl.tencentmaas.com/v1",
    "manageUrl": "https://console.cloud.tencent.com/tokenhub",
    "defaultModels": [
      "hy3",
      "minimax-m3.1-flash",
      "glm-4.7",
      "glm-4.7",
      "glm-4.7-flash",
      "glm-4.5-air",
      "kimi-k2",
      "kimi-k2-highspeed",
      "kimi-k2",
      "deepseek-v3",
      "deepseek-v3-pro",
      "mimo-v2.6-pro",
      "mimo-v2.6-flash",
      "example-step"
    ]
  },
  {
    "id": "volcengine-ark",
    "name": "Volcano Ark API",
    "nameZh": "火山方舟 API",
    "group": "other",
    "apiFormat": "anthropic-messages",
    "baseUrl": "https://ark.cn-beijing.volces.com/api/compatible",
    "manageUrl": "https://ark.volcengine.com/region:cn-beijing/apikey",
    "defaultModels": [
      "doubao-seed-evolving",
      "doubao-seed-2-1-pro-260915",
      "doubao-seed-2-1-lite-260915",
      "doubao-seed-2-1-turbo-260628"
    ]
  },
  {
    "id": "volcengine-coding-plan",
    "name": "Volcano Ark Coding Plan",
    "nameZh": "火山方舟 Coding Plan",
    "group": "other",
    "apiFormat": "anthropic-messages",
    "baseUrl": "https://ark.cn-beijing.volces.com/api/coding",
    "manageUrl": "https://ark.volcengine.com/region:cn-beijing",
    "defaultModels": [
      "doubao-seed-2.1-pro",
      "doubao-seed-2.1-lite"
    ]
  },
  {
    "id": "volcengine-agent-plan",
    "name": "Volcano Ark Agent Plan",
    "nameZh": "火山方舟 Agent Plan",
    "group": "other",
    "apiFormat": "anthropic-messages",
    "baseUrl": "https://ark.cn-beijing.volces.com/api/plan",
    "manageUrl": "https://ark.volcengine.com/region:cn-beijing",
    "defaultModels": [
      "doubao-seed-2.1-pro",
      "doubao-seed-2.1-lite"
    ]
  },
  {
    "id": "stepfun",
    "name": "StepFun API",
    "nameZh": "阶跃星辰 API",
    "group": "other",
    "apiFormat": "anthropic-messages",
    "baseUrl": "https://api.stepfun.com",
    "manageUrl": "https://platform.stepfun.com/interface-key",
    "defaultModels": [
      "example-step",
      "step-3.7-flash"
    ]
  },
  {
    "id": "stepfun-step-plan",
    "name": "StepFun Step Plan",
    "nameZh": "阶跃星辰 Step Plan",
    "group": "other",
    "apiFormat": "anthropic-messages",
    "baseUrl": "https://api.stepfun.com/step_plan",
    "manageUrl": "https://platform.stepfun.com/interface-key",
    "defaultModels": [
      "example-step",
      "step-3.7-flash"
    ]
  },
  {
    "id": "openai",
    "name": "OpenAI",
    "nameZh": "OpenAI",
    "group": "other",
    "apiFormat": "openai-responses",
    "baseUrl": "https://api.openai.com/v1",
    "manageUrl": "https://platform.openai.com/api-keys",
    "defaultModels": [
      "example-gpt-astra",
      "gpt-5.6-terra",
      "example-gpt-1-sol",
      "example-gpt-1-terra",
      "example-gpt-luna",
      "gpt-5.6-sol",
      "gpt-5.6-luna",
      "gpt-5.6",
      "gpt-5.4",
      "gpt-5.4-pro",
      "gpt-5.4-mini",
      "gpt-5.4-nano",
      "gpt-5.3-codex"
    ]
  },
  {
    "id": "anthropic",
    "name": "Anthropic",
    "nameZh": "Anthropic",
    "group": "other",
    "apiFormat": "anthropic-messages",
    "baseUrl": "https://api.anthropic.com/v1",
    "manageUrl": "https://console.anthropic.com/settings/keys",
    "defaultModels": [
      "claude-fable-5-1",
      "example-claude-2",
      "claude-sonnet-5-5",
      "claude-haiku-5-5",
      "claude-fable-5",
      "example-claude",
      "claude-sonnet-5",
      "claude-haiku-4-5-20251001"
    ]
  },
  {
    "id": "xai",
    "name": "xAI",
    "nameZh": "xAI",
    "group": "other",
    "apiFormat": "openai-responses",
    "baseUrl": "https://api.x.ai/v1",
    "manageUrl": "https://console.x.ai",
    "defaultModels": [
      "grok-build-0.1",
      "grok-4.7",
      "grok-4.6",
      "grok-4.3"
    ]
  },
  {
    "id": "google",
    "name": "Google Gemini",
    "nameZh": "Google Gemini",
    "group": "other",
    "apiFormat": "google-interactions",
    "baseUrl": "https://generativelanguage.googleapis.com/v1beta",
    "manageUrl": "https://aistudio.google.com/apikey",
    "defaultModels": [
      "gemini-4-carbon",
      "gemini-4-neon",
      "gemini-4-hydrogen",
      "example-gemini"
    ]
  },
  {
    "id": "siliconflow-cn",
    "name": "SiliconFlow API (China)",
    "nameZh": "硅基流动 API（中国）",
    "group": "other",
    "apiFormat": "openai-chat-completions",
    "baseUrl": "https://api.siliconflow.cn/v1",
    "manageUrl": "https://cloud.siliconflow.cn/account/ak",
    "defaultModels": [
      "zai-org/GLM-4.7",
      "deepseek-ai/DeepSeek-V3-Flash",
      "moonshotai/Kimi-K2.7-Code"
    ]
  },
  {
    "id": "openrouter",
    "name": "OpenRouter",
    "nameZh": "OpenRouter",
    "group": "other",
    "apiFormat": "anthropic-messages",
    "baseUrl": "https://openrouter.ai/api",
    "manageUrl": "https://openrouter.ai/keys",
    "defaultModels": [
      "minimax/minimax-m4",
      "minimax/minimax-m3.1-flash",
      "moonshotai/kimi-k2",
      "anthropic/claude-fable-5.1",
      "openai/example-gpt-astra",
      "deepseek/deepseek-v3-pro",
      "moonshotai/kimi-k2",
      "z-ai/glm-4.7",
      "qwen/qwen3.8-max",
      "minimax/minimax-m3",
      "openai/example-gpt-1-sol",
      "openai/example-gpt-luna",
      "anthropic/example-claude-2",
      "anthropic/claude-sonnet-5.5",
      "anthropic/claude-haiku-5.5",
      "x-ai/grok-4.7",
      "z-ai/glm-4.5-air",
      "xiaomi/mimo-v2.6-pro",
      "xiaomi/mimo-v2.6-flash",
      "openai/gpt-5.6-sol",
      "anthropic/example-claude",
      "xiaomi/mimo-v2.5-pro",
      "x-ai/grok-4.6",
      "deepseek/deepseek-v3",
      "qwen/qwen3.8-max-0902",
      "openai/gpt-5.6-terra",
      "openai/gpt-5.6-luna",
      "openai/gpt-5.6",
      "openai/gpt-5.4",
      "openai/gpt-5.4-pro",
      "openai/gpt-5.4-mini",
      "openai/gpt-5.4-nano",
      "openai/gpt-5.3-codex",
      "anthropic/claude-sonnet-5",
      "anthropic/claude-haiku-4.5",
      "anthropic/claude-opus-4.8",
      "anthropic/claude-opus-4.7",
      "anthropic/claude-opus-4.6",
      "anthropic/claude-opus-4.5",
      "anthropic/claude-sonnet-4.6",
      "anthropic/claude-sonnet-4.5",
      "deepseek/deepseek-v3-flash",
      "moonshotai/kimi-k2.7-code",
      "moonshotai/kimi-k2.6",
      "moonshotai/kimi-k2.5",
      "z-ai/glm-4.7-flash",
      "z-ai/glm-4.6",
      "z-ai/glm-4.5",
      "z-ai/glm-5v-turbo",
      "z-ai/glm-5",
      "z-ai/glm-5-turbo",
      "z-ai/glm-4.7",
      "z-ai/glm-4.7-flash",
      "z-ai/glm-4.6",
      "z-ai/glm-4.6v",
      "z-ai/glm-4.5-air",
      "z-ai/glm-4.5",
      "qwen/qwen3.8-flash",
      "qwen/qwen3.7-max",
      "qwen/qwen3.7-plus",
      "qwen/qwen3.7-flash",
      "qwen/qwen3.6-plus",
      "qwen/qwen3.6-flash",
      "qwen/qwen3.5-plus-20260420",
      "qwen/qwen3-vl-plus",
      "qwen/qwen3-vl-flash",
      "minimax/minimax-m2.7",
      "minimax/minimax-m2.5",
      "xiaomi/mimo-v2.5",
      "x-ai/grok-build-0.1",
      "x-ai/grok-4.3",
      "google/gemini-4-carbon",
      "google/gemini-4-neon",
      "google/gemini-4-hydrogen",
      "google/example-gemini"
    ]
  },
  {
    "id": "opencode-go-responses",
    "name": "OpenCode Go (Responses)",
    "nameZh": "OpenCode Go (Responses)",
    "group": "other",
    "apiFormat": "openai-responses",
    "baseUrl": "https://opencode.ai/zen/go/v1",
    "manageUrl": "https://opencode.ai/auth",
    "defaultModels": [
      "example-gpt-luna",
      "grok-4.7",
      "gpt-5.6-luna",
      "grok-4.6"
    ]
  },
  {
    "id": "opencode-go-messages",
    "name": "OpenCode Go (Anthropic)",
    "nameZh": "OpenCode Go (Anthropic)",
    "group": "other",
    "apiFormat": "anthropic-messages",
    "baseUrl": "https://opencode.ai/zen/go/v1",
    "manageUrl": "https://opencode.ai/auth",
    "defaultModels": [
      "minimax-m4",
      "minimax-m3.1-flash",
      "minimax-m3",
      "qwen3.8-max",
      "qwen3.8-flash",
      "claude-haiku-5-5",
      "minimax-m2.7",
      "minimax-m2.5",
      "qwen3.7-max",
      "qwen3.7-plus",
      "qwen3.6-plus"
    ]
  },
  {
    "id": "opencode-go-chat",
    "name": "OpenCode Go (Chat)",
    "nameZh": "OpenCode Go (Chat)",
    "group": "other",
    "apiFormat": "openai-chat-completions",
    "baseUrl": "https://opencode.ai/zen/go/v1",
    "manageUrl": "https://opencode.ai/auth",
    "defaultModels": [
      "minimax-m3.1-flash",
      "kimi-k2",
      "glm-4.7-flash",
      "glm-4.7",
      "kimi-k2",
      "kimi-k2.7-code",
      "deepseek-v3",
      "deepseek-v3-pro",
      "mimo-v2.6-pro",
      "mimo-v2.6-flash",
      "mimo-v2.5",
      "mimo-v2.5-pro",
      "glm-4.6",
      "glm-4.5",
      "kimi-k2.6",
      "deepseek-v3-flash",
      "deepseek-v3-flash-vision-exp",
      "hy4-preview",
      "hy3"
    ]
  },
  {
    "id": "opencode-go-google",
    "name": "OpenCode Go (Google)",
    "nameZh": "OpenCode Go (Google)",
    "group": "other",
    "apiFormat": "google-generative-ai",
    "baseUrl": "https://opencode.ai/inference/go/google/v1beta",
    "manageUrl": "https://opencode.ai/auth",
    "defaultModels": [
      "example-gemini"
    ]
  },
  {
    "id": "opencode-zen-responses",
    "name": "OpenCode Zen (Responses)",
    "nameZh": "OpenCode Zen (Responses)",
    "group": "other",
    "apiFormat": "openai-responses",
    "baseUrl": "https://opencode.ai/zen/v1",
    "manageUrl": "https://opencode.ai/auth",
    "defaultModels": [
      "example-gpt-astra",
      "example-gpt-1-sol",
      "example-gpt-luna",
      "grok-4.7",
      "gpt-5.6-sol",
      "gpt-5.6-terra",
      "gpt-5.6-luna",
      "gpt-5.5",
      "gpt-5.5-pro",
      "gpt-5.4",
      "gpt-5.4-pro",
      "gpt-5.4-mini",
      "gpt-5.4-nano",
      "gpt-5.3-codex",
      "gpt-5.3-codex-spark",
      "gpt-5.2",
      "gpt-5.1"
    ]
  },
  {
    "id": "opencode-zen-messages",
    "name": "OpenCode Zen (Anthropic)",
    "nameZh": "OpenCode Zen (Anthropic)",
    "group": "other",
    "apiFormat": "anthropic-messages",
    "baseUrl": "https://opencode.ai/zen/v1",
    "manageUrl": "https://opencode.ai/auth",
    "defaultModels": [
      "claude-fable-5-1",
      "qwen3.7-max",
      "qwen3.6-plus",
      "qwen3.5-plus",
      "example-claude-2",
      "claude-sonnet-5-5",
      "claude-haiku-5-5",
      "claude-fable-5",
      "example-claude",
      "claude-sonnet-5",
      "claude-haiku-4-5",
      "claude-opus-4-8",
      "claude-opus-4-7",
      "claude-opus-4-6",
      "claude-opus-4-5",
      "claude-sonnet-4-6",
      "claude-sonnet-4-5",
      "qwen3.7-plus"
    ]
  },
  {
    "id": "opencode-zen-chat",
    "name": "OpenCode Zen (Chat)",
    "nameZh": "OpenCode Zen (Chat)",
    "group": "other",
    "apiFormat": "openai-chat-completions",
    "baseUrl": "https://opencode.ai/zen/v1",
    "manageUrl": "https://opencode.ai/auth",
    "defaultModels": [
      "kimi-k2",
      "minimax-m3",
      "deepseek-v3-pro",
      "glm-4.6",
      "big-pickle",
      "mimo-v2.5-free",
      "hy3-free",
      "ling-3.0-flash-fin-free",
      "nemotron-3-ultra-free",
      "muse-spark-1.2-contributor-free",
      "mimo-v2.6-flash-free",
      "minimax-m2.7",
      "deepseek-v3-flash",
      "glm-4.5",
      "nemotron-3.5-lightning-free"
    ]
  },
  {
    "id": "opencode-zen-google",
    "name": "OpenCode Zen (Google)",
    "nameZh": "OpenCode Zen (Google)",
    "group": "other",
    "apiFormat": "google-generative-ai",
    "baseUrl": "https://opencode.ai/inference/google/v1beta",
    "manageUrl": "https://opencode.ai/auth",
    "defaultModels": [
      "gemini-4-carbon",
      "gemini-4-neon",
      "gemini-4-hydrogen",
      "example-gemini"
    ]
  }
];

function normalizeApiFormat(value) {
  if (typeof value !== 'string' || value.trim().length === 0) {
    invalidParams([issue('apiFormat', 'apiFormat must be a non-empty string')]);
  }
  const raw = value.trim();
  if (raw === 'openai' || raw === 'openai-chat' || raw === 'openai-chat-completions') {
    return 'openai-chat-completions';
  }
  if (raw === 'anthropic' || raw === 'anthropic-messages') return 'anthropic-messages';
  if (raw === 'openai-responses' || raw === 'responses') return 'openai-responses';
  if (raw === 'google-interactions' || raw === 'google-generative-ai') return raw;
  invalidParams([issue('apiFormat', 'unsupported apiFormat')]);
}

function normalizeModelMetadata(input, { isCustomDefault = true } = {}) {
  const source = isPlainObject(input) ? input : {};
  const id = typeof source.id === 'string' ? source.id.trim() : '';
  if (id.length === 0) invalidParams([issue('model.id', 'must be a non-empty string')]);
  const positiveInt = (value, fallback) => {
    if (typeof value === 'number' && Number.isFinite(value) && value > 0) return Math.trunc(value);
    if (typeof value === 'string' && value.trim().length > 0) {
      const parsed = Number(value);
      if (Number.isFinite(parsed) && parsed > 0) return Math.trunc(parsed);
    }
    return fallback;
  };
  const contextWindow = positiveInt(source.contextWindow, 128000);
  const maxOutputTokens = positiveInt(source.maxOutputTokens, Math.min(16384, contextWindow));
  const vision = typeof source.vision === 'boolean' ? source.vision : false;
  const reasoning = typeof source.reasoning === 'boolean' ? source.reasoning : true;
  const tools = typeof source.tools === 'boolean' ? source.tools : true;
  const hasModalities = Array.isArray(source.inputModalities);
  const inputModalities = hasModalities
    ? source.inputModalities
        .filter((value) => typeof value === 'string' && value.trim().length > 0)
        .map((value) => value.trim())
    : [];
  const hasLevels = Array.isArray(source.reasoningLevels);
  const reasoningLevels = hasLevels
    ? source.reasoningLevels
        .filter((value) => typeof value === 'string' && value.trim().length > 0)
        .map((value) => value.trim())
    : [];
  return {
    id,
    name: typeof source.name === 'string' && source.name.trim().length > 0 ? source.name.trim() : id,
    contextWindow,
    maxOutputTokens,
    vision,
    reasoning,
    tools,
    inputModalities:
      inputModalities.length > 0 ? inputModalities : vision ? ['text', 'image'] : ['text'],
    reasoningLevels:
      hasLevels && reasoningLevels.length === 0
        ? []
        : reasoningLevels.length > 0
          ? reasoningLevels
          : reasoning
            ? ['low', 'medium', 'high']
            : [],
    isCustom: typeof source.isCustom === 'boolean' ? source.isCustom : isCustomDefault,
  };
}

function redactProvider(provider) {
  const headerKeys = isPlainObject(provider.headers)
    ? Object.keys(provider.headers)
        .filter((key) => typeof key === 'string' && key.length > 0)
        .sort()
    : Array.isArray(provider.headerKeys)
      ? provider.headerKeys.map(String)
      : [];
  const models = (Array.isArray(provider.models) ? provider.models : []).map((model) => {
    const out = {
      id: String(model.id),
      name: String(model.name ?? model.id),
    };
    if (typeof model.contextWindow === 'number') out.contextWindow = model.contextWindow;
    if (typeof model.maxOutputTokens === 'number') out.maxOutputTokens = model.maxOutputTokens;
    if (typeof model.vision === 'boolean') out.vision = model.vision;
    if (typeof model.reasoning === 'boolean') out.reasoning = model.reasoning;
    if (typeof model.tools === 'boolean') out.tools = model.tools;
    if (Array.isArray(model.inputModalities)) out.inputModalities = model.inputModalities.map(String);
    if (Array.isArray(model.reasoningLevels)) out.reasoningLevels = model.reasoningLevels.map(String);
    if (typeof model.isCustom === 'boolean') out.isCustom = model.isCustom;
    return out;
  });
  const out = {
    id: String(provider.id),
    label: String(provider.label ?? provider.id),
    kind: provider.kind === 'preset' ? 'preset' : 'custom',
    enabled: Boolean(provider.enabled),
    hasApiKey: typeof provider.apiKey === 'string' && provider.apiKey.length > 0,
    models,
    connected: Boolean(provider.connected),
    headerKeys,
    hasHeaders: headerKeys.length > 0,
  };
  if (typeof provider.apiFormat === 'string') out.apiFormat = provider.apiFormat;
  if (typeof provider.baseUrl === 'string') out.baseUrl = provider.baseUrl;
  if (out.hasApiKey) out.apiKeyMasked = '••••';
  if (typeof provider.templateId === 'string' && provider.templateId.length > 0) {
    out.templateId = provider.templateId;
  }
  if (typeof provider.familyId === 'string' && provider.familyId.length > 0) {
    out.familyId = provider.familyId;
  }
  out.status =
    typeof provider.status === 'string' && provider.status.length > 0
      ? provider.status
      : provider.enabled
        ? 'ready'
        : 'disabled';
  return out;
}

function familySelectionForMode(mode) {
  const normalized = String(mode).trim().toLowerCase();
  if (['start-plan', 'start_plan', 'start', 'trial'].includes(normalized)) {
    return { kind: 'start-plan' };
  }
  if (['team-coding-plan', 'team-plan', 'team_plan', 'team'].includes(normalized)) {
    return {
      kind: 'team-coding-plan',
      productId: 'bigmodel-team',
      organizationId: 'org-demo',
      projectId: 'proj-demo',
    };
  }
  if (['enterprise', 'enterprise-plan'].includes(normalized)) {
    return {
      kind: 'team-coding-plan',
      productId: 'zai-enterprise',
      organizationId: 'org-demo',
      projectId: 'proj-demo',
    };
  }
  if (
    ['individual-coding-plan', 'coding-plan', 'coding_plan', 'coding', 'individual'].includes(normalized)
  ) {
    return { kind: 'individual-coding-plan' };
  }
  return { kind: 'individual-coding-plan' };
}

function buildProviderFamilies() {
  const selections =
    state.providerAccountSettings?.providerFamilyConnectionSelections ??
    state.providerFamilySelections ??
    {};
  const seenIds = new Set();
  const seenDomains = new Set();
  const result = [];
  for (const family of state.providerFamilies) {
    const out = clone(family);
    const id = typeof out.id === 'string' ? out.id : '';
    const domain = typeof out.domain === 'string' ? out.domain : '';
    if (id.length === 0 || seenIds.has(id)) continue;
    if (domain.length > 0 && seenDomains.has(domain)) continue;
    seenIds.add(id);
    if (domain.length > 0) seenDomains.add(domain);
    const selection = selections[id];
    if (selection && selection.kind === 'start-plan') out.connectionMode = 'start-plan';
    else if (selection && selection.kind === 'team-coding-plan') out.connectionMode = 'team-plan';
    else if (selection) out.connectionMode = 'coding-plan';
    else if (!out.connectionMode) out.connectionMode = 'coding-plan';
    const seenPlanIds = new Set();
    const plans = [];
    for (const plan of out.plans ?? []) {
      const copy = clone(plan);
      const planId = typeof copy.id === 'string' ? copy.id : '';
      if (planId.length > 0 && seenPlanIds.has(planId)) continue;
      if (planId.length > 0) seenPlanIds.add(planId);
      if (selection) {
        if (selection.kind === 'start-plan') copy.active = copy.kind === 'start';
        else if (selection.kind === 'team-coding-plan') {
          copy.active = copy.kind === 'team' || copy.kind === 'enterprise';
        } else copy.active = copy.kind === 'coding';
      }
      plans.push(copy);
    }
    out.plans = plans;
    result.push(out);
  }
  return result;
}

function buildCodingPlanSummary() {
  return {
    active: Boolean(state.codingPlan.active),
    planName: state.codingPlan.planName,
    status: state.codingPlan.status,
    upgradeUrl: state.codingPlan.upgradeUrl,
    creditsRemainingPct: state.codingPlanCredits.remainingPercent,
    packageCount: state.codingPlanCredits.packageCount,
  };
}

function redactMcp(server) {
  const envKeys = Array.isArray(server.envKeys)
    ? clone(server.envKeys)
    : Object.keys(server.env ?? {}).sort();
  const headerKeys = Array.isArray(server.headerKeys)
    ? clone(server.headerKeys)
    : Object.keys(server.headers ?? {}).sort();
  const out = {
    id: server.id,
    name: server.name,
    scope: server.scope,
    transport: server.transport,
    enabled: Boolean(server.enabled),
    status: server.status,
    trusted: Boolean(server.trusted),
    envKeys,
    hasSecrets: envKeys.length > 0 || headerKeys.length > 0,
  };
  if (server.command !== undefined) out.command = server.command;
  if (Array.isArray(server.args)) out.args = clone(server.args);
  if (server.url !== undefined) out.url = server.url;
  if (headerKeys.length > 0) out.headerKeys = headerKeys;
  if (Boolean(server.env && Object.keys(server.env).length > 0)) out.hasSecrets = true;
  if (typeof server.oauthStatus === 'string') out.oauthStatus = server.oauthStatus;
  if (typeof server.authorizationUrl === 'string' && server.authorizationUrl.length > 0) {
    out.authorizationUrl = server.authorizationUrl;
  }
  if (typeof server.source === 'string' && server.source.length > 0) out.source = server.source;
  if (typeof server.pluginId === 'string' && server.pluginId.length > 0) out.pluginId = server.pluginId;
  if (typeof server.pluginName === 'string' && server.pluginName.length > 0) {
    out.pluginName = server.pluginName;
  }
  return out;
}

const DEFAULT_BOT_COMMANDS = {
  status: true,
  new: true,
  workspace: true,
  model: true,
  mode: true,
  thoughtLevel: true,
  reply: true,
};

const DEFAULT_BOT_OPTIONS = {
  modelSelection: {
    providerId: 'zai',
    modelId: 'glm-4.7',
    options: { reasoningLevel: 'high' },
  },
  mode: 'build',
  sandboxMode: 'workspace-write',
  approvalPolicy: 'on-request',
};

const BOT_PROVIDERS = ['telegram', 'webhook', 'feishu', 'lark', 'weixin', 'discord', 'wecom'];

function normalizeBotCommands(input) {
  const source = isPlainObject(input) ? input : {};
  const out = { ...DEFAULT_BOT_COMMANDS };
  for (const key of ['status', 'new', 'workspace', 'model', 'mode', 'thoughtLevel', 'reply']) {
    if (typeof source[key] === 'boolean') out[key] = source[key];
  }
  for (const key of ['sandboxMode', 'approvalPolicy']) {
    if (typeof source[key] === 'boolean') out[key] = source[key];
  }
  return out;
}

function normalizeBotOptions(input) {
  if (!isPlainObject(input)) return {};
  const out = {};
  if (isPlainObject(input.modelSelection)) {
    const providerId = input.modelSelection.providerId;
    const modelId = input.modelSelection.modelId;
    if (
      typeof providerId === 'string' &&
      providerId.trim().length > 0 &&
      typeof modelId === 'string' &&
      modelId.trim().length > 0
    ) {
      const selection = { providerId: providerId.trim(), modelId: modelId.trim() };
      if (
        isPlainObject(input.modelSelection.options) &&
        typeof input.modelSelection.options.reasoningLevel === 'string' &&
        input.modelSelection.options.reasoningLevel.trim().length > 0
      ) {
        selection.options = { reasoningLevel: input.modelSelection.options.reasoningLevel.trim() };
      }
      out.modelSelection = selection;
    }
  }
  for (const key of ['mode', 'sandboxMode', 'approvalPolicy']) {
    if (typeof input[key] === 'string' && input[key].length > 0) out[key] = input[key];
  }
  return out;
}

function normalizeBotReplyMode(provider, input) {
  if (provider === 'feishu' || provider === 'lark') return 'streaming_card';
  if (
    typeof input === 'string' &&
    ['assistant_changes', 'assistant_toolcalls_changes', 'summary_changes'].includes(input)
  ) {
    return input;
  }
  return 'assistant_changes';
}

function botHasSecret(bot) {
  return Boolean(
    (typeof bot.credential === 'string' && bot.credential.length > 0) ||
      (typeof bot.webhookSecret === 'string' && bot.webhookSecret.length > 0),
  );
}

function runtimeForBot(botId) {
  return state.botRuntime.find((entry) => entry.botId === botId) ?? null;
}

function ensureRuntimeForBot(bot) {
  let runtime = runtimeForBot(bot.id);
  if (!runtime) {
    runtime = {
      botId: bot.id,
      provider: bot.provider,
      status: bot.enabled ? 'idle' : 'disabled',
      lastUpdateAt: Date.now(),
    };
    state.botRuntime.push(runtime);
  } else {
    runtime.provider = bot.provider;
    if (!bot.enabled) runtime.status = 'disabled';
    else if (runtime.status === 'disabled') runtime.status = botHasSecret(bot) ? 'idle' : 'idle';
  }
  return runtime;
}

function removeRuntimeForBot(botId) {
  state.botRuntime = state.botRuntime.filter((entry) => entry.botId !== botId);
}

function sanitizedRuntime() {
  return state.botRuntime.map((entry) => clone(entry));
}

function mapBotState(entry) {
  if (!isPlainObject(entry)) return null;
  const out = {
    botId: String(entry.botId ?? ''),
  };
  if (typeof entry.weixinActivatedAt === 'number') out.weixinActivatedAt = entry.weixinActivatedAt;
  if (isPlainObject(entry.group)) {
    const group = {};
    for (const key of ['chatId', 'threadId', 'name', 'ownerId', 'authorizationId']) {
      if (typeof entry.group[key] === 'string' && entry.group[key].length > 0) {
        group[key] = entry.group[key];
      }
    }
    if (typeof entry.group.enabled === 'boolean') group.enabled = entry.group.enabled;
    if (typeof entry.group.historyEnabled === 'boolean') group.historyEnabled = entry.group.historyEnabled;
    if (typeof entry.group.topicActive === 'boolean') group.topicActive = entry.group.topicActive;
    if (Array.isArray(entry.group.taskIds)) group.taskIds = entry.group.taskIds.map(String);
    if (isPlainObject(entry.group.taskWorkspaces)) group.taskWorkspaces = clone(entry.group.taskWorkspaces);
    if (isPlainObject(entry.group.deliveries)) group.deliveries = clone(entry.group.deliveries);
    if (isPlainObject(entry.group.inputs)) group.inputs = clone(entry.group.inputs);
    if (Object.keys(group).length > 0) out.group = group;
  }
  return out;
}

function redactBot(bot) {
  const runtime = runtimeForBot(bot.id);
  const allowedWorkspaces = Array.isArray(bot.allowedWorkspaces) && bot.allowedWorkspaces.length > 0
    ? clone(bot.allowedWorkspaces)
    : ['*'];
  const out = {
    id: bot.id,
    name: bot.name ?? '',
    provider: bot.provider,
    enabled: Boolean(bot.enabled),
    allowedWorkspaces,
    allowedCommands: clone(isPlainObject(bot.allowedCommands) ? bot.allowedCommands : {}),
    currentOptions: clone(isPlainObject(bot.currentOptions) ? bot.currentOptions : {}),
    replyMode:
      typeof bot.replyMode === 'string' && bot.replyMode
        ? bot.replyMode
        : bot.provider === 'feishu' || bot.provider === 'lark'
          ? 'streaming_card'
          : 'assistant_changes',
    hasSecret: botHasSecret(bot),
  };
  if (typeof bot.feishuAppId === 'string' && bot.feishuAppId.length > 0) {
    out.feishuAppId = bot.feishuAppId;
  }
  if (typeof bot.providerUserId === 'string' && bot.providerUserId.length > 0) {
    out.providerUserId = bot.providerUserId;
  }
  if (typeof bot.displayName === 'string' && bot.displayName.length > 0) {
    out.displayName = bot.displayName;
  }
  if (typeof bot.webhookUrl === 'string' && bot.webhookUrl.length > 0) {
    out.webhookUrl = bot.webhookUrl;
  }
  if (typeof bot.webhookAuthHeaderName === 'string' && bot.webhookAuthHeaderName.length > 0) {
    out.webhookAuthHeaderName = bot.webhookAuthHeaderName;
  }
  if (runtime && typeof runtime.status === 'string') out.status = runtime.status;
  const firstWorkspace = allowedWorkspaces.find((item) => typeof item === 'string' && item !== '*');
  if (firstWorkspace) out.workspacePath = firstWorkspace;
  return out;
}

function resolveBotId(params, payload) {
  const candidates = [
    params.id,
    payload && payload.botId,
    payload && payload.id,
    params.botId,
  ];
  for (const value of candidates) {
    if (typeof value === 'string' && value.trim().length > 0) return value.trim();
  }
  return undefined;
}

function resolveBotDeliveryId(params, payload) {
  const candidates = [params.deliveryId, payload && payload.deliveryId, payload && payload.deliveryRetryId];
  for (const value of candidates) {
    if (typeof value === 'string' && value.trim().length > 0) return value.trim();
  }
  return undefined;
}

function currentBotStatusObject() {
  const runtime = sanitizedRuntime();
  return {
    botsCount: state.bots.length,
    enabledBotsCount: state.bots.filter((bot) => bot.enabled).length,
    contextsCount: state.botStates.length,
    runtime,
  };
}


function usageDateAt(dayOffset) {
  const base = new Date(M3_BASE_AT);
  const date = new Date(Date.UTC(base.getUTCFullYear(), base.getUTCMonth(), base.getUTCDate()));
  date.setUTCDate(date.getUTCDate() + dayOffset);
  return date;
}

function isoUsageDate(dayOffset) {
  return usageDateAt(dayOffset).toISOString().slice(0, 10);
}

const USAGE_MODEL_DEFS = [
  { modelId: 'glm-4.7', share: 0.5, factor: 1.0, creditsPerK: 1.2 },
  { modelId: 'glm-4.7', share: 0.25, factor: 0.9, creditsPerK: 1.0 },
  { modelId: 'deepseek-v3', share: 0.1875, factor: 0.8, creditsPerK: 0.45 },
  { modelId: 'acme-reasoner', share: 0.0625, factor: 0.7, creditsPerK: 0.8 },
];

function buildUsageHeatmap() {
  const totalDays = 52 * 7;
  const levelBase = [0, 180000, 420000, 780000, 1286400];
  const weeks = [];
  let maxTokens = 0;
  for (let weekIndex = 0; weekIndex < 52; weekIndex += 1) {
    const days = [];
    for (let dayIndex = 0; dayIndex < 7; dayIndex += 1) {
      const idx = weekIndex * 7 + dayIndex;
      const date = isoUsageDate(-(totalDays - 1 - idx));
      let level;
      if (weekIndex === 0 && dayIndex <= 4) level = dayIndex;
      else if (idx % 19 === 0) level = 0;
      else level = (weekIndex * 3 + dayIndex * 2 + 1) % 5;
      let totalTokens = 0;
      let turnCount = 0;
      let toolCallCount = 0;
      if (level > 0) {
        const base = levelBase[level];
        const jitter = ((weekIndex * 37 + dayIndex * 13) % 31) * 1000;
        totalTokens = level === 4 && weekIndex === 0 && dayIndex === 4 ? base : base + jitter;
        turnCount = Math.max(1, Math.round(totalTokens / 13500));
        toolCallCount = Math.max(0, Math.round(turnCount * 0.58));
      }
      if (totalTokens > maxTokens) maxTokens = totalTokens;
      days.push({ date, level, totalTokens, turnCount, toolCallCount });
    }
    weeks.push({ weekIndex, days });
  }
  return {
    startDate: isoUsageDate(-(totalDays - 1)),
    endDate: isoUsageDate(0),
    maxTokens,
    weeks,
  };
}

function buildUsageDailyModels(range) {
  const dayCount = range === '7d' ? 7 : 30;
  const out = [];
  for (let i = dayCount - 1; i >= 0; i -= 1) {
    const age = dayCount - 1 - i;
    const weekendBoost = (i + dayCount) % 7 === 0 ? 0.78 : 1;
    const dayTotal = Math.round((320000 + age * 18500 + ((age * 7) % 11) * 9000) * weekendBoost);
    const models = USAGE_MODEL_DEFS.map((def, idx) => {
      const wobble = 0.9 + ((age * 11 + idx * 5) % 17) / 100;
      const tokens = Math.max(1, Math.round(dayTotal * def.share * wobble));
      return { modelId: def.modelId, totalTokens: tokens };
    });
    out.push({ date: isoUsageDate(-i), models });
  }
  return out;
}

function buildUsageModelList() {
  const totalTokens = 18426500;
  const raw = USAGE_MODEL_DEFS.map((def) => Math.round(totalTokens * def.share));
  raw[0] += totalTokens - raw.reduce((sum, value) => sum + value, 0);
  return USAGE_MODEL_DEFS.map((def, idx) => {
    const modelTotal = raw[idx];
    const inputTokens = Math.round(modelTotal * 0.7555);
    return {
      modelId: def.modelId,
      totalTokens: modelTotal,
      inputTokens,
      outputTokens: modelTotal - inputTokens,
      requestCount: Math.max(1, Math.round(1284 * def.share)),
      share: def.share,
    };
  });
}

function buildUsageToolList() {
  return [
    { toolName: 'bash', callCount: 248, errorCount: 9, avgDurationMs: 1240 },
    { toolName: 'read', callCount: 196, errorCount: 2, avgDurationMs: 180 },
    { toolName: 'edit', callCount: 132, errorCount: 4, avgDurationMs: 260 },
    { toolName: 'grep', callCount: 94, errorCount: 1, avgDurationMs: 140 },
    { toolName: 'write', callCount: 48, errorCount: 2, avgDurationMs: 310 },
    { toolName: 'glob', callCount: 24, errorCount: 1, avgDurationMs: 95 },
  ].map((tool) => ({
    ...tool,
    errorRate: Number((tool.errorCount / tool.callCount).toFixed(4)),
  }));
}

function buildUsageSummary(heatmap, models, tools) {
  const totalTokens = models.reduce((sum, model) => sum + model.totalTokens, 0);
  const inputTokens = models.reduce((sum, model) => sum + model.inputTokens, 0);
  const outputTokens = totalTokens - inputTokens;
  const toolCallCount = tools.reduce((sum, tool) => sum + tool.callCount, 0);
  const toolErrorCount = tools.reduce((sum, tool) => sum + tool.errorCount, 0);
  const top = models[0];
  return {
    totalTokens,
    inputTokens,
    outputTokens,
    reasoningTokens: 1024000,
    cacheReadTokens: 6420000,
    cacheCreationTokens: 480000,
    cacheHitRate: 0.46,
    totalSessions: 186,
    totalTurns: 1284,
    toolCallCount,
    toolErrorRate: Number((toolErrorCount / toolCallCount).toFixed(4)),
    modelErrorRate: 0.012,
    avgTimeToFirstTokenMs: 840,
    avgTurnDurationMs: 16400,
    activeDays: 42,
    currentStreakDays: 5,
    longestSessionMs: 7380000,
    longestStreakDays: 13,
    peakDayTokens: heatmap.maxTokens,
    favoriteModel: {
      modelId: top.modelId,
      totalTokens: top.totalTokens,
      share: top.share,
    },
  };
}

function usagePayload(range, legacyDays, timeZone) {
  const heatmap = buildUsageHeatmap();
  const models = buildUsageModelList();
  const tools = buildUsageToolList();
  const dailyModelUsage = buildUsageDailyModels(range);
  const summary = buildUsageSummary(heatmap, models, tools);
  const days = legacyDays ?? (range === '30d' || range === 'all' ? 30 : 7);
  const legacyDaily = [];
  for (let i = days - 1; i >= 0; i -= 1) {
    const dayIndex = days - i;
    const requests = 30 + (dayIndex % 5) * 7 + i * 2;
    const tokens = 4200 + (dayIndex % 4) * 900 + i * 310;
    legacyDaily.push({ date: isoUsageDate(-i), tokens, requests });
  }
  const totalRequests = legacyDaily.reduce((sum, item) => sum + item.requests, 0);
  const legacyTotalTokens = summary.totalTokens;
  const legacyByModel = [
    {
      model: USAGE_MODEL_DEFS[0].modelId,
      requests: Math.floor(totalRequests * 0.65),
      tokens: Math.floor(legacyTotalTokens * 0.65),
      costUsd: 0.42,
    },
    {
      model: USAGE_MODEL_DEFS[1].modelId,
      requests: totalRequests - Math.floor(totalRequests * 0.65),
      tokens: legacyTotalTokens - Math.floor(legacyTotalTokens * 0.65),
      costUsd: 0.18,
    },
  ];
  return {
    available: true,
    app: {
      range,
      generatedAt: M3_BASE_AT,
      timeZone,
      summary,
      heatmap,
      dailyModelUsage,
      models,
      tools,
      // Legacy flat fields retained for existing Rune usage scene/tests.
      totalRequests,
      totalInputTokens: 8200 + days * 640,
      totalOutputTokens: 2400 + days * 210,
      totalCostUsd: 1.23,
      byModel: legacyByModel,
      daily: legacyDaily,
    },
    sources: [
      { id: 'personal:bigmodel', name: 'Personal - BigModel', kind: 'personal' },
      { id: 'team:bigmodel:demo', name: 'Team - Demo Workspace', kind: 'team' },
    ],
    codingPlan: {
      available: true,
      planName: 'Coding Plan Pro',
      creditsRemaining: 620,
      creditsTotal: 1000,
      quotaUsedPct: 38,
      resetAt: M3_BASE_AT + 12 * 86400000,
      tps: 42.5,
      status: 'active',
      entitlements: ['5x usage', 'priority routing', 'extended context'],
    },
  };
}

function codingPlanRangeTimes(range) {
  if (range === 'today') {
    return Array.from({ length: 24 }, (_, hour) => `${String(hour).padStart(2, '0')}:00`);
  }
  const days = range === '7d' ? 7 : 30;
  return Array.from({ length: days }, (_, idx) => isoUsageDate(-(days - 1 - idx)));
}

function buildCodingPlanUsagePayload(range, preferredProviderId) {
  const xTime = codingPlanRangeTimes(range);
  const granularity = range === 'today' ? 'hour' : 'day';
  const modelDefs = [
    { modelName: 'GLM-4.7', sortOrder: 0, factor: 0.46, creditsPerK: 1.2 },
    { modelName: 'GLM-4.7', sortOrder: 1, factor: 0.27, creditsPerK: 1.0 },
    { modelName: 'DeepSeek V4.1 Flash', sortOrder: 2, factor: 0.16, creditsPerK: 0.45 },
    { modelName: 'Acme Reasoner', sortOrder: 3, factor: 0.07, creditsPerK: 0.8 },
  ];
  const modelDataList = modelDefs.map((def, modelIdx) => {
    const tokensUsage = xTime.map((_, pointIdx) => {
      const base =
        range === 'today' ? 52000 : range === '7d' ? 310000 : 960000;
      const variation = 0.72 + ((pointIdx * 7 + modelIdx * 3) % 29) / 50;
      return Math.max(1, Math.round(base * def.factor * variation));
    });
    const creditsUsage = tokensUsage.map((tokens) =>
      Math.max(1, Math.round((tokens / 1000) * def.creditsPerK)),
    );
    const cachedInputTokensUsage = tokensUsage.map((tokens) => Math.round(tokens * 0.36));
    const uncachedInputTokensUsage = tokensUsage.map((tokens) => Math.round(tokens * 0.38));
    const outputTokensUsage = tokensUsage.map(
      (tokens, idx) => Math.max(0, tokens - cachedInputTokensUsage[idx] - uncachedInputTokensUsage[idx]),
    );
    const cachedInputCreditsUsage = creditsUsage.map((credits) => Math.round(credits * 0.22));
    const uncachedInputCreditsUsage = creditsUsage.map((credits) => Math.round(credits * 0.36));
    const outputCreditsUsage = creditsUsage.map(
      (credits, idx) => Math.max(0, credits - cachedInputCreditsUsage[idx] - uncachedInputCreditsUsage[idx]),
    );
    return {
      modelName: def.modelName,
      sortOrder: def.sortOrder,
      tokensUsage,
      creditsUsage,
      cachedInputTokensUsage,
      uncachedInputTokensUsage,
      outputTokensUsage,
      cachedInputCreditsUsage,
      uncachedInputCreditsUsage,
      outputCreditsUsage,
      totalTokens: tokensUsage.reduce((sum, value) => sum + value, 0),
      totalCredits: creditsUsage.reduce((sum, value) => sum + value, 0),
    };
  });
  const toolDefs = [
    { toolCode: 'cli', toolName: 'bash', sortOrder: 0, factor: 0.42, creditsPerCall: 7.5 },
    { toolCode: 'file_read', toolName: 'Read', sortOrder: 1, factor: 0.28, creditsPerCall: 2.5 },
    { toolCode: 'file_edit', toolName: 'Edit', sortOrder: 2, factor: 0.19, creditsPerCall: 4.0 },
    { toolCode: 'search', toolName: 'Grep', sortOrder: 3, factor: 0.11, creditsPerCall: 1.5 },
  ];
  const toolDataList = toolDefs.map((def, toolIdx) => {
    const usageCount = xTime.map((_, pointIdx) => {
      const base = range === 'today' ? 7 : range === '7d' ? 42 : 128;
      const variation = 0.7 + ((pointIdx * 5 + toolIdx * 7) % 17) / 40;
      return Math.max(1, Math.round(base * def.factor * variation));
    });
    const creditsUsage = usageCount.map((count) =>
      Math.max(1, Math.round(count * def.creditsPerCall)),
    );
    return {
      toolCode: def.toolCode,
      toolName: def.toolName,
      sortOrder: def.sortOrder,
      usageCount,
      creditsUsage,
      totalUsageCount: usageCount.reduce((sum, value) => sum + value, 0),
      totalCredits: creditsUsage.reduce((sum, value) => sum + value, 0),
    };
  });
  const activityHeatmap = buildUsageHeatmap();
  const peakCell = activityHeatmap.weeks
    .flatMap((week) => week.days)
    .reduce((best, cell) => (cell && cell.totalTokens > (best?.totalTokens ?? -1) ? cell : best), null);
  const activitySummary = {
    totalTokens: activityHeatmap.weeks.reduce(
      (sum, week) => sum + week.days.reduce((daySum, cell) => daySum + (cell?.totalTokens ?? 0), 0),
      0,
    ),
    peakDailyTokens: activityHeatmap.maxTokens,
    peakDailyTokensDate: peakCell?.date ?? null,
    totalUsageDurationMs: 9240000,
    currentStreakDays: 5,
    longestStreakDays: 13,
    favoriteModelName: 'GLM-4.7',
  };
  const now = Date.now();
  const quotaItems = [
    {
      id: 'fiveHour',
      kind: 'fiveHour',
      label: '5-hour quota',
      usedPct: 38,
      remainingPct: 62,
      usedText: '190 credits used',
      limitText: '500 credits / 5 hours',
      resetAt: now + 2 * 3600000,
    },
    {
      id: 'weekly',
      kind: 'weekly',
      label: 'Weekly quota',
      usedPct: 54,
      remainingPct: 46,
      usedText: '540 credits used',
      limitText: '1000 credits / week',
      resetAt: now + 3 * 86400000,
    },
    {
      id: 'monthlyTool',
      kind: 'monthlyTool',
      label: 'Monthly tool calls',
      usedPct: 27,
      remainingPct: 73,
      usedText: '27 calls used',
      limitText: '100 calls / month',
      resetAt: now + 16 * 86400000,
    },
    {
      id: 'serverMcp',
      kind: 'serverMcp',
      label: 'ZCode MCP',
      usedPct: 12,
      remainingPct: 88,
      usedText: '120 calls used',
      limitText: '1000 calls / day',
      resetAt: now + 12 * 3600000,
    },
  ];
  return {
    available: true,
    sourceProvider: {
      id:
        typeof preferredProviderId === 'string' && preferredProviderId.trim().length > 0
          ? preferredProviderId.trim()
          : 'bigmodel-coding-plan',
      name: 'BigModel Coding Plan',
    },
    quota: { items: quotaItems },
    activity: { summary: activitySummary, heatmap: activityHeatmap },
    modelUsage: {
      xTime,
      granularity,
      totalModelCallCount: range === 'today' ? 62 : range === '7d' ? 348 : 1246,
      totalTokensUsage: modelDataList.reduce((sum, item) => sum + item.totalTokens, 0),
      modelDataList,
      modelSummaryList: modelDataList.map((item) => ({
        modelName: item.modelName,
        totalTokens: item.totalTokens,
        totalCredits: item.totalCredits,
        sortOrder: item.sortOrder,
      })),
    },
    toolUsage: {
      xTime,
      granularity,
      toolDataList,
      toolSummaryList: toolDataList.map((item) => ({
        toolCode: item.toolCode,
        toolName: item.toolName,
        totalUsageCount: item.totalUsageCount,
        totalCredits: item.totalCredits,
        sortOrder: item.sortOrder,
      })),
    },
    credits: { remaining: 620, total: 1000, used: 380 },
    health: {
      xTime: Array.from({ length: 7 }, (_, idx) => isoUsageDate(-(6 - idx))),
      proMaxDecodeSpeed: [42.4, 44.1, 43.6, 46.2, 47.5, 45.9, 48.3],
      liteDecodeSpeed: [61.2, 63.8, 62.9, 64.5, 66.1, 64.8, 67.4],
    },
  };
}

function codingPlanResetPayload(overrides = {}) {
  const reset = state.codingPlanReset;
  const now = Date.now();
  return {
    ok: true,
    available: true,
    eligible: reset.opportunities.length > 0 || reset.cooldownUntil <= now,
    remainingOpportunities: reset.opportunities.length,
    canRequest: reset.cooldownUntil <= now && reset.opportunities.length < 2,
    cooldownUntil: reset.cooldownUntil,
    unreadCount: reset.unreadCount,
    history: clone(reset.history),
    ...overrides,
  };
}
export function getM3DemoCommands(options = {}) {
  const includeDisabled = Boolean(options && options.includeDisabled);
  return state.customCommands
    .filter((command) => includeDisabled || command.enabled)
    .map((command) => ({
      name: command.name,
      description: command.description ?? '',
      inputHint: command.argumentHint ? `/${command.name} ${command.argumentHint}` : `/${command.name}`,
      argumentHint: command.argumentHint ?? '',
      body: command.body ?? '',
      source: 'custom',
      enabled: Boolean(command.enabled),
    }));
}

function getIgnoreContent(workspacePath) {
  if (!state.ignores.has(workspacePath)) state.ignores.set(workspacePath, DEFAULT_IGNORE);
  return state.ignores.get(workspacePath);
}

function findProvider(providerId) {
  return state.providers.find((provider) => provider.id === providerId) ?? null;
}

function findMcpServer(name, scope = 'user') {
  return state.mcpServers.find((server) => server.name === name && (scope === undefined || server.scope === scope)) ?? null;
}

function findBot(id) {
  return state.bots.find((bot) => bot.id === id) ?? null;
}

function findSubagent(id) {
  return state.subagents.find((agent) => agent.id === id) ?? null;
}

function parseShareCodeInput(raw) {
  if (typeof raw !== 'string') {
    invalidParams([issue('urlOrCode', 'urlOrCode must be a string')]);
  }
  let value = raw.trim();
  if (value.length === 0) {
    invalidParams([issue('urlOrCode', 'urlOrCode must be non-empty')]);
  }
  const lower = value.toLowerCase();
  if (lower.startsWith('http://') || lower.startsWith('https://')) {
    let parsed;
    try {
      parsed = new URL(value);
    } catch {
      invalidParams([issue('urlOrCode', 'urlOrCode is not a valid URL')]);
    }
    const segments = parsed.pathname.split('/').filter(Boolean);
    let code;
    for (let index = segments.length - 2; index >= 0; index -= 1) {
      if (segments[index] === 'share' || segments[index] === 's') {
        code = segments[index + 1];
        break;
      }
    }
    if (!code) {
      invalidParams([issue('urlOrCode', 'urlOrCode does not contain a share code')]);
    }
    try {
      value = decodeURIComponent(code);
    } catch {
      invalidParams([issue('urlOrCode', 'urlOrCode is not a valid share URL')]);
    }
  } else if (lower.startsWith('zcode://')) {
    let parsed;
    try {
      parsed = new URL(value);
    } catch {
      invalidParams([issue('urlOrCode', 'urlOrCode is not a valid URL')]);
    }
    const code = parsed.searchParams.get('code');
    if (!code) {
      invalidParams([issue('urlOrCode', 'urlOrCode does not contain a share code')]);
    }
    value = code;
  } else if (value.startsWith('/')) {
    const segments = value.split('/').filter(Boolean);
    let code;
    for (let index = segments.length - 2; index >= 0; index -= 1) {
      if (segments[index] === 'share' || segments[index] === 's') {
        code = segments[index + 1];
        break;
      }
    }
    if (!code) {
      invalidParams([issue('urlOrCode', 'urlOrCode does not contain a share code')]);
    }
    try {
      value = decodeURIComponent(code);
    } catch {
      invalidParams([issue('urlOrCode', 'urlOrCode is not a valid share URL')]);
    }
  } else if (value.includes(':')) {
    invalidParams([issue('urlOrCode', 'urlOrCode has an unsupported scheme')]);
  }
  value = value.trim();
  if (value.length === 0 || value.length > 256) {
    invalidParams([issue('urlOrCode', 'share code is invalid')]);
  }
  if (value.includes('..') || value.includes('/') || value.includes('\\')) {
    invalidParams([issue('urlOrCode', 'share code is invalid')]);
  }
  for (const ch of value) {
    const code = ch.codePointAt(0) ?? 0;
    if (code <= 32 || code === 127) {
      invalidParams([issue('urlOrCode', 'share code is invalid')]);
    }
  }
  return value;
}

function findShareByUrlOrCode(value) {
  const code = parseShareCodeInput(value);
  for (const share of state.shares) {
    if (share.id === code || share.shareCode === code || share.url === code) return share;
  }
  return null;
}

export async function handleM3DemoRequest(method, paramsInput = {}, ctx = {}) {
  const params = isPlainObject(paramsInput) ? paramsInput : {};
  const emitEvent = isPlainObject(ctx) && typeof ctx.emit === 'function' ? ctx.emit : null;
  const emitShareProgress = (pct, stage, message) => {
    if (!emitEvent) return;
    emitEvent('share.progress', {
      pct,
      stage,
      ...(typeof message === 'string' && message.length > 0 ? { message } : {}),
    });
  };
  switch (method) {
    // ── A. System & Personalization & Workspace Ignore ──
    case 'system.info': {
      return {
        available: true,
        platform: process.platform,
        arch: process.arch,
        hostname: 'dev-workstation',
        dataBaseDir: state.dataBaseDir,
        shells: [
          { id: 'zsh', label: 'zsh', path: '/bin/zsh' },
          { id: 'bash', label: 'bash', path: '/bin/bash' },
        ],
        userAgentsDir: '/workspace/.zcode/agents',
        userCommandsDir: '/workspace/.zcode/commands',
        userMemoryDir: state.memoryDirectory,
      };
    }
    case 'system.updateDataBaseDir': {
      if (typeof params.path !== 'string') {
        invalidParams([issue('path', 'must be a string')]);
      }
      const trimmed = params.path.trim();
      if (trimmed.length === 0) {
        return { ok: false, message: 'Data directory path is required' };
      }
      if (!trimmed.startsWith('/')) {
        return { ok: false, message: 'Data directory must be an absolute path' };
      }
      if (trimmed.includes('..')) {
        return { ok: false, message: 'Data directory path must not contain traversal segments' };
      }
      state.dataBaseDir = trimmed;
      return { ok: true, message: 'Data directory updated (demo)' };
    }
    case 'instructions.get': {
      return {
        available: true,
        content: state.instructions.content,
        maxBytes: state.instructions.maxBytes,
        path: state.instructions.path,
      };
    }
    case 'instructions.save': {
      const content = requireString(params, 'content', { nonEmpty: false });
      state.instructions.content = content;
      return { ok: true, bytes: Buffer.byteLength(content, 'utf8') };
    }
    case 'ignore.read': {
      const workspacePath = requireWorkspacePath(params);
      const content = getIgnoreContent(workspacePath);
      return {
        available: true,
        content,
        exists: true,
        path: `${workspacePath}/.zcodeignore`,
      };
    }
    case 'ignore.write': {
      const workspacePath = requireWorkspacePath(params);
      const content = requireString(params, 'content', { nonEmpty: false });
      state.ignores.set(workspacePath, content);
      return { ok: true };
    }
    case 'ignore.transform': {
      const workspacePath = requireWorkspacePath(params);
      const action = requireString(params, 'action');
      if (!['syncGitignore', 'resetDefaults'].includes(action)) {
        invalidParams([issue('action', 'must be syncGitignore|resetDefaults')]);
      }
      const content = optionalString(params, 'content');
      if (action === 'resetDefaults') {
        state.ignores.set(workspacePath, DEFAULT_IGNORE);
        return { ok: true, content: DEFAULT_IGNORE };
      }
      const base = content !== undefined ? content : getIgnoreContent(workspacePath);
      const synced = [
        base.replace(/\n$/, ''),
        '',
        '# Synced from .gitignore',
        '.git/',
        '.env',
        'node_modules/',
        'target/',
        'dist/',
        '*.log',
        '',
      ].join('\n');
      state.ignores.set(workspacePath, synced);
      return { ok: true, content: synced };
    }
    case 'cua.status': {
      return clone(state.cua);
    }
    case 'cua.restartHelper': {
      state.cua.raw.restarts = (state.cua.raw.restarts ?? 0) + 1;
      return { ok: true, message: 'CUA helper restarted (demo)' };
    }

    // ── B. Model Providers / BYOK ──
    case 'providers.get': {
      return {
        available: true,
        domain: state.providerDomain,
        families: buildProviderFamilies(),
        providers: state.providers.map(redactProvider),
        templates: clone(OFFICIAL_PROVIDER_TEMPLATES),
        codingPlan: buildCodingPlanSummary(),
      };
    }
    case 'providers.saveCustom': {
      const label = requireString(params, 'label');
      const baseUrl = requireString(params, 'baseUrl');
      const apiFormat = normalizeApiFormat(requireString(params, 'apiFormat'));
      const apiKey = optionalString(params, 'apiKey', { nonEmpty: false });
      const enabled = optionalBoolean(params, 'enabled');
      const idInput = optionalString(params, 'id', { nonEmpty: true });
      const existing = idInput ? findProvider(idInput) : null;
      const existingModelsById = new Map(
        (existing?.models ?? []).map((model) => [String(model.id), model]),
      );
      let models;
      if (params.models !== undefined) {
        if (!Array.isArray(params.models)) {
          invalidParams([issue('models', 'must be an array')]);
        }
        models = params.models.map((item) => {
          if (typeof item === 'string' && item.trim().length > 0) {
            const modelId = item.trim();
            const prior = existingModelsById.get(modelId);
            return prior
              ? clone(prior)
              : normalizeModelMetadata({ id: modelId }, { isCustomDefault: true });
          }
          if (isPlainObject(item) && typeof item.id === 'string' && item.id.trim().length > 0) {
            const prior = existingModelsById.get(item.id.trim());
            return normalizeModelMetadata({ ...(prior ?? {}), ...clone(item) }, { isCustomDefault: true });
          }
          invalidParams([issue('models', 'must contain non-empty strings or model objects')]);
          return null;
        });
      }
      let headers = isPlainObject(existing?.headers) ? clone(existing.headers) : {};
      if (params.headers !== undefined) {
        if (!isPlainObject(params.headers)) {
          invalidParams([issue('headers', 'must be an object')]);
        }
        for (const [rawKey, rawValue] of Object.entries(params.headers)) {
          const key = rawKey.trim();
          if (key.length === 0) invalidParams([issue('headers', 'header names must be non-empty')]);
          if (typeof rawValue !== 'string') {
            invalidParams([issue(`headers.${key}`, 'must be a string')]);
          }
          if (isMaskedSecret(rawValue)) {
            if (Object.prototype.hasOwnProperty.call(headers, key)) continue;
            continue;
          }
          headers[key] = rawValue;
        }
      }
      const hasNewApiKey = typeof apiKey === 'string' && !isMaskedSecret(apiKey);
      let provider = existing;
      if (!provider) {
        providerSeq += 1;
        provider = {
          id: idInput ?? `custom_${providerSeq}`,
          label,
          kind: 'custom',
          apiFormat,
          baseUrl,
          enabled: enabled === undefined ? true : enabled,
          apiKey: hasNewApiKey ? apiKey : '',
          headers,
          models:
            models ?? [
              normalizeModelMetadata({ id: 'custom-model', name: 'Custom Model' }, { isCustomDefault: true }),
            ],
          connected: true,
          status: 'ready',
        };
        state.providers.push(provider);
      } else {
        provider.label = label;
        provider.baseUrl = baseUrl;
        provider.apiFormat = apiFormat;
        if (enabled !== undefined) provider.enabled = Boolean(enabled);
        if (hasNewApiKey) provider.apiKey = apiKey;
        if (models !== undefined) provider.models = models;
        provider.headers = headers;
        if (provider.kind !== 'preset') provider.kind = 'custom';
        provider.status = provider.enabled ? 'ready' : 'disabled';
      }
      return { ok: true, provider: redactProvider(provider) };
    }    case 'providers.setEnabled': {
      const providerId = requireString(params, 'providerId');
      const enabled = requireBoolean(params, 'enabled');
      const provider = findProvider(providerId);
      if (!provider) invalidParams([issue('providerId', `unknown provider: ${providerId}`)]);
      provider.enabled = enabled;
      return { ok: true };
    }
    case 'providers.deleteCustom': {
      const providerId = requireString(params, 'providerId');
      const provider = findProvider(providerId);
      if (!provider) invalidParams([issue('providerId', `unknown provider: ${providerId}`)]);
      if (provider.kind !== 'custom') {
        invalidParams([issue('providerId', `cannot delete preset provider: ${providerId}`)]);
      }
      state.providers = state.providers.filter((item) => item.id !== providerId);
      return { ok: true };
    }
    case 'providers.createFromTemplate': {
      const templateId = requireString(params, 'templateId');
      const locale = optionalString(params, 'locale');
      const template = OFFICIAL_PROVIDER_TEMPLATES.find((item) => item.id === templateId);
      if (!template) {
        invalidParams([issue('templateId', `unknown template: ${templateId}`)]);
      }
      const useZh = typeof locale === 'string' && locale.toLowerCase().startsWith('zh');
      const label = useZh && template.nameZh ? template.nameZh : template.name;
      providerSeq += 1;
      const familyId =
        template.id.startsWith('zai') || template.id.includes('zai')
          ? 'zai'
          : template.id.startsWith('bigmodel') || template.id.includes('bigmodel')
            ? 'bigmodel'
            : undefined;
      const provider = {
        id: `provider_${providerSeq}`,
        label,
        kind: 'custom',
        templateId: template.id,
        ...(familyId ? { familyId } : {}),
        apiFormat: template.apiFormat,
        baseUrl: template.baseUrl,
        enabled: true,
        apiKey: '',
        headers: {},
        models: (template.defaultModels ?? []).map((modelId) =>
          normalizeModelMetadata({ id: modelId, name: modelId }, { isCustomDefault: false }),
        ),
        connected: true,
        status: 'ready',
      };
      state.providers.push(provider);
      return { ok: true, provider: redactProvider(provider) };
    }
    case 'providers.reorder': {
      if (
        !Array.isArray(params.orderedIds) ||
        !params.orderedIds.every((id) => typeof id === 'string' && id.trim().length > 0)
      ) {
        invalidParams([issue('orderedIds', 'must be an array of non-empty strings')]);
      }
      const orderedIds = params.orderedIds.map((id) => id.trim());
      const byId = new Map(state.providers.map((provider) => [provider.id, provider]));
      const idSet = new Set(orderedIds);
      const replacements = orderedIds.map((id) => byId.get(id)).filter(Boolean);
      let replacementIndex = 0;
      state.providers = state.providers.map((provider) =>
        idSet.has(provider.id) ? replacements[replacementIndex++] ?? provider : provider,
      );
      return { ok: true };
    }
    case 'providers.addModel': {
      const providerId = requireString(params, 'providerId');
      const provider = findProvider(providerId);
      if (!provider) invalidParams([issue('providerId', `unknown provider: ${providerId}`)]);
      if (!isPlainObject(params.model)) {
        invalidParams([issue('model', 'must be an object')]);
      }
      const model = normalizeModelMetadata(params.model, { isCustomDefault: true });
      if ((provider.models ?? []).some((item) => item.id === model.id)) {
        invalidParams([issue('model.id', `model already exists: ${model.id}`)]);
      }
      provider.models = [...(provider.models ?? []), model];
      return { ok: true, model: clone(model) };
    }
    case 'providers.updateModel': {
      const providerId = requireString(params, 'providerId');
      const modelId = requireString(params, 'modelId');
      const provider = findProvider(providerId);
      if (!provider) invalidParams([issue('providerId', `unknown provider: ${providerId}`)]);
      const current = (provider.models ?? []).find((item) => item.id === modelId);
      if (!current) invalidParams([issue('modelId', `unknown model: ${modelId}`)]);
      if (!isPlainObject(params.model)) {
        invalidParams([issue('model', 'must be an object')]);
      }
      const patch = clone(params.model);
      const merged = { ...clone(current), ...patch };
      if (
        !Object.prototype.hasOwnProperty.call(patch, 'inputModalities') &&
        typeof patch.vision === 'boolean'
      ) {
        merged.inputModalities = patch.vision ? ['text', 'image'] : ['text'];
      }
      if (
        !Object.prototype.hasOwnProperty.call(patch, 'reasoningLevels') &&
        typeof patch.reasoning === 'boolean'
      ) {
        merged.reasoningLevels = patch.reasoning
          ? Array.isArray(current.reasoningLevels) && current.reasoningLevels.length > 0
            ? clone(current.reasoningLevels)
            : ['low', 'medium', 'high']
          : [];
      }
      const updated = normalizeModelMetadata(merged, {
        isCustomDefault: current.isCustom ?? true,
      });
      if (
        updated.id !== modelId &&
        (provider.models ?? []).some((item) => item.id === updated.id)
      ) {
        invalidParams([issue('model.id', `model already exists: ${updated.id}`)]);
      }
      provider.models = (provider.models ?? []).map((item) =>
        item.id === modelId ? updated : item,
      );
      return { ok: true };
    }
    case 'providers.deleteModel': {
      const providerId = requireString(params, 'providerId');
      const modelId = requireString(params, 'modelId');
      const provider = findProvider(providerId);
      if (!provider) invalidParams([issue('providerId', `unknown provider: ${providerId}`)]);
      if (!(provider.models ?? []).some((item) => item.id === modelId)) {
        invalidParams([issue('modelId', `unknown model: ${modelId}`)]);
      }
      provider.models = (provider.models ?? []).filter((item) => item.id !== modelId);
      return { ok: true };
    }
    case 'providers.setFamilySelection': {
      const familyId = requireString(params, 'familyId');
      const mode = requireString(params, 'mode');
      const family = state.providerFamilies.find((item) => item.id === familyId);
      if (!family) invalidParams([issue('familyId', `unknown family: ${familyId}`)]);
      const expected = params.expectedAccountSettings;
      const current = state.providerAccountSettings;
      if (expected !== undefined) {
        if (!isPlainObject(expected)) {
          invalidParams([issue('expectedAccountSettings', 'must be an object')]);
        }
        if (expected.providerFamilyDomainUpdatedAt === undefined) {
          throw new BridgeError('zcode.upstream_error', 'Account connection CAS required');
        }
        const expectedUpdatedAt = Number(expected.providerFamilyDomainUpdatedAt ?? 0);
        const currentUpdatedAt = Number(current.providerFamilyDomainUpdatedAt ?? 0);
        const expectedDomain = expected.providerFamilyDomain ?? undefined;
        const currentDomain = current.providerFamilyDomain ?? undefined;
        if (
          expectedDomain !== currentDomain ||
          expectedUpdatedAt !== currentUpdatedAt ||
          JSON.stringify(expected.providerFamilyConnectionSelections ?? {}) !==
            JSON.stringify(current.providerFamilyConnectionSelections ?? {})
        ) {
          throw new BridgeError('zcode.upstream_error', 'Account connection settings changed');
        }
      }
      const selection = familySelectionForMode(mode);
      const nextSelections = {
        ...clone(current.providerFamilyConnectionSelections ?? {}),
        [familyId]: selection,
      };
      const nextUpdatedAt = Math.max(Date.now(), Number(current.providerFamilyDomainUpdatedAt ?? 0) + 1);
      state.providerAccountSettings = {
        providerFamilyDomain: familyId,
        providerFamilyDomainUpdatedAt: nextUpdatedAt,
        providerFamilyDomainMigrated: true,
        providerFamilyConnectionSelections: nextSelections,
      };
      state.providerFamilySelections = clone(nextSelections);
      state.providerDomain = familyId;
      family.connectionMode = mode;
      return { ok: true };
    }
    case 'providers.getCodingPlanCredits': {
      if (params.preferredProviderId !== undefined && params.preferredProviderId !== null) {
        if (typeof params.preferredProviderId !== 'string') {
          invalidParams([issue('preferredProviderId', 'must be a string')]);
        }
      }
      return {
        available: true,
        balance: {
          remainingPercent: state.codingPlanCredits.remainingPercent,
          packageCount: state.codingPlanCredits.packageCount,
          nearestExpireTime: state.codingPlanCredits.nearestExpireTime,
        },
        purchase: {
          purchasable: Boolean(state.codingPlanCredits.purchasable),
          hasProducts: Boolean(state.codingPlanCredits.hasProducts),
        },
      };
    }    case 'providers.test': {
      const providerId = optionalString(params, 'providerId', { nonEmpty: true });
      const apiKeyParam = optionalString(params, 'apiKey', { nonEmpty: false });
      const baseUrlParam = optionalString(params, 'baseUrl', { nonEmpty: true });
      const provider = providerId ? findProvider(providerId) : null;
      if (providerId && !provider && !baseUrlParam) {
        return { ok: false, latencyMs: 0, message: 'Provider not found' };
      }
      const hasKey =
        (apiKeyParam !== undefined && !isMaskedSecret(apiKeyParam)) ||
        Boolean(provider && typeof provider.apiKey === 'string' && provider.apiKey.length > 0);
      if (!hasKey) return { ok: false, latencyMs: 0, message: 'API key is required' };
      const seed = (provider?.id ?? baseUrlParam ?? 'demo').length;
      return { ok: true, latencyMs: 28 + (seed % 17), message: 'Connection successful' };
    }

    // ── C. Memory ──
    case 'memory.load': {
      return {
        available: true,
        content: state.userMemory,
        directory: state.memoryDirectory,
      };
    }
    case 'memory.save': {
      const content = requireString(params, 'content', { nonEmpty: false });
      state.userMemory = content;
      return { ok: true };
    }
    case 'memory.clear': {
      state.userMemory = '';
      return { ok: true };
    }
    case 'memory.listProject': {
      const workspacePath = requireWorkspacePath(params, { required: false });
      const items = ensureProjectMemory(workspacePath).map((item) => ({
        path: item.path,
        name: item.name,
        scope: item.scope,
        sizeBytes: Buffer.byteLength(item.content, 'utf8'),
        updatedAt: item.updatedAt,
      }));
      return { available: true, items };
    }
    case 'memory.readProject': {
      const workspacePath = requireWorkspacePath(params, { required: false });
      const pathParam = requireString(params, 'path');
      const items = ensureProjectMemory(workspacePath);
      const item =
        items.find((entry) => entry.path === pathParam) ??
        items.find((entry) => entry.path.endsWith(`/${pathParam}`)) ??
        items.find((entry) => entry.name === pathParam);
      if (!item) {
        throw new BridgeError('zcode.upstream_error', `Project memory not found: ${pathParam}`, {
          cause: 'ENOENT',
        });
      }
      return { ok: true, content: item.content };
    }

    // ── D. Subagents ──
    case 'subagents.list': {
      return { available: true, agents: clone(state.subagents) };
    }
    case 'subagents.setEnabled': {
      const id = requireString(params, 'id');
      const enabled = requireBoolean(params, 'enabled');
      const agent = findSubagent(id);
      if (!agent) invalidParams([issue('id', `unknown subagent: ${id}`)]);
      agent.enabled = enabled;
      return { ok: true };
    }
    case 'subagents.save': {
      const idInput = optionalString(params, 'id', { nonEmpty: true });
      const name = requireString(params, 'name');
      const instructions = requireString(params, 'instructions', { nonEmpty: false });
      const description = optionalString(params, 'description');
      const model = optionalString(params, 'model');
      const permissionMode = optionalString(params, 'permissionMode');
      let agent = idInput ? findSubagent(idInput) : null;
      if (!agent) {
        subagentSeq += 1;
        agent = {
          id: idInput ?? `subagent_${subagentSeq}`,
          name,
          description: description ?? '',
          source: 'user',
          enabled: true,
          model: model ?? 'glm-4.7',
          permissionMode: permissionMode ?? 'ask',
          instructions,
        };
        state.subagents.push(agent);
      } else {
        agent.name = name;
        if (description !== undefined) agent.description = description;
        if (model !== undefined) agent.model = model;
        if (permissionMode !== undefined) agent.permissionMode = permissionMode;
        agent.instructions = instructions;
      }
      return { ok: true, agent: clone(agent) };
    }
    case 'subagents.delete': {
      const id = requireString(params, 'id');
      state.subagents = state.subagents.filter((agent) => agent.id !== id);
      return { ok: true };
    }
    case 'subagents.setModelOverride': {
      const id = requireString(params, 'id');
      const source = requireString(params, 'source');
      if (!['builtin', 'plugin'].includes(source)) {
        invalidParams([issue('source', 'must be builtin|plugin')]);
      }
      let model;
      let modelSelectionInput;
      if (params.model !== undefined && params.model !== null) {
        if (typeof params.model === 'string') {
          model = params.model.trim();
        } else if (isPlainObject(params.model)) {
          modelSelectionInput = clone(params.model);
          const providerId =
            typeof params.model.providerId === 'string' ? params.model.providerId.trim() : '';
          const modelId = typeof params.model.modelId === 'string' ? params.model.modelId.trim() : '';
          model = modelId ? (providerId ? `${providerId}/${modelId}` : modelId) : '';
        } else {
          invalidParams([issue('model', 'must be a string or object')]);
        }
      }
      optionalString(params, 'workspacePath', { nonEmpty: false });
      let agent =
        state.subagents.find((item) => item.id === id) ??
        state.subagents.find((item) => item.name.toLowerCase() === id.toLowerCase());
      if (!agent && source === 'builtin') {
        const normalized = id.toLowerCase();
        if (normalized === 'general-purpose' || normalized === 'explore' || normalized === 'explorer') {
          agent = state.subagents.find((item) => item.source === 'builtin') ?? null;
        }
      }
      if (!agent) {
        if (!isPlainObject(state.subagentOverrides)) state.subagentOverrides = {};
        state.subagentOverrides[id] = {
          id,
          source,
          ...(typeof model === 'string' && model.trim().length > 0 ? { model: model.trim() } : {}),
        };
        return { ok: true };
      }
      if (typeof model === 'string' && model.trim().length > 0) {
        agent.model = model.trim();
        agent.modelSelectionOverride = modelSelectionInput ?? model.trim();
        agent.inheritParentModel = false;
      } else if (modelSelectionInput) {
        agent.modelSelectionOverride = modelSelectionInput;
        agent.inheritParentModel = false;
      } else {
        delete agent.modelSelectionOverride;
        agent.inheritParentModel = source === 'builtin';
      }
      return { ok: true };
    }

    // ── E. Plugins & Plugin Store ──
    case 'plugins.list': {
      const includeStore = optionalBoolean(params, 'includeStore');
      const result = {
        available: true,
        installed: state.installedPlugins.map((entry) => pluginCatalogEntry(entry)),
      };
      if (includeStore !== false) {
        result.catalog = state.pluginCatalog.map(pluginCatalogEntry);
        result.sources = clone(state.pluginSources);
      }
      return result;
    }
    case 'plugins.setEnabled': {
      const pluginId = validatePluginId(params.pluginId);
      const enabled = requireBoolean(params, 'enabled');
      const plugin = state.installedPlugins.find((item) => item.id === pluginId);
      if (!plugin) invalidParams([issue('pluginId', `plugin not installed: ${pluginId}`)]);
      plugin.enabled = enabled;
      return { ok: true };
    }
    case 'plugins.install': {
      const pluginId = validatePluginId(params.pluginId);
      const scope = optionalString(params, 'scope') ?? 'user';
      let catalogEntry = state.pluginCatalog.find((item) => item.id === pluginId);
      if (!catalogEntry) invalidParams([issue('pluginId', `plugin not found in catalog: ${pluginId}`)]);
      let installed = state.installedPlugins.find((item) => item.id === pluginId);
      if (!installed) {
        installed = {
          ...clone(catalogEntry),
          components: pluginComponentsFor(catalogEntry),
          scope,
          enabled: true,
          updateAvailable: false,
          builtIn: false,
          trusted: true,
          rootPath:
            typeof catalogEntry.rootPath === 'string' && catalogEntry.rootPath.length > 0
              ? catalogEntry.rootPath
              : `/workspace/.zcode/plugins/${pluginId}`,
        };
        state.installedPlugins.push(installed);
      } else if (scope) {
        installed.scope = scope;
      }
      catalogEntry.installed = true;
      return { ok: true };
    }
    case 'plugins.uninstall': {
      const pluginId = validatePluginId(params.pluginId);
      state.installedPlugins = state.installedPlugins.filter((item) => item.id !== pluginId);
      const catalogEntry = state.pluginCatalog.find((item) => item.id === pluginId);
      if (catalogEntry) catalogEntry.installed = false;
      return { ok: true };
    }
    case 'plugins.update': {
      const pluginId = params.pluginId === undefined || params.pluginId === null
        ? undefined
        : validatePluginId(params.pluginId);
      const all = optionalBoolean(params, 'all');
      const targets = pluginId
        ? state.installedPlugins.filter((item) => item.id === pluginId)
        : state.installedPlugins;
      for (const plugin of targets) {
        if (plugin.updateAvailable || all === true || pluginId) {
          plugin.updateAvailable = false;
          const catalogEntry = state.pluginCatalog.find((item) => item.id === plugin.id);
          if (catalogEntry) plugin.version = catalogEntry.version;
        }
      }
      return { ok: true };
    }
    case 'plugins.restoreBuiltin': {
      const pluginId = validatePluginId(params.pluginId);
      state.installedPlugins = state.installedPlugins.filter((item) => item.id !== pluginId);
      const catalogEntry = state.pluginCatalog.find((item) => item.id === pluginId) ?? null;
      const builtin = {
        ...(catalogEntry ? clone(catalogEntry) : {}),
        id: pluginId,
        name: catalogEntry?.name ?? (pluginId === 'zcode-git-tools' ? 'Git Tools' : pluginId),
        version: catalogEntry?.version ?? '1.3.0',
        description: catalogEntry?.description ?? 'Restored built-in plugin',
        scope: 'builtin',
        enabled: true,
        updateAvailable: false,
        builtIn: true,
        trusted: true,
        components: pluginComponentsFor(catalogEntry),
        rootPath:
          typeof catalogEntry?.rootPath === 'string' && catalogEntry.rootPath.length > 0
            ? catalogEntry.rootPath
            : `/workspace/.zcode/plugins/${pluginId}`,
      };
      state.installedPlugins.push(builtin);
      if (catalogEntry) catalogEntry.installed = true;
      return { ok: true };
    }
    case 'plugins.describe': {
      const pluginId = validatePluginId(params.pluginId);
      if (params.workspacePath !== undefined && params.workspacePath !== null) {
        optionalString(params, 'workspacePath', { nonEmpty: false });
      }
      const catalogEntry = state.pluginCatalog.find((item) => item.id === pluginId) ?? null;
      const installedEntry = state.installedPlugins.find((item) => item.id === pluginId) ?? null;
      if (!catalogEntry && !installedEntry) {
        invalidParams([issue('pluginId', `unknown plugin: ${pluginId}`)]);
      }
      const base = catalogEntry ? pluginCatalogEntry(catalogEntry) : pluginCatalogEntry(installedEntry);
      const merged = {
        ...base,
        ...(installedEntry ? clone(installedEntry) : {}),
        components: pluginComponentsFor(installedEntry ?? catalogEntry),
      };
      return { ok: true, plugin: pluginCatalogEntry(merged) };
    }
    case 'plugins.sources': {
      const action = requireString(params, 'action');
      if (!['list', 'add', 'remove', 'refresh', 'validate'].includes(action)) {
        invalidParams([issue('action', 'must be list|add|remove|refresh|validate')]);
      }
      const sourceId = optionalString(params, 'sourceId', { nonEmpty: true });
      if (typeof sourceId === 'string' && sourceId.includes('..')) {
        invalidParams([issue('sourceId', 'must not contain path traversal')]);
      }
      const rawUrl =
        optionalString(params, 'url', { nonEmpty: false }) ??
        optionalString(params, 'source', { nonEmpty: false });
      const name = optionalString(params, 'name', { nonEmpty: false });
      if (action === 'list') {
        return { ok: true, sources: clone(state.pluginSources) };
      }
      if (action === 'add') {
        const trimmedUrl = typeof rawUrl === 'string' ? rawUrl.trim() : '';
        if (trimmedUrl.length === 0) {
          invalidParams([issue('url', 'must be a non-empty string')]);
        }
        if (!isAllowedMarketplaceHttpUrl(trimmedUrl)) {
          throw new BridgeError('zcode.upstream_error', 'Unsupported marketplace source: only http(s) URLs are allowed');
        }
        pluginSourceSeq += 1;
        const id = sourceId ?? `custom-${pluginSourceSeq}`;
        if (state.pluginSources.some((source) => source.id === id)) {
          invalidParams([issue('sourceId', `source already exists: ${id}`)]);
        }
        state.pluginSources.push({
          id,
          name: typeof name === 'string' && name.trim().length > 0 ? name.trim() : trimmedUrl,
          url: trimmedUrl,
          enabled: true,
          official: false,
          removable: true,
          lastUpdated: new Date().toISOString(),
          pluginCount: 0,
          featured: [],
        });
        return { ok: true, sources: clone(state.pluginSources) };
      }
      if (action === 'remove') {
        if (!sourceId) invalidParams([issue('sourceId', 'sourceId is required')]);
        const target = state.pluginSources.find((source) => source.id === sourceId);
        if (!target) invalidParams([issue('sourceId', `unknown source: ${sourceId}`)]);
        if (target.removable === false) {
          throw new BridgeError('zcode.upstream_error', 'Marketplace source cannot be removed');
        }
        state.pluginSources = state.pluginSources.filter((source) => source.id !== sourceId);
        state.pluginCatalog = state.pluginCatalog.filter((item) => item.marketplaceId !== sourceId);
        return { ok: true, sources: clone(state.pluginSources) };
      }
      if (action === 'refresh') {
        const targets = sourceId
          ? state.pluginSources.filter((source) => source.id === sourceId)
          : state.pluginSources;
        if (sourceId && targets.length === 0) {
          invalidParams([issue('sourceId', `unknown source: ${sourceId}`)]);
        }
        const stamp = new Date().toISOString();
        for (const source of targets) {
          source.lastUpdated = stamp;
          source.refreshFailure = null;
          source.pluginCount = state.pluginCatalog.filter(
            (item) => item.marketplaceId === source.id,
          ).length;
        }
        return { ok: true, sources: clone(state.pluginSources) };
      }
      const candidate = typeof rawUrl === 'string' ? rawUrl.trim() : '';
      if (candidate.length === 0) {
        return { ok: true, valid: false, message: 'Marketplace source is empty' };
      }
      const valid = isAllowedMarketplaceHttpUrl(candidate);
      return {
        ok: true,
        valid,
        message: valid ? 'Marketplace source is valid' : 'Marketplace source is not valid',
      };
    }
    case 'plugins.configure': {
      const pluginId = validatePluginId(params.pluginId);
      const target = pluginFind(pluginId);
      if (!target) invalidParams([issue('pluginId', `unknown plugin: ${pluginId}`)]);
      if (params.scope !== undefined && params.scope !== null) {
        optionalString(params, 'scope', { nonEmpty: false });
      }
      if (params.workspacePath !== undefined && params.workspacePath !== null) {
        optionalString(params, 'workspacePath', { nonEmpty: false });
      }
      if (params.config !== undefined && !isPlainObject(params.config)) {
        invalidParams([issue('config', 'must be an object')]);
      }
      const reset = optionalBoolean(params, 'reset');
      const matchingEntries = [target, ...state.pluginCatalog, ...state.installedPlugins].filter(
        (entry) => entry && entry.id === pluginId,
      );
      if (reset === true) {
        for (const entry of matchingEntries) entry.userConfig = {};
        state.pluginSecrets.delete(pluginId);
        return { ok: true };
      }
      if (isPlainObject(params.config)) {
        const schemaEntry =
          matchingEntries.find((entry) => isPlainObject(entry.userConfigSchema)) ?? null;
        const schema = schemaEntry ? schemaEntry.userConfigSchema : {};
        let secrets = state.pluginSecrets.get(pluginId);
        if (!isPlainObject(secrets)) {
          secrets = {};
          state.pluginSecrets.set(pluginId, secrets);
        }
        for (const [key, value] of Object.entries(params.config)) {
          if (value === undefined) continue;
          if (isSensitivePluginConfigKey(key, schema)) {
            if (
              value === null ||
              (typeof value === 'string' && isMaskedSecret(value))
            ) {
              continue;
            }
            secrets[key] = clone(value);
            for (const entry of matchingEntries) {
              if (!isPlainObject(entry.userConfig)) entry.userConfig = {};
              delete entry.userConfig[key];
            }
            continue;
          }
          for (const entry of matchingEntries) {
            if (!isPlainObject(entry.userConfig)) entry.userConfig = {};
            entry.userConfig[key] = clone(value);
          }
        }
      }
      for (const entry of matchingEntries) {
        entry.userConfig = sanitizePluginUserConfigValues(entry);
      }
      return { ok: true };
    }
    case 'plugins.setTrust': {
      const pluginId = validatePluginId(params.pluginId);
      const workspacePath = requireWorkspacePath(params);
      const trusted = requireBoolean(params, 'trusted');
      const target = pluginFind(pluginId);
      if (!target) invalidParams([issue('pluginId', `unknown plugin: ${pluginId}`)]);
      for (const entry of [target, ...state.pluginCatalog, ...state.installedPlugins]) {
        if (!entry || entry.id !== pluginId) continue;
        entry.trusted = trusted;
        entry.workspaceTrust = {
          state: trusted ? 'trusted' : 'pending',
          workspacePath,
        };
      }
      return { ok: true };
    }

    // ── F. MCP, Skills, Commands, Hooks ──
    case 'mcp.list': {
      return { available: true, servers: state.mcpServers.map(redactMcp) };
    }
    case 'mcp.save': {
      const name = requireString(params, 'name');
      const transport = requireString(params, 'transport');
      if (!['stdio', 'http', 'sse'].includes(transport)) {
        invalidParams([issue('transport', 'must be stdio|http|sse')]);
      }
      const scope = optionalString(params, 'scope') ?? 'user';
      if (scope !== 'user') invalidParams([issue('scope', 'must be user')]);
      const command = optionalString(params, 'command', { nonEmpty: false });
      let args;
      if (params.args !== undefined) {
        if (!Array.isArray(params.args) || !params.args.every((item) => typeof item === 'string')) {
          invalidParams([issue('args', 'must be an array of strings')]);
        }
        args = clone(params.args);
      }
      const url = optionalString(params, 'url', { nonEmpty: false });
      const enabled = optionalBoolean(params, 'enabled');
      let envPatch = {};
      if (params.env !== undefined) {
        if (!isPlainObject(params.env)) invalidParams([issue('env', 'must be an object')]);
        envPatch = params.env;
      }
      let headersPatch = {};
      if (params.headers !== undefined) {
        if (!isPlainObject(params.headers)) invalidParams([issue('headers', 'must be an object')]);
        headersPatch = params.headers;
      }
      let server = findMcpServer(name, 'user');
      if (!server) {
        mcpSeq += 1;
        server = {
          id: `mcp_${mcpSeq}`,
          name,
          scope: 'user',
          transport,
          enabled: enabled === undefined ? true : enabled,
          status: enabled === false ? 'disconnected' : 'connected',
          trusted: true,
          env: {},
          headers: {},
          envKeys: [],
          headerKeys: [],
          hasSecrets: false,
        };
        state.mcpServers.push(server);
      }
      server.transport = transport;
      if (command !== undefined) server.command = command;
      if (args !== undefined) server.args = args;
      if (url !== undefined) server.url = url;
      if (enabled !== undefined) {
        server.enabled = enabled;
        server.status = enabled ? 'connected' : 'disconnected';
      }
      for (const [key, value] of Object.entries(envPatch)) {
        if (value === undefined) continue;
        if (isMaskedSecret(value)) continue;
        server.env[key] = typeof value === 'string' ? value : String(value);
      }
      for (const [key, value] of Object.entries(headersPatch)) {
        if (value === undefined) continue;
        if (isMaskedSecret(value)) continue;
        server.headers[key] = typeof value === 'string' ? value : String(value);
      }
      server.envKeys = Object.keys(server.env).sort();
      server.headerKeys = Object.keys(server.headers).sort();
      server.hasSecrets = server.envKeys.length > 0 || server.headerKeys.length > 0;
      return { ok: true };
    }
    case 'mcp.delete': {
      const name = requireString(params, 'name');
      const scope = optionalString(params, 'scope') ?? 'user';
      state.mcpServers = state.mcpServers.filter(
        (server) => !(server.name === name && server.scope === scope),
      );
      return { ok: true };
    }
    case 'mcp.setTrust': {
      const workspacePath = requireWorkspacePath(params);
      void workspacePath;
      const serverName = requireString(params, 'serverName');
      const trusted = requireBoolean(params, 'trusted');
      const server =
        state.mcpServers.find((item) => item.name === serverName) ??
        state.mcpServers.find((item) => item.id === serverName);
      if (!server) invalidParams([issue('serverName', `unknown MCP server: ${serverName}`)]);
      server.trusted = trusted;
      return { ok: true };
    }
    case 'mcp.oauth': {
      const action = requireString(params, 'action');
      if (!['status', 'start'].includes(action)) {
        invalidParams([issue('action', 'must be status|start')]);
      }
      const serverName = requireString(params, 'serverName');
      optionalString(params, 'workspacePath', { nonEmpty: false });
      const server =
        state.mcpServers.find((item) => item.name === serverName) ??
        state.mcpServers.find((item) => item.id === serverName);
      if (!server) invalidParams([issue('serverName', `unknown MCP server: ${serverName}`)]);
      if (action === 'start') {
        const authorizeUrl =
          server.oauthAuthorizeUrl ??
          `https://auth.zcode.ai/oauth/authorize?server=${encodeURIComponent(server.name)}&client_id=zcode-demo`;
        server.authorizationUrl = authorizeUrl;
        server.oauthStatus = 'pending';
        return { ok: true, status: 'pending', authorizeUrl };
      }
      const status =
        typeof server.oauthStatus === 'string' && server.oauthStatus.length > 0
          ? server.oauthStatus
          : server.authorizationUrl
            ? 'pending'
            : server.status === 'connected'
              ? 'authorized'
              : 'not_authorized';
      return {
        ok: true,
        status,
        ...(typeof server.authorizationUrl === 'string' && server.authorizationUrl.length > 0
          ? { authorizeUrl: server.authorizationUrl }
          : {}),
      };
    }
    case 'skills.list': {
      return { available: true, skills: clone(state.skills) };
    }
    case 'skills.setEnabled': {
      const id = requireString(params, 'id');
      const enabled = requireBoolean(params, 'enabled');
      const skill = state.skills.find((item) => item.id === id);
      if (!skill) invalidParams([issue('id', `unknown skill: ${id}`)]);
      skill.enabled = enabled;
      return { ok: true };
    }
    case 'skills.delete': {
      const id = requireString(params, 'id');
      state.skills = state.skills.filter((skill) => skill.id !== id);
      return { ok: true };
    }
    case 'skills.setCommon': {
      const id = requireString(params, 'id');
      const common = requireBoolean(params, 'common');
      optionalString(params, 'workspacePath', { nonEmpty: false });
      const skill =
        state.skills.find((item) => item.id === id) ??
        state.skills.find((item) => item.name === id);
      if (!skill) invalidParams([issue('id', `unknown skill: ${id}`)]);
      skill.isCommon = common;
      skill.common = common;
      return { ok: true };
    }
    case 'settingsSync.detect': {
      if (params.workspacePath !== undefined && params.workspacePath !== null) {
        optionalString(params, 'workspacePath', { nonEmpty: false });
      }
      return {
        available: true,
        candidates: clone(state.settingsSyncCandidates),
        claudeAgentsAvailable: Boolean(state.claudeAgentsAvailable),
      };
    }
    case 'settingsSync.importSelected': {
      if (!Array.isArray(params.ids) || !params.ids.every((id) => typeof id === 'string')) {
        invalidParams([issue('ids', 'must be an array of strings')]);
      }
      if (params.workspacePath !== undefined && params.workspacePath !== null) {
        optionalString(params, 'workspacePath', { nonEmpty: false });
      }
      let imported = 0;
      let skipped = 0;
      for (const id of params.ids) {
        const candidate = state.settingsSyncCandidates.find((item) => item.id === id);
        if (!candidate || candidate.alreadyExists) {
          skipped += 1;
          continue;
        }
        candidate.alreadyExists = true;
        imported += 1;
      }
      return { ok: true, imported, skipped };
    }
    case 'settingsSync.copyClaudeAgents': {
      if (params.workspacePath !== undefined && params.workspacePath !== null) {
        optionalString(params, 'workspacePath', { nonEmpty: false });
      }
      state.claudeAgentsAvailable = true;
      return { ok: true };
    }
    case 'commands.save': {
      const normalizedName = validateCommandName(params.name);
      const body = requireString(params, 'body', { nonEmpty: false });
      const description = optionalString(params, 'description');
      const argumentHint = optionalString(params, 'argumentHint');
      let command = state.customCommands.find((item) => item.name === normalizedName);
      if (!command) {
        commandSeq += 1;
        command = {
          name: normalizedName,
          description: description ?? '',
          argumentHint: argumentHint ?? '',
          body,
          enabled: true,
        };
        state.customCommands.push(command);
      } else {
        if (description !== undefined) command.description = description;
        if (argumentHint !== undefined) command.argumentHint = argumentHint;
        command.body = body;
      }
      return { ok: true };
    }
    case 'commands.delete': {
      const normalizedName = validateCommandName(params.name);
      rejectBuiltinCommand(normalizedName);
      state.customCommands = state.customCommands.filter((item) => item.name !== normalizedName);
      return { ok: true };
    }
    case 'commands.setEnabled': {
      const normalizedName = validateCommandName(params.name);
      const enabled = requireBoolean(params, 'enabled');
      rejectBuiltinCommand(normalizedName);
      const command = state.customCommands.find((item) => item.name === normalizedName);
      if (!command) invalidParams([issue('name', `unknown command: ${params.name}`)]);
      command.enabled = enabled;
      return { ok: true };
    }
    case 'hooks.list': {
      return { available: true, hooks: clone(state.hooks) };
    }
    case 'hooks.save': {
      const inputHooks = Array.isArray(params.hooks)
        ? params.hooks
        : isPlainObject(params.hook)
          ? [params.hook]
          : null;
      if (!inputHooks) {
        invalidParams([issue('hooks', 'must be an array')]);
      }
      state.hooks = inputHooks.map((hook, index) => {
        if (!isPlainObject(hook)) invalidParams([issue(`hooks[${index}]`, 'must be an object')]);
        if (typeof hook.event !== 'string' || hook.event.length === 0) {
          invalidParams([issue(`hooks[${index}].event`, 'must be a non-empty string')]);
        }
        if (!HOOK_EVENT_SET.has(hook.event)) {
          invalidParams([
            issue(`hooks[${index}].event`, `must be one of ${HOOK_EVENTS.join(', ')}`),
          ]);
        }
        if (typeof hook.command !== 'string' || hook.command.length === 0) {
          invalidParams([issue(`hooks[${index}].command`, 'must be a non-empty string')]);
        }
        const type = hook.type === 'process' || hook.type === 'command' ? hook.type : 'command';
        if (hook.type !== undefined && type !== hook.type) {
          invalidParams([issue(`hooks[${index}].type`, 'must be command|process')]);
        }
        const scope =
          typeof hook.scope === 'string'
            ? hook.scope
            : hook.storageLevel === 'project'
              ? 'workspace'
              : 'user';
        const timeout =
          typeof hook.timeout === 'number' && Number.isFinite(hook.timeout) && hook.timeout > 0
            ? Math.trunc(hook.timeout)
            : 60;
        const out = {
          id: typeof hook.id === 'string' && hook.id.length > 0 ? hook.id : `hook_${index + 100}`,
          event: hook.event,
          matcher: typeof hook.matcher === 'string' ? hook.matcher : '',
          type,
          command: hook.command,
          args: type === 'process' && Array.isArray(hook.args) ? hook.args.map(String) : [],
          shell:
            type === 'command'
              ? hook.shell === true || typeof hook.shell === 'string'
                ? hook.shell
                : null
              : null,
          async: type === 'command' && hook.async === true,
          statusMessage: typeof hook.statusMessage === 'string' ? hook.statusMessage : '',
          timeout,
          custom: isPlainObject(hook.custom) ? clone(hook.custom) : {},
          scope,
          enabled: hook.enabled !== false,
          trusted: hook.trusted !== false,
          editable: hook.editable !== false,
          location: isPlainObject(hook.location)
            ? clone(hook.location)
            : {
                scope: scope === 'workspace' ? 'project' : 'user',
                ...(typeof hook.sourcePath === 'string' ? { sourcePath: hook.sourcePath } : {}),
              },
        };
        if (isPlainObject(hook.workspaceHook)) out.workspaceHook = clone(hook.workspaceHook);
        return out;
      });
      return { ok: true };
    }
    case 'hooks.setTrust': {
      const workspacePath = requireWorkspacePath(params);
      void workspacePath;
      const trusted = requireBoolean(params, 'trusted');
      const hookId = optionalString(params, 'hookId', { nonEmpty: true });
      if (hookId) {
        const hook = state.hooks.find((item) => item.id === hookId);
        if (hook) hook.trusted = trusted;
      } else {
        for (const hook of state.hooks) hook.trusted = trusted;
      }
      return { ok: true };
    }

    // ── G. Usage, Projects, Worktrees, Sync, Remote Devices, Shares ──
    case 'usage.get': {
      let range = '7d';
      if (params.range !== undefined) {
        if (typeof params.range !== 'string' || !['7d', '30d', 'all'].includes(params.range)) {
          invalidParams([issue('range', 'must be 7d|30d|all')]);
        }
        range = params.range;
      }
      let rangeDays;
      if (params.rangeDays !== undefined) {
        if (typeof params.rangeDays !== 'number' || !Number.isFinite(params.rangeDays)) {
          invalidParams([issue('rangeDays', 'must be a number')]);
        }
        rangeDays = Math.max(1, Math.min(30, Math.trunc(params.rangeDays)));
        if (params.range === undefined) {
          range = rangeDays <= 7 ? '7d' : '30d';
        }
      }
      const timeZone = optionalString(params, 'timeZone');
      return usagePayload(range, rangeDays, timeZone && timeZone.length > 0 ? timeZone : 'UTC');
    }
    case 'usage.codingPlan': {
      let range = '7d';
      if (params.range !== undefined) {
        if (typeof params.range !== 'string' || !['7d', '30d', 'today'].includes(params.range)) {
          invalidParams([issue('range', 'must be 7d|30d|today')]);
        }
        range = params.range;
      }
      const preferredProviderId = optionalString(params, 'preferredProviderId', { nonEmpty: true });
      return buildCodingPlanUsagePayload(range, preferredProviderId);
    }
    case 'usage.reset': {
      const action = requireString(params, 'action');
      if (!['status', 'request', 'use', 'markRead'].includes(action)) {
        invalidParams([issue('action', 'must be status|request|use|markRead')]);
      }
      optionalString(params, 'preferredProviderId', { nonEmpty: true });
      const opportunityId = optionalString(params, 'opportunityId', { nonEmpty: true });
      const reset = state.codingPlanReset;
      const now = Date.now();
      if (action === 'status') {
        return codingPlanResetPayload({ message: 'Reset status loaded' });
      }
      if (action === 'request') {
        if (reset.cooldownUntil > now) {
          return codingPlanResetPayload({
            eligible: false,
            canRequest: false,
            message: 'Reset request cooldown active',
          });
        }
        if (reset.opportunities.length >= 2) {
          reset.cooldownUntil = now + 10 * 60 * 1000;
          return codingPlanResetPayload({
            eligible: false,
            canRequest: false,
            message: 'No additional reset opportunity available',
          });
        }
        const id = `reset_opp_${reset.nextId++}`;
        const resetType = reset.opportunities.some((item) => item.resetType === 'WEEK')
          ? 'FIVE_HOUR'
          : 'WEEK';
        reset.opportunities.push({ id, resetType, expiresAt: now + 30 * 60 * 1000 });
        reset.cooldownUntil = now + 10 * 60 * 1000;
        return codingPlanResetPayload({
          eligible: true,
          canRequest: false,
          message: 'Reset opportunity granted',
        });
      }
      if (action === 'use') {
        let index;
        if (opportunityId) {
          index = reset.opportunities.findIndex((item) => item.id === opportunityId);
          if (index < 0) {
            throw new BridgeError('zcode.upstream_error', 'Reset opportunity is no longer available');
          }
        } else {
          index = reset.opportunities.length > 0 ? 0 : -1;
        }
        if (index >= 0) {
          const [opportunity] = reset.opportunities.splice(index, 1);
          reset.history.unshift({
            id: opportunity.id,
            resetType: opportunity.resetType,
            usedAt: now,
            providerId: 'bigmodel',
          });
          reset.unreadCount = 1;
          return codingPlanResetPayload({ message: 'Reset opportunity used' });
        }
        return codingPlanResetPayload({ message: 'No reset opportunities available' });
      }
      reset.unreadCount = 0;
      return codingPlanResetPayload({ message: 'Reset history marked read' });
    }
    case 'projects.manage': {
      const action = requireString(params, 'action');
      if (!['measure', 'restore', 'reorder'].includes(action)) {
        invalidParams([issue('action', 'must be measure|restore|reorder')]);
      }
      if (action === 'measure') {
        const projectId = optionalString(params, 'projectId', { nonEmpty: true }) ?? DEFAULT_WORKSPACE;
        const sizeBytes = 52428800 + (projectId.length % 7) * 1048576;
        return { ok: true, sizeBytes };
      }
      if (action === 'restore') {
        const projectId = optionalString(params, 'projectId', { nonEmpty: true }) ?? 'proj_zcode_rune';
        return { ok: true, result: { projectId, restored: true } };
      }
      if (!Array.isArray(params.orderedIds) || !params.orderedIds.every((id) => typeof id === 'string')) {
        invalidParams([issue('orderedIds', 'must be an array of strings')]);
      }
      return { ok: true, result: { orderedIds: clone(params.orderedIds) } };
    }
    case 'worktrees.list': {
      return { available: true, worktrees: clone(state.worktrees) };
    }
    case 'worktrees.remove': {
      const path = requireString(params, 'path');
      optionalBoolean(params, 'force');
      state.worktrees = state.worktrees.filter((worktree) => worktree.path !== path);
      return { ok: true };
    }
    case 'worktrees.prune': {
      const before = state.worktrees.length;
      state.worktrees = state.worktrees.filter((worktree) => worktree.status !== 'stale');
      return { ok: true, pruned: before - state.worktrees.length };
    }
    case 'sync.status': {
      // Mirrors IDeviceSyncStateService.getDeviceSyncStates(): Record<sourceServerId, { lastSyncAt, lastResult }>
      // flattened into the UI's device rows (status derived from lastResult; raw lastResult retained).
      const rawStates = {
        'dev-workstation': { lastSyncAt: M3_BASE_AT - 30000, lastResult: 'success' },
        'laptop-dev': { lastSyncAt: M3_BASE_AT - 120000, lastResult: 'partial' },
        'macbook-air-m1': { lastSyncAt: M3_BASE_AT - 300000, lastResult: 'failed' },
      };
      const deviceNames = {
        'dev-workstation': 'dev-workstation',
        'laptop-dev': 'laptop-dev',
        'macbook-air-m1': 'MacBook Air M1',
      };
      const devices = Object.entries(rawStates).map(([id, syncState]) => ({
        id,
        name: deviceNames[id] ?? id,
        status: syncState.lastResult,
        lastSyncAt: syncState.lastSyncAt,
        result: syncState.lastResult,
      }));
      return {
        available: true,
        devices,
        categories: [
          { id: 'settings', name: 'Settings', count: 22, status: 'success' },
          { id: 'providers', name: 'Model Providers', count: 2, status: 'success' },
          { id: 'conversations', name: 'Conversations', count: 10, status: 'partial' },
        ],
        provisioning: [
          { providerId: 'zai', status: 'success', lastSyncAt: M3_BASE_AT - 100000 },
          { providerId: 'acme-gateway', status: 'none' },
        ],
      };
    }
    case 'remoteDevices.snapshot': {
      return {
        available: true,
        servers: [
          {
            id: 'server-dev-1',
            name: 'dev-workstation',
            status: 'online',
            host: '192.0.2.10',
            profiles: [
              { id: 'default', name: 'default', status: 'ready' },
              { id: 'rune', name: 'Rune', status: 'ready' },
            ],
          },
          {
            id: 'server-macbook-air',
            name: 'MacBook Air M1',
            status: 'offline',
            host: '192.0.2.20',
            profiles: [],
          },
        ],
      };
    }
    case 'shares.list': {
      const cursor = optionalString(params, 'cursor');
      void cursor;
      return { available: true, shares: clone(state.shares) };
    }
    case 'shares.capabilities': {
      return { available: true, authenticated: true };
    }
    case 'shares.preflight': {
      const sessionId = requireString(params, 'sessionId');
      const workspacePath = requireWorkspacePath(params);
      void workspacePath;
      optionalWorkspaceIdentity(params);
      let turnCount = 6;
      if (params.turnIds !== undefined) {
        if (
          !Array.isArray(params.turnIds) ||
          !params.turnIds.every((id) => typeof id === 'string' && id.length > 0)
        ) {
          invalidParams([issue('turnIds', 'must be an array of non-empty strings')]);
        }
        turnCount = params.turnIds.length;
      }
      return {
        ok: true,
        issues: [
          {
            severity: 'warning',
            code: 'inline_tool_image_skipped',
            message: '1 inline tool image was not included in the share.',
          },
        ],
        requiresDisclosure: true,
        turnCount,
      };
    }
    case 'shares.publish': {
      const sessionId = requireString(params, 'sessionId');
      const workspacePath = requireWorkspacePath(params);
      optionalWorkspaceIdentity(params);
      if (params.turnIds !== undefined) {
        if (
          !Array.isArray(params.turnIds) ||
          !params.turnIds.every((id) => typeof id === 'string' && id.length > 0)
        ) {
          invalidParams([issue('turnIds', 'must be an array of non-empty strings')]);
        }
      }
      const visibilityParam = optionalString(params, 'visibility');
      if (
        visibilityParam !== undefined &&
        !['link', 'private', 'public_readonly', 'public_importable'].includes(visibilityParam)
      ) {
        invalidParams([issue('visibility', 'must be link|private|public_readonly|public_importable')]);
      }
      const accessModeParam = optionalString(params, 'accessMode');
      if (
        accessModeParam !== undefined &&
        !['public_importable', 'public_readonly', 'private'].includes(accessModeParam)
      ) {
        invalidParams([issue('accessMode', 'must be public_importable|public_readonly|private')]);
      }
      const importableParam = optionalBoolean(params, 'importable');
      let accessMode;
      if (accessModeParam !== undefined) accessMode = accessModeParam;
      else if (visibilityParam === 'private') accessMode = 'private';
      else if (visibilityParam === 'public_readonly') accessMode = 'public_readonly';
      else accessMode = (importableParam ?? true) ? 'public_importable' : 'public_readonly';
      const importable =
        accessMode === 'public_importable'
          ? true
          : accessMode === 'private'
            ? false
            : (importableParam ?? false);
      const visibility =
        visibilityParam ??
        (accessMode === 'private'
          ? 'private'
          : accessMode === 'public_readonly'
            ? 'public_readonly'
            : 'link');
      const titleInput = optionalString(params, 'title', { nonEmpty: false });
      const expiresInDays =
        params.expiresInDays === undefined
          ? 7
          : typeof params.expiresInDays === 'number' && Number.isFinite(params.expiresInDays)
            ? Math.max(1, Math.min(365, Math.trunc(params.expiresInDays)))
            : invalidParams([issue('expiresInDays', 'must be a number')]);
      emitShareProgress(20, 'collecting', 'Preparing conversation content');
      emitShareProgress(58, 'uploading', 'Uploading conversation artifacts');
      emitShareProgress(82, 'checking', 'Confirming publication');
      shareSeq += 1;
      const now = Date.now();
      let safeSession = '';
      for (const ch of sessionId) {
        const code = ch.codePointAt(0) ?? 0;
        const allowed =
          (code >= 48 && code <= 57) ||
          (code >= 65 && code <= 90) ||
          (code >= 97 && code <= 122) ||
          ch === '_' ||
          ch === '-';
        if (allowed) safeSession += ch;
      }
      safeSession = safeSession.slice(-12) || 'session';
      const id = `share_${shareSeq}_${safeSession}`;
      const share = {
        id,
        shareCode: id,
        title:
          typeof titleInput === 'string' && titleInput.trim().length > 0
            ? titleInput.trim()
            : `共享会话 ${sessionId}`,
        status: 'active',
        visibility,
        accessMode,
        importable,
        url: `https://share.zcode.ai/s/${id}`,
        createdAt: now,
        expiresAt: now + expiresInDays * 86400000,
        workspacePath,
        sessionId,
        turnCount: Array.isArray(params.turnIds) ? params.turnIds.length : 4,
        author: 'Demo User',
      };
      state.shares.unshift(share);
      emitShareProgress(100, 'complete', 'Share created');
      return {
        ok: true,
        share: clone(share),
        url: share.url,
        shareId: share.id,
        shareCode: share.shareCode,
        title: share.title,
      };
    }
    case 'shares.getPreview': {
      const urlOrCode = requireString(params, 'urlOrCode');
      const share = findShareByUrlOrCode(urlOrCode);
      if (!share) {
        throw new BridgeError('zcode.upstream_error', 'Share not found');
      }
      return {
        ok: true,
        preview: {
          title: share.title,
          turnCount: share.turnCount ?? 4,
          createdAt: share.createdAt,
          author: share.author ?? 'Demo User',
          importable: Boolean(share.importable),
        },
      };
    }
    case 'shares.import': {
      const urlOrCode = requireString(params, 'urlOrCode');
      const workspacePath = requireWorkspacePath(params);
      void workspacePath;
      const share = findShareByUrlOrCode(urlOrCode);
      if (!share) {
        throw new BridgeError('zcode.upstream_error', 'Share not found');
      }
      if (share.status !== 'active') {
        throw new BridgeError('zcode.upstream_error', 'Share is no longer available');
      }
      if (share.accessMode === 'public_readonly') {
        throw new BridgeError('zcode.upstream_error', 'Share is not importable');
      }
      emitShareProgress(20, 'downloading', 'Downloading shared files');
      emitShareProgress(58, 'installing', 'Installing shared files');
      emitShareProgress(82, 'committing', 'Creating imported conversation');
      if (!share.importedSessionId) {
        shareImportSeq += 1;
        share.importedSessionId = `sess_import_${shareImportSeq}_${share.id}`;
      }
      emitShareProgress(100, 'complete', 'Import complete');
      return {
        ok: true,
        sessionId: share.importedSessionId,
        shareId: share.id,
        title: share.title,
      };
    }
    case 'shares.mutate': {
      const shareId = requireString(params, 'shareId');
      const action = requireString(params, 'action');
      if (!['revoke', 'restore', 'delete'].includes(action)) {
        invalidParams([issue('action', 'must be revoke|restore|delete')]);
      }
      const share = state.shares.find((item) => item.id === shareId);
      if (!share) invalidParams([issue('shareId', `unknown share: ${shareId}`)]);
      if (action === 'delete') {
        state.shares = state.shares.filter((item) => item.id !== shareId);
      } else if (action === 'revoke') {
        share.status = 'revoked';
      } else {
        share.status = 'active';
      }
      return { ok: true };
    }
    case 'automations.list': {
      return {
        available: true,
        automations: clone(state.automations),
        workflows: clone(state.workflows),
        offPeak: clone(state.offPeak),
        offPeakGate: clone(state.offPeakGate),
        dynamicWorkflowEnabled: true,
      };
    }
    case 'automations.runs': {
      const action = requireString(params, 'action');
      if (!['list', 'delete'].includes(action)) {
        invalidParams([issue('action', 'must be list|delete')]);
      }
      const automationId =
        optionalString(params, 'automationId', { nonEmpty: true }) ??
        optionalString(params, 'id', { nonEmpty: true });
      if (!automationId) invalidParams([issue('automationId', 'automationId is required')]);
      const runs = state.automationRuns[automationId] ?? [];
      if (action === 'list') {
        return { ok: true, runs: clone(runs) };
      }
      const runId = requireString(params, 'runId');
      state.automationRuns[automationId] = runs.filter((run) => run.id !== runId);
      return { ok: true };
    }
    case 'automations.offPeak': {
      const action = requireString(params, 'action');
      if (!['create', 'update', 'pause', 'resume', 'cancel', 'delete', 'history'].includes(action)) {
        invalidParams([
          issue('action', 'must be create|update|pause|resume|cancel|delete|history'),
        ]);
      }
      const id = optionalString(params, 'id', { nonEmpty: true });
      const payload = params.payload === undefined ? {} : params.payload;
      if (!isPlainObject(payload)) invalidParams([issue('payload', 'must be an object')]);
      if (action === 'history') {
        const history = id
          ? state.offPeakHistory.filter((entry) => entry.taskId === id)
          : state.offPeakHistory;
        return { ok: true, history: clone(history) };
      }
      if (action === 'create') {
        offPeakSeq += 1;
        const title =
          typeof payload.title === 'string' && payload.title.trim().length > 0
            ? payload.title.trim()
            : 'New Off-Peak Task';
        const prompt = typeof payload.prompt === 'string' ? payload.prompt : '';
        const workspacePath =
          typeof payload.workspacePath === 'string' && payload.workspacePath.length > 0
            ? payload.workspacePath
            : DEFAULT_WORKSPACE;
        const maxPosition = state.offPeak.reduce(
          (max, task) => Math.max(max, typeof task.queuePosition === 'number' ? task.queuePosition : 0),
          0,
        );
        const requestedModelSelection = isPlainObject(payload.modelSelection)
          ? payload.modelSelection
          : isPlainObject(params.modelSelection)
            ? params.modelSelection
            : null;
        const requestedPermissionMode =
          typeof payload.permissionMode === 'string'
            ? payload.permissionMode
            : typeof params.permissionMode === 'string'
              ? params.permissionMode
              : undefined;
        const task = {
          id: `offpeak_${offPeakSeq}`,
          title,
          prompt,
          status: 'queued',
          queuePosition: maxPosition + 1,
          createdAt: Date.now(),
          workspacePath,
          sessionId: `sess_offpeak_${offPeakSeq}`,
          permissionMode: requestedPermissionMode ?? 'build',
          modelSelection: requestedModelSelection
            ? clone(requestedModelSelection)
            : {
                providerId: 'zai',
                modelId: 'glm-4.7-flash',
                options: { reasoningLevel: 'medium' },
              },
          startedAt: null,
          endedAt: null,
        };
        if (isPlainObject(payload.modelSelectionIssue)) {
          task.modelSelectionIssue = clone(payload.modelSelectionIssue);
        }
        state.offPeak.push(task);
        return { ok: true, task: clone(task) };
      }
      if (!id) invalidParams([issue('id', 'id is required')]);
      const task = state.offPeak.find((entry) => entry.id === id);
      if (!task) invalidParams([issue('id', `unknown off-peak task: ${id}`)]);
      if (action === 'update') {
        if (typeof payload.title === 'string') task.title = payload.title;
        if (typeof payload.prompt === 'string') task.prompt = payload.prompt;
        if (typeof payload.workspacePath === 'string') task.workspacePath = payload.workspacePath;
        const permissionMode =
          typeof payload.permissionMode === 'string'
            ? payload.permissionMode
            : typeof params.permissionMode === 'string'
              ? params.permissionMode
              : undefined;
        if (permissionMode !== undefined) task.permissionMode = permissionMode;
        const modelSelection = isPlainObject(payload.modelSelection)
          ? payload.modelSelection
          : isPlainObject(params.modelSelection)
            ? params.modelSelection
            : null;
        if (modelSelection) task.modelSelection = clone(modelSelection);
        if (isPlainObject(payload.modelSelectionIssue)) {
          task.modelSelectionIssue = clone(payload.modelSelectionIssue);
        }
        return { ok: true, task: clone(task) };
      }
      if (action === 'pause') {
        task.status = 'paused';
        return { ok: true, task: clone(task) };
      }
      if (action === 'resume') {
        task.status = 'queued';
        return { ok: true, task: clone(task) };
      }
      if (action === 'cancel') {
        task.status = 'cancelled';
        task.endedAt = Date.now();
        return { ok: true, task: clone(task) };
      }
      state.offPeak = state.offPeak.filter((entry) => entry.id !== id);
      return { ok: true, task: clone(task) };
    }
    case 'automations.workflow': {
      const action = requireString(params, 'action');
      if (
        !['get', 'updateMeta', 'move', 'listRuns', 'saveFromRun', 'findForRun', 'launch'].includes(
          action,
        )
      ) {
        invalidParams([
          issue('action', 'must be get|updateMeta|move|listRuns|saveFromRun|findForRun|launch'),
        ]);
      }
      const id = optionalString(params, 'id', { nonEmpty: true });
      const payload = params.payload === undefined ? {} : params.payload;
      if (!isPlainObject(payload)) invalidParams([issue('payload', 'must be an object')]);
      const findWorkflow = (workflowId) => {
        if (workflowId) {
          const found = state.workflows.find(
            (entry) => entry.id === workflowId || entry.name === workflowId,
          );
          if (found) return found;
        }
        if (typeof payload.name === 'string' && payload.name.length > 0) {
          return state.workflows.find((entry) => entry.name === payload.name) ?? null;
        }
        return null;
      };
      if (action === 'get' || action === 'updateMeta' || action === 'move' || action === 'listRuns' || action === 'launch') {
        const workflow = findWorkflow(id);
        if (!workflow) invalidParams([issue('id', `unknown workflow: ${id ?? ''}`)]);
        if (action === 'get') {
          return { ok: true, workflow: clone(workflow) };
        }
        if (action === 'updateMeta') {
          const previousName = workflow.name;
          if (typeof payload.name === 'string' && payload.name.trim().length > 0) {
            workflow.name = payload.name.trim();
          }
          if (typeof payload.description === 'string') {
            workflow.description = payload.description;
          } else if (
            isPlainObject(payload.meta) &&
            typeof payload.meta.description === 'string'
          ) {
            workflow.description = payload.meta.description;
          }
          if (Array.isArray(payload.args)) workflow.args = clone(payload.args);
          else if (isPlainObject(payload.meta) && Array.isArray(payload.meta.args)) {
            workflow.args = clone(payload.meta.args);
          }
          workflow.updatedAt = Date.now();
          for (const run of state.workflowRuns) {
            if (run.workflowId === workflow.id || run.name === previousName) {
              run.name = workflow.name;
            }
          }
          return { ok: true, workflow: clone(workflow) };
        }
        if (action === 'move') {
          const scope = payload.scope === 'global' ? 'global' : 'project';
          if (payload.scope !== undefined && !['global', 'project'].includes(payload.scope)) {
            invalidParams([issue('payload.scope', 'must be global|project')]);
          }
          workflow.scope = scope;
          if (scope === 'project') {
            const targetWorkspace =
              (typeof payload.workspacePath === 'string' && payload.workspacePath.length > 0
                ? payload.workspacePath
                : null) ??
              (typeof params.workspacePath === 'string' && params.workspacePath.length > 0
                ? params.workspacePath
                : null) ??
              workflow.workspacePath ??
              DEFAULT_WORKSPACE;
            workflow.workspacePath = targetWorkspace;
          } else {
            delete workflow.workspacePath;
          }
          workflow.updatedAt = Date.now();
          return { ok: true, workflow: clone(workflow) };
        }
        if (action === 'listRuns') {
          const runs = state.workflowRuns.filter(
            (run) => run.workflowId === workflow.id || run.name === workflow.name,
          );
          return { ok: true, runs: clone(runs) };
        }
        workflowRunSeq += 1;
        const runId = `wf_run_demo_${workflowRunSeq}`;
        const sessionId = `sess_wf_launch_${workflowRunSeq}`;
        const now = Date.now();
        const runCwd =
          typeof params.workspacePath === 'string' && params.workspacePath.length > 0
            ? params.workspacePath
            : workflow.workspacePath ?? DEFAULT_WORKSPACE;
        if (isPlainObject(ctx) && typeof ctx.createSession === 'function') {
          await ctx.createSession({
            sessionId,
            workspacePath: runCwd,
            title: workflow.name,
            firstMessage: `Run workflow: ${workflow.name}`,
          });
        }
        state.workflowRuns.unshift({
          id: runId,
          runId,
          workflowId: workflow.id,
          name: workflow.name,
          status: 'running',
          createdAt: now,
          updatedAt: now,
          spentTokens: 0,
          parentSessionId: sessionId,
          toolCallId: `call_${runId}`,
          args: isPlainObject(payload.args) ? clone(payload.args) : {},
          cwd:
            typeof params.workspacePath === 'string' && params.workspacePath.length > 0
              ? params.workspacePath
              : workflow.workspacePath ?? DEFAULT_WORKSPACE,
          artifacts: [],
        });
        return {
          ok: true,
          sessionId,
          workflow: clone(workflow),
          runs: clone(state.workflowRuns.filter((run) => run.workflowId === workflow.id)),
        };
      }
      if (action === 'findForRun') {
        const runId =
          optionalString(payload, 'runId', { nonEmpty: true }) ??
          optionalString(payload, 'toolCallId', { nonEmpty: true }) ??
          optionalString(params, 'runId', { nonEmpty: true }) ??
          optionalString(params, 'toolCallId', { nonEmpty: true });
        if (!runId) invalidParams([issue('runId', 'runId is required')]);
        const matchingRuns = state.workflowRuns.filter(
          (run) => run.runId === runId || run.id === runId || run.toolCallId === runId,
        );
        const workflow = matchingRuns[0]
          ? state.workflows.find(
              (entry) =>
                entry.id === matchingRuns[0].workflowId || entry.name === matchingRuns[0].name,
            ) ?? null
          : null;
        return {
          ok: true,
          ...(workflow ? { workflow: clone(workflow) } : {}),
          runs: clone(matchingRuns),
        };
      }
      // saveFromRun
      const sourceRun =
        (typeof payload.runId === 'string'
          ? state.workflowRuns.find(
              (run) => run.runId === payload.runId || run.id === payload.runId,
            )
          : null) ??
        (typeof params.runId === 'string'
          ? state.workflowRuns.find((run) => run.runId === params.runId || run.id === params.runId)
          : null);
      const sourceWorkflow = sourceRun
        ? state.workflows.find(
            (entry) => entry.id === sourceRun.workflowId || entry.name === sourceRun.name,
          ) ?? null
        : null;
      const name =
        typeof payload.name === 'string' && payload.name.trim().length > 0
          ? payload.name.trim()
          : sourceRun?.name ?? 'Saved Workflow';
      const scope = payload.scope === 'global' ? 'global' : 'project';
      workflowSeq += 1;
      const workflow = {
        id: `wf_saved_${workflowSeq}`,
        name,
        description:
          typeof payload.description === 'string'
            ? payload.description
            : sourceWorkflow?.description ?? 'Saved from run',
        scope,
        ...(scope === 'project'
          ? {
              workspacePath:
                typeof payload.workspacePath === 'string' && payload.workspacePath.length > 0
                  ? payload.workspacePath
                  : sourceRun?.cwd ?? DEFAULT_WORKSPACE,
            }
          : {}),
        updatedAt: Date.now(),
        script:
          typeof payload.script === 'string'
            ? payload.script
            : sourceWorkflow?.script ?? `workflow "${name}" {\n  run "saved-from-run"\n}`,
        args: Array.isArray(payload.args)
          ? clone(payload.args)
          : Array.isArray(sourceWorkflow?.args)
            ? clone(sourceWorkflow.args)
            : [
                {
                  name: 'input',
                  label: '输入',
                  description: '运行参数',
                  required: false,
                  defaultValue: '',
                },
              ],
      };
      state.workflows.push(workflow);
      return { ok: true, workflow: clone(workflow) };
    }
    case 'automations.mutate': {
      const action = requireString(params, 'action');
      const id = optionalString(params, 'id', { nonEmpty: true });
      const payload = params.payload === undefined ? {} : params.payload;
      if (!isPlainObject(payload)) invalidParams([issue('payload', 'must be an object')]);
      if (action === 'create') {
        automationSeq += 1;
        const enabled = payload.enabled !== false;
        const scheduleRule = isPlainObject(payload.scheduleRule)
          ? clone(payload.scheduleRule)
          : {
              unit: 'daily',
              interval: 1,
              hour: 9,
              minute: 0,
              daysOfWeek: [1, 2, 3, 4, 5],
              dayOfMonth: 1,
              month: 1,
              endDate: null,
              maxRuns: null,
              recurring: true,
            };
        const item = {
          id: `auto_${automationSeq}`,
          title:
            typeof payload.title === 'string' && payload.title.length > 0
              ? payload.title
              : 'New Automation',
          prompt: typeof payload.prompt === 'string' ? payload.prompt : '',
          scheduleText: typeof payload.scheduleText === 'string' ? payload.scheduleText : '每天 09:00',
          scheduleRule,
          cronExpr: typeof payload.cronExpr === 'string' ? payload.cronExpr : '0 9 * * *',
          enabled,
          mode: typeof payload.mode === 'string' ? payload.mode : 'build',
          permissionMode:
            typeof payload.permissionMode === 'string' ? payload.permissionMode : 'ask',
          modelSelection: isPlainObject(payload.modelSelection)
            ? clone(payload.modelSelection)
            : {
                providerId: 'zai',
                modelId: 'glm-4.7',
                options: { reasoningLevel: 'high' },
              },
          workspacePath:
            typeof payload.workspacePath === 'string' ? payload.workspacePath : DEFAULT_WORKSPACE,
          lastRunAt: null,
          nextRunAt: enabled ? M3_BASE_AT + 3600000 : null,
          runCount: 0,
          status: enabled ? 'active' : 'paused',
          dispatchStatus: 'idle',
          lastError: null,
        };
        state.automations.push(item);
        state.automationRuns[item.id] = [];
        return { ok: true, result: clone(item) };
      }
      if (action === 'update') {
        if (!id) invalidParams([issue('id', 'is required for update')]);
        const item = state.automations.find((entry) => entry.id === id);
        if (!item) invalidParams([issue('id', `unknown automation: ${id}`)]);
        if (typeof payload.title === 'string') item.title = payload.title;
        if (typeof payload.prompt === 'string') item.prompt = payload.prompt;
        if (typeof payload.scheduleText === 'string') item.scheduleText = payload.scheduleText;
        if (typeof payload.workspacePath === 'string') item.workspacePath = payload.workspacePath;
        if (typeof payload.cronExpr === 'string') item.cronExpr = payload.cronExpr;
        if (typeof payload.mode === 'string') item.mode = payload.mode;
        if (typeof payload.permissionMode === 'string') item.permissionMode = payload.permissionMode;
        if (isPlainObject(payload.modelSelection)) item.modelSelection = clone(payload.modelSelection);
        if (isPlainObject(payload.scheduleRule)) item.scheduleRule = clone(payload.scheduleRule);
        if (typeof payload.enabled === 'boolean') {
          item.enabled = payload.enabled;
          item.status = payload.enabled ? 'active' : 'paused';
          item.nextRunAt = payload.enabled ? M3_BASE_AT + 3600000 : null;
        }
        return { ok: true, result: clone(item) };
      }
      if (action === 'delete') {
        if (!id) invalidParams([issue('id', 'is required for delete')]);
        const before = state.automations.length;
        state.automations = state.automations.filter((entry) => entry.id !== id);
        delete state.automationRuns[id];
        return { ok: true, result: { id, deleted: before !== state.automations.length } };
      }
      if (action === 'toggle') {
        if (!id) invalidParams([issue('id', 'is required for toggle')]);
        const item = state.automations.find((entry) => entry.id === id);
        if (!item) invalidParams([issue('id', `unknown automation: ${id}`)]);
        item.enabled = typeof payload.enabled === 'boolean' ? payload.enabled : !item.enabled;
        item.status = item.enabled ? 'active' : 'paused';
        item.nextRunAt = item.enabled ? M3_BASE_AT + 3600000 : null;
        return { ok: true, result: clone(item) };
      }
      if (action === 'runNow') {
        if (!id) invalidParams([issue('id', 'is required for runNow')]);
        const item = state.automations.find((entry) => entry.id === id);
        if (!item) invalidParams([issue('id', `unknown automation: ${id}`)]);
        item.lastRunAt = Date.now();
        item.runCount += 1;
        if (!Array.isArray(state.automationRuns[id])) state.automationRuns[id] = [];
        state.automationRuns[id].unshift({
          id: `${id}:manual:${Date.now()}`,
          status: 'running',
          startedAt: item.lastRunAt,
          finishedAt: null,
          durationMs: null,
          sessionId: `sess_auto_manual_${automationSeq}_${state.automationRuns[id].length}`,
        });
        return {
          ok: true,
          result: { id, lastRunAt: item.lastRunAt, status: 'queued' },
        };
      }
      if (action === 'deleteWorkflow') {
        if (!id) invalidParams([issue('id', 'is required for deleteWorkflow')]);
        const before = state.workflows.length;
        state.workflows = state.workflows.filter((entry) => entry.id !== id);
        state.workflowRuns = state.workflowRuns.filter((run) => run.workflowId !== id);
        return { ok: true, result: { id, deleted: before !== state.workflows.length } };
      }
      if (action === 'runWorkflow') {
        if (!id) invalidParams([issue('id', 'is required for runWorkflow')]);
        const workflow = state.workflows.find((entry) => entry.id === id);
        if (!workflow) invalidParams([issue('id', `unknown workflow: ${id}`)]);
        workflowRunSeq += 1;
        const runId = `wf_run_demo_${workflowRunSeq}`;
        const sessionId = `sess_wf_${workflowRunSeq}`;
        const now = Date.now();
        state.workflowRuns.unshift({
          id: runId,
          runId,
          workflowId: workflow.id,
          name: workflow.name,
          status: 'running',
          createdAt: now,
          updatedAt: now,
          spentTokens: 0,
          parentSessionId: sessionId,
          toolCallId: `call_${runId}`,
          args: {},
          cwd: workflow.workspacePath ?? DEFAULT_WORKSPACE,
          artifacts: [],
        });
        return {
          ok: true,
          result: {
            runId,
            sessionId,
            workflowId: id,
            name: workflow.name,
            status: 'running',
            startedAt: now,
          },
        };
      }
      invalidParams([
        issue('action', 'must be create|update|delete|toggle|runNow|deleteWorkflow|runWorkflow'),
      ]);
      break;
    }    case 'bots.list': {
      for (const bot of state.bots) ensureRuntimeForBot(bot);
      state.botRuntime = state.botRuntime.filter((entry) =>
        state.bots.some((bot) => bot.id === entry.botId),
      );
      return {
        available: true,
        running: true,
        bots: state.bots.map(redactBot),
        runtime: sanitizedRuntime(),
        workspaceRefs: clone(state.botWorkspaceRefs),
        botStates: state.botStates.map(mapBotState).filter(Boolean),
        storageIssues: clone(state.botStorageIssues),
      };
    }
    case 'bots.mutate': {
      const action = requireString(params, 'action');
      const payload = params.payload === undefined ? {} : params.payload;
      if (!isPlainObject(payload)) invalidParams([issue('payload', 'must be an object')]);
      const allowedActions = [
        'save',
        'delete',
        'removeSecret',
        'unbind',
        'createBindCode',
        'beginFeishu',
        'pollFeishu',
        'beginWeixin',
        'pollWeixin',
        'recoverStorage',
        'setGroupEnabled',
        'retryPrivateDelivery',
        'reconcileGroupResult',
        'resendGroupResult',
        'getGroupMemberNames',
        'status',
        'test',
        'toggle',
        'resetState',
      ];
      if (!allowedActions.includes(action)) {
        invalidParams([issue('action', `must be one of ${allowedActions.join('|')}`)]);
      }
      const topLevelId = optionalString(params, 'id', { nonEmpty: true });
      const targetId = resolveBotId(params, payload);
      const pickSecret = (value) =>
        typeof value === 'string' && !isMaskedSecret(value) ? value : undefined;
      const findTargetBot = (required = true) => {
        if (!targetId) {
          if (required) invalidParams([issue('id', 'id is required')]);
          return null;
        }
        const bot = findBot(targetId);
        if (!bot && required) invalidParams([issue('id', `unknown bot: ${targetId}`)]);
        return bot;
      };
      const clearBotSecret = (bot) => {
        bot.credential = '';
        bot.webhookSecret = '';
        delete bot.providerUserId;
        delete bot.displayName;
        if (bot.provider === 'feishu' || bot.provider === 'lark') delete bot.feishuAppId;
        state.botStates = state.botStates.filter((entry) => entry.botId !== bot.id);
        state.bindCodes.delete(bot.id);
        if (state.feishuRegistration && state.feishuRegistration.botId === bot.id) {
          state.feishuRegistration = null;
        }
        if (state.weixinRegistration && state.weixinRegistration.botId === bot.id) {
          state.weixinRegistration = null;
        }
        const runtime = ensureRuntimeForBot(bot);
        runtime.status = bot.enabled ? 'idle' : 'disabled';
        runtime.lastUpdateAt = Date.now();
        delete runtime.deliveryError;
        delete runtime.deliveryRetryId;
      };

      if (action === 'save') {
        const rawBotInput = isPlainObject(payload.bot) ? payload.bot : payload;
        const rawRequestedId =
          topLevelId ??
          (typeof rawBotInput.id === 'string' && rawBotInput.id.trim().length > 0
            ? rawBotInput.id.trim()
            : undefined) ??
          (typeof payload.id === 'string' && payload.id.trim().length > 0
            ? payload.id.trim()
            : undefined);
        const existing = rawRequestedId ? findBot(rawRequestedId) : null;
        const botId =
          existing?.id ??
          (rawRequestedId && rawRequestedId.trim().length > 0
            ? rawRequestedId.trim()
            : `bot_${++botSeq}`);
        const provider =
          typeof rawBotInput.provider === 'string' && rawBotInput.provider.trim().length > 0
            ? rawBotInput.provider.trim()
            : existing?.provider;
        if (!provider) invalidParams([issue('payload.provider', 'provider is required')]);
        if (!BOT_PROVIDERS.includes(provider)) {
          invalidParams([issue('payload.provider', `must be one of ${BOT_PROVIDERS.join('|')}`)]);
        }
        const name = typeof rawBotInput.name === 'string' ? rawBotInput.name : existing?.name ?? '';
        const enabled =
          typeof rawBotInput.enabled === 'boolean'
            ? rawBotInput.enabled
            : existing
              ? existing.enabled !== false
              : true;
        const allowedWorkspaces = Array.isArray(rawBotInput.allowedWorkspaces)
          ? rawBotInput.allowedWorkspaces.map((item) => String(item))
          : existing?.allowedWorkspaces
            ? existing.allowedWorkspaces.map((item) => String(item))
            : ['*'];
        const allowedCommands = isPlainObject(rawBotInput.allowedCommands)
          ? normalizeBotCommands(rawBotInput.allowedCommands)
          : existing?.allowedCommands ?? clone(DEFAULT_BOT_COMMANDS);
        const currentOptions = isPlainObject(rawBotInput.currentOptions)
          ? normalizeBotOptions(rawBotInput.currentOptions)
          : existing?.currentOptions ?? {};
        const replyMode = normalizeBotReplyMode(
          provider,
          typeof rawBotInput.replyMode === 'string' && rawBotInput.replyMode.length > 0
            ? rawBotInput.replyMode
            : existing?.replyMode,
        );
        let bot = existing;
        if (!bot) {
          bot = {
            id: botId,
            name,
            provider,
            enabled,
            credential: '',
            webhookSecret: '',
            allowedWorkspaces,
            allowedCommands,
            currentOptions,
            replyMode,
          };
          state.bots.push(bot);
        } else {
          bot.id = botId;
          bot.name = name;
          bot.provider = provider;
          bot.enabled = enabled;
          bot.allowedWorkspaces = allowedWorkspaces;
          bot.allowedCommands = allowedCommands;
          bot.currentOptions = currentOptions;
          bot.replyMode = replyMode;
        }
        for (const key of [
          'webhookUrl',
          'webhookAuthHeaderName',
          'feishuAppId',
          'providerUserId',
          'displayName',
        ]) {
          if (!Object.prototype.hasOwnProperty.call(rawBotInput, key)) continue;
          if (rawBotInput[key] === null) delete bot[key];
          else if (typeof rawBotInput[key] === 'string') bot[key] = rawBotInput[key];
        }
        const explicitCredential =
          pickSecret(rawBotInput.credentialValue) ??
          pickSecret(payload.credentialValue) ??
          pickSecret(params.credentialValue);
        const explicitWebhookSecret =
          pickSecret(rawBotInput.webhookSecretValue) ??
          pickSecret(payload.webhookSecretValue) ??
          pickSecret(params.webhookSecretValue);
        const legacySecret =
          pickSecret(payload.secret) ??
          pickSecret(rawBotInput.secret) ??
          pickSecret(params.secret);
        const credentialValue =
          explicitCredential ?? (provider === 'telegram' ? legacySecret : undefined);
        const webhookSecretValue =
          explicitWebhookSecret ?? (provider === 'webhook' ? legacySecret : undefined);
        if (credentialValue !== undefined) bot.credential = credentialValue;
        if (webhookSecretValue !== undefined) bot.webhookSecret = webhookSecretValue;
        if (provider === 'weixin') delete bot.webhookUrl;
        const runtime = ensureRuntimeForBot(bot);
        runtime.provider = bot.provider;
        runtime.lastUpdateAt = Date.now();
        if (!bot.enabled) runtime.status = 'disabled';
        else if (runtime.status === 'disabled') runtime.status = 'idle';
        const mapped = redactBot(bot);
        return { ok: true, result: mapped, bot: mapped };
      }
      if (action === 'delete') {
        if (!targetId) invalidParams([issue('id', 'id is required')]);
        state.bots = state.bots.filter((bot) => bot.id !== targetId);
        removeRuntimeForBot(targetId);
        state.botStates = state.botStates.filter((entry) => entry.botId !== targetId);
        state.bindCodes.delete(targetId);
        if (state.feishuRegistration && state.feishuRegistration.botId === targetId) {
          state.feishuRegistration = null;
        }
        if (state.weixinRegistration && state.weixinRegistration.botId === targetId) {
          state.weixinRegistration = null;
        }
        return { ok: true };
      }
      if (action === 'removeSecret') {
        const bot = findTargetBot(true);
        clearBotSecret(bot);
        const mapped = redactBot(bot);
        return { ok: true, result: mapped, bot: mapped };
      }
      if (action === 'unbind') {
        const bot = findTargetBot(true);
        if (bot.provider === 'weixin') {
          clearBotSecret(bot);
        } else {
          delete bot.providerUserId;
          delete bot.displayName;
          state.botStates = state.botStates.filter((entry) => entry.botId !== bot.id);
          state.bindCodes.delete(bot.id);
          const runtime = ensureRuntimeForBot(bot);
          runtime.status = bot.enabled ? (botHasSecret(bot) ? 'idle' : 'disabled') : 'disabled';
          runtime.lastUpdateAt = Date.now();
          delete runtime.deliveryError;
          delete runtime.deliveryRetryId;
        }
        const mapped = redactBot(bot);
        return { ok: true, result: mapped, bot: mapped };
      }
      if (action === 'createBindCode') {
        const botId = targetId;
        if (!botId) invalidParams([issue('botId', 'botId is required')]);
        let ttlMs;
        for (const rawTtl of [payload.ttlMs, params.ttlMs]) {
          if (typeof rawTtl === 'number' && Number.isFinite(rawTtl)) {
            ttlMs = rawTtl;
            break;
          }
        }
        const effectiveTtl =
          ttlMs !== undefined ? Math.max(1000, Math.min(300000, Math.trunc(ttlMs))) : 30000;
        const code = crypto.randomBytes(3).toString('hex').toUpperCase();
        const expiresAt = Date.now() + effectiveTtl;
        state.bindCodes.set(botId, { code, expiresAt });
        const bind = {
          botId,
          code,
          expiresAt,
          ...(ttlMs !== undefined ? { ttlMs } : {}),
        };
        return { ok: true, result: bind, ...bind };
      }
      if (action === 'beginFeishu') {
        const domainRaw =
          typeof payload.domain === 'string' && ['feishu', 'lark'].includes(payload.domain)
            ? payload.domain
            : typeof params.domain === 'string' && ['feishu', 'lark'].includes(params.domain)
              ? params.domain
              : 'feishu';
        const botId = targetId;
        feishuRegSeq += 1;
        const deviceCode = `feishu_device_demo_${feishuRegSeq}`;
        const qrUrl =
          `https://accounts.feishu.cn/oauth/v1/app/registration?device_code=${encodeURIComponent(deviceCode)}` +
          '&from=sdk&source=node-sdk%2Fzcode&tp=sdk';
        const userCode = `FS${String(1000 + feishuRegSeq).slice(-4)}-DEMO`;
        const interval = 5;
        const expiresAt = Date.now() + 600000;
        const pollDomain = 'feishu';
        state.feishuRegistration = {
          deviceCode,
          qrUrl,
          userCode,
          interval,
          expiresAt,
          domain: domainRaw,
          pollDomain,
          pollCount: 0,
          status: 'pending',
          botId: botId ?? null,
        };
        const begin = {
          ...(botId ? { botId } : {}),
          deviceCode,
          qrUrl,
          userCode,
          interval,
          expiresAt,
          domain: domainRaw,
          pollDomain,
        };
        return { ok: true, result: begin, ...begin };
      }
      if (action === 'pollFeishu') {
        const deviceCode =
          typeof payload.deviceCode === 'string' && payload.deviceCode.length > 0
            ? payload.deviceCode
            : typeof params.deviceCode === 'string' && params.deviceCode.length > 0
              ? params.deviceCode
              : undefined;
        if (!deviceCode) invalidParams([issue('payload.deviceCode', 'deviceCode is required')]);
        const botId = targetId;
        const registration = state.feishuRegistration;
        if (!registration || registration.deviceCode !== deviceCode) {
          const terminal = {
            status: 'expired',
            message: 'Feishu registration is no longer active',
            domain: typeof payload.domain === 'string' ? payload.domain : 'feishu',
            ...(botId ? { botId } : {}),
          };
          return { ok: true, result: terminal, ...terminal };
        }
        const domain =
          typeof payload.domain === 'string' &&
          ['feishu', 'lark'].includes(payload.domain)
            ? payload.domain
            : registration.domain;
        const pollDomain = 'feishu';
        if (registration.status === 'success') {
          const bot = findBot(registration.savedBotId);
          const mapped = bot ? redactBot(bot) : undefined;
          const success = {
            status: 'success',
            appId: registration.appId,
            domain: registration.domain,
            ...(registration.appName ? { appName: registration.appName } : {}),
            ...(registration.openId ? { openId: registration.openId } : {}),
            botId: registration.savedBotId,
            ...(mapped ? { bot: mapped } : {}),
          };
          return { ok: true, result: success, ...success };
        }
        registration.pollCount += 1;
        if (registration.pollCount < 2) {
          const pending = {
            status: 'pending',
            interval: registration.interval,
            domain,
            pollDomain,
            ...(botId ? { botId } : {}),
          };
          return { ok: true, result: pending, ...pending };
        }
        let bot = null;
        if (botId) {
          bot = findBot(botId);
          if (!bot) invalidParams([issue('botId', 'bot not found')]);
        } else {
          const candidates = state.bots.filter(
            (entry) =>
              (entry.provider === 'feishu' || entry.provider === 'lark') && !botHasSecret(entry),
          );
          if (candidates.length === 1) bot = candidates[0];
          else invalidParams([issue('botId', 'botId is required')]);
        }
        const appId = `cli_demo_feishu_${feishuRegSeq}`;
        const appName = 'Feishu Demo App';
        const openId = bot.providerUserId ?? 'ou_demo_feishu_user';
        bot.name = appName;
        bot.feishuAppId = appId;
        bot.credential = 'feishu_qr_demo_app_secret_not_for_output';
        const runtime = ensureRuntimeForBot(bot);
        runtime.status = bot.enabled ? 'idle' : 'disabled';
        runtime.message = 'Feishu app authorized';
        runtime.lastUpdateAt = Date.now();
        registration.status = 'success';
        registration.pollCount = 2;
        registration.botId = bot.id;
        registration.savedBotId = bot.id;
        registration.appId = appId;
        registration.appName = appName;
        registration.openId = openId;
        const mapped = redactBot(bot);
        const success = {
          status: 'success',
          appId,
          domain: registration.domain,
          appName,
          openId,
          botId: bot.id,
          bot: mapped,
        };
        return { ok: true, result: success, ...success };
      }
      if (action === 'beginWeixin') {
        const botId = targetId;
        weixinRegSeq += 1;
        const qrCode = `wx_qr_demo_${weixinRegSeq}`;
        const qrUrl = `https://ilinkai.weixin.qq.com/ilink/bot/qrcode/${encodeURIComponent(qrCode)}?bot_type=3`;
        const interval = 3;
        const expiresAt = Date.now() + 120000;
        state.weixinRegistration = {
          qrCode,
          qrUrl,
          interval,
          expiresAt,
          pollCount: 0,
          status: 'pending',
          botId: botId ?? null,
        };
        const begin = {
          ...(botId ? { botId } : {}),
          qrCode,
          qrUrl,
          interval,
          expiresAt,
        };
        return { ok: true, result: begin, ...begin };
      }
      if (action === 'pollWeixin') {
        const qrCode =
          typeof payload.qrCode === 'string' && payload.qrCode.length > 0
            ? payload.qrCode
            : typeof params.qrCode === 'string' && params.qrCode.length > 0
              ? params.qrCode
              : undefined;
        if (!qrCode) invalidParams([issue('payload.qrCode', 'qrCode is required')]);
        const botId = targetId;
        const registration = state.weixinRegistration;
        if (!registration || registration.qrCode !== qrCode) {
          const terminal = { status: 'expired', ...(botId ? { botId } : {}) };
          return { ok: true, result: terminal, ...terminal };
        }
        if (registration.status === 'success') {
          const bot = findBot(registration.savedBotId);
          const mapped = bot ? redactBot(bot) : undefined;
          const success = {
            status: 'success',
            ...(registration.providerBotId ? { botId: registration.providerBotId } : {}),
            ...(mapped ? { bot: mapped } : {}),
          };
          return { ok: true, result: success, ...success };
        }
        registration.pollCount += 1;
        if (registration.pollCount === 1 || registration.pollCount === 2) {
          const status = registration.pollCount === 1 ? 'pending' : 'scanned';
          const pending = {
            status,
            interval: registration.interval,
            ...(botId ? { botId } : {}),
          };
          return { ok: true, result: pending, ...pending };
        }
        weixinProviderBotSeq += 1;
        const providerBotId = `wx_bot_demo_${weixinProviderBotSeq}`;
        let bot = null;
        if (botId) {
          bot = findBot(botId);
          if (!bot) invalidParams([issue('botId', 'bot not found')]);
        } else {
          const candidates = state.bots.filter(
            (entry) => entry.provider === 'weixin' && !botHasSecret(entry),
          );
          if (candidates.length === 1) bot = candidates[0];
          else invalidParams([issue('botId', 'botId is required')]);
        }
        delete bot.webhookUrl;
        bot.credential = 'weixin_qr_demo_bot_token_not_for_output';
        bot.providerUserId = providerBotId;
        bot.displayName = providerBotId;
        const runtime = ensureRuntimeForBot(bot);
        runtime.status = bot.enabled ? 'idle' : 'disabled';
        runtime.message = 'Weixin bot authorized';
        runtime.lastUpdateAt = Date.now();
        if (!state.botStates.some((entry) => entry.botId === bot.id)) {
          state.botStates.push({
            botId: bot.id,
            workspacePath:
              Array.isArray(bot.allowedWorkspaces) && bot.allowedWorkspaces[0] !== '*'
                ? bot.allowedWorkspaces[0]
                : DEFAULT_WORKSPACE,
            updatedAt: Date.now(),
            weixinActivatedAt: Date.now(),
          });
        }
        registration.status = 'success';
        registration.pollCount = 3;
        registration.botId = bot.id;
        registration.savedBotId = bot.id;
        registration.providerBotId = providerBotId;
        const mapped = redactBot(bot);
        const success = {
          status: 'success',
          botId: providerBotId,
          bot: mapped,
        };
        return { ok: true, result: success, ...success };
      }
      if (action === 'recoverStorage') {
        const rawIssues = Array.isArray(params.issues)
          ? params.issues
          : Array.isArray(payload.issues)
            ? payload.issues
            : null;
        if (!rawIssues) invalidParams([issue('issues', 'issues must be an array')]);
        const issues = rawIssues.map((entry) => ({
          kind: entry?.kind,
          filename: entry?.filename,
          fingerprint: entry?.fingerprint,
        }));
        if (issues.length === 0 || issues.length > 2) {
          throw new BridgeError('zcode.upstream_error', 'Invalid Bot recovery request.');
        }
        const seenKinds = new Set();
        for (const item of issues) {
          if (
            (item.kind !== 'config' && item.kind !== 'state') ||
            typeof item.filename !== 'string' ||
            item.filename.length === 0 ||
            typeof item.fingerprint !== 'string' ||
            item.fingerprint.length === 0 ||
            seenKinds.has(item.kind)
          ) {
            throw new BridgeError('zcode.upstream_error', 'Invalid Bot recovery request.');
          }
          seenKinds.add(item.kind);
        }
        const actualIssues = state.botStorageIssues.map((entry) => ({
          kind: entry.kind,
          filename: entry.filename,
          fingerprint: entry.fingerprint,
        }));
        const matchesAll =
          issues.length === actualIssues.length &&
          issues.every((requested) =>
            actualIssues.some(
              (actual) =>
                actual.kind === requested.kind &&
                actual.filename === requested.filename &&
                actual.fingerprint === requested.fingerprint,
            ),
          );
        if (!matchesAll) {
          throw new BridgeError(
            'zcode.upstream_error',
            'Bot data changed. Reload Bot settings before restoring.',
          );
        }
        state.botStorageIssues = actualIssues.filter(
          (actual) =>
            !issues.some(
              (requested) =>
                requested.kind === actual.kind &&
                requested.filename === actual.filename &&
                requested.fingerprint === actual.fingerprint,
            ),
        );
        return { ok: true };
      }
      if (action === 'setGroupEnabled') {
        const botId = targetId;
        const chatId =
          typeof payload.chatId === 'string' && payload.chatId.length > 0
            ? payload.chatId
            : typeof params.chatId === 'string' && params.chatId.length > 0
              ? params.chatId
              : undefined;
        const enabled =
          typeof payload.enabled === 'boolean'
            ? payload.enabled
            : typeof params.enabled === 'boolean'
              ? params.enabled
              : undefined;
        if (!botId) invalidParams([issue('botId', 'botId is required')]);
        if (!chatId) invalidParams([issue('chatId', 'chatId is required')]);
        if (typeof enabled !== 'boolean') invalidParams([issue('enabled', 'enabled must be a boolean')]);
        const targets = state.botStates.filter(
          (entry) => entry.botId === botId && entry.group && entry.group.chatId === chatId,
        );
        if (targets.length === 0) {
          throw new BridgeError('zcode.upstream_error', 'Group authorization was not updated', {
            cause: 'group_not_found',
          });
        }
        for (const entry of targets) {
          entry.group.enabled = enabled;
          entry.updatedAt = Date.now();
        }
        return { ok: true };
      }
      if (action === 'retryPrivateDelivery') {
        const botId = targetId;
        const deliveryId =
          typeof payload.deliveryId === 'string' && payload.deliveryId.length > 0
            ? payload.deliveryId
            : typeof params.deliveryId === 'string' && params.deliveryId.length > 0
              ? params.deliveryId
              : undefined;
        if (!botId) invalidParams([issue('botId', 'botId is required')]);
        if (!deliveryId) invalidParams([issue('payload.deliveryId', 'deliveryId is required')]);
        const bot = findBot(botId);
        if (!bot) invalidParams([issue('botId', `unknown bot: ${botId}`)]);
        const runtime = runtimeForBot(botId);
        if (
          !bot.enabled ||
          !runtime ||
          runtime.deliveryRetryId !== deliveryId ||
          !runtime.deliveryError
        ) {
          throw new BridgeError('zcode.upstream_error', 'Private delivery is no longer available', {
            cause: 'private_delivery_unavailable',
          });
        }
        delete runtime.deliveryError;
        delete runtime.deliveryRetryId;
        runtime.status = 'connected';
        runtime.message = 'Private delivery retried (demo)';
        runtime.lastUpdateAt = Date.now();
        return { ok: true };
      }
      if (action === 'reconcileGroupResult') {
        const botId = targetId;
        const chatId = typeof payload.chatId === 'string' ? payload.chatId : undefined;
        const deliveryId = typeof payload.deliveryId === 'string' ? payload.deliveryId : undefined;
        const received = typeof payload.received === 'boolean' ? payload.received : undefined;
        if (!botId) invalidParams([issue('botId', 'botId is required')]);
        if (!chatId) invalidParams([issue('chatId', 'chatId is required')]);
        if (!deliveryId) invalidParams([issue('deliveryId', 'deliveryId is required')]);
        if (typeof received !== 'boolean') invalidParams([issue('received', 'received must be a boolean')]);
        const stateEntry = state.botStates.find(
          (entry) =>
            entry.botId === botId &&
            entry.group &&
            entry.group.chatId === chatId &&
            isPlainObject(entry.group.deliveries) &&
            isPlainObject(entry.group.deliveries[deliveryId]),
        );
        if (!stateEntry) {
          throw new BridgeError('zcode.upstream_error', 'Saved group result cannot be reconciled in the current state', {
            cause: 'group_delivery_missing',
          });
        }
        const delivery = stateEntry.group.deliveries[deliveryId];
        delivery.status = received ? 'sent' : 'failed';
        delete delivery.lastError;
        delivery.updatedAt = Date.now();
        return { ok: true, result: clone(delivery) };
      }
      if (action === 'resendGroupResult') {
        const botId = targetId;
        const chatId = typeof payload.chatId === 'string' ? payload.chatId : undefined;
        const deliveryId = typeof payload.deliveryId === 'string' ? payload.deliveryId : undefined;
        if (!botId) invalidParams([issue('botId', 'botId is required')]);
        if (!chatId) invalidParams([issue('chatId', 'chatId is required')]);
        if (!deliveryId) invalidParams([issue('deliveryId', 'deliveryId is required')]);
        const bot = findBot(botId);
        if (!bot || !['feishu', 'lark'].includes(bot.provider)) {
          throw new BridgeError('zcode.upstream_error', 'Group bot unavailable', { cause: 'group_bot_unavailable' });
        }
        const stateEntry = state.botStates.find(
          (entry) =>
            entry.botId === botId &&
            entry.group &&
            entry.group.chatId === chatId &&
            isPlainObject(entry.group.deliveries) &&
            isPlainObject(entry.group.deliveries[deliveryId]),
        );
        if (!stateEntry) {
          throw new BridgeError('zcode.upstream_error', 'Saved group result unavailable', { cause: 'group_delivery_missing' });
        }
        const delivery = stateEntry.group.deliveries[deliveryId];
        delivery.status = 'sent';
        delete delivery.lastError;
        delivery.updatedAt = Date.now();
        return { ok: true, result: clone(delivery) };
      }
      if (action === 'getGroupMemberNames') {
        const botId = targetId;
        const chatId = typeof payload.chatId === 'string' ? payload.chatId : undefined;
        if (!botId) invalidParams([issue('botId', 'botId is required')]);
        if (!chatId) invalidParams([issue('chatId', 'chatId is required')]);
        const stateEntry = state.botStates.find(
          (entry) => entry.botId === botId && entry.group && entry.group.chatId === chatId,
        );
        const ownerId = stateEntry?.group?.ownerId ?? 'ou_demo_feishu_user';
        return { ok: true, result: { [ownerId]: 'Demo Owner' } };
      }
      if (action === 'status') {
        const statusResult = currentBotStatusObject();
        return { ok: true, result: statusResult, runtime: statusResult.runtime };
      }
      if (action === 'test') {
        if (!targetId) invalidParams([issue('id', 'id is required')]);
        const bot = findBot(targetId);
        if (!bot) {
          const testResult = { ok: false, message: 'Bot not found.' };
          return { ok: true, result: testResult, message: testResult.message };
        }
        if (['dingding', 'discord', 'wecom'].includes(bot.provider)) {
          const testResult = {
            ok: false,
            message: `${bot.provider} is reserved for a future version.`,
            provider: bot.provider,
          };
          return { ok: true, result: testResult, message: testResult.message };
        }
        const testResult = {
          ok: true,
          message: 'Bot connection test passed (demo)',
          ...(bot.displayName || bot.name ? { name: bot.displayName || bot.name } : {}),
          provider: bot.provider,
        };
        return { ok: true, result: testResult, message: testResult.message };
      }
      if (action === 'toggle') {
        if (!targetId) invalidParams([issue('id', 'id is required')]);
        const bot = findBot(targetId);
        if (!bot) invalidParams([issue('id', `unknown bot: ${targetId}`)]);
        bot.enabled = typeof payload.enabled === 'boolean' ? payload.enabled : !bot.enabled;
        const runtime = ensureRuntimeForBot(bot);
        runtime.status = bot.enabled
          ? botHasSecret(bot)
            ? runtime.status === 'error'
              ? 'error'
              : 'idle'
            : 'idle'
          : 'disabled';
        runtime.lastUpdateAt = Date.now();
        const mapped = redactBot(bot);
        return { ok: true, result: mapped, bot: mapped };
      }
      if (action === 'resetState') {
        const contextKey =
          (typeof payload.contextKey === 'string' && payload.contextKey.length > 0
            ? payload.contextKey
            : null) ??
          topLevelId ??
          (typeof payload.id === 'string' && payload.id.length > 0 ? payload.id : null) ??
          (typeof payload.botId === 'string' && payload.botId.length > 0 ? payload.botId : null);
        if (!contextKey) invalidParams([issue('id', 'id is required')]);
        state.botStates = state.botStates.filter((entry) => entry.botId !== contextKey);
        state.bindCodes.delete(contextKey);
        const bot = findBot(contextKey);
        if (bot) {
          const runtime = ensureRuntimeForBot(bot);
          runtime.status = bot.enabled ? (botHasSecret(bot) ? 'idle' : 'disabled') : 'disabled';
          runtime.lastUpdateAt = Date.now();
          delete runtime.deliveryError;
          delete runtime.deliveryRetryId;
        }
        return { ok: true };
      }
      return { ok: false, message: 'unsupported bot action' };
    }    default: {
      throw new BridgeError('bridge.method_not_found', `Unknown method: ${method}`, { method });
    }
  }
}