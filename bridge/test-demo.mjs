#!/usr/bin/env node
import { spawn } from 'node:child_process';
import readline from 'node:readline';
import assert from 'node:assert/strict';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const BRIDGE_DIR = path.dirname(fileURLToPath(import.meta.url));
const INDEX = path.join(BRIDGE_DIR, 'index.mjs');

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

class BridgeClient {
  constructor(args = []) {
    this.child = spawn(process.execPath, [INDEX, ...args], {
      cwd: BRIDGE_DIR,
      stdio: ['pipe', 'pipe', 'pipe'],
    });
    this.transcript = [];
    this.nextId = 1;
    this.pending = new Map();
    this.stderr = '';
    this.badLines = [];
    this.exit = null;
    this.child.stderr.on('data', (chunk) => {
      this.stderr += chunk.toString('utf8');
    });
    this.rl = readline.createInterface({ input: this.child.stdout });
    this.rl.on('line', (line) => {
      let item;
      try {
        item = JSON.parse(line);
      } catch (err) {
        this.badLines.push({ line, error: String(err) });
        return;
      }
      this.transcript.push(item);
      if (item && item.id !== undefined && item.id !== null) {
        const resolver = this.pending.get(item.id);
        if (resolver) {
          this.pending.delete(item.id);
          resolver(item);
        }
      }
    });
    this.exitPromise = new Promise((resolve) => {
      this.child.on('exit', (code, signal) => {
        this.exit = { code, signal };
        resolve({ code, signal });
      });
    });
  }

  mark() {
    return this.transcript.length;
  }

  sendRaw(line) {
    this.child.stdin.write(`${line}\n`);
  }

  request(method, params, id) {
    const reqId = id ?? this.nextId++;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(reqId);
        reject(
          new Error(
            `timeout waiting response id=${reqId} method=${method}\nstderr tail: ${this.stderr.slice(-1200)}`,
          ),
        );
      }, 8000);
      this.pending.set(reqId, (item) => {
        clearTimeout(timer);
        resolve(item);
      });
      const obj = { id: reqId, method };
      if (params !== undefined) obj.params = params;
      this.child.stdin.write(`${JSON.stringify(obj)}\n`);
    });
  }

  async rpc(method, params) {
    const frame = await this.request(method, params);
    if (frame.error) {
      throw new Error(
        `RPC ${method} failed: ${JSON.stringify(frame.error)}\nstderr: ${this.stderr.slice(-1200)}`,
      );
    }
    return frame.result;
  }

  async rpcError(method, params) {
    const frame = await this.request(method, params);
    assert.ok(frame.error, `expected error for ${method}, got: ${JSON.stringify(frame.result)}`);
    return frame.error;
  }

  async waitUntil(fn, label = 'condition', timeout = 12000) {
    const start = Date.now();
    for (;;) {
      let value;
      try {
        value = fn();
      } catch {
        value = false;
      }
      if (value) return value;
      if (Date.now() - start > timeout) {
        throw new Error(
          `timeout waiting for ${label}\nlast frames: ${JSON.stringify(this.transcript.slice(-6))}\nstderr tail: ${this.stderr.slice(-1500)}`,
        );
      }
      await sleep(2);
    }
  }

  waitEvent(eventName, predicate = () => true, opts = {}) {
    const since = opts.since ?? 0;
    const timeout = opts.timeout ?? 12000;
    return this.waitUntil(() => {
      for (let i = since; i < this.transcript.length; i += 1) {
        const item = this.transcript[i];
        if (item && item.event === eventName && predicate(item.params, item)) {
          return { item, index: i, params: item.params };
        }
      }
      return null;
    }, opts.label ?? `event ${eventName}`, timeout);
  }

  eventsSince(mark, eventName, predicate = () => true) {
    return this.transcript
      .slice(mark)
      .filter((item) => item && item.event === eventName && predicate(item.params, item))
      .map((item) => item.params);
  }

  framesSince(mark) {
    return this.transcript.slice(mark);
  }

  findIndex(predicate, since = 0) {
    for (let i = since; i < this.transcript.length; i += 1) {
      if (predicate(this.transcript[i], i)) return i;
    }
    return -1;
  }

  async close() {
    if (this.exit) return this.exit;
    try {
      this.child.stdin.end();
    } catch {
      // ignore
    }
    const raced = await Promise.race([
      this.exitPromise,
      sleep(2000).then(() => ({ timeout: true })),
    ]);
    if (raced.timeout) {
      this.child.kill('SIGKILL');
      await this.exitPromise;
    }
    return this.exit ?? raced;
  }
}

function reconstructRows(snapshotRows, frames, sessionId) {
  const rows = new Map();
  for (const row of snapshotRows ?? []) rows.set(row.rowId, structuredClone(row));
  for (const frame of frames) {
    if (!frame || frame.sessionId !== sessionId) continue;
    for (const delta of frame.deltas ?? []) {
      if (delta.op === 'row.appended' || delta.op === 'row.upserted') {
        rows.set(delta.row.rowId, structuredClone(delta.row));
      } else if (delta.op === 'row.delta') {
        const row = rows.get(delta.rowId);
        if (!row) continue;
        if (delta.path === 'output.text') {
          row.output = row.output ?? {};
          row.output.text = (row.output.text ?? '') + delta.append;
        } else {
          row[delta.path] = (row[delta.path] ?? '') + delta.append;
        }
      } else if (delta.op === 'row.removed') {
        rows.delete(delta.fromRowId ?? delta.rowId);
      }
    }
  }
  return rows;
}

function countCodePoints(text) {
  let n = 0;
  for (const _ of text) n += 1;
  return n;
}

async function main() {
  let passed = 0;
  const step = async (name, fn) => {
    const start = Date.now();
    try {
      await fn();
      passed += 1;
      console.log(`ok ${passed} - ${name} (${Date.now() - start}ms)`);
    } catch (err) {
      console.error(`not ok - ${name}`);
      console.error(err?.stack || err);
      throw err;
    }
  };

  const client = new BridgeClient([
    '--demo',
    '--demo-rate',
    '2000',
    '--demo-chunk-chars',
    '512',
  ]);

  try {
    await step('bridge.ready + hello/ping + protocol errors', async () => {
      const ready = await client.waitEvent('bridge.ready');
      const info = ready.params;
      assert.equal(info.protocolVersion, 1);
      assert.equal(info.mode, 'demo');
      assert.equal(info.zcodeVersion, 'demo-4.2.0');
      assert.match(info.bridgeVersion, /^\d+\.\d+\.\d+/);
      assert.equal(typeof info.pid, 'number');
      assert.equal(typeof info.startedAt, 'number');
      assert.deepEqual(info.capabilities, {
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
      });

      const hello = await client.rpc('hello', { client: 'test-demo', version: '0.1.0' });
      assert.equal(hello.info.mode, 'demo');
      assert.equal(hello.info.protocolVersion, 1);
      assert.equal(typeof hello.now, 'number');

      const ping = await client.rpc('ping', { nonce: 'abc' });
      assert.equal(ping.pong, true);
      assert.equal(ping.nonce, 'abc');
      assert.equal(typeof ping.now, 'number');

      // invalid JSON -> id null, bridge.invalid_json
      let mark = client.mark();
      client.sendRaw('{not valid json');
      const badJson = await client.waitUntil(
        () =>
          client
            .framesSince(mark)
            .find((item) => item.id === null && item.error && item.error.code === 'bridge.invalid_json'),
        'invalid_json response',
      );
      assert.equal(badJson.error.code, 'bridge.invalid_json');
      assert.equal(typeof badJson.error.details.line, 'number');

      // non-object JSON -> id null bridge.invalid_request
      mark = client.mark();
      client.sendRaw('[]');
      const invalidReq = await client.waitUntil(
        () => client.framesSince(mark).find((item) => item.id === null && item.error),
        'invalid_request response',
      );
      assert.equal(invalidReq.error.code, 'bridge.invalid_request');

      // valid id missing method
      mark = client.mark();
      client.sendRaw(JSON.stringify({ id: 9001, params: {} }));
      const missingMethod = await client.waitUntil(
        () => client.framesSince(mark).find((item) => item.id === 9001 && item.error),
        'missing method response',
      );
      assert.equal(missingMethod.error.code, 'bridge.invalid_request');

      // invalid params type
      const invalidParams = await client.rpcError('projects.list', null);
      assert.equal(invalidParams.code, 'bridge.invalid_params');
      assert.ok(Array.isArray(invalidParams.details.issues));

      // unknown method
      const unknown = await client.rpcError('not.a.method', {});
      assert.equal(unknown.code, 'bridge.method_not_found');
      assert.equal(unknown.details.method, 'not.a.method');

      // duplicate in-flight id in the same chunk
      mark = client.mark();
      const dupLine = JSON.stringify({ id: 777, method: 'sessions.list', params: {} });
      client.child.stdin.write(`${dupLine}\n${dupLine}\n`);
      await client.waitUntil(
        () =>
          client
            .framesSince(mark)
            .filter((item) => item.id === 777 && (item.result || item.error)).length >= 2,
        'duplicate id responses',
      );
      const dupFrames = client
        .framesSince(mark)
        .filter((item) => item.id === 777 && (item.result || item.error));
      assert.equal(dupFrames.filter((f) => f.result).length, 1);
      const dupError = dupFrames.find((f) => f.error);
      assert.equal(dupError.error.code, 'bridge.invalid_request');
      assert.equal(dupError.error.details.reason, 'duplicate in-flight id');
    });

    await step('projects.* + sessions.* CRUD', async () => {
      const projects = await client.rpc('projects.list', {});
      assert.equal(projects.projects.length, 3);
      const names = projects.projects.map((p) => p.name);
      assert.deepEqual(names, ['zcode-rune', 'demo-web', 'demo-cli']);
      assert.equal(projects.projects[0].pinned, true);
      assert.equal(projects.projects[0].sessionCount, 5);
      assert.equal(projects.projects[1].sessionCount, 3);
      assert.equal(projects.projects[2].sessionCount, 2);
      for (const p of projects.projects) {
        assert.equal(p.hostId, 'local');
        assert.equal(p.deleted, false);
        assert.equal(p.primaryRootStatus, 'available');
        assert.equal(typeof p.lastActivityAt, 'number');
        assert.equal(p.roots[0].rootPath, p.primaryRoot);
      }

      const sessionsAll = await client.rpc('sessions.list', {});
      assert.equal(sessionsAll.sessions.length, 10);
      const ids = sessionsAll.sessions.map((s) => s.sessionId).sort();
      assert.deepEqual(ids, [
        'sess_console_failover',
        'sess_console_pricing',
        'sess_console_r2',
        'sess_demo_cli_async',
        'sess_demo_cli_world',
        'sess_rune_bridge',
        'sess_rune_git',
        'sess_rune_mega',
        'sess_rune_ui',
        'sess_rune_workflow',
      ]);
      for (const s of sessionsAll.sessions) {
        assert.equal(s.hostId, 'local');
        assert.equal(typeof s.phase, 'string');
        assert.equal(typeof s.createdAt, 'number');
        assert.equal(typeof s.updatedAt, 'number');
        assert.ok('lastError' in s);
      }
      const world = sessionsAll.sessions.find((s) => s.sessionId === 'sess_demo_cli_world');
      assert.equal(world.archived, true);
      const activeSessions = await client.rpc('sessions.list', { includeArchived: false });
      assert.equal(activeSessions.sessions.length, 9);
      assert.ok(!activeSessions.sessions.some((s) => s.sessionId === 'sess_demo_cli_world'));
      const runeSessions = await client.rpc('sessions.list', { projectId: 'proj_zcode_rune' });
      assert.equal(runeSessions.sessions.length, 5);
      const wsSessions = await client.rpc('sessions.list', {
        workspacePath: '/workspace/demo-cli',
      });
      assert.equal(wsSessions.sessions.length, 2);
      // pinned DESC, updatedAt DESC
      assert.equal(runeSessions.sessions[0].sessionId, 'sess_rune_mega');
      assert.equal(runeSessions.sessions[0].pinned, true);

      // projects.open new path
      let mark = client.mark();
      const opened = await client.rpc('projects.open', {
        path: '/workspace/demo-project',
        name: 'Demo Project',
      });
      assert.equal(opened.created, true);
      assert.equal(opened.project.name, 'Demo Project');
      assert.equal(opened.project.nameOverridden, true);
      assert.equal(opened.project.primaryRoot, '/workspace/demo-project');
      const openedEvent = await client.waitEvent('projects.changed', (p) => p.reason === 'opened' && p.projectId === opened.project.id, { since: mark });
      assert.ok(openedEvent.params.at > 0);
      const openedAgain = await client.rpc('projects.open', { path: '/workspace/demo-project' });
      assert.equal(openedAgain.created, false);
      assert.equal(openedAgain.project.id, opened.project.id);
      const projectsAfterOpen = await client.rpc('projects.list', {});
      assert.equal(projectsAfterOpen.projects.length, 4);

      // files in opened project
      const openedFiles = await client.rpc('files.list', { path: '/workspace/demo-project' });
      assert.ok(openedFiles.entries.some((e) => e.name === 'README.md' && e.type === 'file'));
      assert.ok(openedFiles.entries.some((e) => e.name === 'src' && e.type === 'directory'));

      // sessions.create draft
      mark = client.mark();
      const created = await client.rpc('sessions.create', {
        projectId: opened.project.id,
        modelSelection: {
          providerId: 'zai',
          modelId: 'glm-4.7',
          options: { reasoningLevel: 'high' },
        },
        mode: 'build',
      });
      assert.match(created.sessionId, /^sess_/);
      assert.equal(created.projectId, opened.project.id);
      assert.equal(created.workspacePath, '/workspace/demo-project');
      assert.deepEqual(created.additionalDirectories, []);
      assert.equal(created.ackStatus, 'accepted');
      const createdEvent = await client.waitEvent('sessions.changed', (p) => p.reason === 'task_created' && p.sessionId === created.sessionId, { since: mark });
      assert.equal(createdEvent.params.session.phase, 'draft');
      const afterCreate = await client.rpc('sessions.list', { projectId: opened.project.id });
      assert.equal(afterCreate.sessions.length, 1);
      assert.equal(afterCreate.sessions[0].phase, 'draft');

      // sessions.rename
      mark = client.mark();
      const renamed = await client.rpc('sessions.rename', {
        sessionId: created.sessionId,
        workspacePath: created.workspacePath,
        title: 'Renamed Demo',
      });
      assert.equal(renamed.session.title, 'Renamed Demo');
      assert.equal(renamed.session.titleOverridden, true);
      const renameEvent = await client.waitEvent('sessions.changed', (p) => p.reason === 'bridge_renamed' && p.sessionId === created.sessionId, { since: mark });
      assert.equal(renameEvent.params.session.sessionId, created.sessionId);

      // sessions.delete
      mark = client.mark();
      const deleted = await client.rpc('sessions.delete', {
        sessionId: created.sessionId,
        workspacePath: created.workspacePath,
      });
      assert.equal(deleted.deleted, true);
      const deleteEvent = await client.waitEvent('sessions.changed', (p) => p.reason === 'bridge_deleted' && p.sessionId === created.sessionId, { since: mark });
      assert.equal(deleteEvent.params.session, null);
      const afterDelete = await client.rpc('sessions.list', { projectId: opened.project.id });
      assert.equal(afterDelete.sessions.length, 0);

      // projects.remove soft delete
      mark = client.mark();
      const removed = await client.rpc('projects.remove', { projectId: opened.project.id });
      assert.equal(removed.projectId, opened.project.id);
      assert.equal(removed.removed, true);
      assert.equal(removed.purged, false);
      await client.waitEvent('projects.changed', (p) => p.reason === 'removed' && p.projectId === opened.project.id, { since: mark });
      await client.waitEvent('sessions.changed', (p) => p.workspacePath === '/workspace/demo-project' && p.sessionId === null && p.reason === 'task_deleted', { since: mark });
      const afterRemove = await client.rpc('projects.list', {});
      assert.equal(afterRemove.projects.length, 3);
      const withDeleted = await client.rpc('projects.list', { includeDeleted: true });
      assert.equal(withDeleted.projects.length, 4);
      const deletedProj = withDeleted.projects.find((p) => p.id === opened.project.id);
      assert.equal(deletedProj.deleted, true);
    });

    await step('models.* + files.* + git.*', async () => {
      const models = await client.rpc('models.list', {});
      assert.equal(typeof models.revision, 'number');
      assert.ok(models.providers.length >= 1);
      const zai = models.providers.find((p) => p.providerId === 'zai');
      assert.ok(zai);
      const glm = zai.models.find((m) => m.modelId === 'glm-4.7');
      assert.deepEqual(glm.reasoningLevels, ['low', 'medium', 'high']);
      assert.deepEqual(models.preferredSelection, {
        providerId: 'zai',
        modelId: 'glm-4.7',
        options: { reasoningLevel: 'high' },
      });
      assert.deepEqual(models.effectiveSelection, models.preferredSelection);
      assert.equal(models.defaultSelection, null);

      const defaultSelect = await client.rpc('models.select', {
        providerId: 'deepseek',
        modelId: 'deepseek-v3',
        reasoningLevel: 'high',
      });
      assert.equal(defaultSelect.scope, 'default');
      assert.deepEqual(defaultSelect.selection, {
        providerId: 'deepseek',
        modelId: 'deepseek-v3',
        options: { reasoningLevel: 'high' },
      });
      const modelsAfter = await client.rpc('models.list', {});
      assert.deepEqual(modelsAfter.defaultSelection, defaultSelect.selection);
      assert.deepEqual(modelsAfter.effectiveSelection, defaultSelect.selection);
      const badModel = await client.rpcError('models.select', {
        providerId: 'nope',
        modelId: 'nope',
      });
      assert.equal(badModel.code, 'bridge.invalid_params');

      const notSubscribed = await client.rpcError('models.select', {
        sessionId: 'sess_console_pricing',
        workspacePath: '/workspace/demo-web',
        providerId: 'zai',
        modelId: 'glm-4.7',
      });
      assert.equal(notSubscribed.code, 'zcode.session_not_subscribed');

      // files.list root + hidden + outside roots
      const rootList = await client.rpc('files.list', { path: '/workspace/zcode-rune' });
      assert.equal(rootList.path, '/workspace/zcode-rune');
      const names = rootList.entries.map((e) => e.name);
      assert.ok(names.includes('bridge'));
      assert.ok(names.includes('docs'));
      assert.ok(names.includes('README.md'));
      assert.ok(!names.includes('.gitignore'));
      const dirIndex = names.indexOf('bridge');
      const readmeIndex = names.indexOf('README.md');
      assert.ok(dirIndex < readmeIndex, 'directories sorted before files');
      const hiddenList = await client.rpc('files.list', {
        path: '/workspace/zcode-rune',
        includeHidden: true,
      });
      assert.ok(hiddenList.entries.some((e) => e.name === '.gitignore' && e.type === 'file'));

      const outside = await client.rpcError('files.list', { path: '/etc' });
      assert.equal(outside.code, 'zcode.path_outside_workspace');
      assert.ok(Array.isArray(outside.details.allowedRoots));
      assert.ok(outside.details.allowedRoots.includes('/workspace/zcode-rune'));
      const traversal = await client.rpcError('files.read', {
        path: '/workspace/zcode-rune/../../etc/passwd',
      });
      assert.equal(traversal.code, 'zcode.path_outside_workspace');

      const protocolEntry = rootList.entries.find((e) => e.name === 'docs');
      const docsList = await client.rpc('files.list', { path: protocolEntry.path });
      assert.ok(docsList.entries.some((e) => e.name === 'bridge-protocol.md'));

      const readme = await client.rpc('files.read', {
        path: '/workspace/zcode-rune/README.md',
        offset: 0,
        length: 1024,
      });
      assert.equal(readme.path, '/workspace/zcode-rune/README.md');
      assert.ok(readme.content.includes('# zcode-rune'));
      assert.equal(typeof readme.totalBytes, 'number');
      assert.equal(readme.isBinary, false);
      assert.equal(readme.truncated, readme.bytesRead < readme.totalBytes);
      const partial = await client.rpc('files.read', {
        path: '/workspace/zcode-rune/README.md',
        offset: 0,
        length: 10,
      });
      assert.equal(partial.bytesRead, 10);
      assert.equal(partial.truncated, true);
      const protocolRead = await client.rpc('files.read', {
        path: '/workspace/zcode-rune/docs/bridge-protocol.md',
      });
      assert.ok(protocolRead.content.includes('Rule 001'));
      assert.ok(protocolRead.totalBytes > 5000);
      const missingFile = await client.rpcError('files.read', {
        path: '/workspace/zcode-rune/does-not-exist.md',
      });
      assert.equal(missingFile.code, 'zcode.upstream_error');

      // git.status / git.diff
      const gitStatus = await client.rpc('git.status', { workspacePath: '/workspace/zcode-rune' });
      assert.equal(gitStatus.summary.branchName, 'main');
      assert.equal(gitStatus.summary.isDirty, true);
      assert.equal(gitStatus.summary.isRepository, true);
      assert.equal(gitStatus.unstaged.length, 2);
      assert.equal(gitStatus.staged.length, 1);
      const protoChange = gitStatus.unstaged.find(
        (c) => c.repoRelativePath === 'docs/bridge-protocol.md',
      );
      assert.equal(protoChange.added, 120);
      assert.equal(protoChange.removed, 8);
      assert.equal(protoChange.kind, 'modified');
      assert.equal(gitStatus.staged[0].repoRelativePath, 'README.md');
      assert.equal(gitStatus.staged[0].section, 'staged');

      const diff = await client.rpc('git.diff', {
        workspacePath: '/workspace/zcode-rune',
        path: 'docs/bridge-protocol.md',
        sourceId: 'unstaged',
      });
      assert.equal(diff.availability, 'patch');
      assert.equal(diff.path, '/workspace/zcode-rune/docs/bridge-protocol.md');
      assert.ok(diff.patch.includes('--- a/docs/bridge-protocol.md'));
      assert.ok(diff.patch.includes('+++ b/docs/bridge-protocol.md'));
      assert.ok(diff.patch.includes('@@'));
      assert.ok(diff.patch.includes('logs and console output are always redirected to stderr.'));
      assert.notEqual(diff.beforeContent, diff.afterContent);

      const stagedDiff = await client.rpc('git.diff', {
        workspacePath: '/workspace/zcode-rune',
        path: 'README.md',
        staged: true,
      });
      assert.equal(stagedDiff.availability, 'patch');
      const wrongSource = await client.rpc('git.diff', {
        workspacePath: '/workspace/zcode-rune',
        path: 'README.md',
        sourceId: 'unstaged',
      });
      assert.equal(wrongSource.availability, 'unavailable');

      const gitConsole = await client.rpc('git.status', { workspacePath: '/workspace/demo-web' });
      assert.equal(gitConsole.summary.branchName, 'dev');
      assert.equal(gitConsole.summary.isDirty, true);
      assert.equal(gitConsole.unstaged.length, 2);
      const consoleDiff = await client.rpc('git.diff', {
        workspacePath: '/workspace/demo-web',
        path: 'packages/console/src/routing/failover.ts',
      });
      assert.equal(consoleDiff.availability, 'patch');
      assert.ok(consoleDiff.patch.includes('+export async function routeWithFailover') || consoleDiff.patch.includes('timeoutMs'));

      const gitDemoCli = await client.rpc('git.status', { workspacePath: '/workspace/demo-cli' });
      assert.equal(gitDemoCli.summary.branchName, 'main');
      assert.equal(gitDemoCli.summary.isDirty, false);
      assert.equal(gitDemoCli.unstaged.length, 0);
      const demoCliDiff = await client.rpc('git.diff', {
        workspacePath: '/workspace/demo-cli',
        path: 'src/unknown.rs',
        sourceId: 'unstaged',
      });
      assert.equal(demoCliDiff.availability, 'unavailable');
      assert.equal(demoCliDiff.path, '/workspace/demo-cli/src/unknown.rs');
    });

    await step('subscribe rich UI session: ACK -> snapshot -> status', async () => {
      let mark = client.mark();
      const sub = await client.rpc('session.subscribe', {
        sessionId: 'sess_rune_ui',
        workspacePath: '/workspace/zcode-rune',
      });
      assert.equal(sub.sessionId, 'sess_rune_ui');
      assert.equal(sub.mode, 'snapshot');
      assert.equal(sub.topic, 'conversation/sess_rune_ui');
      assert.ok(sub.subscriptionId);
      const snapshot = await client.waitEvent('session.snapshot', (p) => p.subscriptionId === sub.subscriptionId, { since: mark });
      const responseIndex = client.findIndex((item) => item.id !== undefined && item.result?.subscriptionId === sub.subscriptionId, mark);
      assert.ok(responseIndex !== -1 && responseIndex < snapshot.index, 'subscribe response precedes snapshot');
      const sp = snapshot.params;
      assert.equal(sp.sessionId, 'sess_rune_ui');
      assert.equal(sp.workspacePath, '/workspace/zcode-rune');
      assert.equal(sp.topic, 'conversation/sess_rune_ui');
      assert.equal(sp.fromSeq, 0);
      assert.equal(sp.toSeq, sp.snapshot.seq);
      assert.equal(sp.snapshot.protocolVersion, 1);
      assert.equal(sp.snapshot.rows.totalCount, 5);
      assert.equal(sp.snapshot.rows.window.length, 5);
      assert.equal(sp.snapshot.rows.firstRowId, 1);
      const uiText = sp.snapshot.rows.window.find((r) => r.kind === 'assistantText').text;
      assert.ok(uiText.includes('```ts'));
      assert.ok(uiText.includes('```rust'));
      assert.ok(uiText.includes('$$'));
      assert.ok(uiText.includes('```mermaid'));
      assert.ok(uiText.includes('sequenceDiagram'));
      assert.ok(uiText.includes('| 能力 | 状态 | 备注 |'));
      assert.ok(uiText.includes('[^1]'));
      const uiReasoning = sp.snapshot.rows.window.find((r) => r.kind === 'reasoning');
      assert.equal(uiReasoning.state, 'complete');
      const status = await client.waitEvent('session.status', (p) => p.subscriptionId === sub.subscriptionId, { since: mark });
      assert.equal(status.params.phase, 'completedSuccess');
      assert.equal(status.params.sessionEnded, true);
      assert.equal(status.params.canStop, false);
      assert.equal(status.params.pendingInteraction, null);
      const unsub = await client.rpc('session.unsubscribe', {
        sessionId: 'sess_rune_ui',
        workspacePath: '/workspace/zcode-rune',
        subscriptionId: sub.subscriptionId,
      });
      assert.deepEqual(unsub, { unsubscribed: true });
    });

    await step('permission flow: pending on subscribe -> replyPermission -> resume', async () => {
      let mark = client.mark();
      const sub = await client.rpc('session.subscribe', {
        sessionId: 'sess_rune_bridge',
        workspacePath: '/workspace/zcode-rune',
      });
      assert.equal(sub.mode, 'snapshot');
      const snapshot = await client.waitEvent('session.snapshot', (p) => p.subscriptionId === sub.subscriptionId, { since: mark });
      const snap = snapshot.params.snapshot;
      assert.equal(snap.pendingInteractions.length, 1);
      const interaction = snap.pendingInteractions[0];
      assert.equal(interaction.interactionId, 'int_rune_1');
      assert.equal(interaction.kind, 'permission');
      assert.equal(interaction.payload.toolName, 'bash');
      assert.deepEqual(
        interaction.payload.options.map((o) => o.optionId),
        ['allow', 'allowAlways', 'deny'],
      );
      const bashRow = snap.rows.window.find((r) => r.rowId === 4);
      assert.equal(bashRow.kind, 'toolCall');
      assert.equal(bashRow.status, 'pendingApproval');
      assert.equal(bashRow.approvalInteractionId, 'int_rune_1');

      const permReq = await client.waitEvent('session.permission', (p) => p.subscriptionId === sub.subscriptionId && p.action === 'request', { since: mark });
      assert.equal(permReq.params.interactionId, 'int_rune_1');
      assert.equal(permReq.params.kind, 'permission');
      assert.equal(permReq.params.interaction.interactionId, 'int_rune_1');
      const statusPending = await client.waitEvent('session.status', (p) => p.subscriptionId === sub.subscriptionId && p.pendingInteraction !== null, { since: mark });
      assert.deepEqual(statusPending.params.pendingInteraction, { permissionCount: 1, userInputCount: 0 });
      assert.equal(statusPending.params.phase, 'running');

      const badOption = await client.rpcError('session.replyPermission', {
        sessionId: 'sess_rune_bridge',
        workspacePath: '/workspace/zcode-rune',
        interactionId: 'int_rune_1',
        optionId: 'not-an-option',
      });
      assert.equal(badOption.code, 'bridge.invalid_params');

      mark = client.mark();
      const reply = await client.rpc('session.replyPermission', {
        sessionId: 'sess_rune_bridge',
        workspacePath: '/workspace/zcode-rune',
        interactionId: 'int_rune_1',
        optionId: 'allow',
      });
      assert.equal(reply.ack.status, 'accepted');
      assert.equal(reply.ack.result.type, 'resolveInteraction');
      assert.equal(reply.ack.result.resolvedBy.optionId, 'allow');
      const resolved = await client.waitEvent('session.permission', (p) => p.subscriptionId === sub.subscriptionId && p.action === 'resolved', { since: mark });
      assert.equal(resolved.params.interactionId, 'int_rune_1');
      assert.equal(resolved.params.interaction, null);
      const deltas = await client.waitUntil(
        () => client.eventsSince(mark, 'session.delta', (p) => p.subscriptionId === sub.subscriptionId).find((p) => p.deltas.some((d) => d.op === 'row.upserted' && d.row.rowId === 4 && d.row.status === 'success')),
        'toolCall success delta',
      );
      assert.equal(deltas.deltas.find((d) => d.op === 'row.upserted' && d.row.rowId === 4).row.output.display.kind, 'bash_output');
      const finalStatus = await client.waitEvent('session.status', (p) => p.subscriptionId === sub.subscriptionId && p.phase === 'completedSuccess', { since: mark });
      assert.equal(finalStatus.params.sessionEnded, true);
      assert.equal(finalStatus.params.pendingInteraction, null);
      const after = await client.rpc('sessions.list', { projectId: 'proj_zcode_rune' });
      const bridgeSummary = after.sessions.find((s) => s.sessionId === 'sess_rune_bridge');
      assert.equal(bridgeSummary.phase, 'completedSuccess');
      await client.rpc('session.unsubscribe', {
        sessionId: 'sess_rune_bridge',
        workspacePath: '/workspace/zcode-rune',
        subscriptionId: sub.subscriptionId,
      });
    });

    await step('demo.configure + session.send streaming + pause/resume + cancel + models.select session', async () => {
      const cfg = await client.rpc('demo.configure', { rate: 120, chunkChars: 40, paused: false });
      assert.equal(cfg.rate, 120);
      assert.equal(cfg.chunkChars, 40);
      assert.equal(cfg.paused, false);
      assert.equal(cfg.autoApproveMs, null);
      const badCfg = await client.rpcError('demo.configure', { rate: 9999 });
      assert.equal(badCfg.code, 'bridge.invalid_params');

      let mark = client.mark();
      const sub = await client.rpc('session.subscribe', {
        sessionId: 'sess_console_pricing',
        workspacePath: '/workspace/demo-web',
      });
      assert.equal(sub.mode, 'snapshot');
      await client.waitEvent('session.snapshot', (p) => p.subscriptionId === sub.subscriptionId, { since: mark });

      // models.select with session + active subscription
      mark = client.mark();
      const selected = await client.rpc('models.select', {
        sessionId: 'sess_console_pricing',
        workspacePath: '/workspace/demo-web',
        providerId: 'zai',
        modelId: 'glm-4.7-flash',
        reasoningLevel: 'medium',
      });
      assert.equal(selected.scope, 'session');
      assert.deepEqual(selected.selection, {
        providerId: 'zai',
        modelId: 'glm-4.7-flash',
        options: { reasoningLevel: 'medium' },
      });
      assert.equal(selected.ack.status, 'accepted');
      const modelDelta = await client.waitUntil(
        () => client.eventsSince(mark, 'session.delta', (p) => p.subscriptionId === sub.subscriptionId).find((p) => p.deltas.some((d) => d.op === 'state.updated' && d.patch.config)),
        'models.select delta',
      );
      const cfgPatch = modelDelta.deltas.find((d) => d.op === 'state.updated' && d.patch.config).patch.config;
      assert.equal(cfgPatch.model, 'glm-4.7-flash');
      assert.equal(cfgPatch.thought, 'medium');
      const modelStatus = await client.waitEvent('session.status', (p) => p.subscriptionId === sub.subscriptionId && p.model === 'glm-4.7-flash', { since: mark });
      assert.equal(modelStatus.params.thought, 'medium');
      const modelChanged = await client.waitEvent('sessions.changed', (p) => p.sessionId === 'sess_console_pricing' && p.reason === 'task_model_changed', { since: mark });
      assert.equal(modelChanged.params.session.model, 'glm-4.7-flash');

      // session.send -> streaming loop
      mark = client.mark();
      const sent = await client.rpc('session.send', {
        sessionId: 'sess_console_pricing',
        workspacePath: '/workspace/demo-web',
        text: '请流式输出并验证暂停、恢复与取消。',
        requestedDelivery: 'startNow',
      });
      assert.equal(sent.ack.status, 'accepted');
      assert.equal(sent.ack.result.type, 'inputAccepted');
      assert.equal(sent.ack.result.delivery, 'startNow');
      const initDelta = await client.waitUntil(
        () => client.eventsSince(mark, 'session.delta', (p) => p.subscriptionId === sub.subscriptionId).find((p) => p.deltas.some((d) => d.op === 'row.appended' && d.row.kind === 'assistantText')),
        'session.send init delta',
      );
      assert.equal(initDelta.fromSeq, modelDelta.toSeq);
      const firstTextDelta = await client.waitUntil(
        () => client.eventsSince(mark, 'session.delta', (p) => p.subscriptionId === sub.subscriptionId).find((p) => p.deltas.some((d) => d.op === 'row.delta' && d.path === 'text')),
        'first streaming delta',
      );
      const firstAppend = firstTextDelta.deltas.find((d) => d.op === 'row.delta' && d.path === 'text').append;
      assert.ok(countCodePoints(firstAppend) <= 40);
      assert.equal(client.badLines.length, 0, 'stdout lines must all be valid JSON');

      // sequence continuity for all deltas of this subscription
      const allFrames = client
        .transcript.filter((item) => item && item.event === 'session.delta' && item.params.subscriptionId === sub.subscriptionId)
        .map((item) => item.params);
      // init delta from earlier snapshot seq; continuity from subscribe snapshot isn't tracked here, but post-send frames continue
      for (let i = 1; i < allFrames.length; i += 1) {
        assert.equal(allFrames[i].fromSeq, allFrames[i - 1].toSeq);
        assert.equal(allFrames[i].toSeq, allFrames[i].fromSeq + allFrames[i].deltas.length);
      }

      // pause
      const paused = await client.rpc('demo.configure', { paused: true });
      assert.equal(paused.paused, true);
      const statePaused1 = await client.rpc('demo.state', { sessionId: 'sess_console_pricing' });
      assert.equal(statePaused1.sessions.length, 1);
      assert.equal(statePaused1.sessions[0].streaming, true);
      assert.equal(statePaused1.sessions[0].paused, true);
      const emittedAtPause = statePaused1.sessions[0].chunksEmitted;
      await sleep(60);
      const statePaused2 = await client.rpc('demo.state', { sessionId: 'sess_console_pricing' });
      assert.equal(statePaused2.sessions[0].chunksEmitted, emittedAtPause, 'no ticks while paused');

      // resume
      const resumedCfg = await client.rpc('demo.configure', { paused: false });
      assert.equal(resumedCfg.paused, false);
      let progressed = null;
      for (let i = 0; i < 100; i += 1) {
        const st = await client.rpc('demo.state', { sessionId: 'sess_console_pricing' });
        if (st.sessions[0].chunksEmitted > emittedAtPause) {
          progressed = st;
          break;
        }
        await sleep(10);
      }
      assert.ok(progressed, 'replay progressed after resume');
      assert.equal(progressed.sessions[0].paused, false);

      // cancel mid-stream
      mark = client.mark();
      const cancelled = await client.rpc('session.cancel', {
        sessionId: 'sess_console_pricing',
        workspacePath: '/workspace/demo-web',
      });
      assert.equal(cancelled.ack.status, 'accepted');
      const interrupted = await client.waitUntil(
        () => client.eventsSince(mark, 'session.delta', (p) => p.subscriptionId === sub.subscriptionId).find((p) => p.deltas.some((d) => d.op === 'row.upserted' && d.row.kind === 'assistantText' && d.row.state === 'interrupted')),
        'assistantText interrupted delta',
      );
      assert.ok(interrupted.deltas.some((d) => d.op === 'row.upserted' && d.row.kind === 'turnHeader' && d.row.state === 'failed'));
      const cancelStatus = await client.waitEvent('session.status', (p) => p.subscriptionId === sub.subscriptionId && p.phase === 'completedInterrupted', { since: mark });
      assert.equal(cancelStatus.params.sessionEnded, true);
      assert.equal(cancelStatus.params.canStop, false);
      const stateCancelled1 = await client.rpc('demo.state', { sessionId: 'sess_console_pricing' });
      assert.equal(stateCancelled1.sessions[0].streaming, false);
      const emittedCancelled = stateCancelled1.sessions[0].chunksEmitted;
      await sleep(60);
      const stateCancelled2 = await client.rpc('demo.state', { sessionId: 'sess_console_pricing' });
      assert.equal(stateCancelled2.sessions[0].chunksEmitted, emittedCancelled, 'no ticks after cancel');

      await client.rpc('session.unsubscribe', {
        sessionId: 'sess_console_pricing',
        workspacePath: '/workspace/demo-web',
        subscriptionId: sub.subscriptionId,
      });

      // sessions.create with firstMessage + subscribe + cancel
      mark = client.mark();
      const createdLive = await client.rpc('sessions.create', {
        projectId: 'proj_zcode_rune',
        firstMessage: '你好，请快速流式回复。',
        sessionId: 'sess_demo_live_create',
      });
      assert.equal(createdLive.sessionId, 'sess_demo_live_create');
      const liveSub = await client.rpc('session.subscribe', {
        sessionId: 'sess_demo_live_create',
        workspacePath: '/workspace/zcode-rune',
      });
      assert.equal(liveSub.mode, 'snapshot');
      await client.waitEvent('sessions.changed', (p) => p.reason === 'task_created' && p.sessionId === 'sess_demo_live_create', { since: mark });
      await client.waitEvent('session.snapshot', (p) => p.subscriptionId === liveSub.subscriptionId, { since: mark });
      await client.rpc('session.cancel', {
        sessionId: 'sess_demo_live_create',
        workspacePath: '/workspace/zcode-rune',
      });
      await client.rpc('session.unsubscribe', {
        sessionId: 'sess_demo_live_create',
        workspacePath: '/workspace/zcode-rune',
        subscriptionId: liveSub.subscriptionId,
      });
    });

    await step('mega replay: 3 concurrent toolCalls, pending bash permission, reply resumes, >=3240 lines', async () => {
      const cfg = await client.rpc('demo.configure', { rate: 2000, chunkChars: 1024, paused: false });
      assert.equal(cfg.rate, 2000);
      assert.equal(cfg.chunkChars, 1024);

      // restore default selection for sanity
      await client.rpc('models.select', {
        providerId: 'zai',
        modelId: 'glm-4.7',
        reasoningLevel: 'high',
      });

      let mark = client.mark();
      const sub = await client.rpc('session.subscribe', {
        sessionId: 'sess_rune_mega',
        workspacePath: '/workspace/zcode-rune',
      });
      assert.equal(sub.mode, 'snapshot');
      assert.equal(sub.topic, 'conversation/sess_rune_mega');
      const snapshot = await client.waitEvent('session.snapshot', (p) => p.subscriptionId === sub.subscriptionId, { since: mark });
      const snap = snapshot.params.snapshot;
      assert.equal(snap.rows.totalCount, 6);
      assert.equal(snap.rows.window.length, 6);
      assert.equal(snap.control.phase, 'running');
      assert.equal(snap.rows.window.find((r) => r.rowId === 3).state, 'streaming');
      for (const id of [4, 5, 6]) {
        const r = snap.rows.window.find((x) => x.rowId === id);
        assert.equal(r.kind, 'toolCall');
        assert.equal(r.status, 'inputStreaming');
      }
      assert.deepEqual(snap.pendingInteractions, []);

      const permRequest = await client.waitEvent('session.permission', (p) => p.subscriptionId === sub.subscriptionId && p.action === 'request' && p.interactionId === 'int_mega_1', { since: mark, timeout: 12000 });
      assert.equal(permRequest.params.kind, 'permission');
      assert.equal(permRequest.params.interaction.payload.toolName, 'bash');
      assert.equal(permRequest.params.interaction.payload.detail.command, 'pnpm --filter @zcode/rune-bridge test');
      const pendingStatus = await client.waitEvent('session.status', (p) => p.subscriptionId === sub.subscriptionId && p.pendingInteraction !== null, { since: mark });
      assert.equal(pendingStatus.params.phase, 'running');
      assert.deepEqual(pendingStatus.params.pendingInteraction, { permissionCount: 1, userInputCount: 0 });

      // while waiting permission no ticks should advance
      const stateWaiting1 = await client.rpc('demo.state', { sessionId: 'sess_rune_mega' });
      assert.equal(stateWaiting1.sessions[0].streaming, true);
      assert.equal(stateWaiting1.sessions[0].paused, true);
      const waitingChunks = stateWaiting1.sessions[0].chunksEmitted;
      await sleep(40);
      const stateWaiting2 = await client.rpc('demo.state', { sessionId: 'sess_rune_mega' });
      assert.equal(stateWaiting2.sessions[0].chunksEmitted, waitingChunks, 'replay waits for permission');

      const replyMark = client.mark();
      const reply = await client.rpc('session.replyPermission', {
        sessionId: 'sess_rune_mega',
        workspacePath: '/workspace/zcode-rune',
        interactionId: 'int_mega_1',
        optionId: 'allow',
      });
      assert.equal(reply.ack.status, 'accepted');
      assert.equal(reply.ack.result.type, 'resolveInteraction');
      const permResolved = await client.waitEvent('session.permission', (p) => p.subscriptionId === sub.subscriptionId && p.action === 'resolved' && p.interactionId === 'int_mega_1', { since: replyMark });
      assert.equal(permResolved.params.interaction, null);

      const done = await client.waitEvent('session.status', (p) => p.subscriptionId === sub.subscriptionId && p.phase === 'completedSuccess' && p.sessionEnded === true, { since: mark, timeout: 20000 });
      assert.equal(done.params.canStop, false);
      assert.equal(done.params.pendingInteraction, null);
      await sleep(20);

      const deltaEvents = client.eventsSince(mark, 'session.delta', (p) => p.subscriptionId === sub.subscriptionId);
      assert.ok(deltaEvents.length > 150, `expected many delta frames, got ${deltaEvents.length}`);
      // fromSeq/toSeq monotonic + contiguous
      assert.equal(deltaEvents[0].fromSeq, snap.seq);
      for (let i = 0; i < deltaEvents.length; i += 1) {
        const f = deltaEvents[i];
        assert.equal(f.toSeq, f.fromSeq + f.deltas.length, `toSeq formula at frame ${i}`);
        if (i > 0) assert.equal(f.fromSeq, deltaEvents[i - 1].toSeq, `contiguous seq at frame ${i}`);
        assert.equal(f.sessionId, 'sess_rune_mega');
        assert.equal(f.workspacePath, '/workspace/zcode-rune');
        assert.equal(f.topic, 'conversation/sess_rune_mega');
        assert.equal(f.subscriptionId, sub.subscriptionId);
        assert.equal(typeof f.sentAt, 'number');
        for (const d of f.deltas) {
          if (d.op === 'row.delta' && d.rowId === 7) {
            assert.ok(countCodePoints(d.append) <= 1024, 'chunk respects chunkChars');
            assert.equal(d.path, 'text');
          }
        }
      }
      // concurrent tool calls in a single delta frame
      const concurrentFrame = deltaEvents.find(
        (f) =>
          f.deltas.filter(
            (d) =>
              (d.op === 'row.appended' || d.op === 'row.upserted') &&
              d.row &&
              d.row.kind === 'toolCall' &&
              [4, 5, 6].includes(d.row.rowId),
          ).length >= 3,
      );
      assert.ok(concurrentFrame, 'expected one delta frame with 3 concurrent toolCall updates');
      assert.ok(concurrentFrame.deltas.some((d) => d.op === 'row.appended' && d.row?.rowId === 4 && d.row.toolName === 'read_file'));
      assert.ok(concurrentFrame.deltas.some((d) => d.op === 'row.appended' && d.row?.rowId === 5 && d.row.toolName === 'grep'));
      assert.ok(concurrentFrame.deltas.some((d) => d.op === 'row.appended' && d.row?.rowId === 6 && d.row.toolName === 'bash' && d.row.status === 'pendingApproval' && d.row.approvalInteractionId === 'int_mega_1'));

      // thinking appended
      const reasoningDeltas = deltaEvents.filter((f) => f.deltas.some((d) => d.op === 'row.delta' && d.rowId === 3));
      assert.ok(reasoningDeltas.length >= 30, `expected ~40 reasoning chunks, got ${reasoningDeltas.length}`);

      // reconstruct rows
      const rows = reconstructRows(snap.rows.window, deltaEvents, 'sess_rune_mega');
      assert.equal(rows.size, 9);
      const row7 = rows.get(7);
      assert.equal(row7.kind, 'assistantText');
      assert.equal(row7.state, 'complete');
      const assistantLines = row7.text.split('\n').length;
      const assistantBytes = Buffer.byteLength(row7.text, 'utf8');
      assert.ok(assistantLines >= 3240, `assistant lines ${assistantLines} < 3240`);
      assert.equal(assistantLines, 3240);
      assert.ok(assistantBytes >= 120000, `assistant bytes ${assistantBytes} < 120000`);
      assert.ok(row7.text.includes('```ts'));
      assert.ok(row7.text.includes('```rust'));
      assert.ok(row7.text.includes('```bash'));
      assert.ok(row7.text.includes('```json'));
      assert.ok(row7.text.includes('```toml'));
      assert.ok(row7.text.includes('```text'));
      assert.ok(row7.text.includes('```mermaid'));
      assert.ok(row7.text.includes('flowchart LR'));
      assert.ok(row7.text.includes('sequenceDiagram'));
      assert.ok(row7.text.includes('$$'));
      assert.ok(row7.text.includes('| 指标 | 目标 | 实测 | 备注 |'));
      assert.ok(row7.text.includes('[^1]'));
      assert.ok(row7.text.includes('第 12 章') || row7.text.includes('风险清单 12.8'));
      assert.ok(row7.text.split('\n').some((line) => line.length > 300), 'expected a >300 char long line');

      const row3 = rows.get(3);
      assert.equal(row3.kind, 'reasoning');
      assert.equal(row3.state, 'complete');
      assert.equal(row3.text.length, 1800);
      assert.equal(typeof row3.durationMs, 'number');
      for (const id of [4, 5, 6]) {
        const tr = rows.get(id);
        assert.equal(tr.kind, 'toolCall');
        assert.equal(tr.status, 'success');
        assert.ok(tr.endedAt);
      }
      assert.equal(rows.get(6).output.display.kind, 'bash_output');
      const row8 = rows.get(8);
      assert.equal(row8.kind, 'toolCall');
      assert.equal(row8.toolName, 'write_file');
      assert.equal(row8.status, 'success');
      assert.equal(row8.output.display.kind, 'file_diff');
      const row9 = rows.get(9);
      assert.equal(row9.kind, 'assistantText');
      assert.equal(row9.state, 'complete');
      assert.ok(row9.text.length >= 300 && row9.text.length <= 500, `summary length ${row9.text.length}`);
      assert.equal(rows.get(1).kind, 'turnHeader');
      assert.equal(rows.get(1).state, 'completedSuccess');

      const stateDone = await client.rpc('demo.state', { sessionId: 'sess_rune_mega' });
      assert.equal(stateDone.sessions[0].streaming, false);
      assert.equal(stateDone.sessions[0].paused, false);
      assert.equal(stateDone.sessions[0].chunksEmitted, stateDone.sessions[0].totalChunks);
      assert.ok(stateDone.sessions[0].subscribers >= 1);

      // second subscriber sees complete snapshot with all 9 rows
      const sub2Mark = client.mark();
      const sub2 = await client.rpc('session.subscribe', {
        sessionId: 'sess_rune_mega',
        workspacePath: '/workspace/zcode-rune',
      });
      const snap2 = await client.waitEvent('session.snapshot', (p) => p.subscriptionId === sub2.subscriptionId, { since: sub2Mark });
      assert.equal(snap2.params.snapshot.rows.totalCount, 9);
      assert.equal(snap2.params.snapshot.rows.window.length, 9);
      assert.equal(snap2.params.snapshot.control.phase, 'completedSuccess');
      assert.equal(snap2.params.snapshot.seq, deltaEvents[deltaEvents.length - 1].toSeq);
      assert.equal(snap2.params.snapshot.rows.window.find((r) => r.rowId === 7).text, row7.text);
      await client.rpc('session.unsubscribe', {
        sessionId: 'sess_rune_mega',
        workspacePath: '/workspace/zcode-rune',
        subscriptionId: sub2.subscriptionId,
      });

      // demo.replay reset: fresh snapshot to existing subscription, then replay restarts
      mark = client.mark();
      const replay = await client.rpc('demo.replay', { sessionId: 'sess_rune_mega', reset: true });
      assert.equal(replay.started, true);
      assert.equal(replay.sessionId, 'sess_rune_mega');
      assert.ok(replay.totalChunks > 0);
      assert.equal(replay.totalLines, 3240);
      assert.ok(replay.estimatedDurationMs > 0);
      const resetSnap = await client.waitEvent('session.snapshot', (p) => p.subscriptionId === sub.subscriptionId, { since: mark });
      assert.equal(resetSnap.params.fromSeq, 0);
      assert.equal(resetSnap.params.snapshot.rows.totalCount, 6);
      assert.notEqual(resetSnap.params.logEpoch, snap.logEpoch);
      assert.equal(resetSnap.params.toSeq, resetSnap.params.snapshot.seq);
      const afterResetDelta = await client.waitEvent('session.delta', (p) => p.subscriptionId === sub.subscriptionId, { since: resetSnap.index });
      assert.equal(afterResetDelta.params.fromSeq, resetSnap.params.toSeq);

      // pause the reset replay, ensure state stops, then cancel it
      await client.rpc('demo.configure', { paused: true });
      const resetPaused1 = await client.rpc('demo.state', { sessionId: 'sess_rune_mega' });
      const resetPausedChunks = resetPaused1.sessions[0].chunksEmitted;
      await sleep(50);
      const resetPaused2 = await client.rpc('demo.state', { sessionId: 'sess_rune_mega' });
      assert.equal(resetPaused2.sessions[0].chunksEmitted, resetPausedChunks);
      await client.rpc('demo.configure', { paused: false });
      const cancelMark = client.mark();
      await client.rpc('session.cancel', {
        sessionId: 'sess_rune_mega',
        workspacePath: '/workspace/zcode-rune',
      });
      const resetCancelStatus = await client.waitEvent('session.status', (p) => p.subscriptionId === sub.subscriptionId && p.phase === 'completedInterrupted', { since: cancelMark });
      assert.equal(resetCancelStatus.params.sessionEnded, true);
      const resetState = await client.rpc('demo.state', { sessionId: 'sess_rune_mega' });
      assert.equal(resetState.sessions[0].streaming, false);

      await client.rpc('session.unsubscribe', {
        sessionId: 'sess_rune_mega',
        workspacePath: '/workspace/zcode-rune',
        subscriptionId: sub.subscriptionId,
      });

      const demoStateAll = await client.rpc('demo.state', {});
      assert.ok(Array.isArray(demoStateAll.sessions));
      assert.ok(demoStateAll.sessions.length >= 6);
      for (const s of demoStateAll.sessions) {
        assert.equal(typeof s.sessionId, 'string');
        assert.equal(typeof s.streaming, 'boolean');
        assert.equal(typeof s.paused, 'boolean');
        assert.equal(typeof s.chunksEmitted, 'number');
        assert.equal(typeof s.totalChunks, 'number');
        assert.equal(typeof s.subscribers, 'number');
      }
    });

    await step('auto-approve flag resolves pending permission without replyPermission', async () => {
      const autoClient = new BridgeClient([
        '--demo',
        '--demo-auto-approve-ms',
        '15',
        '--demo-rate',
        '2000',
        '--demo-chunk-chars',
        '512',
      ]);
      try {
        const ready = await autoClient.waitEvent('bridge.ready');
        assert.equal(ready.params.mode, 'demo');
        const mark = autoClient.mark();
        const sub = await autoClient.rpc('session.subscribe', {
          sessionId: 'sess_rune_bridge',
          workspacePath: '/workspace/zcode-rune',
        });
        assert.equal(sub.mode, 'snapshot');
        await autoClient.waitEvent('session.permission', (p) => p.subscriptionId === sub.subscriptionId && p.action === 'request', { since: mark });
        const resolved = await autoClient.waitEvent('session.permission', (p) => p.subscriptionId === sub.subscriptionId && p.action === 'resolved', { since: mark });
        assert.equal(resolved.params.interactionId, 'int_rune_1');
        const status = await autoClient.waitEvent('session.status', (p) => p.subscriptionId === sub.subscriptionId && p.phase === 'completedSuccess', { since: mark });
        assert.equal(status.params.pendingInteraction, null);
        const state = await autoClient.rpc('demo.state', { sessionId: 'sess_rune_bridge' });
        assert.equal(state.sessions[0].streaming, false);
      } finally {
        await autoClient.close();
      }
    });

    await step('terminal.create/write/resize/dispose + terminal.data/exit ANSI shell', async () => {
      let mark = client.mark();
      const term = await client.rpc('terminal.create', {
        cwd: '/workspace/zcode-rune',
        cols: 120,
        rows: 40,
        title: 'Demo Shell',
      });
      assert.equal(typeof term.id, 'string');
      assert.equal(term.shell, '/bin/zsh');
      assert.equal(term.cwd, '/workspace/zcode-rune');
      assert.equal(term.cols, 120);
      assert.equal(term.rows, 40);
      assert.equal(term.title, 'Demo Shell');
      const prompt = await client.waitEvent('terminal.data', (p) => p.id === term.id, { since: mark });
      assert.ok(prompt.params.data.includes('\x1b['));
      assert.ok(prompt.params.data.includes('$ '));

      mark = client.mark();
      assert.deepEqual(await client.rpc('terminal.write', { id: term.id, data: 'echo hello-rune\r' }), { ok: true });
      const echoEvt = await client.waitEvent('terminal.data', (p) => p.id === term.id && p.data.includes('hello-rune'), { since: mark });
      assert.ok(echoEvt.params.data.includes('echo hello-rune'));
      assert.ok(echoEvt.params.data.includes('hello-rune\r\n'));

      mark = client.mark();
      await client.rpc('terminal.write', { id: term.id, data: 'ls\r' });
      const lsEvt = await client.waitEvent('terminal.data', (p) => p.id === term.id && p.data.includes('README.md'), { since: mark });
      assert.ok(lsEvt.params.data.includes('bridge'));
      assert.ok(lsEvt.params.data.includes('docs'));
      assert.ok(lsEvt.params.data.includes('\x1b['));

      mark = client.mark();
      await client.rpc('terminal.write', { id: term.id, data: 'pwd\r' });
      const pwdEvt = await client.waitEvent('terminal.data', (p) => p.id === term.id && p.data.includes('/workspace/zcode-rune\r\n'), { since: mark });
      assert.ok(pwdEvt.params.data.includes('/workspace/zcode-rune'));

      mark = client.mark();
      await client.rpc('terminal.write', { id: term.id, data: 'git status\r' });
      const gitEvt = await client.waitEvent('terminal.data', (p) => p.id === term.id && p.data.includes('On branch'), { since: mark });
      assert.ok(gitEvt.params.data.includes('main'));
      assert.ok(gitEvt.params.data.includes('modified'));
      assert.ok(gitEvt.params.data.includes('docs/bridge-protocol.md'));

      mark = client.mark();
      await client.rpc('terminal.write', { id: term.id, data: 'cargo check\r' });
      const cargoEvt = await client.waitEvent('terminal.data', (p) => p.id === term.id && p.data.includes('Finished'), { since: mark });
      assert.ok(cargoEvt.params.data.includes('Checking'));
      assert.ok(cargoEvt.params.data.includes('zcode-rune'));

      mark = client.mark();
      await client.rpc('terminal.write', { id: term.id, data: 'help\r' });
      const helpEvt = await client.waitEvent('terminal.data', (p) => p.id === term.id && p.data.includes('Available commands'), { since: mark });
      assert.ok(helpEvt.params.data.includes('echo'));
      assert.ok(helpEvt.params.data.includes('exit'));

      mark = client.mark();
      await client.rpc('terminal.write', { id: term.id, data: 'clear\r' });
      const clearEvt = await client.waitEvent('terminal.data', (p) => p.id === term.id && p.data.includes('\x1b[2J'), { since: mark });
      assert.ok(clearEvt.params.data.includes('\x1b[H'));

      mark = client.mark();
      await client.rpc('terminal.write', { id: term.id, data: '\x03' });
      const ctrlCEvt = await client.waitEvent('terminal.data', (p) => p.id === term.id && p.data.includes('^C'), { since: mark });
      assert.ok(ctrlCEvt.params.data.includes('$ '));
      await sleep(20);
      assert.ok(
        !client.framesSince(mark).some((item) => item.event === 'terminal.exit' && item.params.id === term.id),
        'Ctrl+C must not exit the shell',
      );

      assert.deepEqual(await client.rpc('terminal.resize', { id: term.id, cols: 132, rows: 50 }), { ok: true });

      mark = client.mark();
      await client.rpc('terminal.write', { id: term.id, data: 'exit\r' });
      const exitData = await client.waitEvent('terminal.data', (p) => p.id === term.id && p.data.includes('exit'), { since: mark });
      assert.ok(exitData.params.data.includes('exit'));
      const exitEvt = await client.waitEvent('terminal.exit', (p) => p.id === term.id, { since: mark });
      assert.equal(exitEvt.params.exitCode, 0);

      mark = client.mark();
      const term2 = await client.rpc('terminal.create', { cwd: '/workspace/demo-cli', cols: 80, rows: 24 });
      assert.equal(term2.cwd, '/workspace/demo-cli');
      assert.equal(term2.cols, 80);
      assert.equal(term2.rows, 24);
      assert.equal(term2.title, undefined);
      await client.waitEvent('terminal.data', (p) => p.id === term2.id, { since: mark });
      await client.rpc('terminal.write', { id: term2.id, data: 'cd src && ls\r' });
      const lsDemoCli = await client.waitEvent('terminal.data', (p) => p.id === term2.id && p.data.includes('physics'), { since: mark });
      assert.ok(lsDemoCli.params.data.includes('world'));
      await client.rpc('terminal.write', { id: term2.id, data: 'pwd\r' });
      await client.waitEvent('terminal.data', (p) => p.id === term2.id && p.data.includes('/workspace/demo-cli/src\r\n'), { since: mark });
      mark = client.mark();
      assert.deepEqual(await client.rpc('terminal.dispose', { id: term2.id }), { ok: true });
      const disposedExit = await client.waitEvent('terminal.exit', (p) => p.id === term2.id, { since: mark });
      assert.equal(disposedExit.params.exitCode, 0);
      const badTerminal = await client.rpcError('terminal.write', { id: 'term_missing', data: 'ls\r' });
      assert.equal(badTerminal.code, 'bridge.invalid_params');
    });

    await step('workflow.listRuns/getRun + sess_rune_workflow workflowLaunch', async () => {
      const listed = await client.rpc('workflow.listRuns', {});
      assert.ok(listed.runs.length >= 2);
      const run = listed.runs.find((r) => r.id === 'wf_run_01');
      assert.ok(run);
      assert.equal(run.sessionId, 'sess_rune_workflow');
      assert.equal(run.title, '发布前全链路验证');
      assert.equal(run.status, 'running');
      assert.equal(run.finishedAt, null);
      assert.equal(typeof run.startedAt, 'number');
      assert.ok(run.durationMs > 0);
      assert.equal(run.nodes.length, 7);
      const kinds = new Set(run.nodes.map((n) => n.kind));
      assert.ok(kinds.has('world-read'));
      assert.ok(kinds.has('world-run'));
      assert.ok(kinds.has('synthesis'));
      const statuses = new Set(run.nodes.map((n) => n.status));
      assert.ok(statuses.has('completed'));
      assert.ok(statuses.has('running'));
      assert.ok(statuses.has('failed'));
      const n3 = run.nodes.find((n) => n.id === 'n3');
      const n4 = run.nodes.find((n) => n.id === 'n4');
      assert.ok(n3.dependsOn.includes('n2'));
      assert.ok(n4.dependsOn.includes('n2'));
      assert.equal(n3.status, 'running');
      assert.equal(n4.status, 'completed');
      const failedNode = run.nodes.find((n) => n.status === 'failed');
      assert.ok(failedNode);
      assert.equal(typeof failedNode.error, 'string');
      assert.equal(typeof failedNode.detail, 'string');
      assert.equal(typeof failedNode.summary, 'string');
      for (const node of run.nodes) {
        assert.equal(typeof node.id, 'string');
        assert.equal(typeof node.label, 'string');
        assert.ok(Array.isArray(node.dependsOn));
        assert.ok('startedAt' in node);
        assert.equal(typeof node.durationMs, 'number');
        assert.ok('error' in node);
      }
      const filtered = await client.rpc('workflow.listRuns', { sessionId: 'sess_rune_workflow' });
      assert.equal(filtered.runs.length, 1);
      assert.equal(filtered.runs[0].id, 'wf_run_01');
      const byWorkspace = await client.rpc('workflow.listRuns', { workspacePath: '/workspace/zcode-rune' });
      assert.ok(byWorkspace.runs.length >= 2);
      const got = await client.rpc('workflow.getRun', {
        runId: 'wf_run_01',
        sessionId: 'sess_rune_workflow',
        workspacePath: '/workspace/zcode-rune',
      });
      assert.deepEqual(got.run, run);
      const doneRun = await client.rpc('workflow.getRun', { runId: 'wf_run_02' });
      assert.equal(doneRun.run.status, 'completed');
      assert.equal(doneRun.run.nodes.length, 7);
      assert.equal(typeof doneRun.run.finishedAt, 'number');
      const missingRun = await client.rpcError('workflow.getRun', { runId: 'wf_missing' });
      assert.equal(missingRun.code, 'bridge.invalid_params');

      const mark = client.mark();
      const sub = await client.rpc('session.subscribe', {
        sessionId: 'sess_rune_workflow',
        workspacePath: '/workspace/zcode-rune',
      });
      const snapshot = await client.waitEvent('session.snapshot', (p) => p.subscriptionId === sub.subscriptionId, { since: mark });
      const rows = snapshot.params.snapshot.rows.window;
      const launchRow = rows.find((r) => r.origin === 'workflowLaunch');
      assert.ok(launchRow);
      assert.equal(launchRow.workflowLaunch.runId, 'wf_run_01');
      assert.equal(launchRow.workflowLaunch.toolCallId, 'launch_wf_01');
      assert.equal(launchRow.workflowLaunch.name, '发布前全链路验证');
      assert.ok(
        rows.some(
          (r) =>
            r.kind === 'turnHeader' &&
            r.origin === 'workflowLaunch' &&
            r.executionKind === 'controlOnly' &&
            r.workflowLaunch.runId === 'wf_run_01',
        ),
      );
      assert.ok(
        snapshot.params.snapshot.backgroundWorks.some(
          (w) => w.workId === 'wf_run_01' && w.kind === 'workflow' && w.status === 'running',
        ),
      );
      const wfStatus = await client.waitEvent('session.status', (p) => p.subscriptionId === sub.subscriptionId, { since: mark });
      assert.equal(wfStatus.params.phase, 'running');
      await client.rpc('session.unsubscribe', {
        sessionId: 'sess_rune_workflow',
        workspacePath: '/workspace/zcode-rune',
        subscriptionId: sub.subscriptionId,
      });
    });

    await step('browserExt.status/start/tabs/stop + browserExt.changed', async () => {
      const initial = await client.rpc('browserExt.status', {});
      assert.equal(initial.running, false);
      assert.equal(initial.connected, false);
      assert.deepEqual(initial.tabs, []);
      assert.equal(initial.extensionPath, '/workspace/ZCode/packages/desktop/resources/chrome-extension');
      assert.equal(typeof initial.generation, 'number');
      assert.deepEqual(await client.rpc('browserExt.tabs', {}), { tabs: [] });

      let mark = client.mark();
      const started = await client.rpc('browserExt.start', {});
      assert.equal(started.running, true);
      assert.equal(started.connected, true);
      assert.equal(started.host, '127.0.0.1');
      assert.equal(started.port, 47821);
      assert.equal(started.extensionPath, '/workspace/ZCode/packages/desktop/resources/chrome-extension');
      assert.equal(typeof started.extensionVersion, 'string');
      assert.ok(started.generation > initial.generation);
      assert.equal(started.tabs.length, 3);
      assert.equal(started.tabs.filter((t) => t.active).length, 1);
      for (const tab of started.tabs) {
        assert.equal(typeof tab.id, 'number');
        assert.equal(typeof tab.windowId, 'number');
        assert.equal(typeof tab.title, 'string');
        assert.equal(typeof tab.url, 'string');
        assert.equal(typeof tab.active, 'boolean');
        assert.equal(typeof tab.attached, 'boolean');
        assert.ok(tab.attached);
      }
      const changedStart = await client.waitEvent(
        'browserExt.changed',
        (p) => p.running === true && p.generation === started.generation,
        { since: mark },
      );
      assert.equal(changedStart.params.connected, true);
      assert.equal(changedStart.params.host, '127.0.0.1');
      assert.equal(changedStart.params.port, 47821);
      assert.equal(changedStart.params.tabs.length, 3);
      const tabs = await client.rpc('browserExt.tabs', {});
      assert.equal(tabs.tabs.length, 3);
      assert.deepEqual(tabs.tabs, started.tabs);
      const runningStatus = await client.rpc('browserExt.status', {});
      assert.equal(runningStatus.running, true);
      assert.equal(runningStatus.connected, true);

      mark = client.mark();
      const stopped = await client.rpc('browserExt.stop', {});
      assert.equal(stopped.running, false);
      assert.equal(stopped.connected, false);
      assert.deepEqual(stopped.tabs, []);
      assert.ok(stopped.generation > started.generation);
      const changedStop = await client.waitEvent(
        'browserExt.changed',
        (p) => p.running === false && p.generation === stopped.generation,
        { since: mark },
      );
      assert.equal(changedStop.params.connected, false);
      assert.deepEqual(changedStop.params.tabs, []);
      assert.deepEqual(await client.rpc('browserExt.tabs', {}), { tabs: [] });
    });

    await step('session.send attachments + files.read preview metadata', async () => {
      const created = await client.rpc('sessions.create', {
        projectId: 'proj_zcode_rune',
        sessionId: 'sess_demo_attachments',
      });
      assert.equal(created.sessionId, 'sess_demo_attachments');
      const mark = client.mark();
      const sub = await client.rpc('session.subscribe', {
        sessionId: 'sess_demo_attachments',
        workspacePath: '/workspace/zcode-rune',
      });
      await client.waitEvent('session.snapshot', (p) => p.subscriptionId === sub.subscriptionId, { since: mark });
      const attachments = [
        {
          path: '/workspace/zcode-rune/assets/logo.png',
          name: 'logo.png',
          kind: 'image',
          mimeType: 'image/png',
          sizeBytes: 68,
        },
        {
          path: '/workspace/zcode-rune/docs/sample.pdf',
          name: 'sample.pdf',
          kind: 'pdf',
          mimeType: 'application/pdf',
          sizeBytes: 211,
        },
        {
          path: '/workspace/zcode-rune/docs/spec.docx',
          name: 'spec.docx',
          kind: 'office',
          mimeType: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
          sizeBytes: 52,
        },
      ];
      const sendMark = client.mark();
      const sent = await client.rpc('session.send', {
        sessionId: 'sess_demo_attachments',
        workspacePath: '/workspace/zcode-rune',
        text: '请分析这些附件',
        attachments,
        requestedDelivery: 'startNow',
      });
      assert.equal(sent.ack.status, 'accepted');
      const initDelta = await client.waitUntil(
        () =>
          client
            .eventsSince(sendMark, 'session.delta', (p) => p.subscriptionId === sub.subscriptionId)
            .find((p) => p.deltas.some((d) => d.op === 'row.appended' && d.row.kind === 'userInput')),
        'attachment userInput delta',
      );
      const userRow = initDelta.deltas.find((d) => d.op === 'row.appended' && d.row.kind === 'userInput').row;
      assert.equal(userRow.text, '请分析这些附件');
      assert.deepEqual(userRow.attachments, attachments);

      const badAttachments = await client.rpcError('session.send', {
        sessionId: 'sess_console_pricing',
        workspacePath: '/workspace/demo-web',
        text: 'bad attachments',
        attachments: [{ path: 'x' }],
      });
      assert.equal(badAttachments.code, 'bridge.invalid_params');

      await client.rpc('session.cancel', {
        sessionId: 'sess_demo_attachments',
        workspacePath: '/workspace/zcode-rune',
      });
      await client.rpc('session.unsubscribe', {
        sessionId: 'sess_demo_attachments',
        workspacePath: '/workspace/zcode-rune',
        subscriptionId: sub.subscriptionId,
      });

      const assets = await client.rpc('files.list', { path: '/workspace/zcode-rune/assets' });
      const assetNames = assets.entries.map((e) => e.name);
      assert.ok(assetNames.includes('logo.png'));
      assert.ok(assetNames.includes('diagram.svg'));
      assert.ok(assetNames.includes('preview.html'));
      assert.ok(assetNames.includes('clip.mp4'));
      assert.ok(assetNames.includes('blob.bin'));

      const png = await client.rpc('files.read', { path: '/workspace/zcode-rune/assets/logo.png' });
      assert.equal(png.previewKind, 'image');
      assert.equal(png.mimeType, 'image/png');
      assert.equal(png.localPath, '/workspace/zcode-rune/assets/logo.png');
      assert.equal(typeof png.base64, 'string');
      assert.ok(png.base64.length > 0);
      assert.equal(png.isBinary, true);

      const svg = await client.rpc('files.read', { path: '/workspace/zcode-rune/assets/diagram.svg' });
      assert.equal(svg.previewKind, 'svg');
      assert.equal(svg.mimeType, 'image/svg+xml');
      assert.equal(svg.localPath, '/workspace/zcode-rune/assets/diagram.svg');
      assert.ok(svg.content.includes('<svg'));
      assert.equal(typeof svg.base64, 'string');
      assert.ok(svg.base64.length > 0);
      assert.equal(svg.isBinary, false);

      const pdf = await client.rpc('files.read', { path: '/workspace/zcode-rune/docs/sample.pdf' });
      assert.equal(pdf.previewKind, 'pdf');
      assert.equal(pdf.mimeType, 'application/pdf');
      assert.equal(pdf.localPath, '/workspace/zcode-rune/docs/sample.pdf');
      assert.equal(pdf.base64, undefined);
      assert.equal(pdf.isBinary, true);
      assert.ok(pdf.totalBytes > 0);

      const docx = await client.rpc('files.read', { path: '/workspace/zcode-rune/docs/spec.docx' });
      assert.equal(docx.previewKind, 'office');
      assert.ok(docx.mimeType.includes('wordprocessingml'));
      assert.equal(docx.localPath, '/workspace/zcode-rune/docs/spec.docx');
      assert.equal(docx.base64, undefined);

      const xlsx = await client.rpc('files.read', { path: '/workspace/zcode-rune/docs/metrics.xlsx' });
      assert.equal(xlsx.previewKind, 'office');
      assert.ok(xlsx.mimeType.includes('spreadsheetml'));
      assert.equal(xlsx.localPath, '/workspace/zcode-rune/docs/metrics.xlsx');
      assert.equal(xlsx.base64, undefined);

      const html = await client.rpc('files.read', { path: '/workspace/zcode-rune/assets/preview.html' });
      assert.equal(html.previewKind, 'html');
      assert.equal(html.mimeType, 'text/html');
      assert.ok(html.content.includes('<!doctype html>'));

      const media = await client.rpc('files.read', { path: '/workspace/zcode-rune/assets/clip.mp4' });
      assert.equal(media.previewKind, 'media');
      assert.ok(media.mimeType.startsWith('video/'));
      assert.equal(media.localPath, '/workspace/zcode-rune/assets/clip.mp4');
      assert.equal(media.base64, undefined);

      const binary = await client.rpc('files.read', { path: '/workspace/zcode-rune/assets/blob.bin' });
      assert.equal(binary.previewKind, 'binary');
      assert.equal(binary.mimeType, 'application/octet-stream');
      assert.equal(binary.localPath, '/workspace/zcode-rune/assets/blob.bin');
      assert.equal(binary.base64, undefined);

      const readme2 = await client.rpc('files.read', { path: '/workspace/zcode-rune/README.md' });
      assert.equal(readme2.previewKind, 'markdown');
      assert.equal(readme2.localPath, '/workspace/zcode-rune/README.md');
      assert.equal(typeof readme2.mimeType, 'string');
      assert.ok(readme2.content.includes('# zcode-rune'));
    });

    await step('auth.status/startOAuth/handleCallback simulated login', async () => {
      const status0 = await client.rpc('auth.status', {});
      assert.equal(status0.authenticated, false);
      assert.equal(status0.mode, 'demo');
      assert.equal(typeof status0.loginUrl, 'string');
      assert.ok(status0.loginUrl.length > 0);

      const started = await client.rpc('auth.startOAuth', { provider: 'zai' });
      assert.equal(started.provider, 'zai');
      assert.equal(typeof started.state, 'string');
      assert.ok(started.state.length > 0);
      assert.ok(started.authorizeUrl.includes('provider=zai'));
      assert.ok(started.authorizeUrl.includes('state='));
      assert.ok(started.authorizeUrl.includes('zcode.ai'));

      const bad = await client.rpc('auth.handleCallback', {
        url: 'zcode-rune://auth/callback?code=demo&state=wrong-state',
      });
      assert.equal(bad.ok, false);
      assert.equal(typeof bad.message, 'string');
      const badUrl = await client.rpc('auth.handleCallback', { url: 'not a valid url' });
      assert.equal(badUrl.ok, false);

      const ok = await client.rpc('auth.handleCallback', {
        url: `zcode-rune://auth/callback?code=demo-code&state=${encodeURIComponent(started.state)}`,
      });
      assert.equal(ok.ok, true);
      assert.equal(typeof ok.message, 'string');
      const status1 = await client.rpc('auth.status', {});
      assert.equal(status1.authenticated, true);
      assert.equal(status1.provider, 'zai');
      assert.equal(typeof status1.accountLabel, 'string');
      assert.ok(status1.accountLabel.length > 0);
      assert.equal(status1.mode, 'demo');

      const started2 = await client.rpc('auth.startOAuth', { provider: 'deepseek' });
      assert.equal(started2.provider, 'deepseek');
      assert.notEqual(started2.state, started.state);
      const ok2 = await client.rpc('auth.handleCallback', {
        url: `zcode-rune://auth/callback?state=${encodeURIComponent(started2.state)}`,
      });
      assert.equal(ok2.ok, true);
      const status2 = await client.rpc('auth.status', {});
      assert.equal(status2.authenticated, true);
      assert.equal(status2.provider, 'deepseek');
      const stale = await client.rpc('auth.handleCallback', {
        url: `zcode-rune://auth/callback?code=demo&state=${encodeURIComponent(started.state)}`,
      });
      assert.equal(stale.ok, false);
    });

    await step('git.branches/switchBranch/stage/unstage/discard/commit mutate workspace state', async () => {
      const ws = '/workspace/zcode-rune';
      const branches = await client.rpc('git.branches', { workspacePath: ws });
      assert.equal(branches.current, 'main');
      assert.ok(branches.branches.length >= 2);
      const mainBranch = branches.branches.find((b) => b.name === 'main');
      assert.ok(mainBranch);
      assert.equal(mainBranch.current, true);
      assert.equal(mainBranch.upstream, 'origin/main');
      assert.equal(typeof mainBranch.ahead, 'number');
      assert.equal(typeof mainBranch.behind, 'number');
      assert.equal(branches.branches.filter((b) => b.current).length, 1);

      const switched = await client.rpc('git.switchBranch', { workspacePath: ws, branch: 'feature/phase2' });
      assert.deepEqual(switched, { ok: true, branch: 'feature/phase2' });
      let status = await client.rpc('git.status', { workspacePath: ws });
      assert.equal(status.summary.branchName, 'feature/phase2');
      let branches2 = await client.rpc('git.branches', { workspacePath: ws });
      assert.equal(branches2.current, 'feature/phase2');
      assert.equal(branches2.branches.find((b) => b.name === 'feature/phase2').current, true);
      assert.equal(branches2.branches.find((b) => b.name === 'main').current, false);
      const badSwitch = await client.rpcError('git.switchBranch', { workspacePath: ws, branch: 'no-such-branch' });
      assert.ok(badSwitch.code);

      await client.rpc('git.switchBranch', { workspacePath: ws, branch: 'main' });
      status = await client.rpc('git.status', { workspacePath: ws });
      assert.equal(status.summary.branchName, 'main');
      assert.ok(
        status.unstaged.some(
          (c) => c.repoRelativePath === 'docs/bridge-protocol.md' && c.staged === false && c.isStaged === false,
        ),
      );
      assert.ok(
        status.staged.some(
          (c) => c.repoRelativePath === 'README.md' && c.staged === true && c.isStaged === true,
        ),
      );

      assert.deepEqual(await client.rpc('git.stage', { workspacePath: ws, paths: ['docs/bridge-protocol.md'] }), { ok: true });
      status = await client.rpc('git.status', { workspacePath: ws });
      assert.ok(!status.unstaged.some((c) => c.repoRelativePath === 'docs/bridge-protocol.md'));
      const stagedProto = status.staged.find((c) => c.repoRelativePath === 'docs/bridge-protocol.md');
      assert.ok(stagedProto);
      assert.equal(stagedProto.staged, true);
      assert.equal(stagedProto.isStaged, true);
      assert.equal(stagedProto.added, 120);
      assert.equal(stagedProto.removed, 8);

      const diffStaged = await client.rpc('git.diff', {
        workspacePath: ws,
        path: 'docs/bridge-protocol.md',
        staged: true,
      });
      assert.equal(diffStaged.availability, 'patch');
      assert.ok(diffStaged.patch.includes('@@'));
      const diffUnstaged = await client.rpc('git.diff', {
        workspacePath: ws,
        path: 'docs/bridge-protocol.md',
        staged: false,
      });
      assert.equal(diffUnstaged.availability, 'unavailable');

      assert.deepEqual(await client.rpc('git.unstage', { workspacePath: ws, paths: ['docs/bridge-protocol.md'] }), { ok: true });
      status = await client.rpc('git.status', { workspacePath: ws });
      assert.ok(status.unstaged.some((c) => c.repoRelativePath === 'docs/bridge-protocol.md'));
      assert.ok(!status.staged.some((c) => c.repoRelativePath === 'docs/bridge-protocol.md'));

      assert.deepEqual(await client.rpc('git.discard', { workspacePath: ws, paths: ['bridge/src/main.mjs'] }), { ok: true });
      status = await client.rpc('git.status', { workspacePath: ws });
      assert.ok(!status.unstaged.some((c) => c.repoRelativePath === 'bridge/src/main.mjs'));
      assert.ok(!status.staged.some((c) => c.repoRelativePath === 'bridge/src/main.mjs'));

      await client.rpc('git.stage', { workspacePath: ws, paths: ['docs/bridge-protocol.md'] });
      const beforeCommit = await client.rpc('git.status', { workspacePath: ws });
      assert.ok(beforeCommit.staged.length >= 2);
      const commit = await client.rpc('git.commit', {
        workspacePath: ws,
        message: 'feat: phase 2 bridge enhancements',
      });
      assert.equal(commit.ok, true);
      assert.match(commit.hash, /^[0-9a-f]{40}$/);
      assert.ok(commit.summary.includes('feat: phase 2 bridge enhancements'));
      assert.ok(commit.summary.includes('[main '));
      const afterCommit = await client.rpc('git.status', { workspacePath: ws });
      assert.equal(afterCommit.staged.length, 0);
      assert.equal(afterCommit.unstaged.length, 0);
      assert.equal(afterCommit.summary.isDirty, false);
      const diffAfterCommit = await client.rpc('git.diff', {
        workspacePath: ws,
        path: 'docs/bridge-protocol.md',
        staged: true,
      });
      assert.equal(diffAfterCommit.availability, 'unavailable');
      const nothingToCommit = await client.rpcError('git.commit', { workspacePath: ws, message: 'empty' });
      assert.ok(nothingToCommit.code);
      const badStage = await client.rpcError('git.stage', { workspacePath: ws, paths: 'not-an-array' });
      assert.equal(badStage.code, 'bridge.invalid_params');
    });
    await step('stdout stays NDJSON-only and logs go to stderr', async () => {
      assert.equal(client.badLines.length, 0, `invalid stdout lines: ${JSON.stringify(client.badLines.slice(0, 2))}`);
      for (const item of client.transcript) {
        assert.ok(item && typeof item === 'object');
        assert.ok('event' in item || 'id' in item);
        if ('event' in item) {
          assert.equal(typeof item.event, 'string');
          assert.ok('params' in item);
          assert.ok(!('id' in item));
        } else {
          assert.ok(!('result' in item && 'error' in item), 'result and error are mutually exclusive');
          assert.ok('result' in item || 'error' in item);
        }
      }
      assert.equal(typeof client.stderr, 'string');
    });
  } finally {
    await client.close();
  }

  console.log(`\n${passed} demo bridge test groups passed`);
}

main().catch((err) => {
  console.error(err?.stack || err);
  process.exit(1);
});