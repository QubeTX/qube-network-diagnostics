// Offline differential test. Build the Rust replay first, then point
// SPEEDQX_CANONICAL at a checked-out SpeedQX tree with npm ci installed.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const root = resolve(process.env.SPEEDQX_CANONICAL ?? '../speedtest');
const binary = process.env.SPEEDQX_REPLAY ?? resolve('target/debug/examples/v6-replay');
const json = (name) => JSON.parse(readFileSync(name, 'utf8'));
assert.deepEqual(
  json('src/speedtest/measurement-contract-v6.json'),
  json(resolve(root, 'src/services/v6/contract.json')),
);
const requireWeb = createRequire(resolve(root, 'package.json'));
const { createServer } = await import(pathToFileURL(requireWeb.resolve('vite')));
const server = await createServer({
  root,
  configFile: false,
  appType: 'custom',
  server: { middlewareMode: true, hmr: false, watch: null },
  optimizeDeps: { noDiscovery: true },
});

// Rates cover stalls, exact verification and agreement boundaries and outliers.
const rates = [0, 1.68, 3.4, 79.999, 80, 89.999, 90, 100, 117.39, 138.89];
function trace(provider, direction, pass, purpose, mbps) {
  const socket = ['msak', 'ndt7'].includes(provider);
  const streams = provider === 'ndt7' ? 1 : 2;
  const points = Array.from({ length: purpose === 'base' ? 21 : 17 }, (_, i) => ({
    t: 500 * i,
    bytes: Math.round(i * 62500 * mbps),
  }));
  return {
    provider,
    direction,
    pass,
    purpose,
    points,
    route: provider + '.test',
    endpoint: 'https://example.test/',
    streams,
    confirmedLanes: streams,
    offeredBytes: 0,
    warmupMs: 2000,
    maxGapMs: 500,
    stopReason: 'complete',
    transport: socket ? 'websocket' : 'https',
    accounting:
      direction === 'download' ? 'received' : socket ? 'server-received' : 'completed-request',
  };
}
function probes(reference, count) {
  const series = (n) => Array.from({ length: n }, (_, i) => ((i * 17) % 29) + 0.25);
  return {
    reference,
    samples: { idle: series(count), download: series(5), upload: series(4) },
    failures: { idle: 1, download: 0, upload: 0 },
    attempts: { idle: count + 1, download: 5, upload: 4 },
  };
}
const normal = (obj) =>
  JSON.parse(
    JSON.stringify(obj, (key, v) =>
      typeof v === 'number' ? Math.round(v * 1e6) / 1e6 : key === 'warnings' ? [...v].sort() : v,
    ),
  );
let count = 0;
try {
  const { scoreProbes, scoreDirection } = await server.ssrLoadModule('/src/services/v6/score.ts');
  const { confirmations, planBase } = await server.ssrLoadModule('/src/services/v6/engine.ts');
  for (const deep of [false, true]) {
    const profile = deep ? 'full' : 'fast';
    const sources = deep
      ? ['cloudflare', 'msak', 'librespeed', 'cachefly', 'vultr', 'fastcom']
      : ['cloudflare', 'msak'];
    for (let i = 0; i < 80; i++) {
      const reverse = i % 2 === 1;
      const base = planBase(sources, deep, reverse);
      const traces = base.map(({ provider, direction, pass, purpose }, j) =>
        trace(provider, direction, pass, purpose, j % 2 ? 100 : rates[(i + j) % rates.length]),
      );
      const extra = confirmations(traces, deep);
      for (const j of extra.slice(0, i % (extra.length + 1))) {
        traces.push(trace(j.provider, j.direction, j.pass, j.purpose, i % 3 ? 100 : 90));
        if (!deep && i % 4 === 0) traces.push(trace(j.provider, j.direction, 3, 'confirm', 99));
      }
      const first = traces[0];
      switch (Math.floor(i / 5)) {
        case 1:
          first.points[8].valid = false;
          break;
        case 2:
          first.confirmedLanes = 1;
          break;
        case 3:
          first.stopReason = 'failed';
          first.reason = 'HTTP 503';
          break;
        case 4:
          first.points[10].t = first.points[9].t;
          break;
        case 5:
          first.points.length = 12;
          break;
        case 6:
          first.reportAgeMs = 1801;
          break;
        case 7:
          first.route = 'different.test';
          break;
        case 8:
          first.maxGapMs = 1100;
          break;
        case 9:
          first.accounting = 'offered';
          break;
        case 10:
          first.stopReason = 'byte-limit';
          break;
        case 11:
          traces.push({ ...first, route: 'duplicate.test' });
          break;
        case 12:
          traces.push(trace('ndt7', 'download', 1, 'diagnostic', 999));
          break;
        case 13:
          first.provider = 'unknown';
          break;
        case 14:
          traces.length = 0;
          break;
      }
      const sets = [probes('z', i % 21), probes('b', 20), probes('z', 4)];
      const native = JSON.parse(
        execFileSync(binary, {
          input: JSON.stringify({ profile, record: { traces, probes: sets }, sources, reverse }),
        }),
      );
      const expected = {
        download: scoreDirection(traces, 'download', profile),
        upload: scoreDirection(traces, 'upload', profile),
        latency: scoreProbes(sets),
        confirmations: confirmations(traces, deep),
        base,
      };
      try {
        assert.deepEqual(normal(native), normal(expected));
      } catch (err) {
        console.error('Mismatch in', profile, 'case', i);
        throw err;
      }
      count++;
    }
  }
  console.log('Matched SpeedQX 6.2 on', count, 'Quick and Deep cases.');
} finally {
  await server.close();
}
