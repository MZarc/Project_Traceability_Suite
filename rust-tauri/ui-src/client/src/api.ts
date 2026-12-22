/**
 * axios instance whose adapter talks to the Rust/Tauri backend over `invoke`
 * instead of the old localhost REST server. Route table mirrors the routes the
 * original Node server exposed.
 */

import axios, { AxiosAdapter, AxiosResponse } from 'axios';

type Route = {
  method: string;
  pattern: RegExp;
  command: string;
  build?: (path: string, data: unknown) => Record<string, unknown>;
};

/// `/api/projects/3`, `http://localhost:5000/api/projects/3` and `/projects/3`
/// all normalise to `/projects/3`.
const normalizePath = (raw: unknown) => {
  let path = String(raw ?? '').split('?')[0];
  path = path.replace(/^[a-z]+:\/\/[^/]+/i, '');
  path = path.replace(/^\/+/, '');
  // Tolerate the baseURL prefix appearing twice (relative "/api/…" calls).
  path = path.replace(/^(api\/)+/, '');
  return `/${path}`;
};

const idFromPath = (path: string) => Number(path.split('/').filter(Boolean).pop());

/// axios hands the adapter the request body as a JSON string.
const parseBody = (raw: unknown): unknown => {
  if (typeof raw === 'string') {
    try {
      return JSON.parse(raw);
    } catch {
      return {};
    }
  }
  return raw ?? {};
};

// build() is always called as (path, data) — bodyArg must ignore the path or
// it parses the URL as the body and sends an empty input (the old todo bug).
const bodyArg = (_path: string, data: unknown): Record<string, unknown> => ({ input: parseBody(data) });
const idAndBody = (path: string, data: unknown) => ({ id: idFromPath(path), input: parseBody(data) });
const idOnly = (path: string) => ({ id: idFromPath(path) });

const ROUTES: Route[] = [
  { method: 'get', pattern: /^\/projects$/, command: 'projects_list' },
  { method: 'post', pattern: /^\/projects$/, command: 'project_create', build: bodyArg },
  { method: 'put', pattern: /^\/projects\/\d+$/, command: 'project_update', build: idAndBody },
  { method: 'delete', pattern: /^\/projects\/\d+$/, command: 'project_delete', build: idOnly },
  { method: 'delete', pattern: /^\/projects-clear$/, command: 'projects_clear' },
  { method: 'get', pattern: /^\/customers$/, command: 'customers_list' },
  { method: 'post', pattern: /^\/customers$/, command: 'customer_create', build: bodyArg },
  { method: 'put', pattern: /^\/customers\/\d+$/, command: 'customer_update', build: idAndBody },
  { method: 'delete', pattern: /^\/customers\/\d+$/, command: 'customer_delete', build: idOnly },
  { method: 'get', pattern: /^\/todos$/, command: 'todos_list' },
  { method: 'post', pattern: /^\/todos$/, command: 'todo_create', build: bodyArg },
  { method: 'put', pattern: /^\/todos\/\d+$/, command: 'todo_update', build: idAndBody },
  { method: 'delete', pattern: /^\/todos\/\d+$/, command: 'todo_delete', build: idOnly },
  { method: 'get', pattern: /^\/columns$/, command: 'columns_list' },
  { method: 'post', pattern: /^\/columns$/, command: 'column_create', build: (_p, d: any) => ({ name: d?.name ?? '' }) },
  { method: 'post', pattern: /^\/import-excel$/, command: 'import_excel', build: (_p, d: any) => ({ projects: d?.projects ?? [], mappings: d?.mappings ?? {} }) },
  { method: 'get', pattern: /^\/db-configs$/, command: 'db_config_list' },
  { method: 'post', pattern: /^\/db-configs$/, command: 'db_config_create', build: bodyArg },
  { method: 'put', pattern: /^\/db-configs\/\d+$/, command: 'db_config_update', build: idAndBody },
  { method: 'delete', pattern: /^\/db-configs\/\d+$/, command: 'db_config_delete', build: idOnly },
  { method: 'post', pattern: /^\/db-configs\/\d+\/activate$/, command: 'db_config_set_active', build: idOnly },
  { method: 'post', pattern: /^\/db-configs\/test$/, command: 'db_config_test', build: bodyArg },
];

const tauriAdapter: AxiosAdapter = (config) => {
  const method = (config.method || 'get').toLowerCase();
  const path = normalizePath(config.url);
  const route = ROUTES.find((r) => r.method === method && r.pattern.test(path));
  if (!route) {
    return Promise.reject(new Error(`no Tauri route for ${method.toUpperCase()} ${path}`));
  }
  const fn = (window as any).__TAURI_INVOKE__;
  if (typeof fn !== 'function') {
    return Promise.reject(new Error('Tauri bridge unavailable'));
  }
  const args = route.build ? route.build(path, parseBody(config.data)) : {};

  return Promise.resolve(fn(route.command, args))
    .then((data: unknown) => {
      const response: AxiosResponse = {
        data,
        status: 200,
        statusText: 'OK',
        headers: {},
        config,
      };
      return response;
    })
    .catch((error: unknown) => {
      const message = typeof error === 'string' ? error : (error as Error)?.message || String(error);
      return Promise.reject(new Error(`${route.command}: ${message}`));
    });
};

export default axios.create({ baseURL: '/api', adapter: tauriAdapter });