// Read-only probe of codex app-server: initialize, account/read, account/rateLimits/read.
// Never calls consume/login/logout. Redacts emails/ids in output.
const { spawn } = require('child_process');
const t0 = Date.now();
const env = { ...process.env };
if (process.argv[2]) env.CODEX_HOME = process.argv[2];
const p = spawn('codex', ['app-server'], { env, stdio: ['pipe', 'pipe', 'pipe'], shell: false });
let buf = '', id = 0; const pending = new Map(); const notes = [];
const mark = (l) => console.log(`[${String(Date.now() - t0).padStart(5)} ms] ${l}`);
p.stdout.on('data', (d) => {
  buf += d; let i;
  while ((i = buf.indexOf('\n')) >= 0) {
    const line = buf.slice(0, i); buf = buf.slice(i + 1); if (!line.trim()) continue;
    let m; try { m = JSON.parse(line); } catch { mark('non-json line'); continue; }
    if (m.id != null && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); }
    else if (m.method) notes.push(m.method);
  }
});
p.stderr.on('data', () => {});
const call = (method, params) => new Promise((res) => { const i = ++id; pending.set(i, res); p.stdin.write(JSON.stringify({ jsonrpc: '2.0', id: i, method, params }) + '\n'); });
const redact = (o) => JSON.parse(JSON.stringify(o, (k, v) => (/email|userId|accountId|^id$|workspaceName|balance/i.test(k) && v != null ? '<redacted>' : v)));
const shape = (o, d = 0) => { if (o === null || typeof o !== 'object') return typeof o === 'string' ? '<str>' : o; if (Array.isArray(o)) return o.length ? [shape(o[0], d + 1), `…×${o.length}`] : []; const r = {}; for (const [k, v] of Object.entries(o)) r[k] = shape(v, d + 1); return r; };
(async () => {
  mark('spawned');
  const init = await call('initialize', { clientInfo: { name: 'aq-probe', version: '0.0.1' }, capabilities: { experimentalApi: true } });
  mark('initialize ' + (init.error ? 'ERR ' + init.error.message : 'ok'));
  p.stdin.write(JSON.stringify({ jsonrpc: '2.0', method: 'initialized' }) + '\n');
  const acc = await call('account/read', { refreshToken: false });
  mark('account/read ' + (acc.error ? 'ERR ' + acc.error.message : 'ok'));
  if (acc.result) console.log(JSON.stringify(redact(acc.result)));
  const rl = await call('account/rateLimits/read', {});
  mark('account/rateLimits/read ' + (rl.error ? 'ERR ' + rl.error.message : 'ok'));
  if (rl.result) {
    const r = rl.result;
    console.log('ordinaryUsageAllowed=', r.ordinaryUsageAllowed, ' resetCredits.availableCount=', r.rateLimitResetCredits && r.rateLimitResetCredits.availableCount);
    const snap = r.rateLimits || {};
    console.log('primary=', JSON.stringify(snap.primary), ' secondary=', JSON.stringify(snap.secondary), ' reached=', snap.rateLimitReachedType, ' plan=', snap.planType);
    console.log('buckets=', Object.keys(r.rateLimitsByLimitId || {}).join(','));
    console.log('shape=', JSON.stringify(shape(redact(r))).slice(0, 900));
  }
  const a2 = Date.now(); await call("account/read", { refreshToken: false }); mark(`second account/read took ${Date.now() - a2} ms (warm)`);
  try { const ws = require("child_process").execSync(`powershell -NoProfile -Command "(Get-Process -Id ${p.pid}).WorkingSet64/1MB; (Get-CimInstance Win32_Process -Filter \"ParentProcessId=${p.pid}\" | Measure-Object).Count"`).toString().trim().split(/\r?\n/); mark(`app-server RSS ${(+ws[0]).toFixed(0)} MB, child processes ${ws[1]}`); } catch (e) { mark("mem probe failed") }
  const rl2s = Date.now(); await call('account/rateLimits/read', {}); mark(`second rateLimits/read took ${Date.now() - rl2s} ms (warm process)`);
  setTimeout(() => { mark('notifications: ' + [...new Set(notes)].join(', ')); p.kill(); process.exit(0); }, 300);
})();
setTimeout(() => { mark('TIMEOUT'); p.kill(); process.exit(1); }, 30000);
