import { useEffect, useMemo, useState } from 'react';
import { Check, Database, Loader2, Plug, Plus, RefreshCw, Trash2 } from 'lucide-react';
import axios from '../api';
import DropdownMenu from './DropdownMenu';

type DbConfig = {
  id?: number;
  backend_type: string;
  connection_string: string;
  api_key: string;
  is_active: boolean;
  created_at?: string;
};

const BACKENDS: Array<{ value: string; label: string }> = [
  { value: 'json', label: 'Local JSON (default, offline)' },
  { value: 'postgres', label: 'PostgreSQL' },
  { value: 'supabase', label: 'Supabase' },
  { value: 'firebase', label: 'Firebase' },
];

// is_active travels with the form so editing the active backend keeps it active.
const EMPTY_FORM = { backend_type: 'json', connection_string: '', api_key: '', is_active: false };

const DatabaseSettings = () => {
  const [configs, setConfigs] = useState<DbConfig[]>([]);
  const [form, setForm] = useState(EMPTY_FORM);
  const [editingId, setEditingId] = useState<number | null>(null);
  const [status, setStatus] = useState<{ tone: 'ok' | 'err' | 'info'; text: string } | null>(null);
  const [busy, setBusy] = useState(false);

  const load = async () => {
    try {
      // Paths are relative to the axios baseURL ('/api') — see api.ts.
      const { data } = await axios.get<DbConfig[]>('/db-configs');
      setConfigs(Array.isArray(data) ? data : []);
    } catch (err: any) {
      console.error(err);
      setStatus({ tone: 'err', text: err?.message || 'Could not read the saved configurations.' });
    }
  };

  useEffect(() => {
    void load();
  }, []);

  const active = useMemo(() => configs.find((c) => c.is_active), [configs]);

  const submit = async (event: React.FormEvent) => {
    event.preventDefault();
    setBusy(true);
    setStatus({ tone: 'info', text: 'Saving configuration…' });
    try {
      if (editingId) {
        await axios.put(`/db-configs/${editingId}`, form);
        setStatus({ tone: 'ok', text: 'Configuration updated.' });
      } else {
        await axios.post('/db-configs', form);
        setStatus({ tone: 'ok', text: 'Configuration saved.' });
      }
      setForm(EMPTY_FORM);
      setEditingId(null);
      await load();
    } catch (err: any) {
      setStatus({ tone: 'err', text: err?.message || 'Could not save the configuration.' });
    } finally {
      setBusy(false);
    }
  };

  const test = async () => {
    setBusy(true);
    setStatus({ tone: 'info', text: `Testing ${form.backend_type}…` });
    try {
      const { data } = await axios.post<string>('/db-configs/test', form);
      setStatus({ tone: 'ok', text: String(data) });
    } catch (err: any) {
      setStatus({ tone: 'err', text: err?.message || 'Connection failed.' });
    } finally {
      setBusy(false);
    }
  };

  const activate = async (id: number) => {
    setBusy(true);
    try {
      await axios.post(`/db-configs/${id}/activate`);
      await load();
      setStatus({ tone: 'ok', text: 'Backend activated. New requests use it immediately.' });
    } catch (err: any) {
      setStatus({ tone: 'err', text: err?.message || 'Could not activate this backend.' });
    } finally {
      setBusy(false);
    }
  };

  const edit = (config: DbConfig) => {
    setEditingId(config.id ?? null);
    setForm({
      backend_type: config.backend_type,
      connection_string: config.connection_string || '',
      api_key: config.api_key || '',
      is_active: Boolean(config.is_active),
    });
    setStatus({ tone: 'info', text: 'Loaded into the form — edit and Save to update.' });
  };

  const remove = async (id: number) => {
    try {
      await axios.delete(`/db-configs/${id}`);
      await load();
    } catch (err: any) {
      setStatus({ tone: 'err', text: err?.message || 'Could not delete the configuration.' });
    }
  };

  return (
    <div className="space-y-4">
      <div className="rounded-2xl border border-slate-200 bg-white p-4 shadow-sm">
        <div className="mb-3 flex items-center gap-2">
          <Database className="h-4 w-4 text-emerald-600" />
          <h4 className="text-[11px] font-black uppercase tracking-[0.2em] text-slate-900">Storage backend</h4>
        </div>
        <p className="mb-4 text-[11px] leading-relaxed text-slate-500">
          Records are stored locally by default. Add an external database, run <b>Test connection</b> to
          confirm the server is reachable, then save it. Only backends whose driver is compiled into
          this build can be made active — <b>Local JSON</b> always is.
        </p>

        <form onSubmit={submit} className="grid grid-cols-1 gap-3 md:grid-cols-2">
          <label className="text-[9px] font-black uppercase tracking-[0.2em] text-slate-400">
            Backend type
            <div className="mt-1">
              <DropdownMenu
                variant="light"
                value={form.backend_type}
                onChange={(value) => setForm({ ...form, backend_type: value })}
                options={BACKENDS}
                className="w-full"
                buttonClassName="!h-[38px] rounded-xl"
                menuClassName="w-full"
              />
            </div>
          </label>

          <label className="text-[9px] font-black uppercase tracking-[0.2em] text-slate-400">
            Connection string / URL
            <input
              className="mt-1 w-full rounded-xl border border-slate-200 bg-white px-3 py-2 text-[12px] text-slate-800"
              placeholder="postgresql://user:pass@host:5432/db"
              value={form.connection_string}
              onChange={(e) => setForm({ ...form, connection_string: e.target.value })}
            />
          </label>

          <label className="text-[9px] font-black uppercase tracking-[0.2em] text-slate-400">
            API key / service key
            <input
              className="mt-1 w-full rounded-xl border border-slate-200 bg-white px-3 py-2 text-[12px] text-slate-800"
              placeholder="optional"
              value={form.api_key}
              onChange={(e) => setForm({ ...form, api_key: e.target.value })}
            />
          </label>

          {/* flex-wrap: the Cancel button appears only while editing and must
              never overflow the form cell. */}
          <div className="flex flex-wrap items-end gap-2">
            <button
              type="submit"
              disabled={busy}
              className="flex items-center gap-1.5 rounded-xl bg-slate-900 px-4 py-2.5 text-[11px] font-black uppercase tracking-widest text-white disabled:opacity-50"
            >
              {editingId ? <Check className="h-3.5 w-3.5" /> : <Plus className="h-3.5 w-3.5" />}
              {editingId ? 'Update' : 'Save'}
            </button>
            <button
              type="button"
              onClick={test}
              disabled={busy}
              className="flex items-center gap-1.5 rounded-xl border border-slate-200 px-4 py-2.5 text-[11px] font-black uppercase tracking-widest text-slate-600 disabled:opacity-50"
            >
              {busy ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <Plug className="h-3.5 w-3.5" />}
              Test
            </button>
            {editingId && (
              <button
                type="button"
                onClick={() => {
                  setEditingId(null);
                  setForm(EMPTY_FORM);
                }}
                className="rounded-xl border border-slate-200 px-3 py-2.5 text-[11px] font-black uppercase tracking-widest text-slate-500"
              >
                Cancel
              </button>
            )}
          </div>
        </form>

        {status && (
          <div
            className={`mt-3 rounded-xl border px-3 py-2 text-[11px] font-semibold ${
              status.tone === 'ok'
                ? 'border-emerald-200 bg-emerald-50 text-emerald-700'
                : status.tone === 'err'
                  ? 'border-rose-200 bg-rose-50 text-rose-700'
                  : 'border-slate-200 bg-slate-50 text-slate-600'
            }`}
          >
            {status.text}
          </div>
        )}
      </div>

      <div className="rounded-2xl border border-slate-200 bg-white p-4 shadow-sm">
        <div className="mb-3 flex items-center justify-between">
          <h4 className="text-[11px] font-black uppercase tracking-[0.2em] text-slate-900">Saved configurations</h4>
          <button
            onClick={load}
            className="flex items-center gap-1 rounded-lg border border-slate-200 px-2 py-1 text-[9px] font-black uppercase tracking-widest text-slate-500"
          >
            <RefreshCw className="h-3 w-3" /> Refresh
          </button>
        </div>

        <table className="w-full text-left text-[11px]">
          <thead>
            <tr className="text-[9px] font-black uppercase tracking-[0.2em] text-slate-400">
              <th className="pb-2">Backend</th>
              <th className="pb-2">Connection</th>
              <th className="pb-2">State</th>
              <th className="pb-2 text-right">Actions</th>
            </tr>
          </thead>
          <tbody>
            {configs.map((c) => (
              <tr key={c.id} className="border-t border-slate-100">
                <td className="py-2 font-bold text-slate-800">{c.backend_type}</td>
                <td className="py-2 text-slate-500">{c.connection_string || '—'}</td>
                <td className="py-2">
                  <span
                    className={`rounded-full px-2 py-0.5 text-[9px] font-black uppercase tracking-widest ${
                      c.is_active ? 'bg-emerald-100 text-emerald-700' : 'bg-slate-100 text-slate-500'
                    }`}
                  >
                    {c.is_active ? 'active' : 'inactive'}
                  </span>
                </td>
                <td className="py-2 text-right">
                  <div className="flex justify-end gap-1.5">
                    <button
                      onClick={() => edit(c)}
                      className="rounded-lg border border-slate-200 px-2 py-1 text-[9px] font-black uppercase tracking-widest text-slate-600"
                    >
                      Edit
                    </button>
                    <button
                      onClick={() => activate(c.id as number)}
                      disabled={c.is_active}
                      className="rounded-lg bg-emerald-600 px-2 py-1 text-[9px] font-black uppercase tracking-widest text-white disabled:opacity-40"
                    >
                      Activate
                    </button>
                    <button
                      onClick={() => remove(c.id as number)}
                      disabled={c.is_active}
                      className="rounded-lg border border-rose-200 px-2 py-1 text-[9px] font-black uppercase tracking-widest text-rose-600 disabled:opacity-30"
                    >
                      <Trash2 className="h-3 w-3" />
                    </button>
                  </div>
                </td>
              </tr>
            ))}
            {!configs.length && (
              <tr>
                <td colSpan={4} className="py-6 text-center text-[11px] text-slate-400">
                  No saved configurations yet. Active backend:{' '}
                  <span className="font-bold text-slate-600">{active?.backend_type ?? 'none'}</span>
                </td>
              </tr>
            )}
          </tbody>
        </table>
      </div>
    </div>
  );
};

export default DatabaseSettings;