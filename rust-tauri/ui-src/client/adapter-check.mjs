// Self-check for the axios→Tauri adapter in src/api.ts.
// Regression guard: route builders are called as build(path, data); a builder
// that reads the wrong argument silently sends `{ input: {} }` (the old
// "Untitled Task" bug). Run with: npm run check:api
import { build } from 'esbuild';
import { unlinkSync } from 'fs';
import { tmpdir } from 'os';
import { join } from 'path';
import { pathToFileURL } from 'url';

const out = join(tmpdir(), `pts-api-check-${process.pid}.mjs`);
await build({ entryPoints: ['src/api.ts'], bundle: true, format: 'esm', platform: 'browser', outfile: out, logLevel: 'silent' });

const calls = [];
globalThis.window = { __TAURI_INVOKE__: (cmd, args) => { calls.push({ cmd, args }); return Promise.resolve([]); } };
const api = (await import(pathToFileURL(out).href)).default;

await api.post('http://localhost:5000/api/todos', { task: 'call back', due_date: '2026-12-25', due_time: '09:00', completed: false });
await api.post('/api/customers', { name: 'Acme' });
await api.post('/api/db-configs', { backend_type: 'json', is_active: true });
await api.put('/api/projects/7', { qty: 5 });
await api.delete('/api/todos/3');

let failed = false;
const expect = (cmd, check) => {
  const call = calls.find((c) => c.cmd === cmd);
  const ok = Boolean(call) && check(call.args);
  console.log(`${ok ? 'PASS' : 'FAIL'} ${cmd}: ${JSON.stringify(call?.args)}`);
  if (!ok) failed = true;
};
expect('todo_create', (a) => a.input?.task === 'call back' && a.input?.due_date === '2026-12-25' && a.input?.due_time === '09:00');
expect('customer_create', (a) => a.input?.name === 'Acme');
expect('db_config_create', (a) => a.input?.backend_type === 'json' && a.input?.is_active === true);
expect('project_update', (a) => a.id === 7 && a.input?.qty === 5);
expect('todo_delete', (a) => a.id === 3);

unlinkSync(out);
if (failed) { console.error('adapter check FAILED'); process.exit(1); }
console.log('adapter check OK');